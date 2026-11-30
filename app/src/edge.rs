//! Gaveta da borda da tela (Linux X11 e Windows; no macOS e em Wayland não faz nada).
//!
//! Enquanto qualquer programa arrasta algo, uma faixa fina aparece na borda direita do monitor
//! onde o arraste começou. Ao chegar nela a faixa vira a gaveta com os aparelhos pareados; soltar
//! num cartão envia na hora pelo mesmo `Engine::send` do resto do app.
//!
//! Detecção: pelo protocolo XDND, quem inicia um arraste vira dono da seleção `XdndSelection`.
//! O XFixes avisa a cada troca de dono, sem varrer nada enquanto ninguém arrasta. O fim do
//! arraste é o botão do mouse solto (`XQueryPointer`, a cada 50 ms, só durante o arraste).
//!
//! A gaveta é uma janela GTK nativa (`edge/ui.rs`), no mesmo processo e sem WebView: abre na hora
//! e custa poucos MB, contra ~100 MB de uma página pré-carregada (docs/borda-da-tela.md, seção 7).
//!
//! No Windows (`edge/win.rs`) a detecção é um gancho de mouse de baixo nível (só botão e posição) e
//! a gaveta é uma janela Win32 em camadas desenhada com Direct2D. Textos, cores e o estado dos
//! envios ficam em `edge/common.rs`, os mesmos nas duas.

use renandrop_core::engine::Event;
use tauri::AppHandle;

#[cfg(any(target_os = "linux", windows))]
mod common;
#[cfg(target_os = "linux")]
mod ui;
#[cfg(windows)]
mod win;

/// Liga a detecção. Em Wayland e macOS não faz nada (veja docs/borda-da-tela.md).
pub fn spawn(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    x11::spawn(app.clone());
    #[cfg(windows)]
    win::spawn(app.clone());
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = app;
}

/// Avisos do motor que mudam a gaveta (chamado de qualquer thread).
pub fn on_event(app: &AppHandle, ev: &Event) {
    #[cfg(target_os = "linux")]
    {
        let _ = match ev {
            Event::Transfer(t) if t.dir == "send" => {
                let t = t.clone();
                app.run_on_main_thread(move || ui::transfer(t))
            }
            Event::Peers | Event::Settings => app.run_on_main_thread(ui::refresh),
            _ => Ok(()),
        };
    }
    #[cfg(windows)]
    {
        let _ = app;
        win::on_event(ev);
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = (app, ev);
}

#[cfg(target_os = "linux")]
mod x11 {
    use std::os::raw::{c_int, c_uint};
    use std::time::{Duration, Instant};
    use tauri::AppHandle;
    use x11_dl::{xfixes, xlib};

    const SET_SELECTION_OWNER_NOTIFY_MASK: std::os::raw::c_ulong = 1;
    const BUTTONS: c_uint = xlib::Button1Mask | xlib::Button2Mask | xlib::Button3Mask;

    /// Liga o detector, só em sessão X11.
    pub fn spawn(app: AppHandle) {
        // GTK em Wayland nativo não deixa posicionar a janela nem enxerga arrastes de fora do XWayland.
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
            && std::env::var("GDK_BACKEND").map_or(true, |b| b != "x11");
        if wayland || std::env::var_os("DISPLAY").is_none() {
            log::info!("gaveta da borda: só em X11 neste protótipo");
            return;
        }
        let _ = std::thread::Builder::new()
            .name("edge-x11".into())
            .spawn(move || {
                if let Err(e) = run(&app) {
                    log::warn!("gaveta da borda desligada: {e}");
                }
            });
    }

    /// A gaveta é GTK: tudo nela roda na thread principal.
    fn on_start(app: &AppHandle, x: i32, y: i32) {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || super::ui::drag_started(&h, x, y));
    }

    fn on_end(app: &AppHandle) {
        let _ = app.run_on_main_thread(super::ui::drag_ended);
    }

    fn run(app: &AppHandle) -> Result<(), String> {
        let xl = xlib::Xlib::open().map_err(|e| e.to_string())?;
        let xf = xfixes::Xlib::open().map_err(|e| e.to_string())?;
        // SAFETY: conexão própria desta thread, usada só aqui; ponteiros válidos durante o loop.
        unsafe {
            let dpy = (xl.XOpenDisplay)(std::ptr::null());
            if dpy.is_null() {
                return Err("não abri o DISPLAY".into());
            }
            let root = (xl.XDefaultRootWindow)(dpy);
            let (mut base, mut err_base) = (0, 0);
            if (xf.XFixesQueryExtension)(dpy, &mut base, &mut err_base) == 0 {
                (xl.XCloseDisplay)(dpy);
                return Err("servidor X sem XFixes".into());
            }
            let (mut major, minor) = (5, 0);
            (xf.XFixesQueryVersion)(dpy, &mut major, &minor);
            let atom = (xl.XInternAtom)(dpy, c"XdndSelection".as_ptr(), xlib::False);
            (xf.XFixesSelectSelectionInput)(dpy, root, atom, SET_SELECTION_OWNER_NOTIFY_MASK);
            (xl.XFlush)(dpy);

            let mut ev: xlib::XEvent = std::mem::zeroed();
            loop {
                (xl.XNextEvent)(dpy, &mut ev);
                // XFixesSelectionNotify = base + 0.
                if ev.get_type() != base {
                    continue;
                }
                let n = &*(&ev as *const xlib::XEvent as *const xfixes::XFixesSelectionNotifyEvent);
                if n.owner == 0 {
                    continue;
                }
                let t0 = Instant::now();
                let mut started = false;
                loop {
                    let (pressed, x, y) = pointer(&xl, dpy, root);
                    if pressed && !started {
                        started = true;
                        on_start(app, x, y);
                    }
                    // Sem botão apertado logo de cara: dono trocado por outro motivo, ignora.
                    if !pressed && (started || t0.elapsed() > Duration::from_millis(300)) {
                        break;
                    }
                    while (xl.XPending)(dpy) > 0 {
                        (xl.XNextEvent)(dpy, &mut ev);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                if started {
                    on_end(app);
                }
            }
        }
    }

    unsafe fn pointer(
        xl: &xlib::Xlib,
        dpy: *mut xlib::Display,
        root: xlib::Window,
    ) -> (bool, c_int, c_int) {
        let (mut r, mut c) = (0, 0);
        let (mut rx, mut ry, mut wx, mut wy) = (0, 0, 0, 0);
        let mut mask: c_uint = 0;
        (xl.XQueryPointer)(
            dpy, root, &mut r, &mut c, &mut rx, &mut ry, &mut wx, &mut wy, &mut mask,
        );
        (mask & BUTTONS != 0, rx, ry)
    }
}
