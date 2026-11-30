//! Gaveta da borda da tela (protótipo, só Linux X11).
//!
//! Enquanto qualquer programa arrasta algo, uma faixa fina aparece na borda direita do monitor
//! onde o arraste começou. Ao chegar nela a faixa vira a gaveta com os aparelhos pareados; soltar
//! num cartão envia na hora pelo mesmo `Engine::send` do resto do app.
//!
//! Detecção: pelo protocolo XDND, quem inicia um arraste vira dono da seleção `XdndSelection`.
//! O XFixes avisa a cada troca de dono, sem varrer nada enquanto ninguém arrasta. O fim do
//! arraste é o botão do mouse solto (`XQueryPointer`, a cada 50 ms, só durante o arraste).
//!
//! A janela é criada escondida quando o app abre e fica carregada: o arraste só a mostra, sem
//! esperar a página carregar. O custo é um processo do WebKit a mais com o app parado (veja
//! docs/borda-da-tela.md, seção 7).

use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{
    AppHandle, DragDropEvent, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

pub const LABEL: &str = "edge";
/// Larguras em pixels lógicos.
const STRIP_W: f64 = 6.0;
const DRAWER_W: f64 = 320.0;

/// Retângulo do monitor (pixels físicos) onde o arraste começou.
#[derive(Clone, Copy)]
struct Area {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    scale: f64,
}

static AREA: Mutex<Option<Area>> = Mutex::new(None);
static DRAGGING: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicBool = AtomicBool::new(false);
/// A página da janela já carregou (pediu `edge_state`).
static READY: AtomicBool = AtomicBool::new(false);
/// O que está sendo arrastado (do último "entrou").
static PATHS: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());

/// Liga a detecção. Em Wayland, Windows e macOS não faz nada (veja docs/borda-da-tela.md).
pub fn spawn(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    if x11::spawn(app.clone()) {
        preload(app);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// Cria a janela escondida já com a página carregando, para o primeiro arraste não esperar.
#[cfg(target_os = "linux")]
fn preload(app: &AppHandle) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(m) = h.primary_monitor().ok().flatten() else {
            return;
        };
        let a = Area {
            x: m.position().x,
            y: m.position().y,
            w: m.size().width,
            h: m.size().height,
            scale: m.scale_factor(),
        };
        *AREA.lock().unwrap() = Some(a);
        build(&h, a);
    });
}

fn area_at(app: &AppHandle, x: f64, y: f64) -> Option<Area> {
    let mons = app.available_monitors().ok()?;
    let to_area = |m: &tauri::Monitor| Area {
        x: m.position().x,
        y: m.position().y,
        w: m.size().width,
        h: m.size().height,
        scale: m.scale_factor(),
    };
    let hit = mons.iter().map(to_area).find(|a| {
        x >= a.x as f64
            && x < (a.x + a.w as i32) as f64
            && y >= a.y as f64
            && y < (a.y + a.h as i32) as f64
    });
    hit.or_else(|| app.primary_monitor().ok().flatten().map(|m| to_area(&m)))
}

/// Posição x da janela: a janela tem sempre a largura da gaveta. Recolhida, só `STRIP_W` fica
/// dentro do monitor e o resto passa da borda. Redimensionar durante o arraste não serve: o GTK
/// não entrega o arraste a uma janela de poucos pixels criada depois que ele começou, e o WebView
/// demora a repintar no tamanho novo.
fn left(a: &Area, open: bool) -> i32 {
    let visible = if open { DRAWER_W } else { STRIP_W };
    a.x + a.w as i32 - (visible * a.scale).round() as i32
}

fn place(w: &WebviewWindow, open: bool) {
    let Some(a) = *AREA.lock().unwrap() else {
        return;
    };
    let _ = w.set_position(PhysicalPosition::new(left(&a, open), a.y));
}

fn drag_started(app: &AppHandle, x: f64, y: f64) {
    DRAGGING.store(true, Ordering::Relaxed);
    let Some(area) = area_at(app, x, y) else {
        return;
    };
    let h = app.clone();
    // A janela é criada e mexida na thread principal (GTK).
    let _ = app.run_on_main_thread(move || {
        let _ = h.emit_to(LABEL, "edge", json!({"type":"drag","active":true}));
        let w = match h.get_webview_window(LABEL) {
            // À mostra (envio anterior ainda na tela): segue onde está.
            Some(w) if w.is_visible().unwrap_or(false) => return,
            Some(w) => w,
            // A pré-carga falhou ou ainda não rodou: cria agora.
            None => match build(&h, area) {
                Some(w) => w,
                None => return,
            },
        };
        // Escondida: vai para o monitor onde o arraste começou, recolhida na faixa.
        *AREA.lock().unwrap() = Some(area);
        OPEN.store(false, Ordering::Relaxed);
        let _ = w.set_size(PhysicalSize::new(
            (DRAWER_W * area.scale).round() as u32,
            area.h,
        ));
        place(&w, false);
        let _ = w.show();
        // Reposiciona depois de mapeada: quem iniciou o arraste guarda a geometria das janelas e
        // só a atualiza com um ConfigureNotify posterior ao mapeamento.
        let h = h.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let h2 = h.clone();
            let _ = h.run_on_main_thread(move || {
                if let Some(w) = h2.get_webview_window(LABEL) {
                    place(&w, OPEN.load(Ordering::Relaxed));
                }
            });
        });
    });
}

fn drag_ended(app: &AppHandle) {
    DRAGGING.store(false, Ordering::Relaxed);
    let _ = app.emit_to(LABEL, "edge", json!({"type":"drag","active":false}));
    // Página ainda carregando (logo depois de abrir o app) não recebe o aviso nem pode ter um
    // envio: esconde daqui, senão a faixa ficaria na tela até ela terminar de carregar.
    if !READY.load(Ordering::Relaxed) {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || edge_close(h));
    }
}

/// Cria a janela escondida, na posição recolhida do monitor `a`.
fn build(app: &AppHandle, a: Area) -> Option<WebviewWindow> {
    READY.store(false, Ordering::Relaxed);
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("edge.html".into()))
        .title("RenanDrop: enviar para")
        .decorations(false)
        .resizable(false)
        .inner_size(DRAWER_W, a.h as f64 / a.scale)
        .position(left(&a, false) as f64 / a.scale, a.y as f64 / a.scale)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .shadow(false)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build();
    let w = match built {
        Ok(w) => w,
        Err(e) => {
            log::warn!("gaveta da borda: {e}");
            return None;
        }
    };
    // Como "dock" o gerenciador de janelas não puxa a janela de volta para dentro da tela nem
    // lhe dá foco, e ela fica na camada acima das janelas comuns.
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::GtkWindowExt;
        if let Ok(g) = w.gtk_window() {
            g.set_type_hint(gtk::gdk::WindowTypeHint::Dock);
        }
    }
    let h = app.clone();
    w.on_window_event(move |e| {
        let WindowEvent::DragDrop(d) = e else { return };
        let ev = match d {
            DragDropEvent::Enter { paths, position } => {
                // Abre daqui mesmo: a página pode ainda estar carregando e, sem abrir já, o cursor
                // sai da faixa de 6 px antes de ela reagir. Ela pega o estado em `edge_state`.
                OPEN.store(true, Ordering::Relaxed);
                *PATHS.lock().unwrap() = paths.clone();
                if let Some(w) = h.get_webview_window(LABEL) {
                    place(&w, true);
                }
                json!({"type":"enter","paths":paths,"x":position.x,"y":position.y})
            }
            DragDropEvent::Over { position } => {
                json!({"type":"over","x":position.x,"y":position.y})
            }
            DragDropEvent::Drop { paths, position } => {
                json!({"type":"drop","paths":paths,"x":position.x,"y":position.y})
            }
            DragDropEvent::Leave => json!({"type":"leave"}),
            _ => return,
        };
        let _ = h.emit_to(LABEL, "edge", ev);
    });
    Some(w)
}

/// A página pede para abrir (gaveta) ou recolher (faixa).
#[tauri::command]
pub fn edge_layout(app: AppHandle, open: bool) {
    OPEN.store(open, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window(LABEL) {
        place(&w, open);
    }
}

/// Esconde a janela (sem descarregar a página): arraste acabou e não há envio para mostrar.
#[tauri::command]
pub fn edge_close(app: AppHandle) {
    OPEN.store(false, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

/// Estado para a página que carregou depois de o arraste ter começado ou entrado nela.
#[tauri::command]
pub fn edge_state() -> serde_json::Value {
    READY.store(true, Ordering::Relaxed);
    json!({
        "dragging": DRAGGING.load(Ordering::Relaxed),
        "open": OPEN.load(Ordering::Relaxed),
        "paths": *PATHS.lock().unwrap(),
    })
}

#[cfg(target_os = "linux")]
mod x11 {
    use std::os::raw::{c_int, c_uint};
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Manager};
    use x11_dl::{xfixes, xlib};

    const SET_SELECTION_OWNER_NOTIFY_MASK: std::os::raw::c_ulong = 1;
    const BUTTONS: c_uint = xlib::Button1Mask | xlib::Button2Mask | xlib::Button3Mask;

    /// Liga o detector; `false` quando a sessão não é X11.
    pub fn spawn(app: AppHandle) -> bool {
        // GTK em Wayland nativo não deixa posicionar a janela nem enxerga arrastes de fora do XWayland.
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
            && std::env::var("GDK_BACKEND").map_or(true, |b| b != "x11");
        if wayland || std::env::var_os("DISPLAY").is_none() {
            log::info!("gaveta da borda: só em X11 neste protótipo");
            return false;
        }
        std::thread::Builder::new()
            .name("edge-x11".into())
            .spawn(move || {
                if let Err(e) = run(&app) {
                    log::warn!("gaveta da borda desligada: {e}");
                    // Sem detector a janela pré-carregada só gastaria memória.
                    let h = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Some(w) = h.get_webview_window(super::LABEL) {
                            let _ = w.destroy();
                        }
                    });
                }
            })
            .is_ok()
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
                        super::drag_started(app, x as f64, y as f64);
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
                    super::drag_ended(app);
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
