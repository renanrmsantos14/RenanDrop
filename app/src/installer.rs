//! App instalado pelo Velopack (Windows): ganchos do instalador, troca do portátil antigo e
//! aplicação da atualização. O portátil e o Linux seguem em `updater.rs`.
//!
//! O Velopack só confere o resumo que vem no próprio feed; por isso aqui ele não consulta nem
//! baixa nada. Quem baixa o pacote e confere a assinatura ed25519 é o `updater`, e o Velopack
//! só recebe o pacote já conferido para aplicar. Pelo mesmo motivo, não aplica nada sozinho ao
//! abrir e não usa pacotes de diferença.

use std::path::{Path, PathBuf};

/// Nome do pacote no release; `{version}` é a versão dele. Vem do `vpk pack` (id `RenanDrop`).
pub const PACKAGE: &str = "RenanDrop-{version}-full.nupkg";

/// Raiz da instalação (`%LOCALAPPDATA%\RenanDrop`) se `exe` é a cópia instalada; `None` no portátil.
pub fn root(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let raiz = dir.parent()?;
    (dir.file_name()? == "current"
        && dir.join("sq.version").is_file()
        && raiz.join("Update.exe").is_file())
    .then(|| raiz.to_path_buf())
}

/// Executável que o sistema deve abrir (início automático e menu de contexto): o instalado, se
/// houver um, mesmo quando quem está rodando é um portátil; senão, o próprio `exe`.
pub fn preferred(exe: &Path) -> PathBuf {
    if cfg!(windows) && root(exe).is_none() {
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            let instalado = Path::new(&base).join(r"RenanDrop\current\renandrop.exe");
            if root(&instalado).is_some() {
                return instalado;
            }
        }
    }
    exe.to_path_buf()
}

/// Grava o pacote já conferido na pasta que o Velopack usa.
pub fn stage(raiz: &Path, asset: &str, bytes: &[u8]) -> anyhow::Result<()> {
    let dir = raiz.join("packages");
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{asset}.partial"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dir.join(asset))?;
    Ok(())
}

/// Roda antes de tudo no `main`. Chamado pelo instalador (instalar, atualizar, desinstalar), o
/// processo faz só o gancho e sai.
#[cfg(windows)]
pub fn startup() {
    velopack::VelopackApp::build()
        .set_auto_apply_on_startup(false)
        .on_after_install_fast_callback(|_| win::installed())
        .on_before_uninstall_fast_callback(|_| crate::integration::remove_all())
        .run();
}
#[cfg(not(windows))]
pub fn startup() {}

/// Ao abrir a cópia instalada: encerra o portátil que ainda segura a porta de controle.
#[cfg(windows)]
pub fn take_over(exe: &Path, port: u16) {
    if root(exe).is_some() {
        win::close_portable(exe, port);
    }
}
#[cfg(not(windows))]
pub fn take_over(_: &Path, _: u16) {}

/// Manda o Velopack aplicar o pacote de `stage` quando este processo sair, e reabrir o app.
#[cfg(windows)]
pub fn apply_on_exit(asset: &str, restart_args: &[String]) -> anyhow::Result<()> {
    let m = velopack::UpdateManager::new(velopack::sources::NoneSource {}, None, None)?;
    let pacote = velopack::VelopackAsset {
        FileName: asset.into(),
        ..Default::default()
    };
    m.wait_exit_then_apply_updates(&pacote, true, true, restart_args)?;
    Ok(())
}
#[cfg(not(windows))]
pub fn apply_on_exit(_: &str, _: &[String]) -> anyhow::Result<()> {
    anyhow::bail!("só no Windows")
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };

    /// Logo após instalar, antes da primeira abertura: o portátil sai e o início com o Windows,
    /// se estava ligado nele, passa para a cópia instalada.
    pub fn installed() {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        close_portable(&exe, crate::control::DEFAULT_PORT);
        if crate::integration::has_autostart() {
            let _ = crate::integration::set_autostart(&exe, true);
        }
    }

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: identificador aberto por este objeto, fechado uma vez só.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// PID de quem escuta `port` em IPv4 (a porta de controle é só do loopback).
    fn listener(port: u16) -> Option<u32> {
        let mut n = 0u32;
        for _ in 0..4 {
            let mut buf = vec![0u32; (n as usize).div_ceil(4).max(1)];
            n = (buf.len() * 4) as u32;
            // SAFETY: `n` é o tamanho real de `buf` em bytes; 2 = AF_INET.
            let r = unsafe {
                GetExtendedTcpTable(
                    buf.as_mut_ptr().cast(),
                    &mut n,
                    0,
                    2,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            match r {
                0 => {
                    // A tabela é um contador u32 seguido das linhas, todas de u32.
                    let linhas = buf[0] as usize;
                    // SAFETY: a API preencheu `linhas` linhas a partir do segundo u32 de `buf`.
                    let t = unsafe {
                        std::slice::from_raw_parts(
                            buf.as_ptr().add(1).cast::<MIB_TCPROW_OWNER_PID>(),
                            linhas,
                        )
                    };
                    return t
                        .iter()
                        .find(|l| u16::from_be(l.dwLocalPort as u16) == port)
                        .map(|l| l.dwOwningPid);
                }
                122 => n += 1024, // ERROR_INSUFFICIENT_BUFFER; folga para conexões novas
                _ => return None,
            }
        }
        None
    }

    fn image(h: &Handle) -> Option<PathBuf> {
        let mut b = vec![0u16; 32_768];
        let mut n = b.len() as u32;
        // SAFETY: `n` é o tamanho real de `b`.
        if unsafe { QueryFullProcessImageNameW(h.0, 0, b.as_mut_ptr(), &mut n) } == 0 {
            return None;
        }
        Some(std::ffi::OsString::from_wide(b.get(..n as usize)?).into())
    }

    /// Encerra o RenanDrop que segura a porta de controle, se não for esta cópia. O portátil
    /// antigo não tem comando de sair; os dados dele aguentam (gravação atômica e SQLite).
    pub fn close_portable(exe: &Path, port: u16) {
        let Some(pid) = listener(port).filter(|p| *p != std::process::id()) else {
            return;
        };
        // SAFETY: só números; o retorno é um identificador novo ou nulo.
        let h = unsafe {
            OpenProcess(
                PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        if h.is_null() {
            return;
        }
        let h = Handle(h);
        let Some(outro) = image(&h) else { return };
        let nome = |p: &Path| p.to_string_lossy().to_lowercase();
        let e_renandrop = outro
            .file_name()
            .is_some_and(|n| nome(Path::new(n)).starts_with("renandrop"));
        // Com o processo preso pelo identificador, confirma que a porta ainda é dele.
        if !e_renandrop || nome(&outro) == nome(exe) || listener(port) != Some(pid) {
            return;
        }
        log::info!("instalador: encerrando o portátil {}", outro.display());
        // SAFETY: identificador válido, aberto com permissão de encerrar e de esperar.
        unsafe {
            if TerminateProcess(h.0, 0) == 0 {
                return;
            }
            WaitForSingleObject(h.0, 5000);
        }
        // Encerrado no meio da subida, ele deixaria a marca que desliga a área de transferência.
        let _ = std::fs::remove_file(
            renandrop_core::store::default_profile_dir().join("clip-iniciando"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raiz_so_da_copia_instalada() {
        let d = tempfile::tempdir().unwrap();
        let cur = d.path().join("current");
        std::fs::create_dir_all(&cur).unwrap();
        let exe = cur.join("renandrop.exe");
        assert_eq!(root(&exe), None);
        std::fs::write(d.path().join("Update.exe"), b"").unwrap();
        std::fs::write(cur.join("sq.version"), b"").unwrap();
        assert_eq!(root(&exe), Some(d.path().to_path_buf()));
        assert_eq!(root(&d.path().join("renandrop.exe")), None);
        assert_eq!(preferred(&exe), exe);
    }

    #[test]
    fn pacote_vai_para_a_pasta_do_velopack() {
        let d = tempfile::tempdir().unwrap();
        stage(d.path(), "RenanDrop-1.0.0-full.nupkg", b"x").unwrap();
        let n: Vec<_> = std::fs::read_dir(d.path().join("packages"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(n, ["RenanDrop-1.0.0-full.nupkg"]);
    }
}
