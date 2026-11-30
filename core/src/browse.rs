//! Pastas liberadas: um aparelho autorizado navega e baixa arquivos do PC, somente leitura.
//!
//! Regras (docs/features/puxar-do-pc/spec.md): nada liberado por padrão; o cliente manda o id
//! aleatório da pasta e um caminho relativo estrito; raiz e alvo são canonicalizados e o alvo
//! precisa continuar dentro da raiz (isso barra `..` e links simbólicos que apontam para fora).

use crate::crypto::{id_of, Identity};
use crate::fsx::{file_item, mtime_ms};
use crate::session::*;
use crate::transfer::{connect, LaneEnd, Progress, RecvTransfer, SEG};
use anyhow::{anyhow, bail, Result};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Maior arquivo que dá para puxar.
pub const PULL_MAX_FILE: u64 = 4 << 30;
/// Entradas por listagem; acima disso a resposta vem com `truncated`.
pub const MAX_ENTRIES: usize = 2_000;
/// Teto de itens lidos de uma pasta antes de ordenar e cortar (protege memória e CPU do PC).
const MAX_SCAN: usize = 50_000;
/// Pedidos por aparelho dentro de `RATE_WINDOW`.
pub const RATE_MAX: usize = 60;
pub const RATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_PATH: usize = 4_096;
const MAX_NAME: usize = 255;

/// Pasta liberada pelo dono do PC. `path` nunca vai pelo fio.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SharedDir {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RootInfo {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub mtime: i64,
}

/// Valida a pasta escolhida pelo dono e cria a entrada da lista branca (id aleatório).
pub fn new_shared(path: &Path, existing: &[SharedDir], deny: &[PathBuf]) -> Result<SharedDir> {
    let canon =
        fs::canonicalize(path).map_err(|_| anyhow!("não encontrei a pasta {}", path.display()))?;
    if !canon.is_dir() {
        bail!("escolha uma pasta");
    }
    if canon.parent().is_none() {
        bail!("não dá para liberar a raiz do disco inteira");
    }
    if is_denied(&canon, deny) {
        bail!("essa pasta guarda as chaves do RenanDrop e não pode ser liberada");
    }
    if existing
        .iter()
        .any(|d| fs::canonicalize(&d.path).ok().as_deref() == Some(canon.as_path()))
    {
        bail!("essa pasta já está liberada");
    }
    let mut id = [0u8; 8];
    OsRng.fill_bytes(&mut id);
    let name = canon
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| canon.display().to_string());
    Ok(SharedDir {
        id: hex::encode(id),
        name,
        path: canon,
    })
}

/// O alvo é (ou está dentro de) algum caminho proibido. Uma pasta que só *contém* o perfil
/// pode ser liberada: o perfil some da listagem e não se baixa.
fn is_denied(p: &Path, deny: &[PathBuf]) -> bool {
    deny.iter().any(|d| {
        let d = fs::canonicalize(d).unwrap_or_else(|_| d.clone());
        p.starts_with(&d)
    })
}

/// Caminho relativo estrito: `""` é a própria pasta; nada de `.`, `..`, vazio, `\`, `:` ou controle,
/// nem a pasta de parciais de recebimento (`.renandrop-partial`). Não "conserta" nada: qualquer desvio é recusa.
fn rel_parts(path: &str) -> Option<Vec<&str>> {
    if path.is_empty() {
        return Some(Vec::new());
    }
    if path.len() > MAX_PATH {
        return None;
    }
    let mut out = Vec::new();
    for c in path.split('/') {
        let bad = c.is_empty()
            || c == "."
            || c == ".."
            || c == ".renandrop-partial"
            || c.len() > MAX_NAME
            || c.chars()
                .any(|ch| ch.is_control() || ch == '\\' || ch == ':' || is_bidi(ch));
        if bad {
            return None;
        }
        out.push(c);
    }
    Some(out)
}

/// Marcas de direção de texto (U+202E e afins): fazem `fotoexe.jpg` aparecer na tela para um `.exe`.
fn is_bidi(ch: char) -> bool {
    matches!(ch, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Erro com texto que pode voltar para o cliente (sem revelar caminhos do PC).
fn deny_err(msg: &str) -> anyhow::Error {
    anyhow!("{msg}")
}

/// Resolve `root` + `path` para um caminho canônico dentro da pasta liberada.
/// Devolve (raiz canônica, alvo canônico).
pub fn resolve(
    dirs: &[SharedDir],
    deny: &[PathBuf],
    root: &str,
    path: &str,
) -> Result<(PathBuf, PathBuf)> {
    let d = dirs
        .iter()
        .find(|d| d.id == root)
        .ok_or_else(|| deny_err("pasta não liberada"))?;
    // A raiz foi guardada canônica; se hoje ela resolve para outro lugar (trocada por um link),
    // a liberação não vale mais.
    let base = fs::canonicalize(&d.path)
        .ok()
        .filter(|b| *b == d.path)
        .ok_or_else(|| deny_err("pasta indisponível no PC"))?;
    let parts = rel_parts(path).ok_or_else(|| deny_err("caminho inválido"))?;
    let mut t = base.clone();
    for p in parts {
        t.push(p);
    }
    let canon = fs::canonicalize(&t).map_err(|_| deny_err("não encontrado"))?;
    if !canon.starts_with(&base) || is_denied(&canon, deny) {
        return Err(deny_err("fora da pasta liberada"));
    }
    Ok((base, canon))
}

/// Lista uma pasta: só arquivos comuns e pastas, links que escapam da raiz ficam de fora.
pub fn list(
    dirs: &[SharedDir],
    deny: &[PathBuf],
    root: &str,
    path: &str,
) -> Result<(Vec<Entry>, bool)> {
    let (base, dir) = resolve(dirs, deny, root, path)?;
    if !dir.is_dir() {
        return Err(deny_err("não é uma pasta"));
    }
    let mut out = Vec::new();
    let mut scan_cut = false;
    let rd = fs::read_dir(&dir).map_err(|_| deny_err("sem permissão para ler a pasta"))?;
    // Conta o que foi lido, não o que foi aceito: uma pasta cheia de itens filtrados também custa.
    for (i, e) in rd.enumerate() {
        if i == MAX_SCAN {
            scan_cut = true;
            break;
        }
        let Ok(e) = e else { continue };
        let Some(name) = e.file_name().to_str().map(str::to_string) else {
            continue; // nome que não é UTF-8 não daria para pedir de volta
        };
        if rel_parts(&name).is_none_or(|p| p.len() != 1) {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        let full = e.path();
        if ft.is_symlink() {
            let inside =
                fs::canonicalize(&full).is_ok_and(|c| c.starts_with(&base) && !is_denied(&c, deny));
            if !inside {
                continue;
            }
        } else if is_denied(&full, deny) {
            continue;
        }
        let Ok(m) = fs::metadata(&full) else { continue };
        if !m.is_file() && !m.is_dir() {
            continue;
        }
        out.push(Entry {
            name,
            dir: m.is_dir(),
            size: if m.is_dir() { 0 } else { m.len() },
            mtime: mtime_ms(&m),
        });
    }
    // Ordena antes de cortar: a ordem do read_dir é arbitrária e as pastas não podem sumir do corte.
    out.sort_by_key(|e| (!e.dir, e.name.to_lowercase()));
    let truncated = scan_cut || out.len() > MAX_ENTRIES;
    out.truncate(MAX_ENTRIES);
    Ok((out, truncated))
}

/// Confere o pedido de download e devolve o item da oferta (só o nome do arquivo), o caminho local
/// e o arquivo já aberto. Abrir aqui e conferir que o aberto é o mesmo do caminho canônico fecha a
/// janela em que um componente trocado por symlink levaria a leitura para fora da pasta.
pub fn pull_item(
    dirs: &[SharedDir],
    deny: &[PathBuf],
    root: &str,
    path: &str,
) -> Result<(Item, PathBuf, File)> {
    let (_, target) = resolve(dirs, deny, root, path)?;
    let file = File::open(&target).map_err(|_| deny_err("não encontrado"))?;
    let m = file.metadata().map_err(|_| deny_err("não encontrado"))?;
    let again = fs::canonicalize(&target).ok();
    if again.as_deref() != Some(target.as_path()) || !same_file(&m, &target) {
        return Err(deny_err("fora da pasta liberada"));
    }
    if !m.is_file() {
        return Err(deny_err("só dá para baixar arquivos"));
    }
    if m.len() > PULL_MAX_FILE {
        return Err(deny_err("arquivo grande demais para baixar (máximo 4 GiB)"));
    }
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| deny_err("nome de arquivo inválido"))?
        .to_string();
    Ok((file_item(name, &m), target, file))
}

/// O arquivo aberto (`m`) é o que está agora em `p`, sem seguir links no último componente.
#[cfg(unix)]
fn same_file(m: &fs::Metadata, p: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(p).is_ok_and(|n| n.dev() == m.dev() && n.ino() == m.ino())
}

/// Sem `file_index` estável no Windows; fica a reconferência do caminho canônico.
#[cfg(not(unix))]
fn same_file(_: &fs::Metadata, _: &Path) -> bool {
    true
}

/// Janela deslizante de pedidos por aparelho.
#[derive(Default)]
pub struct RateLimit {
    hits: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl RateLimit {
    pub fn allow(&self, peer: &str) -> bool {
        let now = Instant::now();
        let mut g = self.hits.lock().unwrap();
        let q = g.entry(peer.to_string()).or_default();
        while q
            .front()
            .is_some_and(|t| now.duration_since(*t) > RATE_WINDOW)
        {
            q.pop_front();
        }
        if q.len() >= RATE_MAX {
            return false;
        }
        q.push_back(now);
        true
    }
}

// ───────────── Cliente (celular, CLI e testes) ─────────────

/// Abre uma sessão, faz um pedido e devolve a primeira resposta (`reject` vira erro).
fn request(
    me: &Identity,
    peer_pub: &[u8],
    addrs: &[SocketAddr],
    m: &Msg,
) -> Result<(Reader, Writer, Msg, std::net::TcpStream)> {
    let s = connect(addrs)?;
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    s.set_write_timeout(Some(Duration::from_secs(60)))?;
    let ctl = s.try_clone()?;
    let (mut r, mut w) = client_handshake(s, me, peer_pub)?;
    send_msg(&mut w, m)?;
    match recv_msg(&mut r)? {
        Msg::Reject { reason } => bail!("{reason}"),
        reply => Ok((r, w, reply, ctl)),
    }
}

pub fn client_roots(me: &Identity, peer_pub: &[u8], addrs: &[SocketAddr]) -> Result<Vec<RootInfo>> {
    match request(me, peer_pub, addrs, &Msg::Roots)?.2 {
        Msg::RootsList { roots } => Ok(roots),
        _ => bail!("resposta inesperada"),
    }
}

pub fn client_list(
    me: &Identity,
    peer_pub: &[u8],
    addrs: &[SocketAddr],
    root: &str,
    path: &str,
) -> Result<(Vec<Entry>, bool)> {
    let m = Msg::List {
        root: root.into(),
        path: path.into(),
    };
    match request(me, peer_pub, addrs, &m)?.2 {
        Msg::Listing { entries, truncated } => Ok((entries, truncated)),
        _ => bail!("resposta inesperada"),
    }
}

/// Baixa um arquivo para `recv_dir` (retoma se já houver parte salva). Devolve o progresso usado.
pub fn client_pull(
    me: &Identity,
    peer_pub: &[u8],
    addrs: &[SocketAddr],
    root: &str,
    path: &str,
    recv_dir: &Path,
) -> Result<Arc<Progress>> {
    let m = Msg::Pull {
        root: root.into(),
        path: path.into(),
    };
    let (mut r, mut w, reply, ctl) = request(me, peer_pub, addrs, &m)?;
    let Msg::Offer {
        tid, items, seg, ..
    } = reply
    else {
        bail!("resposta inesperada");
    };
    // O cliente também desconfia: um item só, arquivo, dentro do limite.
    if seg != SEG || items.len() != 1 || items[0].dir || items[0].size > PULL_MAX_FILE {
        let _ = send_reject(&mut w, "oferta inválida para um download");
        bail!("oferta inválida para um download");
    }
    let peer_id = hex::encode(id_of(peer_pub));
    let t = RecvTransfer::prepare(recv_dir, &peer_id, &tid, items)?;
    send_msg(&mut w, &Msg::Accept { have: t.have() })?;
    ctl.set_read_timeout(Some(Duration::from_secs(60))).ok();
    match t.lane_loop(&mut r, &mut w) {
        Ok(LaneEnd::Complete) => Ok(t.prog.clone()),
        Ok(end) => {
            t.cleanup();
            bail!("download interrompido: {end:?}")
        }
        Err(e) => {
            t.save();
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(dir: &Path) -> Vec<SharedDir> {
        vec![new_shared(dir, &[], &[]).unwrap()]
    }

    #[test]
    fn caminho_estrito() {
        for bad in [
            "..", "../x", "a/../b", "/etc", "a//b", "a/", "./a", "a\\b", "..\\x", "C:x", "a\0b",
            "a\nb",
        ] {
            assert!(rel_parts(bad).is_none(), "{bad:?} deveria ser recusado");
        }
        assert_eq!(rel_parts("").unwrap(), Vec::<&str>::new());
        assert_eq!(
            rel_parts("fotos/2026/a b.jpg").unwrap(),
            vec!["fotos", "2026", "a b.jpg"]
        );
        assert!(rel_parts(&"a/".repeat(3000)).is_none());
        assert!(rel_parts(&"x".repeat(256)).is_none());
        assert!(
            rel_parts(".renandrop-partial/x").is_none(),
            "parciais não se navegam"
        );
        for bidi in ["foto\u{202E}gpj.exe", "a\u{2066}b", "x\u{200F}"] {
            assert!(
                rel_parts(bidi).is_none(),
                "{bidi:?}: marca de direção engana o nome"
            );
        }
    }

    #[test]
    fn nada_liberado_por_padrao() {
        let s = crate::store::Settings::default();
        assert!(s.shared_dirs.is_empty());
        assert!(resolve(&[], &[], "qualquer", "").is_err());
    }

    #[test]
    fn traversal_recusado() {
        let tmp = tempfile::tempdir().unwrap();
        let pub_ = tmp.path().join("liberada");
        fs::create_dir_all(pub_.join("sub")).unwrap();
        fs::write(tmp.path().join("segredo.txt"), b"x").unwrap();
        fs::write(pub_.join("sub/ok.txt"), b"ok").unwrap();
        let d = shared(&pub_);
        let id = &d[0].id;
        for bad in [
            "..",
            "../segredo.txt",
            "sub/../../segredo.txt",
            "/etc/passwd",
            "sub\\..\\..",
        ] {
            assert!(resolve(&d, &[], id, bad).is_err(), "{bad}");
            assert!(pull_item(&d, &[], id, bad).is_err(), "{bad}");
        }
        assert!(resolve(&d, &[], "id-falso", "").is_err());
        let (item, p, _) = pull_item(&d, &[], id, "sub/ok.txt").unwrap();
        assert_eq!(item.path, "ok.txt");
        assert!(p.ends_with("sub/ok.txt"));
        assert!(pull_item(&d, &[], id, "sub").is_err(), "pasta não se baixa");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_que_escapa_some() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let pub_ = tmp.path().join("liberada");
        fs::create_dir_all(pub_.join("dentro")).unwrap();
        fs::write(tmp.path().join("segredo.txt"), b"x").unwrap();
        fs::write(pub_.join("dentro/a.txt"), b"a").unwrap();
        symlink(tmp.path().join("segredo.txt"), pub_.join("link-fora.txt")).unwrap();
        symlink(tmp.path(), pub_.join("pasta-fora")).unwrap();
        symlink(pub_.join("dentro/a.txt"), pub_.join("link-dentro.txt")).unwrap();
        let d = shared(&pub_);
        let id = &d[0].id;
        let (names, _) = list(&d, &[], id, "").unwrap();
        let names: Vec<_> = names.into_iter().map(|e| e.name).collect();
        assert_eq!(names, vec!["dentro", "link-dentro.txt"]);
        assert!(pull_item(&d, &[], id, "link-fora.txt").is_err());
        assert!(list(&d, &[], id, "pasta-fora").is_err());
        assert!(pull_item(&d, &[], id, "pasta-fora/segredo.txt").is_err());
        assert!(pull_item(&d, &[], id, "link-dentro.txt").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn raiz_trocada_por_link_deixa_de_valer() {
        let tmp = tempfile::tempdir().unwrap();
        let pub_ = tmp.path().join("liberada");
        let fora = tmp.path().join("fora");
        fs::create_dir_all(&pub_).unwrap();
        fs::create_dir_all(&fora).unwrap();
        fs::write(fora.join("segredo.txt"), b"x").unwrap();
        let d = shared(&pub_);
        let id = &d[0].id;
        fs::remove_dir(&pub_).unwrap();
        std::os::unix::fs::symlink(&fora, &pub_).unwrap();
        assert!(list(&d, &[], id, "").is_err());
        assert!(pull_item(&d, &[], id, "segredo.txt").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn parciais_bloqueadas_pelo_caminho_mesmo_com_atalho() {
        let tmp = tempfile::tempdir().unwrap();
        let recv = tmp.path().join("recebidos");
        fs::create_dir_all(recv.join(".renandrop-partial")).unwrap();
        fs::write(recv.join(".renandrop-partial/x.part"), b"x").unwrap();
        std::os::unix::fs::symlink(recv.join(".renandrop-partial"), recv.join("atalho")).unwrap();
        let deny = vec![recv.join(".renandrop-partial")];
        let d = vec![new_shared(&recv, &[], &deny).unwrap()];
        let id = &d[0].id;
        assert!(pull_item(&d, &deny, id, "atalho/x.part").is_err());
        assert!(list(&d, &deny, id, "atalho").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn arquivo_trocado_depois_de_aberto_e_detectado() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a.txt"), tmp.path().join("b.txt"));
        fs::write(&a, b"a").unwrap();
        fs::write(&b, b"b").unwrap();
        let m = File::open(&a).unwrap().metadata().unwrap();
        assert!(same_file(&m, &a));
        fs::rename(&b, &a).unwrap();
        assert!(!same_file(&m, &a), "outro arquivo no mesmo caminho");
    }

    #[test]
    fn perfil_com_chaves_nunca_aparece() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let perfil = home.join(".config/RenanDrop");
        fs::create_dir_all(&perfil).unwrap();
        fs::write(perfil.join("identity.bin"), b"chave").unwrap();
        let deny = vec![perfil.clone()];
        assert!(new_shared(&perfil, &[], &deny).is_err());
        let d = vec![new_shared(&home, &[], &deny).unwrap()];
        let id = &d[0].id;
        assert!(pull_item(&d, &deny, id, ".config/RenanDrop/identity.bin").is_err());
        assert!(list(&d, &deny, id, ".config/RenanDrop").is_err());
        let (e, _) = list(&d, &deny, id, ".config").unwrap();
        assert!(e.is_empty(), "a pasta do perfil some da listagem");
    }

    #[test]
    fn revogar_vale_no_proximo_pedido() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("a.txt"), b"a").unwrap();
        let mut d = shared(tmp.path());
        let id = d[0].id.clone();
        assert!(list(&d, &[], &id, "").is_ok());
        d.clear();
        assert!(list(&d, &[], &id, "").is_err());
        // Liberar de novo gera outro id: o antigo não volta a valer.
        let d2 = shared(tmp.path());
        assert_ne!(d2[0].id, id);
        assert!(list(&d2, &[], &id, "").is_err());
    }

    #[test]
    fn listagem_limitada_e_ordenada() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..(MAX_ENTRIES + 5) {
            fs::write(tmp.path().join(format!("f{i:05}.txt")), b"").unwrap();
        }
        fs::create_dir(tmp.path().join("zpasta")).unwrap();
        let d = shared(tmp.path());
        let (e, truncated) = list(&d, &[], &d[0].id, "").unwrap();
        assert!(truncated);
        assert_eq!(e.len(), MAX_ENTRIES);
        assert_eq!(
            (e[0].name.as_str(), e[0].dir),
            ("zpasta", true),
            "a pasta sobrevive ao corte"
        );
        let small = tempfile::tempdir().unwrap();
        fs::write(small.path().join("b.txt"), b"bb").unwrap();
        fs::create_dir(small.path().join("Z")).unwrap();
        let d = shared(small.path());
        let (e, truncated) = list(&d, &[], &d[0].id, "").unwrap();
        assert!(!truncated);
        assert_eq!((e[0].name.as_str(), e[0].dir), ("Z", true));
        assert_eq!((e[1].name.as_str(), e[1].size), ("b.txt", 2));
    }

    #[test]
    fn arquivo_grande_demais() {
        let tmp = tempfile::tempdir().unwrap();
        let f = fs::File::create(tmp.path().join("grande.bin")).unwrap();
        f.set_len(PULL_MAX_FILE + 1).unwrap(); // esparso: não ocupa disco
        let d = shared(tmp.path());
        let e = pull_item(&d, &[], &d[0].id, "grande.bin").unwrap_err();
        assert!(e.to_string().contains("grande demais"));
    }

    #[test]
    fn taxa_limitada() {
        let r = RateLimit::default();
        for _ in 0..RATE_MAX {
            assert!(r.allow("a"));
        }
        assert!(!r.allow("a"));
        assert!(r.allow("b"), "cada aparelho tem a sua janela");
    }

    #[test]
    fn raiz_do_disco_e_duplicata_recusadas() {
        assert!(new_shared(Path::new("/"), &[], &[]).is_err());
        let tmp = tempfile::tempdir().unwrap();
        let d = shared(tmp.path());
        assert!(new_shared(tmp.path(), &d, &[]).is_err());
        let f = tmp.path().join("arq");
        fs::write(&f, b"").unwrap();
        assert!(new_shared(&f, &[], &[]).is_err());
    }
}
