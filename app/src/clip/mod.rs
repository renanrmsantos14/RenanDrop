//! Área de transferência compartilhada no app de PC: captura, aplicação, OCR, atalho global e
//! lista rápida. O histórico e a rede ficam no núcleo (`renandrop_core::clip`); aqui só o que
//! depende do sistema. Qualquer falha daqui é isolada: o envio de arquivos segue igual.

mod board;
pub mod cmds;
mod legacy;
mod ocr;
pub mod popup;

#[cfg(target_os = "linux")]
#[path = "sys_linux.rs"]
mod sys;
#[cfg(windows)]
#[path = "sys_win.rs"]
mod sys;
#[cfg(not(any(target_os = "linux", windows)))]
#[path = "sys_other.rs"]
mod sys;

use renandrop_core::clip::Event as ClipEvent;
use renandrop_core::Engine;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, Once, OnceLock};
use std::time::Duration;
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

/// Subida que não passou deste tempo conta como falha: na próxima abertura a área fica desligada.
const BOOT_OK_AFTER: Duration = Duration::from_secs(60);

pub struct Rt {
    pub app: AppHandle,
    pub engine: Engine,
    profile: PathBuf,
    cache: PathBuf,
    /// Por que a área está desligada sem o núcleo saber (marcador de subida que travou).
    reason: Mutex<Option<String>>,
    hotkey_warning: Mutex<Option<String>>,
    /// Atalho hoje registrado.
    hotkey: Mutex<Option<String>>,
    tray: Mutex<Option<CheckMenuItem<Wry>>>,
}

static RT: OnceLock<Rt> = OnceLock::new();
static WATCH: Once = Once::new();

pub fn rt() -> Option<&'static Rt> {
    RT.get()
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Último item que o app pôs na área de transferência e se ele já foi apagado do histórico: o
/// arquivo dele em `clip-recebidos` fica até outra coisa ser copiada, senão colar falharia.
static NA_AREA: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// A área de transferência passou a ter este item (None = cópia de outro programa).
fn na_area(id: Option<&str>) {
    let antes = std::mem::replace(&mut *lock(&NA_AREA), id.map(|i| (i.to_string(), false)));
    if let (Some((velho, true)), Some(r)) = (antes, rt()) {
        if id != Some(velho.as_str()) {
            board::remove_cached(&r.cache, &velho);
        }
    }
}

fn marker() -> Option<PathBuf> {
    rt().map(|r| r.profile.join("clip-iniciando"))
}

/// Avisa a janela principal, se houver uma aberta (com ela fechada ninguém escuta).
pub fn emit(v: Value) {
    if let Some(r) = rt() {
        if !r.app.webview_windows().is_empty() {
            let _ = r.app.emit("rd", v);
        }
    }
}

/// Chamado uma vez no setup do app.
pub fn start(app: &AppHandle, engine: Engine, profile: PathBuf) {
    let cache = profile.join("clip-recebidos");
    let _ = RT.set(Rt {
        app: app.clone(),
        engine,
        profile,
        cache,
        reason: Mutex::new(None),
        hotkey_warning: Mutex::new(None),
        hotkey: Mutex::new(None),
        tray: Mutex::new(None),
    });
    let Some(r) = rt() else { return };
    legacy::start();
    register_hotkey_from_settings();
    let Some(m) = marker() else { return };
    if m.exists() {
        let msg = "A área de transferência não terminou de abrir da última vez e ficou desligada. \
                   Use \"Tentar de novo\"."
            .to_string();
        log::warn!("clip: marcador de subida encontrado; área desligada");
        *lock(&r.reason) = Some(msg);
        return;
    }
    boot();
}

/// Escreve o marcador, abre a área em segundo plano e o apaga se a subida passar do prazo.
fn boot() {
    let Some(m) = marker() else { return };
    let _ = std::fs::write(&m, std::process::id().to_string());
    let _ = std::thread::Builder::new()
        .name("clip-boot".into())
        .spawn(|| {
            open_now();
            std::thread::sleep(BOOT_OK_AFTER);
            if let Some(m) = marker() {
                let _ = std::fs::remove_file(m);
            }
        });
}

fn open_now() {
    let Some(r) = rt() else { return };
    // Só para teste: simula a subida que derruba o processo, depois do marcador gravado.
    if std::env::var_os("RENANDROP_TEST_CLIP_CRASH").is_some() {
        log::warn!("clip: queda simulada (teste)");
        std::process::abort();
    }
    // Com o RenanClip aberto, a área já nasce em espera.
    match r.engine.open_clip(legacy::em_espera()) {
        Ok((clip, rx)) => {
            *lock(&r.reason) = None;
            let _ = set_hotkey(&clip.settings().hotkey);
            pump(rx);
            legacy::area_abriu();
            WATCH.call_once(|| sys::watch(on_change));
            ocr::start(r.engine.clone());
            let (cache, days) = (
                r.cache.clone(),
                clip.settings().retention_days.max(1) as u64,
            );
            let _ = std::thread::Builder::new()
                .name("clip-cache".into())
                .spawn(move || board::clean_cache(&cache, days));
            log::info!("clip: área de transferência aberta");
        }
        Err(e) => log::warn!("clip: não abriu: {e:#}"),
    }
    sync_tray();
    emit(json!({"type":"clip_state"}));
}

/// "Tentar de novo": só vale com a área fechada.
pub fn retry() -> Result<(), String> {
    let r = rt().ok_or("área de transferência indisponível")?;
    if r.engine.clip().is_some() {
        return Ok(());
    }
    *lock(&r.reason) = None;
    boot();
    Ok(())
}

/// Saída limpa (inclusive a da atualização): apaga o marcador de subida.
pub fn clean_exit() {
    popup::close();
    if let Some(m) = marker() {
        let _ = std::fs::remove_file(m);
    }
}

fn pump(rx: Receiver<ClipEvent>) {
    let _ = std::thread::Builder::new()
        .name("clip-pump".into())
        .spawn(move || {
            for ev in rx {
                let Some(r) = rt() else { return };
                match ev {
                    ClipEvent::History => {
                        emit(json!({"type":"clip_history"}));
                        ocr::wake();
                        popup::history_changed();
                    }
                    ClipEvent::State => {
                        sync_tray();
                        emit(json!({"type":"clip_state"}));
                    }
                    ClipEvent::Apply { id, payload } => {
                        if let Some(c) = r.engine.clip() {
                            c.mark_applied(&id);
                        }
                        match board::apply(&payload, &r.cache, &id) {
                            Ok(()) => {
                                na_area(Some(&id));
                                log::info!("clip: aplicado {id}");
                            }
                            Err(e) => log::warn!("clip: não apliquei {id}: {e}"),
                        }
                    }
                }
            }
        });
}

/// Uma cópia feita por outro programa.
fn on_change(kind: board::Kind, app: Option<String>, sensitive: bool, still: &dyn Fn() -> bool) {
    na_area(None);
    let Some(r) = rt() else { return };
    let Some(clip) = r.engine.clip() else { return };
    let s = clip.settings();
    if s.paused || sensitive || app.as_deref().is_some_and(|a| s.is_ignored(a)) {
        return;
    }
    if (kind == board::Kind::Image && !s.sync_images)
        || (kind == board::Kind::Files && !s.sync_files)
    {
        return;
    }
    // A cópia pode ter sido trocada entre o aviso e a leitura (ou durante ela): o que foi lido
    // não é mais dela e é descartado; o aviso da cópia nova é tratado em seguida pelo observador.
    if !still() {
        return;
    }
    let Some(mut c) = board::read_current(kind, s.max_blob() as u64) else {
        return;
    };
    if !still() {
        log::info!("clip: a área de transferência mudou durante a leitura; descartei");
        return;
    }
    c.source_app = app;
    if let Some(id) = clip.local_copy(c) {
        log::info!("clip: copiado aqui {id}");
    }
}

// ---------- atalho global ----------

fn register_hotkey_from_settings() {
    let Some(r) = rt() else { return };
    let key = r
        .engine
        .clip()
        .map(|c| c.settings().hotkey)
        .unwrap_or_else(|| renandrop_core::clip::Settings::default().hotkey);
    let _ = set_hotkey(&key);
}

/// Troca o atalho (vazio = sem atalho). Falhando, o anterior continua e o aviso fica no estado.
pub fn set_hotkey(key: &str) -> Result<(), String> {
    let r = rt().ok_or("indisponível")?;
    let gs = r.app.global_shortcut();
    let old = lock(&r.hotkey).clone();
    if old.as_deref() == Some(key) {
        return Ok(());
    }
    if let Some(o) = &old {
        let _ = gs.unregister(o.as_str());
    }
    if key.is_empty() {
        *lock(&r.hotkey) = None;
        *lock(&r.hotkey_warning) = None;
        return Ok(());
    }
    let res = gs
        .on_shortcut(key, |app, _sc, ev| {
            if ev.state == ShortcutState::Pressed {
                popup::toggle(app);
            }
        })
        .map_err(|e| format!("Não consegui registrar o atalho {key}: {e}"));
    match res {
        Ok(()) => {
            *lock(&r.hotkey) = Some(key.to_string());
            *lock(&r.hotkey_warning) = None;
            log::info!("clip: atalho {key} registrado");
            Ok(())
        }
        Err(msg) => {
            log::warn!("clip: {msg}");
            // volta ao anterior, se havia
            *lock(&r.hotkey) = None;
            if let Some(o) = old {
                let again = gs.on_shortcut(o.as_str(), |app, _sc, ev| {
                    if ev.state == ShortcutState::Pressed {
                        popup::toggle(app);
                    }
                });
                if again.is_ok() {
                    *lock(&r.hotkey) = Some(o);
                }
            }
            *lock(&r.hotkey_warning) = Some(msg.clone());
            Err(msg)
        }
    }
}

// ---------- bandeja ----------

pub fn set_tray_item(item: CheckMenuItem<Wry>) {
    if let Some(r) = rt() {
        *lock(&r.tray) = Some(item);
    }
    sync_tray();
}

pub fn sync_tray() {
    let Some(r) = rt() else { return };
    let paused = r.engine.clip().is_some_and(|c| c.settings().paused);
    let espera = legacy::em_espera();
    // Copiado para fora da trava: mexer no menu espera a thread principal.
    let item = lock(&r.tray).clone();
    if let Some(i) = item {
        let _ = i.set_text(match espera {
            true if legacy::aberto() => "Em espera: RenanClip aberto",
            true => "Em espera: trazendo o histórico",
            false => "Pausar área de transferência",
        });
        let _ = i.set_checked(paused && !espera);
        let _ = i.set_enabled(r.engine.clip().is_some() && !espera);
    }
    if let Some(t) = r.app.tray_by_id("main") {
        let _ = t.set_tooltip(Some(if espera {
            "RenanDrop: área de transferência em espera"
        } else {
            "RenanDrop"
        }));
    }
}

/// Clique no item da bandeja.
pub fn toggle_pause() {
    if let Some(c) = rt().and_then(|r| r.engine.clip()) {
        let now = c.settings().paused;
        if let Err(e) = c.set_paused(!now) {
            log::warn!("clip: não alterei a pausa: {e:#}");
        }
    }
    sync_tray();
}

// ---------- estado e aplicação ----------

/// Estado completo para a janela (e para o canal de controle dos testes).
pub fn state() -> Value {
    let Some(r) = rt() else {
        return json!({"state":"off","error":null,"warning":null,"hotkey_warning":null,
            "paused":false,"devices":[],"ocr":{"enabled":false,"available":false},"hotkey":"",
            "legacy":null});
    };
    let clip = r.engine.clip();
    let mut st = r.engine.clip_status();
    let reason = lock(&r.reason).clone();
    if clip.is_none() {
        if let Some(m) = reason {
            st.state = "error";
            st.error = Some(m);
        }
    }
    let s = clip.as_ref().map(|c| c.settings());
    json!({
        "state": st.state,
        "error": st.error,
        "warning": st.warning,
        // Em espera, quem segura o atalho é o RenanClip; volta a ser tentado ao sair dela.
        "hotkey_warning": lock(&r.hotkey_warning).clone().filter(|_| st.state != "standby"),
        "paused": s.as_ref().is_some_and(|s| s.paused),
        "devices": clip.as_ref().map(|c| c.devices()).unwrap_or_default(),
        "ocr": {
            "enabled": s.as_ref().is_some_and(|s| s.ocr_images),
            "available": ocr::available(),
        },
        "hotkey": s.map(|s| s.hotkey).unwrap_or_default(),
        "legacy": legacy::view(),
    })
}

/// Põe o item na área de transferência do sistema e o sobe ao topo (sem colar).
pub fn apply_item(id: &str) -> Result<(), String> {
    let r = rt().ok_or("área de transferência indisponível")?;
    let clip = r.engine.clip().ok_or("área de transferência desligada")?;
    let payload = clip.payload(id).ok_or("item não encontrado")?;
    clip.mark_applied(id);
    board::apply(&payload, &r.cache, id)?;
    na_area(Some(id));
    clip.touch(id);
    Ok(())
}

/// O item foi apagado: some também o arquivo que ele deixou em `clip-recebidos` (se for o que
/// está na área de transferência, só quando sair dela).
pub fn forget_cached(id: &str) {
    if let Some((atual, apagado)) = lock(&NA_AREA).as_mut() {
        if atual.as_str() == id {
            *apagado = true;
            return;
        }
    }
    if let Some(r) = rt() {
        board::remove_cached(&r.cache, id);
    }
}

/// O histórico foi limpo: some o que sobrou de arquivos de itens que já não existem.
pub fn forget_cleared() {
    let Some(r) = rt() else { return };
    let Some(c) = r.engine.clip() else { return };
    if let Ok(v) = c.history("", Some("file"), 1_000_000) {
        let mut keep: HashSet<String> = v.into_iter().map(|i| i.id).collect();
        if let Some((atual, apagado)) = lock(&NA_AREA).as_mut() {
            *apagado = !keep.contains(atual.as_str());
            keep.insert(atual.clone());
        }
        board::keep_only_cached(&r.cache, &keep);
    }
}

pub fn thumb(id: &str) -> Option<String> {
    let clip = rt()?.engine.clip()?;
    let png = clip.store().blob(id)?;
    board::thumbnail(&png, 96)
}

/// Comandos do canal de controle (testes ponta a ponta): devolvem JSON.
pub fn control(cmd: &str) -> Value {
    match cmd {
        "clip-status" => state(),
        "clip-pause-on" | "clip-pause-off" => {
            let on = cmd.ends_with("on");
            let r = rt()
                .and_then(|r| r.engine.clip())
                .map(|c| c.set_paused(on).map_err(|e| e.to_string()));
            sync_tray();
            json!({"ok": matches!(r, Some(Ok(())))})
        }
        "clip-items" => {
            let items = rt()
                .and_then(|r| r.engine.clip())
                .and_then(|c| c.history("", None, 200).ok())
                .unwrap_or_default();
            json!({"items": items})
        }
        "clip-retry" => json!({"ok": retry().is_ok()}),
        "clip-popup" => {
            if let Some(r) = rt() {
                popup::toggle(&r.app);
            }
            json!({"ok": true})
        }
        "clip-legacy-import" => resposta(legacy::importar()),
        "clip-legacy-undo" => resposta(legacy::desfazer()),
        _ => match cmd.strip_prefix("clip-delete:") {
            Some(id) => resposta(match rt().and_then(|r| r.engine.clip()) {
                Some(c) => c.delete(id).map_err(|e| e.to_string()),
                None => Err("área de transferência desligada".into()),
            }),
            None => json!({"ok": false, "error": "comando desconhecido"}),
        },
    }
}

fn resposta(r: Result<(), String>) -> Value {
    json!({"ok": r.is_ok(), "error": r.err()})
}
