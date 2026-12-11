//! Motor da área de transferência. Regra de ouro: nada sai nem entra sem conferir, na hora, se o
//! aparelho está pareado e ligado (`allowed`); a fila de um canal guarda só ids, nunca conteúdo.

use super::devices::{valid_code, Devices, Entry, Loaded};
use super::legacy::{self, Imported};
use super::lock;
use super::proto::*;
use super::settings::Settings;
use super::store::{content_id, Item, NewItem, Store, Upsert, DAY_MS};
use crate::engine::Engine;
use crate::session::{self, client_handshake, recv_msg, send_msg, Reader, Writer, T_DATA, T_JSON};
use crate::store::{now_ms, Peer};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Sem nada para dizer por este tempo, o canal manda um `ping`.
const PING: Duration = Duration::from_secs(15);
/// Sem receber nada por este tempo, o canal caiu.
const SILENCE: Duration = Duration::from_secs(45);
/// Canal que durou isto conta como bom: a espera para religar volta ao começo.
const STEADY: Duration = Duration::from_secs(30);
/// Quanto tempo um conteúdo aplicado aqui é reconhecido como eco.
const ECHO: Duration = Duration::from_secs(4);
/// Pasta (dentro de `clip/`) onde a cópia do histórico do RenanClip é conferida.
const IMPORTANDO: &str = "importando";

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub on: bool,
    pub connected: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Status {
    /// "off" (não aberta), "active", "paused", "standby" ou "error".
    pub state: &'static str,
    /// Por que não abriu.
    pub error: Option<String>,
    /// Aberta, mas com algo a avisar (lista de aparelhos ilegível ou sumida).
    pub warning: Option<String>,
}

enum Out {
    Msg(Msg),
    Inv,
    Item { id: String, live: bool },
    Close,
}

/// O que foi combinado na abertura do canal. Muda a chave de um dos lados, muda o código, e o
/// canal antigo deixa de valer.
struct Gate {
    closed: AtomicBool,
    mine: String,
    theirs: String,
}

struct Conn {
    cid: u64,
    by_me: bool,
    tx: Sender<Out>,
    sock: TcpStream,
    gate: Arc<Gate>,
}

impl Conn {
    fn kill(self) {
        self.gate.closed.store(true, SeqCst);
        let _ = self.tx.send(Out::Close);
        let _ = self.sock.shutdown(Shutdown::Both);
    }
}

struct Dial {
    fails: u32,
    next: Instant,
    addrs: Vec<SocketAddr>,
    busy: bool,
}

// Ordem das travas: conns → manut → (list | settings) → banco. Nunca o contrário.
struct Inner {
    eng: Engine,
    me: String,
    store: Store,
    settings: Mutex<Settings>,
    /// Limpeza, troca de ajustes e importação, uma de cada vez: a limpeza nunca roda no meio de
    /// uma importação nem com ajustes de antes dela.
    manut: Mutex<()>,
    list: Mutex<Devices>,
    conns: Mutex<HashMap<String, Conn>>,
    dials: Mutex<HashMap<String, Dial>>,
    applied: Mutex<Vec<(String, Instant)>>,
    /// Ids que este aparelho recusou ou expulsou: não são pedidos de novo a cada conexão.
    refused: Mutex<Refused>,
    clock: Mutex<i64>,
    tx: Mutex<Sender<Event>>,
    wake: (Mutex<bool>, Condvar),
    standby: AtomicBool,
    stop: AtomicBool,
    seq: AtomicU64,
}

#[derive(Clone)]
pub struct Clip(Arc<Inner>);

/// Quantos ids recusados a memória guarda; os mais antigos saem primeiro.
const REFUSED_MAX: usize = 2000;
/// Quanto à frente do relógio daqui o `ts` vindo da rede pode estar.
const SKEW_MS: i64 = 5 * 60 * 1000;

/// Memória (só deste processo, limitada) dos itens que não servem para este aparelho.
#[derive(Default)]
struct Refused {
    /// Id → hora da cópia recusada: só uma cópia mais nova é pedida de novo.
    map: HashMap<String, i64>,
    order: VecDeque<String>,
}

impl Refused {
    fn add(&mut self, id: &str, ts: i64) {
        if let Some(t) = self.map.get_mut(id) {
            *t = ts.max(*t);
            return;
        }
        self.map.insert(id.to_string(), ts);
        self.order.push_back(id.to_string());
        while self.order.len() > REFUSED_MAX {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
    }
    fn has(&self, id: &str, ts: i64) -> bool {
        self.map.get(id).is_some_and(|t| ts <= *t)
    }
    fn contains(&self, id: &str) -> bool {
        self.map.contains_key(id)
    }
    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

/// Espera antes de tentar de novo: dobra a cada falha, até 5 min.
fn backoff(fails: u32) -> Duration {
    Duration::from_secs(2u64.saturating_pow(fails.min(16)).min(300))
}

fn raw_id(id: &str) -> Option<[u8; 16]> {
    if !valid_code(id) {
        return None;
    }
    hex::decode(id).ok()?.try_into().ok()
}

impl Clip {
    pub(crate) fn open(eng: Engine, standby: bool) -> Result<(Clip, Receiver<Event>)> {
        let dir = eng.store().dir.join("clip");
        std::fs::create_dir_all(&dir).with_context(|| format!("criando {}", dir.display()))?;
        let store = Store::open(&dir.join("historico.db")).context("abrindo o histórico")?;
        // Cópia do RenanClip que sobrou de uma importação interrompida.
        let _ = std::fs::remove_dir_all(dir.join(IMPORTANDO));
        // Ajustes ilegíveis: pausada, até alguém conferir.
        let settings = match store.setting("settings") {
            None => Settings::default(),
            Some(j) => serde_json::from_str(&j).unwrap_or_else(|_| Settings {
                paused: true,
                ..Default::default()
            }),
        }
        .clamp();

        let seen = eng.settings().clip_iniciada || store.setting("iniciada").is_some();
        let (mut list, how) = Devices::load(&dir.join("aparelhos.json"), !seen);
        let mut clock = list
            .max_since()
            .max(store.last_copied_here()?)
            .max(now_ms());
        if matches!(how, Loaded::First) {
            let peers = eng.store().peers();
            clock = peers.iter().map(|p| p.paired_at).fold(clock + 1, i64::max);
            list.change(|m| {
                for p in &peers {
                    m.insert(p.id.clone(), Entry::new(clock));
                }
            })?;
        }
        // Marca nos dois lugares que a lista já existiu: se sumir, ninguém volta ligado.
        if !seen || !eng.settings().clip_iniciada {
            store.set_setting("iniciada", "1")?;
            eng.store().update_settings(|s| s.clip_iniciada = true)?;
        }

        let (tx, rx) = channel();
        let clip = Clip(Arc::new(Inner {
            me: eng.id(),
            eng,
            store,
            settings: Mutex::new(settings),
            manut: Mutex::new(()),
            list: Mutex::new(list),
            conns: Mutex::new(HashMap::new()),
            dials: Mutex::new(HashMap::new()),
            applied: Mutex::new(Vec::new()),
            refused: Mutex::new(Refused::default()),
            clock: Mutex::new(clock),
            tx: Mutex::new(tx),
            wake: (Mutex::new(false), Condvar::new()),
            standby: AtomicBool::new(standby),
            stop: AtomicBool::new(false),
            seq: AtomicU64::new(1),
        }));
        clip.purge();
        let c2 = clip.clone();
        std::thread::Builder::new()
            .name("clip-maint".into())
            .spawn(move || c2.maint())?;
        Ok((clip, rx))
    }

    /// Fecha tudo, de vez.
    pub(crate) fn close(&self) {
        self.0.stop.store(true, SeqCst);
        self.kill_all();
        self.poke();
    }

    fn emit(&self, e: Event) {
        let _ = lock(&self.0.tx).send(e);
    }

    /// Relógio que só anda para frente: a ordem entre "copiei" e "liguei o aparelho" não depende
    /// de acerto de hora do sistema.
    fn tick(&self, at_least: i64) -> i64 {
        let mut c = lock(&self.0.clock);
        *c = c.saturating_add(1).max(now_ms()).max(at_least);
        *c
    }

    fn poke(&self) {
        *lock(&self.0.wake.0) = true;
        self.0.wake.1.notify_all();
    }

    // ---------- histórico ----------

    /// Cópia feita neste aparelho: guarda e manda a quem está ligado. `None` = ignorada (pausada,
    /// em espera, sensível, app ignorado, eco, vazia ou acima do limite).
    pub fn local_copy(&self, c: LocalCopy) -> Option<String> {
        let s = self.settings();
        if s.paused
            || self.in_standby()
            || c.sensitive
            || c.source_app.as_deref().is_some_and(|a| s.is_ignored(a))
        {
            return None;
        }
        let mut name = String::new();
        let (text, blob) = match c.kind.as_str() {
            "text" => {
                let t = c
                    .text
                    .filter(|t| !t.trim().is_empty() && t.len() <= MAX_TEXT)?;
                (Some(t), None)
            }
            "image" if s.sync_images => (None, Some(c.bytes?)),
            "file" if s.sync_files => {
                name = c
                    .name
                    .chars()
                    .map(|x| {
                        if x.is_control() || matches!(x, '/' | '\\' | ':') {
                            '_'
                        } else {
                            x
                        }
                    })
                    .collect();
                if !safe_name(&name) {
                    return None;
                }
                (None, Some(c.bytes?))
            }
            _ => return None,
        };
        if blob
            .as_ref()
            .is_some_and(|b| b.is_empty() || b.len() > s.max_blob())
        {
            return None;
        }
        let bytes = match (&text, &blob) {
            (Some(t), _) => t.as_bytes(),
            (_, Some(b)) => b.as_slice(),
            _ => return None,
        };
        let id = content_id(&c.kind, &name, bytes);
        if self.recently_applied(&id) {
            return None;
        }
        let size = bytes.len() as i64;
        let item = NewItem {
            kind: c.kind,
            name,
            mime: c.mime,
            text,
            origin: self.0.me.clone(),
        };
        let marca = self.tick(0);
        self.0
            .store
            .copy_here(&id, &item, size, now_ms(), marca, blob.as_deref())
            .map_err(|e| log::warn!("área de transferência: {e:#}"))
            .ok()?;
        self.purge();
        self.emit(Event::History);
        self.broadcast(&id);
        Some(id)
    }

    /// Item da lista usado de novo: sobe ao topo e conta como copiado aqui (vai a quem está
    /// ligado). Pausada ou em espera, só sobe ao topo.
    pub fn touch(&self, id: &str) {
        let blocked = self.settings().paused || self.in_standby();
        let marca = (!blocked).then(|| self.tick(0));
        if matches!(
            self.0.store.touch(id, &self.0.me, now_ms(), marca),
            Ok(true)
        ) {
            self.emit(Event::History);
            if !blocked {
                self.broadcast(id);
            }
        }
    }

    /// O app acabou de pôr este item na área de transferência do sistema: se o observador vir o
    /// mesmo conteúdo nos próximos segundos, é eco.
    pub fn mark_applied(&self, id: &str) {
        let mut v = lock(&self.0.applied);
        v.retain(|(x, at)| x != id && at.elapsed() < ECHO);
        v.push((id.to_string(), Instant::now()));
    }
    fn recently_applied(&self, id: &str) -> bool {
        lock(&self.0.applied)
            .iter()
            .any(|(x, at)| x == id && at.elapsed() < ECHO)
    }

    /// `kind`: text, image, file ou `None` (todos). A busca olha texto, nome e OCR.
    pub fn history(&self, query: &str, kind: Option<&str>, limit: usize) -> Result<Vec<Item>> {
        self.0.store.history(query, kind, limit)
    }

    pub fn payload(&self, id: &str) -> Option<Payload> {
        let it = self.0.store.get(id).ok().flatten()?;
        match it.kind.as_str() {
            "text" => self.0.store.full_text(id).map(Payload::Text),
            "image" => self.0.store.blob(id).map(|png| Payload::Image { png }),
            "file" => self.0.store.blob(id).map(|bytes| Payload::File {
                name: it.name,
                mime: it.mime,
                bytes,
            }),
            _ => None,
        }
    }

    pub fn pin(&self, id: &str, pinned: bool) -> Result<()> {
        self.0.store.set_pinned(id, pinned)?;
        self.emit(Event::History);
        Ok(())
    }
    pub fn delete(&self, id: &str) -> Result<()> {
        self.0.store.delete(id, now_ms())?;
        self.emit(Event::History);
        Ok(())
    }
    /// Apaga tudo o que não está fixado; devolve quantos.
    pub fn clear(&self) -> Result<usize> {
        let n = self.0.store.clear_unpinned(now_ms())?;
        self.emit(Event::History);
        Ok(n)
    }
    /// Acesso direto ao histórico (OCR, contagem, importação).
    pub fn store(&self) -> &Store {
        &self.0.store
    }

    fn purge(&self) {
        let _m = lock(&self.0.manut);
        let s = self.settings();
        let now = now_ms();
        if let Ok((_, gone)) =
            self.0
                .store
                .purge_ids(now, s.retention_days, s.store_cap_mb * 1024 * 1024)
        {
            // Expulso por idade ou teto: pedir de volta só o faria voltar a ser expulso.
            let mut r = lock(&self.0.refused);
            for id in &gone {
                r.add(id, now);
            }
        }
    }

    fn refuse(&self, id: &str, ts: i64) {
        lock(&self.0.refused).add(id, ts);
    }

    /// Pedir um item do inventário do outro? (`ts` é o que veio da rede.)
    fn wants(&self, id: &str, ts: i64) -> bool {
        let top = now_ms().saturating_add(SKEW_MS);
        if ts > top {
            // Relógio do outro adiantado: a hora não diz nada. Só serve se nunca passou por aqui,
            // senão voltaria a cada conexão, mesmo apagado.
            return self.0.store.has_row(id).is_none() && !lock(&self.0.refused).contains(id);
        }
        !lock(&self.0.refused).has(id, ts) && self.needs(id, ts)
    }

    /// Traz o histórico do RenanClip antigo (`db` é o banco dele, que só é lido). Nada do que vem
    /// é enviado a outro aparelho. `passo` é chamado antes de cada fase ("conferindo",
    /// "importando") e, devolvendo erro, desiste sem mudar nada.
    pub fn import_legacy(&self, db: &Path, passo: &dyn Fn(&str) -> Result<()>) -> Result<Imported> {
        let area = self.0.eng.store().dir.join("clip").join(IMPORTANDO);
        let r: Result<Imported> = (|| {
            let copia = legacy::copiar(db, &area)?;
            passo("conferindo")?;
            legacy::conferir(&copia)?;
            passo("importando")?;
            let _m = lock(&self.0.manut);
            let atual = self.settings();
            let (res, novos) = self.0.store.import(&copia, &self.0.me, &atual, now_ms())?;
            if let Some(s) = novos {
                *lock(&self.0.settings) = s;
                lock(&self.0.refused).clear();
            }
            Ok(res)
        })();
        if let Err(e) = std::fs::remove_dir_all(&area) {
            if area.exists() {
                log::warn!("área de transferência: sobrou a cópia do RenanClip: {e}");
            }
        }
        if r.is_ok() {
            self.emit(Event::History);
            self.emit(Event::State);
        }
        r
    }
    /// O histórico do RenanClip já foi trazido alguma vez.
    pub fn legacy_imported(&self) -> bool {
        self.0.store.setting(legacy::MARCA).is_some()
    }

    // ---------- ajustes e estado ----------

    pub fn settings(&self) -> Settings {
        lock(&self.0.settings).clone()
    }
    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let (s, resumed, saved) = {
            let _m = lock(&self.0.manut);
            let mut g = lock(&self.0.settings);
            let mut s = g.clone();
            f(&mut s);
            let s = s.clamp();
            if (
                s.sync_images,
                s.sync_files,
                s.max_blob_mb,
                s.store_cap_mb,
                s.retention_days,
            ) != (
                g.sync_images,
                g.sync_files,
                g.max_blob_mb,
                g.store_cap_mb,
                g.retention_days,
            ) {
                lock(&self.0.refused).clear(); // outro critério: o que foi recusado pode servir agora
            }
            let saved = serde_json::to_string(&s)
                .map_err(anyhow::Error::from)
                .and_then(|j| self.0.store.set_setting("settings", &j));
            // Não gravou: só vale o que fecha (pausar), nunca o que abre.
            let resumed = saved.is_ok() && g.paused && !s.paused;
            if saved.is_ok() {
                *g = s;
            } else if s.paused {
                g.paused = true;
            }
            (g.clone(), resumed, saved)
        };
        if s.paused {
            self.kill_all();
        }
        self.purge();
        if resumed {
            self.redial_all();
        }
        self.emit(Event::History);
        self.emit(Event::State);
        saved.map(|_| s)
    }
    pub fn set_paused(&self, paused: bool) -> Result<()> {
        self.update_settings(|s| s.paused = paused).map(|_| ())
    }

    fn in_standby(&self) -> bool {
        self.0.standby.load(SeqCst) || self.0.stop.load(SeqCst)
    }
    /// Em espera: o RenanClip antigo está aberto. Nada é copiado, enviado ou recebido.
    pub fn set_standby(&self, on: bool) {
        if self.0.standby.swap(on, SeqCst) == on {
            return;
        }
        if on {
            self.kill_all();
        } else {
            self.redial_all();
        }
        self.emit(Event::State);
    }
    fn blocked(&self) -> bool {
        self.in_standby() || lock(&self.0.settings).paused
    }

    pub fn status(&self) -> Status {
        let state = if self.0.stop.load(SeqCst) {
            "off"
        } else if self.in_standby() {
            "standby"
        } else if self.settings().paused {
            "paused"
        } else {
            "active"
        };
        Status {
            state,
            error: None,
            warning: lock(&self.0.list).warning.clone(),
        }
    }

    // ---------- aparelhos ----------

    fn peer(&self, id: &str) -> Option<Peer> {
        self.0.eng.store().peer(id)
    }

    /// Aparelhos pareados e o estado da chave de cada um.
    pub fn devices(&self) -> Vec<DeviceView> {
        let conns: Vec<String> = lock(&self.0.conns).keys().cloned().collect();
        let list = lock(&self.0.list);
        self.0
            .eng
            .store()
            .peers()
            .into_iter()
            .map(|p| DeviceView {
                on: list.valid(&p.id, p.paired_at).is_some(),
                connected: conns.contains(&p.id),
                id: p.id,
                name: p.name,
            })
            .collect()
    }

    pub fn device_on(&self, id: &str) -> bool {
        self.my_code(id).is_some()
    }

    fn my_code(&self, id: &str) -> Option<String> {
        let p = self.peer(id)?;
        lock(&self.0.list)
            .valid(id, p.paired_at)
            .map(|e| e.codigo.clone())
    }

    /// Liga ou desliga a área de transferência com um aparelho. Desligar vale na hora, mesmo que
    /// devolva erro (não conseguiu gravar); ligar conta do zero: nada copiado antes vai.
    pub fn set_device(&self, id: &str, on: bool) -> Result<()> {
        if on {
            let p = self
                .peer(id)
                .ok_or_else(|| anyhow!("aparelho não pareado"))?;
            if self.device_on(id) {
                return Ok(());
            }
            self.switch_on(id, p.paired_at)
        } else {
            let r = lock(&self.0.list).remove(id);
            self.kill(id);
            self.emit(Event::State);
            r
        }
    }

    fn switch_on(&self, id: &str, paired_at: i64) -> Result<()> {
        {
            let mut l = lock(&self.0.list);
            let e = Entry::new(self.tick(paired_at));
            l.change(|m| {
                m.insert(id.to_string(), e);
            })?;
        }
        self.kill(id); // um canal da combinação anterior não serve mais
        self.redial(id);
        self.emit(Event::State);
        Ok(())
    }

    /// Pareamento desfeito (chamado antes de sair de peers.json).
    pub(crate) fn peer_removed(&self, id: &str) {
        if let Err(e) = self.set_device(id, false) {
            log::warn!("área de transferência: {e:#}");
        }
    }

    /// Pareamento novo ou refeito: vale a escolha feita agora, e ligar conta do zero.
    pub(crate) fn peer_paired(&self, id: &str, on: bool) {
        let r = match self.peer(id) {
            Some(p) if on => self.switch_on(id, p.paired_at),
            _ => self.set_device(id, false),
        };
        if let Err(e) = r {
            log::warn!("área de transferência: {e:#}");
            let _ = self.set_device(id, false);
        }
    }

    // ---------- permissão ----------

    /// O canal ainda pode levar e trazer itens? Devolve o "desde" do aparelho.
    fn allowed(&self, peer: &str, gate: &Gate) -> Option<i64> {
        if gate.closed.load(SeqCst) || self.blocked() {
            return None;
        }
        let p = self.peer(peer)?;
        lock(&self.0.list)
            .valid(peer, p.paired_at)
            .filter(|e| e.codigo == gate.mine && e.visto.as_deref() == Some(gate.theirs.as_str()))
            .map(|e| e.desde)
    }

    /// Recebeu o código do outro lado. Código que ainda não conhecia = ele ligou a chave agora:
    /// o "desde" recomeça antes de qualquer envio.
    fn meet(&self, peer: &str, mine: &str, theirs: &str) -> Result<Arc<Gate>> {
        ensure!(valid_code(theirs), "código inválido");
        let p = self
            .peer(peer)
            .ok_or_else(|| anyhow!("aparelho não pareado"))?;
        let mut l = lock(&self.0.list);
        let e = l
            .valid(peer, p.paired_at)
            .filter(|e| e.codigo == mine)
            .ok_or_else(|| anyhow!("aparelho desligado"))?;
        if e.visto.as_deref() != Some(theirs) {
            let desde = self.tick(p.paired_at);
            l.change(|m| {
                if let Some(e) = m.get_mut(peer) {
                    e.desde = desde;
                    e.visto = Some(theirs.to_string());
                }
            })?;
        }
        Ok(Arc::new(Gate {
            closed: AtomicBool::new(false),
            mine: mine.to_string(),
            theirs: theirs.to_string(),
        }))
    }

    // ---------- canais ----------

    fn kill(&self, peer: &str) {
        let c = lock(&self.0.conns).remove(peer);
        if let Some(c) = c {
            c.kill();
        }
    }
    fn kill_all(&self) {
        let all: Vec<Conn> = lock(&self.0.conns).drain().map(|(_, c)| c).collect();
        for c in all {
            c.kill();
        }
    }
    fn unregister(&self, peer: &str, cid: u64) {
        let mut g = lock(&self.0.conns);
        if g.get(peer).is_some_and(|c| c.cid == cid) {
            if let Some(c) = g.remove(peer) {
                c.kill();
            }
        }
    }
    fn broadcast(&self, id: &str) {
        for c in lock(&self.0.conns).values() {
            let _ = c.tx.send(Out::Item {
                id: id.to_string(),
                live: true,
            });
        }
    }

    /// Um canal por aparelho. Se os dois ligaram ao mesmo tempo, fica o aberto pelo de menor id.
    fn register(
        &self,
        peer: &str,
        by_me: bool,
        gate: Arc<Gate>,
        r: Reader,
        w: Writer,
        sock: TcpStream,
    ) -> Result<Channel> {
        sock.set_read_timeout(Some(SILENCE))?;
        let cid = self.0.seq.fetch_add(1, SeqCst);
        let (tx, rx) = channel();
        let conn = Conn {
            cid,
            by_me,
            tx: tx.clone(),
            sock: sock.try_clone()?,
            gate: gate.clone(),
        };
        {
            let mut g = lock(&self.0.conns);
            if let Some(old) = g.get(peer) {
                let best = (self.0.me.as_str() < peer) == old.by_me;
                if best && old.by_me != by_me && self.allowed(peer, &old.gate).is_some() {
                    bail!("já existe um canal com o aparelho");
                }
            }
            if let Some(old) = g.insert(peer.to_string(), conn) {
                old.kill();
            }
        }
        let ch = Channel {
            clip: self.clone(),
            peer: peer.to_string(),
            cid,
            gate,
            tx,
            rx: Some(rx),
            r,
            w: Some(w),
            sock,
        };
        // Alguém pode ter desligado entre a conferência e o registro.
        ensure!(self.allowed(peer, &ch.gate).is_some(), "aparelho desligado");
        Ok(ch)
    }

    /// Lado que recebeu a conexão, depois do aperto de mãos e do `clip`.
    pub(crate) fn accept(
        &self,
        peer: &str,
        theirs: &str,
        r: Reader,
        w: Writer,
        sock: TcpStream,
    ) -> Result<Channel> {
        ensure!(!self.blocked(), "área de transferência pausada");
        let mine = self
            .my_code(peer)
            .ok_or_else(|| anyhow!("aparelho desligado"))?;
        let gate = self.meet(peer, &mine, theirs)?;
        let mut ch = self.register(peer, false, gate, r, w, sock)?;
        if let Some(w) = ch.w.as_mut() {
            send_msg(w, &session::Msg::ClipOk { code: mine })?;
        }
        Ok(ch)
    }

    fn dial_one(&self, p: &Peer, addr: &SocketAddr) -> Result<Channel> {
        let s = TcpStream::connect_timeout(addr, Duration::from_secs(4))?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(20)))?;
        s.set_write_timeout(Some(Duration::from_secs(60)))?;
        let sock = s.try_clone()?;
        let me = &self.0.eng.store().identity;
        let (mut r, mut w) = client_handshake(s, me, &hex::decode(&p.pubkey)?)?;
        ensure!(!self.blocked(), "área de transferência pausada");
        let mine = self
            .my_code(&p.id)
            .ok_or_else(|| anyhow!("aparelho desligado"))?;
        send_msg(&mut w, &session::Msg::Clip { code: mine.clone() })?;
        let session::Msg::ClipOk { code } = recv_msg(&mut r)? else {
            bail!("resposta inesperada");
        };
        let gate = self.meet(&p.id, &mine, &code)?;
        self.register(&p.id, true, gate, r, w, sock)
    }

    // ---------- ligação ----------

    /// Primeira tentativa: o de maior id dá um instante ao outro, para não abrirem dois canais.
    fn first_try(&self, peer: &str) -> Instant {
        let wait = if self.0.me.as_str() < peer { 0 } else { 1500 };
        Instant::now() + Duration::from_millis(wait)
    }

    fn redial(&self, peer: &str) {
        let next = self.first_try(peer);
        if let Some(d) = lock(&self.0.dials).get_mut(peer) {
            d.fails = 0;
            d.next = next;
        }
        self.poke();
    }
    fn redial_all(&self) {
        let ids: Vec<String> = lock(&self.0.dials).keys().cloned().collect();
        for id in ids {
            self.redial(&id);
        }
        self.poke();
    }

    fn maint(&self) {
        let hour = Duration::from_secs(3600);
        let mut purged = Instant::now();
        while !self.0.stop.load(SeqCst) {
            self.dial_due();
            if purged.elapsed() > hour {
                purged = Instant::now();
                self.purge();
                self.emit(Event::History);
            }
            let g = lock(&self.0.wake.0);
            let (mut g, _) = self
                .0
                .wake
                .1
                .wait_timeout_while(g, Duration::from_secs(2), |woken| !*woken)
                .unwrap_or_else(|e| e.into_inner());
            *g = false;
        }
    }

    fn connected(&self, peer: &str) -> bool {
        lock(&self.0.conns).contains_key(peer)
    }

    fn dial_due(&self) {
        if self.blocked() {
            return;
        }
        for p in self.0.eng.store().peers() {
            if !self.device_on(&p.id) || self.connected(&p.id) {
                continue;
            }
            let addrs = self.0.eng.addrs_for(&p.id);
            let mut known = addrs.clone();
            known.sort();
            {
                let first = self.first_try(&p.id);
                let mut g = lock(&self.0.dials);
                let d = g.entry(p.id.clone()).or_insert(Dial {
                    fails: 0,
                    next: first,
                    addrs: Vec::new(),
                    busy: false,
                });
                // A descoberta viu o aparelho (ou ele mudou de endereço): tenta já.
                if d.addrs != known {
                    d.addrs = known;
                    d.fails = 0;
                    d.next = first;
                }
                if d.busy || addrs.is_empty() || Instant::now() < d.next {
                    continue;
                }
                d.busy = true;
            }
            let (c, id) = (self.clone(), p.id.clone());
            let spawned = std::thread::Builder::new()
                .name("clip-dial".into())
                .spawn(move || {
                    let good = c.dial(&p, &addrs);
                    if let Some(d) = lock(&c.0.dials).get_mut(&p.id) {
                        d.busy = false;
                        d.fails = if good { 0 } else { d.fails.saturating_add(1) };
                        d.next = Instant::now() + backoff(d.fails.max(1));
                    }
                });
            if spawned.is_err() {
                if let Some(d) = lock(&self.0.dials).get_mut(&id) {
                    d.busy = false;
                }
            }
        }
    }

    /// Tenta cada endereço e fica no canal até ele cair. `true` = deu certo (zera a espera).
    fn dial(&self, p: &Peer, addrs: &[SocketAddr]) -> bool {
        for a in addrs {
            match self.dial_one(p, a) {
                Ok(ch) => {
                    let t = Instant::now();
                    ch.run();
                    return t.elapsed() >= STEADY || self.connected(&p.id);
                }
                Err(e) => log::debug!("área de transferência, {a}: {e:#}"),
            }
            if self.connected(&p.id) {
                return true;
            }
        }
        false
    }

    // ---------- recebimento ----------

    /// Precisa do item? (não tem, ou o outro copiou depois)
    fn needs(&self, id: &str, ts: i64) -> bool {
        self.0.store.has_row(id).is_none_or(|mine| ts > mine)
    }

    fn receive(&self, peer: &str, mut meta: ClipMeta, payload: Payload) {
        meta.ts = meta.ts.min(now_ms().saturating_add(SKEW_MS));
        let (name, mime, text, blob): (_, _, _, Option<&[u8]>) = match &payload {
            Payload::Text(t) => (String::new(), "text/plain".into(), Some(t.clone()), None),
            Payload::Image { png } => (String::new(), "image/png".into(), None, Some(png)),
            Payload::File { name, mime, bytes } => (name.clone(), mime.clone(), None, Some(bytes)),
        };
        let size = match (&text, blob) {
            (Some(t), _) => t.len(),
            (_, Some(b)) => b.len(),
            _ => 0,
        };
        let item = NewItem {
            kind: meta.kind,
            name,
            mime,
            text,
            origin: peer.to_string(),
        };
        match self
            .0
            .store
            .upsert(&meta.id, &item, size as i64, meta.ts, blob)
        {
            Ok(Upsert::Unchanged) => return,
            Ok(_) => {}
            Err(e) => {
                log::warn!("área de transferência: {e:#}");
                return;
            }
        }
        self.purge();
        if meta.live {
            self.mark_applied(&meta.id);
            self.emit(Event::Apply {
                id: meta.id,
                payload,
            });
        }
        self.emit(Event::History);
    }
}

/// Um canal aberto com um aparelho. Largar sem `run` fecha e tira do registro.
pub(crate) struct Channel {
    clip: Clip,
    peer: String,
    cid: u64,
    gate: Arc<Gate>,
    tx: Sender<Out>,
    rx: Option<Receiver<Out>>,
    r: Reader,
    w: Option<Writer>,
    sock: TcpStream,
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.gate.closed.store(true, SeqCst);
        let _ = self.tx.send(Out::Close);
        let _ = self.sock.shutdown(Shutdown::Both);
        self.clip.unregister(&self.peer, self.cid);
    }
}

struct Assembly {
    raw: [u8; 16],
    meta: ClipMeta,
    buf: Vec<u8>,
}

impl Channel {
    /// Corre o canal até cair.
    pub(crate) fn run(mut self) {
        let (Some(w), Some(rx)) = (self.w.take(), self.rx.take()) else {
            return;
        };
        let out = Outgoing {
            clip: self.clip.clone(),
            peer: self.peer.clone(),
            gate: self.gate.clone(),
            w,
        };
        let Ok(sock) = self.sock.try_clone() else {
            return;
        };
        let _ = self.tx.send(Out::Inv);
        let writer = std::thread::Builder::new()
            .name("clip-out".into())
            .spawn(move || {
                let mut out = out;
                if let Err(e) = out.run(&rx) {
                    log::debug!("área de transferência, envio: {e:#}");
                }
                out.gate.closed.store(true, SeqCst);
                let _ = sock.shutdown(Shutdown::Both);
            });
        if writer.is_err() {
            return;
        }
        self.clip.emit(Event::State);
        if let Err(e) = self.read_loop() {
            log::debug!("área de transferência, recebimento: {e:#}");
        }
        let clip = self.clip.clone();
        drop(self);
        if let Ok(h) = writer {
            let _ = h.join();
        }
        clip.emit(Event::State);
        clip.poke();
    }

    fn check(&self) -> Result<()> {
        ensure!(
            self.clip.allowed(&self.peer, &self.gate).is_some(),
            "aparelho desligado"
        );
        Ok(())
    }

    fn read_loop(&mut self) -> Result<()> {
        let mut asm: Option<Assembly> = None;
        loop {
            let (t, body) = self.r.recv()?;
            match t {
                T_JSON => {
                    let m = serde_json::from_slice::<Msg>(body)?;
                    self.check()?;
                    self.on_msg(m, &mut asm)?;
                }
                T_DATA => {
                    let Some(a) = asm.as_mut() else { continue };
                    let (Some(id), Some(off), Some(data)) = (
                        body.get(..16),
                        body.get(16..CHUNK_HEAD),
                        body.get(CHUNK_HEAD..),
                    ) else {
                        bail!("bloco inválido");
                    };
                    if id != a.raw {
                        continue; // resto de um item recusado
                    }
                    let left = (a.meta.size as usize).saturating_sub(a.buf.len());
                    ensure!(
                        off == (a.buf.len() as u32).to_be_bytes()
                            && !data.is_empty()
                            && data.len() <= left,
                        "bloco fora de ordem"
                    );
                    a.buf.extend_from_slice(data);
                    self.check()?;
                    if data_done(&asm) {
                        if let Some(a) = asm.take() {
                            self.finish(a);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn on_msg(&self, m: Msg, asm: &mut Option<Assembly>) -> Result<()> {
        match m {
            Msg::Ping => {
                let _ = self.tx.send(Out::Msg(Msg::Pong));
            }
            Msg::Pong | Msg::Other => {}
            Msg::Inv { items } => {
                let days = self.clip.settings().retention_days;
                let cutoff = now_ms().saturating_sub(days.saturating_mul(DAY_MS));
                let ids: Vec<String> = items
                    .into_iter()
                    .take(INVENTORY * 2)
                    .filter(|(id, ts)| valid_code(id) && *ts >= cutoff && self.clip.wants(id, *ts))
                    .map(|(id, _)| id)
                    .collect();
                if !ids.is_empty() {
                    let _ = self.tx.send(Out::Msg(Msg::Want { ids }));
                }
            }
            Msg::Want { ids } => {
                for id in ids.into_iter().take(INVENTORY * 2) {
                    let _ = self.tx.send(Out::Item { id, live: false });
                }
            }
            Msg::Clip(meta) => {
                *asm = None; // o anterior, se incompleto, é descartado
                self.on_clip(meta, asm);
            }
        }
        Ok(())
    }

    /// Item que não serve é ignorado em silêncio: não derruba o canal.
    fn on_clip(&self, mut meta: ClipMeta, asm: &mut Option<Assembly>) {
        let Some(raw) = raw_id(&meta.id) else { return };
        // Ao vivo = acabou de ser copiado: vale a hora daqui, e o relógio do outro não importa.
        if meta.live {
            meta.ts = meta.ts.max(now_ms());
        }
        // Relógio errado do outro lado não pode fixar um item no topo para sempre.
        meta.ts = meta.ts.min(now_ms().saturating_add(SKEW_MS));
        if !self.clip.needs(&meta.id, meta.ts) {
            return;
        }
        let s = self.clip.settings();
        match meta.kind.as_str() {
            "text" => {
                let Some(t) = meta.text.take() else { return };
                if t.is_empty() || content_id("text", "", t.as_bytes()) != meta.id {
                    return; // corrompido ou forjado: não diz nada sobre o item verdadeiro
                }
                if t.len() > MAX_TEXT {
                    self.clip.refuse(&meta.id, meta.ts);
                } else {
                    self.clip.receive(&self.peer, meta, Payload::Text(t));
                }
            }
            kind @ ("image" | "file") => {
                let wanted = if kind == "image" {
                    s.sync_images
                } else {
                    s.sync_files
                };
                let size = usize::try_from(meta.size).unwrap_or(0);
                if !wanted || size > s.max_blob() {
                    self.clip.refuse(&meta.id, meta.ts); // mudar o ajuste faz esquecer
                    return;
                }
                let name_ok = kind == "image" || safe_name(&meta.name);
                let mime_ok = meta.mime.len() <= 127 && !meta.mime.chars().any(char::is_control);
                if size > 0 && name_ok && mime_ok {
                    *asm = Some(Assembly {
                        raw,
                        meta,
                        buf: Vec::new(),
                    });
                }
            }
            _ => {}
        }
    }

    fn finish(&self, a: Assembly) {
        let Assembly { meta, buf, .. } = a;
        let image = meta.kind == "image";
        let name = if image { "" } else { meta.name.as_str() };
        if content_id(&meta.kind, name, &buf) != meta.id {
            return; // corrompido ou forjado
        }
        let payload = if image {
            if png_pixels(&buf).is_none_or(|n| n == 0 || n > MAX_PIXELS) {
                log::warn!("área de transferência: imagem recusada (não é PNG ou passa de 50 MP)");
                self.clip.refuse(&meta.id, meta.ts);
                return;
            }
            Payload::Image { png: buf }
        } else {
            Payload::File {
                name: meta.name.clone(),
                mime: meta.mime.clone(),
                bytes: buf,
            }
        };
        self.clip.receive(&self.peer, meta, payload);
    }
}

fn data_done(asm: &Option<Assembly>) -> bool {
    asm.as_ref()
        .is_some_and(|a| a.buf.len() as i64 >= a.meta.size)
}

/// Metade que escreve: confere a permissão antes de cada quadro, e só então lê o conteúdo.
struct Outgoing {
    clip: Clip,
    peer: String,
    gate: Arc<Gate>,
    w: Writer,
}

impl Outgoing {
    fn run(&mut self, rx: &Receiver<Out>) -> Result<()> {
        loop {
            match rx.recv_timeout(PING) {
                Err(RecvTimeoutError::Timeout) => self.send(&Msg::Ping)?,
                Err(RecvTimeoutError::Disconnected) | Ok(Out::Close) => return Ok(()),
                Ok(Out::Msg(m)) => self.send(&m)?,
                Ok(Out::Inv) => {
                    let items = self.clip.0.store.inventory(self.since()?, INVENTORY)?;
                    self.send(&Msg::Inv { items })?;
                }
                Ok(Out::Item { id, live }) => self.item(&id, live)?,
            }
        }
    }

    fn since(&self) -> Result<i64> {
        self.clip
            .allowed(&self.peer, &self.gate)
            .ok_or_else(|| anyhow!("aparelho desligado"))
    }

    fn send(&mut self, m: &Msg) -> Result<()> {
        let b = serde_json::to_vec(m)?;
        self.since()?;
        self.w.send(T_JSON, &b)
    }

    fn item(&mut self, id: &str, live: bool) -> Result<()> {
        let since = self.since()?;
        let Some(raw) = raw_id(id) else {
            return Ok(());
        };
        let Some(it) = self.clip.0.store.outgoing(id, since) else {
            return Ok(()); // não foi copiado aqui, ou foi antes de ligar o aparelho
        };
        let s = self.clip.settings();
        let synced = match it.kind.as_str() {
            "text" => it.text.is_some(),
            "image" => s.sync_images && it.blob.is_some(),
            "file" => s.sync_files && it.blob.is_some(),
            _ => false,
        };
        if !synced {
            return Ok(());
        }
        let blob = it.blob.unwrap_or_default();
        let meta = ClipMeta {
            id: id.to_string(),
            ts: it.ts,
            size: it.text.as_ref().map_or(blob.len(), String::len) as i64,
            kind: it.kind,
            mime: it.mime,
            name: it.name,
            live,
            text: it.text,
        };
        self.send(&Msg::Clip(meta))?;
        let mut frame = Vec::with_capacity(CHUNK_HEAD + CHUNK.min(blob.len()));
        for (i, part) in blob.chunks(CHUNK).enumerate() {
            self.since()?;
            frame.clear();
            frame.extend_from_slice(&raw);
            frame.extend_from_slice(&((i * CHUNK) as u32).to_be_bytes());
            frame.extend_from_slice(part);
            self.w.send(T_DATA, &frame)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn espera_dobra_ate_cinco_minutos() {
        let s: Vec<u64> = [1, 2, 3, 8, 9, 40, u32::MAX]
            .iter()
            .map(|n| backoff(*n).as_secs())
            .collect();
        assert_eq!(s, [2, 4, 8, 256, 300, 300, 300]);
    }

    #[test]
    fn recusados_sao_lembrados_com_limite_e_podem_ser_esquecidos() {
        let mut r = Refused::default();
        r.add("a", 10);
        r.add("a", 5);
        assert!(r.has("a", 10) && r.order.len() == 1);
        assert!(!r.has("a", 11), "copiado de novo depois da recusa");
        for i in 0..REFUSED_MAX + 10 {
            r.add(&format!("x{i}"), 1);
        }
        assert_eq!(r.map.len(), REFUSED_MAX);
        assert!(!r.contains("a") && !r.contains("x0"));
        assert!(r.has(&format!("x{}", REFUSED_MAX + 9), 1));
        r.clear();
        assert!(!r.contains("x20") && r.order.is_empty());
    }
}
