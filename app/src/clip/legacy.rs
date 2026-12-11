//! Fim do RenanClip antigo: percebe quando ele está aberto (a área de transferência daqui fica em
//! espera) e, só com o clique do dono, encerra-o, traz o histórico e o tira do início automático.
//! O processo é achado pela trava que ele segura (`renanclip.lock`), nunca pelo nome, e o arquivo
//! da trava nunca é aberto.

use super::{emit, lock, rt};
use renandrop_core::clip::Imported;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
#[path = "legacy_linux.rs"]
mod so;
#[cfg(windows)]
#[path = "legacy_win.rs"]
mod so;
#[cfg(not(any(target_os = "linux", windows)))]
#[path = "legacy_other.rs"]
mod so;

/// Olhada com o RenanClip aberto (para perceber que fechou) e, mais espaçada, com ele fechado:
/// cada olhada com a trava presente abre uma sessão do Gerenciador de Reinicialização.
const VIGIA: Duration = Duration::from_secs(5);
const VIGIA_LIVRE: Duration = Duration::from_secs(30);
const ESPERA_FECHAR: Duration = Duration::from_secs(10);
const ESPERA_ABRIR: Duration = Duration::from_secs(8);

#[derive(Default)]
struct Estado {
    /// O histórico do RenanClip existe neste PC.
    achado: bool,
    /// A trava dele está presa.
    preso: bool,
    importado: bool,
    /// Fase em andamento, quando há.
    fase: Option<String>,
    resultado: Option<Imported>,
    erro: Option<String>,
    /// Deu certo, mas com algo a dizer (o início automático não saiu).
    aviso: Option<String>,
}

static ESTADO: Mutex<Option<Estado>> = Mutex::new(None);

fn estado<T>(f: impl FnOnce(&mut Estado) -> T) -> T {
    f(lock(&ESTADO).get_or_insert_with(Estado::default))
}

/// Pasta de dados do RenanClip, pelas mesmas regras dele.
fn pasta() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("RENANCLIP_DATA_DIR") {
        return Some(d.into());
    }
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    base.map(|b| b.join("RenanClip"))
}

fn banco() -> Option<PathBuf> {
    pasta().map(|p| p.join("renanclip.db"))
}

fn donos() -> Result<Vec<so::Dono>, String> {
    let Some(trava) = pasta().map(|p| p.join("renanclip.lock")) else {
        return Ok(vec![]);
    };
    match std::fs::symlink_metadata(&trava) {
        Ok(_) => so::donos(&trava),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(format!("não consegui olhar a trava do RenanClip: {e}")),
    }
}

// ---------- vigia ----------

/// Começa a vigiar. A primeira olhada é na hora: a área já abre em espera, se for o caso.
pub fn start() {
    olhar();
    let _ = std::thread::Builder::new()
        .name("clip-legado".into())
        .spawn(|| loop {
            // Depois de trazer o histórico não há mais o que vigiar.
            let Some(espera) = estado(|e| match (e.importado, e.preso) {
                (true, _) => None,
                (false, true) => Some(VIGIA),
                (false, false) => Some(VIGIA_LIVRE),
            }) else {
                log::info!("clip: histórico do RenanClip já trazido; parei de vigiá-lo");
                break;
            };
            std::thread::sleep(espera);
            olhar();
        });
}

/// A área de transferência daqui deve ficar em espera?
pub fn em_espera() -> bool {
    estado(|e| e.preso || e.fase.is_some())
}

/// O RenanClip está aberto (para o texto da bandeja).
pub fn aberto() -> bool {
    estado(|e| e.preso)
}

/// A área acabou de abrir.
pub fn area_abriu() {
    if let Some(c) = rt().and_then(|r| r.engine.clip()) {
        let ja = c.legacy_imported();
        estado(|e| e.importado = ja);
    }
    olhar();
}

fn olhar() {
    let achado = banco().is_some_and(|b| b.is_file());
    // Sem conseguir olhar, vale o que se sabia.
    let preso = donos().map(|d| !d.is_empty());
    if let Err(e) = &preso {
        log::debug!("clip: {e}");
    }
    let mudou = estado(|e| {
        let preso = preso.unwrap_or(e.preso);
        let mudou = e.achado != achado || e.preso != preso;
        e.achado = achado;
        e.preso = preso;
        mudou
    });
    aplicar();
    if mudou {
        avisar();
    }
}

/// Liga ou desliga a espera. Saindo dela, tenta de novo o atalho que o RenanClip segurava.
fn aplicar() {
    // Um por vez, para uma olhada atrasada não tirar a espera que acabou de ser pedida.
    static VEZ: Mutex<()> = Mutex::new(());
    let Some(clip) = rt().and_then(|r| r.engine.clip()) else {
        return;
    };
    let vez = lock(&VEZ);
    let espera = em_espera();
    let antes = clip.status().state == "standby";
    clip.set_standby(espera);
    drop(vez);
    if antes && !espera {
        log::info!("clip: saiu da espera");
        let _ = super::set_hotkey(&clip.settings().hotkey);
    } else if espera && !antes {
        log::info!("clip: em espera, RenanClip aberto");
    }
}

fn avisar() {
    super::sync_tray();
    emit(json!({"type":"clip_state"}));
}

fn fase(f: Option<&str>) {
    estado(|e| e.fase = f.map(String::from));
    if let Some(f) = f {
        log::info!("clip: RenanClip antigo: {f}");
    }
    avisar();
}

pub fn view() -> Value {
    let desfazer = rt().is_some_and(|r| copia_do_inicio(&r.profile).is_file());
    estado(|e| {
        json!({
            "found": e.achado,
            "running": e.preso,
            "imported": e.importado,
            "step": e.fase,
            "result": e.resultado,
            "error": e.erro,
            "warning": e.aviso,
            "can_undo": desfazer,
        })
    })
}

// ---------- trazer o histórico ----------

/// O clique do dono. Roda em segundo plano; o andamento vai no estado.
pub fn importar() -> Result<(), String> {
    let r = rt().ok_or("indisponível")?;
    if r.engine.clip().is_none() {
        return Err("A área de transferência está desligada: use \"Tentar de novo\" antes.".into());
    }
    if !banco().is_some_and(|b| b.is_file()) {
        return Err("Não achei o histórico do RenanClip neste PC.".into());
    }
    estado(|e| {
        if e.fase.is_some() {
            return Err("O histórico já está sendo trazido.".to_string());
        }
        e.fase = Some("encerrando".into());
        e.resultado = None;
        e.erro = None;
        e.aviso = None;
        Ok(())
    })?;
    let ok = std::thread::Builder::new()
        .name("clip-importa".into())
        .spawn(|| {
            let fim = executar();
            estado(|e| {
                e.fase = None;
                match fim {
                    Ok((res, aviso)) => {
                        log::info!("clip: histórico do RenanClip trazido: {res:?}");
                        e.importado = true;
                        e.resultado = Some(res);
                        e.aviso = aviso;
                    }
                    Err(m) => {
                        log::warn!("clip: não trouxe o histórico do RenanClip: {m}");
                        e.erro = Some(m);
                    }
                }
            });
            olhar();
            avisar();
        });
    if ok.is_err() {
        estado(|e| e.fase = None);
        return Err("não consegui começar".into());
    }
    aplicar();
    avisar();
    Ok(())
}

fn executar() -> Result<(Imported, Option<String>), String> {
    let r = rt().ok_or("indisponível")?;
    let clip = r.engine.clip().ok_or("área de transferência desligada")?;
    let db = banco().ok_or("não achei o histórico do RenanClip")?;
    aplicar();
    fase(Some("encerrando"));
    let mut exe = None;
    if let Err(e) = encerrar(&mut exe) {
        // Pode ter fechado o antigo antes de falhar: sem ninguém no ar, ele volta.
        let mut m = format!("Nada foi alterado: {}.", e.trim_end_matches('.'));
        if let Some(exe) = exe.as_ref().filter(|_| donos().is_ok_and(|d| d.is_empty())) {
            m.push_str(&reabrir_texto(exe));
        }
        return Err(m);
    }
    fase(Some("copiando"));
    let trazido = clip.import_legacy(&db, &|f| {
        // A cópia só vale se ninguém abriu o RenanClip enquanto ela era feita.
        match donos() {
            Ok(d) if d.is_empty() => {}
            Ok(_) => anyhow::bail!("o RenanClip foi aberto de novo no meio"),
            Err(e) => anyhow::bail!("{e}"),
        }
        fase(Some(f));
        Ok(())
    });
    match trazido {
        Ok(res) => {
            fase(Some("inicio"));
            let aviso = tirar_do_inicio(&copia_do_inicio(&r.profile))
                .err()
                .map(|e| {
                    format!("O histórico veio, mas o RenanClip continua no início automático: {e}")
                });
            Ok((res, aviso))
        }
        Err(e) => {
            let mut m = format!("Nada foi alterado: {e:#}.");
            if let Some(exe) = exe {
                m.push_str(&reabrir_texto(&exe));
            }
            Err(m)
        }
    }
}

fn reabrir_texto(exe: &Path) -> String {
    match reabrir(exe) {
        Ok(()) => " O RenanClip foi reaberto.".into(),
        Err(e) => {
            log::warn!("clip: não reabri o RenanClip: {e}");
            " Não consegui reabrir o RenanClip; abra-o você mesmo.".into()
        }
    }
}

/// O executável é mesmo o do RenanClip? Vale o nome do arquivo em uso, inclusive depois de uma
/// atualização dele (renomeado ou apagado do disco).
fn e_do_renanclip(exe: &Path) -> bool {
    exe.file_name()
        .is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("renanclip"))
}

/// Encerra quem segura a trava, se for o RenanClip. `exe` recebe o executável assim que se decide
/// encerrá-lo (também quando falha depois), para reabrir se algo der errado; fica `None` se já
/// estava fechado. Outro programa com a trava: recusa.
fn encerrar(exe_out: &mut Option<PathBuf>) -> Result<(), String> {
    let lista = donos()?;
    if lista.is_empty() {
        return Ok(());
    }
    for dono in lista {
        // O processo é preso por identificador do sistema antes da conferência: o PID não pode
        // passar a ser de outro programa entre conferir e encerrar.
        let Ok(alvo) = so::Alvo::abrir(&dono) else {
            continue;
        };
        let Some(exe) = alvo.exe().filter(|e| e_do_renanclip(e)) else {
            continue;
        };
        if !donos()?.contains(&dono) {
            continue;
        }
        log::info!("clip: encerrando o RenanClip (pid {})", dono.pid);
        *exe_out = Some(exe);
        alvo.encerrar(false)?;
        let inicio = Instant::now();
        let mut forcado = false;
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let agora = donos()?;
            if agora.is_empty() {
                return Ok(());
            }
            if !agora.contains(&dono) {
                return Err("o RenanClip foi aberto de novo enquanto era encerrado".into());
            }
            if !forcado && inicio.elapsed() > ESPERA_FECHAR / 2 {
                forcado = true;
                alvo.encerrar(true)?;
            }
            if inicio.elapsed() > ESPERA_FECHAR {
                return Err("o RenanClip não fechou; feche-o e tente de novo".into());
            }
        }
    }
    Err("a trava do RenanClip está com um programa que não é ele (ou que não posso encerrar). Nada foi encerrado.".into())
}

/// Caminho que abre o RenanClip de novo, mesmo se ele se atualizou enquanto rodava.
fn reabrivel(exe: &Path) -> Option<PathBuf> {
    let t = exe.to_str()?;
    let sem_marca = t.strip_suffix(" (deleted)").unwrap_or(t);
    let p = PathBuf::from(sem_marca);
    let novo = p.with_extension("exe");
    if p.extension().is_some_and(|e| e == "old") && novo.is_file() {
        return Some(novo);
    }
    p.is_file().then_some(p)
}

fn reabrir(exe: &Path) -> Result<(), String> {
    if !donos()?.is_empty() {
        return Ok(()); // alguém já abriu
    }
    let exe = reabrivel(exe).ok_or("o programa não está mais no lugar")?;
    let mut c = Command::new(exe);
    c.arg("--background")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let mut filho = crate::integration::sem_janela(&mut c)
        .spawn()
        .map_err(|e| e.to_string())?;
    let _ = std::thread::Builder::new()
        .name("clip-renanclip".into())
        .spawn(move || filho.wait());
    let fim = Instant::now() + ESPERA_ABRIR;
    while Instant::now() < fim {
        std::thread::sleep(Duration::from_millis(250));
        if donos().is_ok_and(|d| !d.is_empty()) {
            return Ok(());
        }
    }
    Err("abri, mas ele não ficou no ar".into())
}

// ---------- início automático ----------

/// Onde fica guardado o valor do início automático do RenanClip.
fn copia_do_inicio(perfil: &Path) -> PathBuf {
    perfil.join("clip").join("renanclip-inicio.json")
}

/// Guarda o valor num arquivo e só então o remove. Sem início automático, não faz nada.
fn tirar_do_inicio(copia: &Path) -> Result<(), String> {
    let Some(v) = so::Inicio::ler()? else {
        return Ok(());
    };
    guardar(copia, &v)?;
    if abrir_copia(copia)? != v {
        return Err("a cópia do valor não confere".into());
    }
    so::Inicio::remover()
}

fn guardar(copia: &Path, v: &so::Inicio) -> Result<(), String> {
    let t = serde_json::to_vec_pretty(&json!({
        "o_que_e": "Início automático do RenanClip, guardado ao trazer o histórico para o RenanDrop.",
        "tipo": v.tipo,
        "valor": hex::encode(&v.dados),
    }))
    .map_err(|e| e.to_string())?;
    let tmp = copia.with_extension("tmp");
    std::fs::write(&tmp, t)
        .and_then(|_| std::fs::rename(&tmp, copia))
        .map_err(|e| format!("não guardei o valor: {e}"))
}

fn abrir_copia(copia: &Path) -> Result<so::Inicio, String> {
    let ruim = || "a cópia do início automático está ilegível".to_string();
    let b = std::fs::read(copia).map_err(|e| format!("não li o valor guardado: {e}"))?;
    let v: Value = serde_json::from_slice(&b).map_err(|_| ruim())?;
    Ok(so::Inicio {
        tipo: v["tipo"]
            .as_u64()
            .and_then(|t| u32::try_from(t).ok())
            .ok_or_else(ruim)?,
        dados: v["valor"]
            .as_str()
            .and_then(|h| hex::decode(h).ok())
            .ok_or_else(ruim)?,
    })
}

/// "Desfazer": o RenanClip volta a abrir com o sistema, com o valor que tinha.
pub fn desfazer() -> Result<(), String> {
    let r = rt().ok_or("indisponível")?;
    let copia = copia_do_inicio(&r.profile);
    if !copia.is_file() {
        return Err("Não há o que desfazer.".into());
    }
    devolver(&copia)?;
    log::info!("clip: início automático do RenanClip devolvido");
    avisar();
    Ok(())
}

fn devolver(copia: &Path) -> Result<(), String> {
    let v = abrir_copia(copia)?;
    // Se ele já voltou sozinho (o RenanClip se põe de volta ao abrir), vale o que está lá.
    if so::Inicio::ler()?.is_none() {
        v.gravar()?;
        if so::Inicio::ler()?.as_ref() != Some(&v) {
            return Err("o início automático não voltou igual".into());
        }
    }
    std::fs::remove_file(copia).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_o_executavel_do_renanclip() {
        for sim in [
            "renanclip",
            "renanclip (deleted)",
            "RenanClip.exe",
            "renanclip.old",
            "renanclip-linux-x86_64",
        ] {
            assert!(e_do_renanclip(&Path::new("/x").join(sim)), "{sim}");
        }
        for nao in ["renandrop", "python3", "renan", "meu-renanclip", ""] {
            assert!(!e_do_renanclip(&Path::new("/x").join(nao)), "{nao}");
        }
        // Pasta com o nome não conta.
        assert!(!e_do_renanclip(Path::new("/renanclip/outro")));
    }

    #[test]
    fn reabre_o_arquivo_que_ficou_no_lugar() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("renanclip.exe");
        std::fs::write(&exe, b"x").unwrap();
        assert_eq!(
            reabrivel(&d.path().join("renanclip.old")),
            Some(exe.clone())
        );
        let apagado = format!("{} (deleted)", exe.display());
        assert_eq!(reabrivel(Path::new(&apagado)), Some(exe));
        assert_eq!(reabrivel(&d.path().join("sumiu")), None);
    }

    #[test]
    fn copia_do_inicio_ida_e_volta() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("inicio.json");
        let v = so::Inicio {
            tipo: 2,
            dados: vec![0, 255, b'"', 13, 10],
        };
        guardar(&p, &v).unwrap();
        assert_eq!(abrir_copia(&p).unwrap(), v);
        std::fs::write(&p, b"{").unwrap();
        assert!(abrir_copia(&p).is_err());
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn acha_quem_segura_a_trava_e_recusa_o_que_nao_e_renanclip() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("renanclip.lock");
        std::fs::write(&p, b"").unwrap();
        assert_eq!(so::donos(&p).unwrap(), vec![]);
        let preso = so::prender(&p);
        let donos = so::donos(&p).unwrap();
        assert_eq!(
            donos.iter().map(|x| x.pid).collect::<Vec<_>>(),
            [std::process::id()]
        );
        let alvo = so::Alvo::abrir(&donos[0]).unwrap();
        assert_eq!(
            alvo.exe().unwrap().file_name(),
            std::env::current_exe().unwrap().file_name()
        );
        assert!(!e_do_renanclip(&alvo.exe().unwrap()));
        drop(preso);
        assert_eq!(so::donos(&p).unwrap(), vec![]);
    }
}
