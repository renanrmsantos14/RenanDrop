//! Windows: o aviso do sistema (`WM_CLIPBOARDUPDATE`) acorda o observador; uma leitura periódica
//! do número de sequência fica de reserva. Eco: o intervalo de números de sequência gerado pela
//! própria aplicação é ignorado.

use super::board::Kind;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW,
    GetWindowThreadProcessId, IsWindow, RegisterClassW, SetForegroundWindow, HWND_MESSAGE, MSG,
    WM_CLIPBOARDUPDATE, WNDCLASSW,
};

const CF_HDROP: u32 = 15;
const CF_DIB: u32 = 8;

/// Números de sequência feitos pelo app: `(antes, depois]`. `OWN_SET` diz se o par vale.
static OWN_LO: AtomicU32 = AtomicU32::new(0);
static OWN_HI: AtomicU32 = AtomicU32::new(0);
static OWN_SET: AtomicBool = AtomicBool::new(false);
static APPLYING: AtomicBool = AtomicBool::new(false);

fn seq() -> u32 {
    // SAFETY: chamada sem argumentos, sem efeito colateral.
    unsafe { GetClipboardSequenceNumber() }
}

/// Guarda aberta durante uma aplicação feita por este app; ao fechar, anota o intervalo.
pub struct OwnChange(u32);

impl OwnChange {
    pub fn begin() -> Self {
        OWN_SET.store(false, SeqCst);
        APPLYING.store(true, SeqCst);
        OwnChange(seq())
    }
}

impl Drop for OwnChange {
    fn drop(&mut self) {
        OWN_LO.store(self.0, SeqCst);
        OWN_HI.store(seq(), SeqCst);
        OWN_SET.store(true, SeqCst);
        APPLYING.store(false, SeqCst);
    }
}

fn is_own(n: u32) -> bool {
    if !OWN_SET.load(SeqCst) {
        return false;
    }
    let lo = OWN_LO.load(SeqCst);
    let d = n.wrapping_sub(lo);
    d != 0 && d <= OWN_HI.load(SeqCst).wrapping_sub(lo)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn owner_exe() -> Option<String> {
    // SAFETY: APIs de leitura do Windows; os handles abertos aqui são fechados aqui.
    unsafe {
        let hwnd: HWND = GetClipboardOwner();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok.then(|| {
            String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
                .rsplit('\\')
                .next()
                .unwrap_or("")
                .to_string()
        })
    }
}

/// Formatos que gerenciadores de senha usam para pedir que a cópia não seja guardada: o
/// `ExcludeClipboardContentFromMonitorProcessing` basta por existir; `CanIncludeInClipboardHistory`
/// e `CanUploadToCloudClipboard` valem quando trazem o DWORD 0.
fn sensitive() -> bool {
    // SAFETY: o nome é uma string UTF-16 terminada em zero que vive até o fim da chamada.
    let exclui = unsafe {
        let f =
            RegisterClipboardFormatW(wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr());
        f != 0 && IsClipboardFormatAvailable(f) != 0
    };
    exclui || dword_zero("CanIncludeInClipboardHistory") || dword_zero("CanUploadToCloudClipboard")
}

/// O formato existe e o seu conteúdo é um DWORD 0. Existe mas não deu para ler: conta como 0, para
/// não guardar o que talvez fosse uma senha.
fn dword_zero(name: &str) -> bool {
    // SAFETY: o handle de `GetClipboardData` pertence à área de transferência e só é usado com ela
    // aberta; `GlobalLock`/`GlobalUnlock` pareiam e o tamanho é conferido antes de ler.
    unsafe {
        let f = RegisterClipboardFormatW(wide(name).as_ptr());
        if f == 0 || IsClipboardFormatAvailable(f) == 0 {
            return false;
        }
        let mut aberta = false;
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                aberta = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !aberta {
            return true;
        }
        let mut zero = true;
        let h = GetClipboardData(f);
        if !h.is_null() {
            let p = GlobalLock(h) as *const u8;
            if !p.is_null() {
                zero = GlobalSize(h) < 4 || std::ptr::read_unaligned(p as *const u32) == 0;
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        zero
    }
}

fn has_bitmap() -> bool {
    // SAFETY: consulta simples.
    unsafe { IsClipboardFormatAvailable(CF_DIB) != 0 }
}
fn has_files() -> bool {
    // SAFETY: consulta simples.
    unsafe { IsClipboardFormatAvailable(CF_HDROP) != 0 }
}

/// Com o aviso do Windows a conferência periódica é só uma rede de segurança; sem ele, volta a 350 ms.
const SAFETY_POLL: Duration = Duration::from_millis(1000);
const FALLBACK_POLL: Duration = Duration::from_millis(350);
/// Pausa curta para o app que copiou terminar de pôr todos os formatos.
const SETTLE: Duration = Duration::from_millis(25);

thread_local! {
    static NOTIFY: RefCell<Option<Sender<()>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn listener_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        NOTIFY.with(|n| {
            if let Some(tx) = &*n.borrow() {
                let _ = tx.send(());
            }
        });
        return 0;
    }
    DefWindowProcW(h, msg, w, l)
}

/// Janela só de mensagens que recebe WM_CLIPBOARDUPDATE na hora da cópia. Se falhar, `tx` cai e o
/// observador volta à leitura periódica.
fn listen(tx: Sender<()>) {
    let _ = std::thread::Builder::new()
        .name("clip-listen".into())
        .spawn(move || {
            // SAFETY: laço de mensagens padrão do Win32 numa thread própria; todos os ponteiros
            // passados vivem durante as chamadas.
            unsafe {
                NOTIFY.with(|n| *n.borrow_mut() = Some(tx));
                let class = wide("RenanDropClipboardListener");
                let inst = GetModuleHandleW(std::ptr::null());
                let mut wc: WNDCLASSW = std::mem::zeroed();
                wc.lpfnWndProc = Some(listener_proc);
                wc.hInstance = inst;
                wc.lpszClassName = class.as_ptr();
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    inst,
                    std::ptr::null(),
                );
                if hwnd.is_null() || AddClipboardFormatListener(hwnd) == 0 {
                    NOTIFY.with(|n| *n.borrow_mut() = None);
                    return;
                }
                let mut m: MSG = std::mem::zeroed();
                while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&m);
                }
                NOTIFY.with(|n| *n.borrow_mut() = None);
            }
        });
}

/// `handler(tipo, app de origem, sensível, ainda_vale)` é chamado a cada cópia feita por outro
/// programa. `ainda_vale()` diz se a área de transferência continua a mesma da notificação: o
/// handler a confere antes e depois de ler, e descarta o que leu se mudou.
pub fn watch(handler: impl Fn(Kind, Option<String>, bool, &dyn Fn() -> bool) + Send + 'static) {
    let (tx, rx) = channel::<()>();
    listen(tx);
    let _ = std::thread::Builder::new()
        .name("clip-watch".into())
        .spawn(move || {
            let mut last = seq();
            let mut wait = SAFETY_POLL;
            loop {
                if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(wait) {
                    wait = FALLBACK_POLL; // sem aviso do Windows: só a leitura periódica
                    std::thread::sleep(wait);
                }
                let now = seq();
                if now == last {
                    continue;
                }
                std::thread::sleep(SETTLE);
                while rx.try_recv().is_ok() {} // avisos da mesma cópia (vários formatos) contam uma vez
                                               // uma aplicação do app em andamento: espera terminar para saber o intervalo dela
                let t0 = Instant::now();
                while APPLYING.load(SeqCst) && t0.elapsed() < Duration::from_secs(3) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                last = seq();
                if is_own(last) {
                    continue; // fomos nós que aplicamos
                }
                let kind = if has_files() {
                    Kind::Files
                } else if has_bitmap() {
                    Kind::Image
                } else {
                    Kind::Text
                };
                // Uma cópia que chegar durante a leitura fica com `seq() != last`: o laço a
                // reprocessa na volta, e o aviso dela já está na fila.
                let ainda_vale = move || seq() == last;
                handler(kind, owner_exe(), sensitive(), &ainda_vale);
            }
        });
}

/// Janela com foco agora, para devolver o foco a ela depois do seletor.
pub fn foreground() -> usize {
    // SAFETY: consulta simples.
    unsafe { GetForegroundWindow() as usize }
}

pub fn refocus(w: usize) {
    if w == 0 {
        return;
    }
    // SAFETY: o handle pode estar velho; `IsWindow` confere antes de usar.
    unsafe {
        let h = w as HWND;
        if IsWindow(h) != 0 {
            SetForegroundWindow(h);
        }
    }
}

pub fn paste() {
    // SAFETY: a sequência de 4 eventos vive durante a chamada.
    unsafe {
        let key = |vk: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let seq = [
            key(VK_CONTROL, false),
            key(0x56, false),
            key(0x56, true),
            key(VK_CONTROL, true),
        ];
        SendInput(
            seq.len() as u32,
            seq.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}
