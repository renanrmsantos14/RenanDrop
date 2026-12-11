//! Linux: a trava do RenanClip é um `flock`; `/proc/locks` diz quem a segura sem abrir o arquivo.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Dono {
    pub pid: u32,
}

/// Linhas como `1: FLOCK  ADVISORY  WRITE 1234 08:02:131090 0 EOF`. As que têm `->` são de quem
/// espera a vez, e não contam.
fn linhas(texto: &str, inode: u64) -> Vec<(u32, u32, u32)> {
    texto
        .lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() < 6 || c[1] != "FLOCK" {
                return None;
            }
            let mut dev = c[5].split(':');
            let hexa = |s: Option<&str>| s.and_then(|s| u32::from_str_radix(s, 16).ok());
            let (maior, menor) = (hexa(dev.next())?, hexa(dev.next())?);
            if dev.next()?.parse::<u64>().ok()? != inode {
                return None;
            }
            Some((c[4].parse().ok()?, maior, menor))
        })
        .collect()
}

/// O processo tem este arquivo aberto? (confirma quando o sistema de arquivos numera o disco de
/// outro jeito em `/proc/locks`, como o btrfs)
fn tem_aberto(pid: u32, arquivo: &Path) -> bool {
    let Ok(real) = std::fs::canonicalize(arquivo) else {
        return false;
    };
    std::fs::read_dir(format!("/proc/{pid}/fd"))
        .map(|d| {
            d.flatten()
                .any(|f| std::fs::read_link(f.path()).is_ok_and(|l| l == real))
        })
        .unwrap_or(false)
}

pub fn donos(trava: &Path) -> Result<Vec<Dono>, String> {
    let m = std::fs::metadata(trava).map_err(|e| e.to_string())?;
    let t = std::fs::read_to_string("/proc/locks").map_err(|e| format!("/proc/locks: {e}"))?;
    let (maior, menor) = (libc::major(m.dev()), libc::minor(m.dev()));
    let mut v: Vec<Dono> = vec![];
    for (pid, ma, mi) in linhas(&t, m.ino()) {
        let dono = Dono { pid };
        if ((ma, mi) == (maior, menor) || tem_aberto(pid, trava)) && !v.contains(&dono) {
            v.push(dono);
        }
    }
    Ok(v)
}

/// Um processo preso por `pidfd`: mesmo que ele morra, o identificador nunca aponta para outro.
pub struct Alvo {
    fd: OwnedFd,
    pid: u32,
}

impl Alvo {
    pub fn abrir(d: &Dono) -> Result<Self, String> {
        let pid = libc::pid_t::try_from(d.pid)
            .ok()
            .filter(|p| *p > 1)
            .ok_or("PID inválido")?;
        // SAFETY: só números; o retorno é um descritor novo, nosso, ou negativo.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        // SAFETY: descritor válido que acabou de ser aberto e não tem outro dono.
        let fd = unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) };
        Ok(Self { fd, pid: d.pid })
    }

    pub fn exe(&self) -> Option<PathBuf> {
        let exe = std::fs::read_link(format!("/proc/{}/exe", self.pid)).ok()?;
        // Lido pelo número: só vale se o processo do `pidfd` ainda está vivo.
        self.sinal(0).ok().map(|_| exe)
    }

    fn sinal(&self, s: libc::c_int) -> Result<(), String> {
        // SAFETY: descritor válido enquanto `self` existir; sem `siginfo`.
        let r = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.fd.as_raw_fd(),
                s,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        };
        if r == 0 {
            return Ok(());
        }
        Err(std::io::Error::last_os_error().to_string())
    }

    pub fn encerrar(&self, forcar: bool) -> Result<(), String> {
        let s = if forcar { libc::SIGKILL } else { libc::SIGTERM };
        let r = self.sinal(s);
        // Já morreu: era o que se queria.
        if r.is_err() && self.sinal(0).is_err() {
            return Ok(());
        }
        r
    }
}

/// O atalho de início automático (`renanclip.desktop`).
#[derive(Clone, Debug, PartialEq)]
pub struct Inicio {
    pub tipo: u32,
    pub dados: Vec<u8>,
}

impl Inicio {
    fn caminho() -> PathBuf {
        crate::integration::xdg_config()
            .join("autostart")
            .join("renanclip.desktop")
    }
    pub fn ler() -> Result<Option<Self>, String> {
        match std::fs::read(Self::caminho()) {
            Ok(dados) => Ok(Some(Self { tipo: 0, dados })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn gravar(&self) -> Result<(), String> {
        let p = Self::caminho();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(p, &self.dados).map_err(|e| e.to_string())
    }
    pub fn remover() -> Result<(), String> {
        std::fs::remove_file(Self::caminho()).map_err(|e| e.to_string())
    }
}

/// Prende a trava como o RenanClip faz.
#[cfg(test)]
pub fn prender(p: &Path) -> std::fs::File {
    let f = std::fs::File::open(p).unwrap();
    // SAFETY: descritor válido, do arquivo aberto acima.
    assert_eq!(
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    f
}

#[cfg(test)]
mod tests {
    #[test]
    fn le_so_quem_segura() {
        let t = "1: POSIX  ADVISORY  WRITE 10 08:02:77 0 EOF\n\
                 2: FLOCK  ADVISORY  WRITE 11 08:02:77 0 EOF\n\
                 2: -> FLOCK  ADVISORY  WRITE 12 08:02:77 0 EOF\n\
                 3: FLOCK  ADVISORY  WRITE 13 08:02:78 0 EOF\n\
                 4: FLOCK  ADVISORY  WRITE -1 08:02:77 0 EOF\nlixo\n";
        assert_eq!(super::linhas(t, 77), [(11, 8, 2)]);
    }
}
