//! Windows: a trava do RenanClip é um arquivo aberto sem compartilhamento; o Gerenciador de
//! Reinicialização diz quem o usa.

use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, FILETIME, HANDLE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SAM_FLAGS,
};
use windows_sys::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, RM_PROCESS_INFO,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Dono {
    pub pid: u32,
    /// Hora em que o processo nasceu: com o PID, identifica um processo só.
    nasceu: (u32, u32),
}

fn larga(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn hora(f: &FILETIME) -> (u32, u32) {
    (f.dwHighDateTime, f.dwLowDateTime)
}

struct Sessao(u32);

impl Drop for Sessao {
    fn drop(&mut self) {
        // SAFETY: sessão aberta por este objeto, fechada uma vez só.
        unsafe { RmEndSession(self.0) };
    }
}

pub fn donos(trava: &Path) -> Result<Vec<Dono>, String> {
    // A trava não deixa ninguém abrir o arquivo: se abriu (e fecha na hora), ninguém a segura.
    // Só o contrário justifica a consulta cara, abaixo.
    match std::fs::File::open(trava) {
        Ok(_) => return Ok(vec![]),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(_) => {}
    }
    let erro = |o: &str, n: u32| Err(format!("Gerenciador de Reinicialização, {o}: erro {n}"));
    let mut id = 0u32;
    let mut chave = [0u16; 33];
    // SAFETY: a chave tem as 32 posições pedidas mais o terminador.
    let n = unsafe { RmStartSession(&mut id, 0, chave.as_mut_ptr()) };
    if n != 0 {
        return erro("sessão", n);
    }
    let s = Sessao(id);
    let nome = larga(trava.as_os_str());
    let nomes = [nome.as_ptr()];
    // SAFETY: um nome de arquivo terminado em zero, vivo durante a chamada; o resto é vazio.
    let n = unsafe {
        RmRegisterResources(
            s.0,
            1,
            nomes.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        )
    };
    if n == ERROR_FILE_NOT_FOUND {
        return Ok(vec![]);
    }
    if n != 0 {
        return erro("registro", n);
    }
    let mut lista: Vec<RM_PROCESS_INFO> = Vec::new();
    for _ in 0..5 {
        // SAFETY: estrutura de dados puros; toda de zeros é válida.
        lista.resize(lista.len().max(4), unsafe { std::mem::zeroed() });
        let (mut precisa, mut tem, mut motivo) = (0u32, lista.len() as u32, 0u32);
        // SAFETY: `tem` é o tamanho real de `lista`.
        let n = unsafe { RmGetList(s.0, &mut precisa, &mut tem, lista.as_mut_ptr(), &mut motivo) };
        if n == ERROR_MORE_DATA {
            // SAFETY: idem.
            lista.resize(precisa as usize + 4, unsafe { std::mem::zeroed() });
            continue;
        }
        if n != 0 {
            return erro("lista", n);
        }
        return Ok(lista
            .iter()
            .take(tem as usize)
            .map(|p| Dono {
                pid: p.Process.dwProcessId,
                nasceu: hora(&p.Process.ProcessStartTime),
            })
            .collect());
    }
    erro("lista", ERROR_MORE_DATA)
}

/// Um processo preso por um identificador aberto: enquanto aberto, o PID não é reaproveitado.
pub struct Alvo(HANDLE);

impl Drop for Alvo {
    fn drop(&mut self) {
        // SAFETY: identificador aberto por este objeto, fechado uma vez só.
        unsafe { CloseHandle(self.0) };
    }
}

impl Alvo {
    pub fn abrir(d: &Dono) -> Result<Self, String> {
        // SAFETY: só números; o retorno é um identificador novo ou nulo.
        let h = unsafe {
            OpenProcess(
                PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                d.pid,
            )
        };
        if h.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let alvo = Self(h);
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut a, mut b, mut c, mut e) = (zero, zero, zero, zero);
        // SAFETY: identificador válido e quatro saídas do tamanho certo.
        if unsafe { GetProcessTimes(alvo.0, &mut a, &mut b, &mut c, &mut e) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if hora(&a) != d.nasceu {
            return Err("o processo já é outro".into());
        }
        Ok(alvo)
    }

    pub fn exe(&self) -> Option<PathBuf> {
        let mut b = vec![0u16; 32_768];
        let mut n = b.len() as u32;
        // SAFETY: `n` é o tamanho real de `b`.
        if unsafe { QueryFullProcessImageNameW(self.0, 0, b.as_mut_ptr(), &mut n) } == 0 {
            return None;
        }
        Some(std::ffi::OsString::from_wide(b.get(..n as usize)?).into())
    }

    /// O RenanClip não tem comando de sair; o banco dele aguenta ser encerrado (SQLite com diário).
    pub fn encerrar(&self, _forcar: bool) -> Result<(), String> {
        // SAFETY: identificador válido, aberto com permissão de encerrar.
        if unsafe { TerminateProcess(self.0, 0) } != 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        // Negado com o processo já terminado (identificador sinalizado): ele já saiu, deu certo.
        // SAFETY: identificador válido, aberto com SYNCHRONIZE; espera zero, só consulta.
        if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32)
            && unsafe { WaitForSingleObject(self.0, 0) } == WAIT_OBJECT_0
        {
            return Ok(());
        }
        Err(e.to_string())
    }
}

/// O valor `RenanClip` em `HKCU\...\Run`, com o tipo e os bytes como estão.
#[derive(Clone, Debug, PartialEq)]
pub struct Inicio {
    pub tipo: u32,
    pub dados: Vec<u8>,
}

struct Chave(HKEY);

impl Drop for Chave {
    fn drop(&mut self) {
        // SAFETY: chave aberta por este objeto, fechada uma vez só.
        unsafe { RegCloseKey(self.0) };
    }
}

fn chave(acesso: REG_SAM_FLAGS) -> Result<Option<Chave>, String> {
    let caminho = larga(r"Software\Microsoft\Windows\CurrentVersion\Run".as_ref());
    let mut k: HKEY = std::ptr::null_mut();
    // SAFETY: texto terminado em zero e uma saída.
    match unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, caminho.as_ptr(), 0, acesso, &mut k) } {
        0 => Ok(Some(Chave(k))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        n => Err(format!("registro do Windows: erro {n}")),
    }
}

impl Inicio {
    fn nome() -> Vec<u16> {
        larga("RenanClip".as_ref())
    }
    pub fn ler() -> Result<Option<Self>, String> {
        let Some(k) = chave(KEY_QUERY_VALUE)? else {
            return Ok(None);
        };
        let mut dados = vec![0u8; 65_536];
        let (mut tipo, mut n) = (0u32, dados.len() as u32);
        // SAFETY: `n` é o tamanho real de `dados`.
        let r = unsafe {
            RegQueryValueExW(
                k.0,
                Self::nome().as_ptr(),
                std::ptr::null(),
                &mut tipo,
                dados.as_mut_ptr(),
                &mut n,
            )
        };
        match r {
            0 => {
                dados.truncate(n as usize);
                Ok(Some(Self { tipo, dados }))
            }
            ERROR_FILE_NOT_FOUND => Ok(None),
            n => Err(format!("registro do Windows: erro {n}")),
        }
    }
    pub fn gravar(&self) -> Result<(), String> {
        let k = chave(KEY_SET_VALUE)?.ok_or("a chave de início automático não existe")?;
        // SAFETY: o tamanho é o de `dados`.
        let r = unsafe {
            RegSetValueExW(
                k.0,
                Self::nome().as_ptr(),
                0,
                self.tipo,
                self.dados.as_ptr(),
                self.dados.len() as u32,
            )
        };
        if r == 0 {
            return Ok(());
        }
        Err(format!("registro do Windows: erro {r}"))
    }
    pub fn remover() -> Result<(), String> {
        let k = chave(KEY_SET_VALUE)?.ok_or("a chave de início automático não existe")?;
        // SAFETY: nome terminado em zero, vivo durante a chamada.
        let r = unsafe { RegDeleteValueW(k.0, Self::nome().as_ptr()) };
        if r == 0 {
            return Ok(());
        }
        Err(format!("registro do Windows: erro {r}"))
    }
}

/// Prende a trava como o RenanClip faz.
#[cfg(test)]
pub fn prender(p: &Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .share_mode(0)
        .open(p)
        .unwrap()
}
