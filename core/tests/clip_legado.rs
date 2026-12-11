//! Histórico do RenanClip antigo: importação a partir de um banco de teste no formato dele.

use renandrop_core::clip::{self, Clip, LocalCopy};
use renandrop_core::{Engine, EngineOptions, Event};
use rusqlite::{params, Connection};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering::SeqCst};
use std::sync::mpsc::Receiver;

const DIA: i64 = 86_400_000;

struct Pc {
    eng: Engine,
    _rx: Receiver<Event>,
    clip: Clip,
    _eventos: Receiver<clip::Event>,
    tmp: tempfile::TempDir,
}

impl Drop for Pc {
    fn drop(&mut self) {
        self.eng.shutdown();
    }
}

fn porta() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    loop {
        let p = 31_000 + (std::process::id() % 500) as u16 * 10 + NEXT.fetch_add(1, SeqCst);
        if TcpListener::bind(("0.0.0.0", p)).is_ok() {
            return p;
        }
    }
}

fn pc() -> Pc {
    let tmp = tempfile::tempdir().unwrap();
    let (eng, rx) = Engine::start(EngineOptions {
        profile: tmp.path().join("perfil"),
        port: Some(porta()),
        name: Some("PC".into()),
        recv_dir: Some(tmp.path().join("recebidos")),
        discovery: false,
    })
    .unwrap();
    let (clip, eventos) = eng.open_clip(false).unwrap();
    Pc {
        eng,
        _rx: rx,
        clip,
        _eventos: eventos,
        tmp,
    }
}

impl Pc {
    fn importa(&self, db: &Path) -> anyhow::Result<clip::Imported> {
        let r = self.clip.import_legacy(db, &|_| Ok(()));
        assert!(
            !self.tmp.path().join("perfil/clip/importando").exists(),
            "a cópia do histórico ficou no disco"
        );
        r
    }
    fn ids(&self) -> Vec<String> {
        let mut v: Vec<_> = self
            .clip
            .history("", None, 500)
            .unwrap()
            .into_iter()
            .map(|i| i.id)
            .collect();
        v.sort();
        v
    }
    fn fixado(&self, id: &str) -> bool {
        self.clip
            .history("", None, 500)
            .unwrap()
            .iter()
            .any(|i| i.id == id && i.pinned)
    }
}

fn agora() -> i64 {
    renandrop_core::store::now_ms()
}

/// Banco no formato do RenanClip v0.0.16. A conexão aberta mantém o `-wal` cheio.
fn antigo(dir: &Path) -> (PathBuf, Connection) {
    std::fs::create_dir_all(dir).unwrap();
    let db = dir.join("renanclip.db");
    let c = Connection::open(&db).unwrap();
    c.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE items(
           id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL DEFAULT '', mime TEXT NOT NULL DEFAULT '',
           size INTEGER NOT NULL DEFAULT 0, text TEXT, ts INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0,
           deleted INTEGER NOT NULL DEFAULT 0, deleted_at INTEGER NOT NULL DEFAULT 0, origin TEXT NOT NULL DEFAULT '');
         CREATE TABLE blobs(id TEXT PRIMARY KEY, data BLOB);
         CREATE TABLE settings(k TEXT PRIMARY KEY, v TEXT NOT NULL);
         INSERT INTO settings VALUES('device_id','aaaa');",
    )
    .unwrap();
    (db, c)
}

fn texto(c: &Connection, id: &str, t: &str, ts: i64, fixado: bool) {
    c.execute(
        "INSERT INTO items(id,kind,mime,size,text,ts,pinned,origin) VALUES(?,'text','text/plain',?,?,?,?,'aaaa')",
        params![id, t.len() as i64, t, ts, fixado],
    )
    .unwrap();
}

fn imagem(c: &Connection, id: &str, bytes: Option<&[u8]>, ts: i64) {
    c.execute(
        "INSERT INTO items(id,kind,mime,size,ts,origin) VALUES(?,'image','image/png',3,?,'bbbb')",
        params![id, ts],
    )
    .unwrap();
    c.execute("INSERT INTO blobs VALUES(?,?)", params![id, bytes])
        .unwrap();
}

fn lapide(c: &Connection, id: &str, quando: i64) {
    c.execute(
        "INSERT INTO items(id,kind,ts,deleted,deleted_at) VALUES(?,'text',?,1,?)",
        params![id, quando, quando],
    )
    .unwrap();
}

/// Todas as linhas do banco antigo, para provar que nada mudou nele.
fn linhas(c: &Connection) -> Vec<String> {
    let mut st = c
        .prepare(
            "SELECT i.id||'|'||kind||'|'||name||'|'||mime||'|'||size||'|'||coalesce(text,'')||'|'||ts||'|'||pinned
                    ||'|'||deleted||'|'||deleted_at||'|'||origin||'|'||coalesce(hex(b.data),'')
               FROM items i LEFT JOIN blobs b ON b.id=i.id ORDER BY i.id",
        )
        .unwrap();
    let v = st
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    v
}

fn bytes(db: &Path) -> (Vec<u8>, Option<Vec<u8>>) {
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    (std::fs::read(db).unwrap(), std::fs::read(wal).ok())
}

#[test]
fn traz_tudo_e_nao_toca_no_original() {
    let p = pc();
    let (db, c) = antigo(&p.tmp.path().join("antigo"));
    let n = agora();
    texto(&c, "t1", "olá", n - 1000, false);
    texto(&c, "t2", "fixado", n - 2000, true);
    imagem(&c, "i1", Some(&[1, 2, 3]), n - 3000);
    lapide(&c, "x1", n - 4000);
    let (antes, disco) = (linhas(&c), bytes(&db));

    let r = p.importa(&db).unwrap();
    assert_eq!(
        (
            r.achados,
            r.trazidos,
            r.existentes,
            r.fixados,
            r.lapides,
            r.ajustes
        ),
        (3, 3, 0, 1, 1, true)
    );
    assert_eq!(p.ids(), ["i1", "t1", "t2"]);
    let h = p.clip.history("", None, 10).unwrap();
    let t1 = h.iter().find(|i| i.id == "t1").unwrap();
    assert_eq!(
        (t1.text.as_deref(), t1.ts, t1.origin.as_str()),
        (Some("olá"), n - 1000, p.eng.id().as_str()),
        "o copiado naquele RenanClip conta como deste PC"
    );
    assert!(p.fixado("t2"));
    assert_eq!(p.clip.store().blob("i1").unwrap(), [1, 2, 3]);
    assert!(p.clip.legacy_imported());

    assert_eq!(linhas(&c), antes);
    assert_eq!(bytes(&db), disco, "o arquivo original mudou");
}

#[test]
fn importado_nunca_e_oferecido_ate_ser_copiado_de_novo() {
    let p = pc();
    let (db, c) = antigo(&p.tmp.path().join("antigo"));
    texto(&c, "t1", "segredo antigo", agora(), false);
    imagem(&c, "i1", Some(&[9]), agora());
    p.importa(&db).unwrap();
    let s = p.clip.store();
    assert!(s.inventory(0, 100).unwrap().is_empty());
    assert!(s.outgoing("t1", 0).is_none() && s.outgoing("i1", 0).is_none());
    // Escolhido na lista, passa a valer como cópia daqui.
    p.clip.touch("t1");
    assert!(p.clip.store().outgoing("t1", 0).is_some());
}

#[test]
fn repetir_nao_duplica_nem_ressuscita() {
    let p = pc();
    let (db, c) = antigo(&p.tmp.path().join("antigo"));
    let n = agora();
    texto(&c, "t1", "um", n, false);
    texto(&c, "t2", "dois", n, true);
    texto(&c, "t3", "três", n, false);
    p.importa(&db).unwrap();
    p.clip.delete("t1").unwrap();
    p.clip.pin("t2", false).unwrap();
    // Some até a lápide, como na limpeza da retenção.
    p.clip.store().purge(n + 400 * DIA, 1, 0).unwrap();
    assert!(p.ids().is_empty());

    texto(&c, "t4", "novo", agora(), false);
    let r = p.importa(&db).unwrap();
    assert_eq!((r.trazidos, r.existentes, r.ajustes), (1, 3, false));
    assert_eq!(p.ids(), ["t4"]);
    assert_eq!(p.importa(&db).unwrap().trazidos, 0);
    assert_eq!(p.ids(), ["t4"]);
}

#[test]
fn o_que_ja_existe_aqui_vence() {
    let p = pc();
    let (db, c) = antigo(&p.tmp.path().join("antigo"));
    let vivo = p.clip.local_copy(LocalCopy::text("vivo")).unwrap();
    let outro = p.clip.local_copy(LocalCopy::text("outro")).unwrap();
    let apagado = p.clip.local_copy(LocalCopy::text("apagado")).unwrap();
    p.clip.pin(&outro, true).unwrap();
    p.clip.delete(&apagado).unwrap();
    let n = agora();
    texto(&c, &vivo, "vivo", n + 5000, true);
    lapide(&c, &outro, n + 5000);
    texto(&c, &apagado, "apagado", n + 5000, false);

    let r = p.importa(&db).unwrap();
    assert_eq!((r.trazidos, r.existentes, r.fixados), (0, 2, 1));
    let mut quer = vec![vivo.clone(), outro.clone()];
    quer.sort();
    assert_eq!(p.ids(), quer);
    assert!(p.fixado(&vivo) && p.fixado(&outro));
}

#[test]
fn falha_no_meio_nao_deixa_metade() {
    let p = pc();
    let meu = p.clip.local_copy(LocalCopy::text("meu")).unwrap();
    let (db, c) = antigo(&p.tmp.path().join("antigo"));
    let n = agora();
    texto(&c, "t1", "um", n, false);
    texto(&c, &meu, "meu", n, true);
    imagem(&c, "i1", None, n); // o conteúdo nulo é recusado depois que os itens já entraram
    let antes = linhas(&c);
    assert!(p.importa(&db).is_err());
    assert_eq!(p.ids(), [meu.clone()]);
    assert!(!p.fixado(&meu) && !p.clip.legacy_imported());
    assert_eq!(linhas(&c), antes);

    // Consertado, a tentativa seguinte traz tudo: nada ficou marcado como já trazido.
    c.execute("UPDATE blobs SET data=x'01'", []).unwrap();
    assert_eq!(p.importa(&db).unwrap().trazidos, 2);
    assert!(p.fixado(&meu));
}

#[test]
fn desistir_entre_as_fases_nao_muda_nada() {
    let p = pc();
    let (db, c) = antigo(&p.tmp.path().join("antigo"));
    texto(&c, "t1", "um", agora(), false);
    let r = p.clip.import_legacy(&db, &|f| {
        anyhow::ensure!(f != "importando", "abriu de novo");
        Ok(())
    });
    assert!(r.is_err() && p.ids().is_empty() && !p.clip.legacy_imported());
}

#[test]
fn banco_corrompido_ou_estranho_e_recusado() {
    let p = pc();
    let dir = p.tmp.path().join("antigo");
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("renanclip.db");
    assert!(p.importa(&db).is_err(), "sem banco");
    std::fs::write(&db, vec![b'x'; 8192]).unwrap();
    assert!(p.importa(&db).is_err(), "lixo");
    std::fs::remove_file(&db).unwrap();

    // Páginas do meio estragadas, com o cabeçalho ainda bom.
    let (db, c) = antigo(&dir);
    for i in 0..300 {
        texto(
            &c,
            &format!("t{i}"),
            &"linha de teste ".repeat(40),
            agora(),
            false,
        );
    }
    c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    c.close().unwrap();
    let mut b = std::fs::read(&db).unwrap();
    let meio = b.len() / 2;
    b[meio..meio + 12_288].fill(0xAA);
    std::fs::write(&db, &b).unwrap();
    assert!(p.importa(&db).is_err(), "páginas estragadas");
    assert_eq!(std::fs::read(&db).unwrap(), b);

    std::fs::remove_file(&db).unwrap();
    let outra = Connection::open(&db).unwrap();
    outra.execute_batch("CREATE TABLE items(id TEXT)").unwrap();
    outra.close().unwrap();
    assert!(p.importa(&db).is_err(), "outro formato");
    assert!(p.ids().is_empty() && !p.clip.legacy_imported());
    // A área segue funcionando depois das falhas.
    assert!(p.clip.local_copy(LocalCopy::text("ok")).is_some());
}

#[test]
fn ajustes_so_na_primeira_vez_e_so_os_do_padrao() {
    let p = pc();
    p.clip
        .update_settings(|s| {
            s.sync_files = false;
            s.store_cap_mb = 900;
            s.ignored_apps = vec!["KeePass".into()];
        })
        .unwrap();
    let (db, c) = antigo(&p.tmp.path().join("antigo"));
    c.execute(
        "INSERT INTO settings VALUES('settings',?)",
        [r#"{"retention_days":30,"paused":true,"ignored_apps":["keepass","cofre"],"sync_images":false,
            "sync_files":true,"max_blob_mb":25,"store_cap_mb":200,"hotkey":"Ctrl+Shift+H","auto_paste":false,
            "device_name":"Velho","autostart":true}"#],
    )
    .unwrap();
    // Mais velho que a retenção daqui (7 dias), mais novo que a dele (30).
    texto(&c, "velho", "de 20 dias", agora() - 20 * DIA, false);
    p.importa(&db).unwrap();
    let s = p.clip.settings();
    assert_eq!(
        (
            s.retention_days,
            s.store_cap_mb,
            s.max_blob_mb,
            s.hotkey.as_str()
        ),
        (30, 900, 25, "Ctrl+Shift+H")
    );
    assert!(!s.paused && !s.sync_images && !s.sync_files && !s.auto_paste && s.ocr_images);
    assert_eq!(s.ignored_apps, ["KeePass", "cofre"]);

    // A limpeza que a troca de ajustes dispara já usa a retenção maior.
    let s = p.clip.update_settings(|s| s.sync_images = true).unwrap();
    assert_eq!(s.retention_days, 30);
    assert_eq!(p.ids(), ["velho"]);
    p.importa(&db).unwrap();
    assert!(p.clip.settings().sync_images, "os ajustes voltaram");
}
