//! A gaveta no Windows: faixa em camadas na borda e painel flutuante com o acrílico do sistema,
//! desenhado com Direct2D e DirectWrite.
//!
//! Três origens de aviso: o gancho de mouse (`WH_MOUSE_LL`, thread própria, só botão e posição)
//! avisa quando um arraste chega à borda; o `IDropTarget` (OLE) recebe entrada, movimento e
//! soltura nas duas janelas; o motor manda o progresso de qualquer thread. Tudo vira `Msg` no canal
//! da thread das janelas, a única que mexe no estado.
//!
//! A faixa é `WS_EX_LAYERED`: um DIB de uma cor só, pulsando pela opacidade de `UpdateLayeredWindow`.
//! O painel é uma janela comum, porque o acrílico do DWM (`DWMSBT_TRANSIENTWINDOW`) não combina com
//! janela em camadas; fica na área de trabalho do monitor, sem cobrir a barra de tarefas, e abre
//! deslizando da borda. Sem acrílico (Windows 10, DWM recusou) o fundo é sólido. As duas janelas e o
//! alvo de desenho nascem escondidos na inicialização e já desenham uma vez, para o gatilho só mostrar.
//!
//! `GetData` de outro processo bombeia mensagens enquanto espera, então os arquivos são lidos antes
//! de pegar o estado: uma mensagem nossa no meio pegaria o estado de novo e derrubaria o app.

use super::common::{self, CardView, Jobs, Mark, Palette, DRAWER_W, STRIP_W};
use renandrop_core::engine::Event;
use renandrop_core::{PeerView, TransferView};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::AppHandle;
use windows::core::{implement, w, Ref, BOOL, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, D2DERR_RECREATE_TARGET, E_OUTOFMEMORY, HWND, LPARAM, LRESULT, POINT, POINTL, RECT,
    SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget,
    ID2D1StrokeStyle, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_IMMEDIATELY,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_FAR,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteObject, GetMonitorInfoW, MonitorFromPoint,
    SelectObject, ValidateRect, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, CF_HDROP,
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Shell::{DragQueryFileW, SHCreateMemStream, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
    GetSystemMetrics, KillTimer, LoadCursorW, PostMessageW, RegisterClassW, SendMessageW, SetTimer,
    SetWindowPos, SetWindowsHookExW, ShowWindow, UpdateLayeredWindow, HC_ACTION, IDC_ARROW, MSG,
    MSLLHOOKSTRUCT, SM_CXDRAG, SM_CYDRAG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WH_MOUSE_LL, WINDOW_EX_STYLE, WM_APP, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCACTIVATE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Distância da borda direita (pixels físicos) em que um arraste mostra a faixa.
const EDGE_PX: i32 = 40;
/// Há mensagens no canal.
const WM_EDGE: u32 = WM_APP + 1;
const LEAVE: usize = 1;
const CLOSE: usize = 2;
const PULSE: usize = 3;
const SLIDE: usize = 4;
/// Distância do painel às bordas da área de trabalho, em pixels lógicos.
const MARGIN: f32 = 12.0;
const SLIDE_MS: f32 = 120.0;
/// Altura do cabeçalho em pixels lógicos (16 + 39 de conteúdo + 12).
const HEAD_H: f32 = 67.0;
/// Botão fechar, em pixels lógicos do painel.
const CLOSE_BTN: D2D_RECT_F = D2D_RECT_F {
    left: 276.0,
    top: 21.0,
    right: 308.0,
    bottom: 49.0,
};
/// Glifos de Segoe Fluent Icons (os mesmos códigos em Segoe MDL2 Assets).
const ICON_CLOSE: &str = "\u{E8BB}";
const ICON_PHONE: &str = "\u{E8EA}";
const ICON_PC: &str = "\u{E977}";

enum Msg {
    /// Arraste com o botão pressionado chegou perto da borda (pixels físicos da tela), e quando.
    Strip(i32, i32, Instant),
    /// Botão solto depois de mostrar a faixa.
    Released,
    Transfer(TransferView),
    Refresh,
    Sent(PeerView, Result<Vec<String>, String>),
}

struct Sink {
    tx: Sender<Msg>,
    hwnd: isize,
}

static SINK: OnceLock<Sink> = OnceLock::new();

/// Entrega à thread da janela; chamado de qualquer thread.
fn post(m: Msg) {
    let Some(s) = SINK.get() else {
        return; // a janela ainda não existe (ou `--no-edge`)
    };
    let _ = s.tx.send(m);
    // SAFETY: a janela vive até o fim do processo; PostMessage aceita qualquer thread.
    unsafe {
        let _ = PostMessageW(Some(HWND(s.hwnd as _)), WM_EDGE, WPARAM(0), LPARAM(0));
    }
}

pub fn spawn(app: AppHandle) {
    let _ = std::thread::Builder::new()
        .name("edge-win".into())
        .spawn(move || {
            if let Err(e) = run(app) {
                log::warn!("gaveta da borda desligada: {e}");
            }
        });
}

pub fn on_event(ev: &Event) {
    match ev {
        Event::Transfer(t) if t.dir == "send" => post(Msg::Transfer(t.clone())),
        Event::Peers | Event::Settings => post(Msg::Refresh),
        _ => {}
    }
}

thread_local! {
    static D: RefCell<Option<Drawer>> = const { RefCell::new(None) };
}

/// Uma mensagem que chegue enquanto o estado está em uso (reentrada) é ignorada.
fn with<R>(f: impl FnOnce(&mut Drawer) -> R) -> Option<R> {
    D.with(|d| d.try_borrow_mut().ok()?.as_mut().map(f))
}

fn run(app: AppHandle) -> windows::core::Result<()> {
    // SAFETY: tudo nesta thread; as janelas e o alvo OLE vivem até o fim do processo.
    unsafe {
        // Pixels reais de cada monitor, os mesmos do gancho e do OLE.
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        let inst = GetModuleHandleW(None)?;
        let class = w!("RenanDropEdge");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            // Sem cursor na classe, o ponteiro sobre o painel ficaria com o formato anterior.
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        });
        let make = |ex: WINDOW_EX_STYLE, title: PCWSTR| {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | ex,
                class,
                title,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(inst.into()),
                None,
            )
        };
        let strip = make(WS_EX_LAYERED, w!("RenanDrop: borda"))?;
        let panel = make(WINDOW_EX_STYLE(0), w!("RenanDrop: enviar para"))?;
        let acrylic = backdrop(panel);
        let (tx, rx) = channel();
        let mut dr = Drawer::new(app, strip, panel, acrylic, Gfx::new(panel)?, rx);
        dr.prewarm();
        D.with(|d| *d.borrow_mut() = Some(dr));
        let target: IDropTarget = Target.into();
        RegisterDragDrop(strip, &target)?;
        RegisterDragDrop(panel, &target)?;
        let _ = SINK.set(Sink {
            tx,
            hwnd: strip.0 as isize,
        });
        let _ = std::thread::Builder::new()
            .name("edge-hook".into())
            .spawn(hook);
        log::info!("gaveta da borda: pronta (Windows)");
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_EDGE => {
            with(|d| d.drain());
        }
        WM_TIMER => {
            with(|d| d.timer(wp.0));
        }
        WM_LBUTTONUP => {
            let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
            with(|d| d.click(x, y));
        }
        WM_PAINT => {
            with(|d| d.render());
            // SAFETY: janela desta thread.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
        }
        // O DWM só mostra o acrílico em janela ativa, e a gaveta nunca é ativada (não rouba o foco).
        // SAFETY: repassa a mensagem dizendo "ativa".
        WM_NCACTIVATE => return unsafe { DefWindowProcW(hwnd, msg, WPARAM(1), lp) },
        // SAFETY: repassa a mensagem recebida tal como veio.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

/// Acrílico, cantos arredondados e sombra do sistema no painel. Antes do Windows 11 22H2 o DWM
/// recusa o fundo e o painel fica sólido.
fn backdrop(hwnd: HWND) -> bool {
    // SAFETY: atributos de uma janela nossa, com valores locais de 4 bytes.
    let r = unsafe {
        let _ = dwm_set(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
        dwm_set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW.0).and_then(|_| {
            let all = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            DwmExtendFrameIntoClientArea(hwnd, &all)
        })
    };
    match &r {
        Ok(()) => log::info!("gaveta da borda: fundo acrílico do sistema"),
        Err(e) => log::info!("gaveta da borda: fundo sólido (DWM recusou o acrílico: {e})"),
    }
    r.is_ok()
}

unsafe fn dwm_set(hwnd: HWND, a: DWMWINDOWATTRIBUTE, v: i32) -> windows::core::Result<()> {
    // SAFETY: quem chama garante a janela; `v` vive durante a chamada.
    unsafe { DwmSetWindowAttribute(hwnd, a, &v as *const i32 as _, 4) }
}

/* ---------- gancho de mouse (thread própria) ---------- */

#[derive(Clone, Copy, Default)]
struct Press {
    /// Onde o botão esquerdo desceu.
    down: Option<(i32, i32)>,
    /// Já passou do deslocamento mínimo de um arraste do sistema.
    moved: bool,
    shown: bool,
}

thread_local! {
    static PRESS: Cell<Press> = Cell::new(Press::default());
}

fn hook() {
    // SAFETY: o gancho fica instalado até o fim do processo.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let inst = GetModuleHandleW(None).ok();
        if let Err(e) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), inst.map(Into::into), 0) {
            log::warn!("gaveta da borda: gancho de mouse recusado: {e}");
            return;
        }
        // O Windows só chama o gancho enquanto esta thread tira mensagens da fila.
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
    }
}

unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: com HC_ACTION, `lp` aponta para um MSLLHOOKSTRUCT válido durante a chamada.
        let pt = unsafe { (*(lp.0 as *const MSLLHOOKSTRUCT)).pt };
        on_mouse(wp.0 as u32, pt);
    }
    // SAFETY: repassa a chamada recebida tal como veio.
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// Precisa voltar rápido: o Windows derruba ganchos lentos.
fn on_mouse(msg: u32, pt: POINT) {
    let mut p = PRESS.get();
    match msg {
        WM_LBUTTONDOWN => {
            // Um soltar perdido (Ctrl+Alt+Del, UAC, Win+L) deixaria a faixa presa.
            if p.shown {
                post(Msg::Released);
            }
            p = Press {
                down: Some((pt.x, pt.y)),
                ..Press::default()
            }
        }
        WM_LBUTTONUP => {
            if p.shown {
                post(Msg::Released);
            }
            p = Press::default();
        }
        WM_MOUSEMOVE => {
            if let Some((x0, y0)) = p.down {
                // SAFETY: GetSystemMetrics só lê.
                let (cx, cy) =
                    unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
                p.moved |= (pt.x - x0).abs() > cx || (pt.y - y0).abs() > cy;
                if p.moved && !p.shown && at_edge(pt) {
                    p.shown = true;
                    post(Msg::Strip(pt.x, pt.y, Instant::now()));
                }
            }
        }
        _ => {}
    }
    PRESS.set(p);
}

/// Borda direita da área de trabalho virtual: na divisa entre monitores o pixel seguinte ainda é tela.
fn at_edge(pt: POINT) -> bool {
    let right = monitor(pt.x, pt.y).0.right;
    // SAFETY: só consulta.
    pt.x >= right - EDGE_PX
        && unsafe { MonitorFromPoint(POINT { x: right, y: pt.y }, MONITOR_DEFAULTTONULL) }
            .is_invalid()
}

/// Monitor sob o ponto, área de trabalho dele (sem a barra de tarefas) e escala (DPI / 96).
fn monitor(x: i32, y: i32) -> (RECT, RECT, f32) {
    // SAFETY: só consultas, com estruturas locais.
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(m, &mut mi);
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (mi.rcMonitor, mi.rcWork, dx as f32 / 96.0)
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/* ---------- soltar (OLE, na thread da janela) ---------- */

#[implement(IDropTarget)]
struct Target;

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let t0 = Instant::now();
        let paths = data.as_ref().map(files).unwrap_or_default();
        let e = with(|d| d.enter(paths, pt, t0)).unwrap_or(DROPEFFECT_NONE);
        // SAFETY: o OLE passa um ponteiro válido para a resposta.
        unsafe { *effect = e };
        Ok(())
    }

    fn DragOver(
        &self,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let e = with(|d| d.over(pt)).unwrap_or(DROPEFFECT_NONE);
        // SAFETY: o OLE passa um ponteiro válido para a resposta.
        unsafe { *effect = e };
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        with(|d| d.leave());
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let paths = data.as_ref().map(files).unwrap_or_default();
        let e = with(|d| d.dropped(paths, pt)).unwrap_or(DROPEFFECT_NONE);
        // SAFETY: o OLE passa um ponteiro válido para a resposta.
        unsafe { *effect = e };
        Ok(())
    }
}

/// Arquivos reais (`CF_HDROP`, o que o Explorer arrasta); vazio para texto, links e anexos.
fn files(data: &IDataObject) -> Vec<PathBuf> {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: o STGMEDIUM é nosso até o ReleaseStgMedium; o HGLOBAL de CF_HDROP é um HDROP.
    unsafe {
        let mut m = match data.GetData(&fmt) {
            Ok(m) => m,
            Err(e) => {
                log::info!("gaveta da borda: sem CF_HDROP no arraste ({e})");
                return Vec::new();
            }
        };
        let drop = HDROP(m.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let v = (0..n)
            .map(|i| {
                let len = DragQueryFileW(drop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(drop, i, Some(&mut buf));
                PathBuf::from(OsString::from_wide(&buf[..len]))
            })
            .collect();
        ReleaseStgMedium(&mut m);
        v
    }
}

/* ---------- estado (thread da janela) ---------- */

struct Drawer {
    app: AppHandle,
    strip: HWND,
    panel: HWND,
    rx: Receiver<Msg>,
    gfx: Gfx,
    bar: Bar,
    acrylic: bool,
    version: String,
    /// Monitor onde o arraste chegou à borda e a área de trabalho dele, em pixels físicos.
    mon: RECT,
    work: RECT,
    scale: f32,
    dark: bool,
    accent: u32,
    peers: Vec<PeerView>,
    /// Cartões do último desenho, em pixels lógicos do painel.
    cards: Vec<(String, D2D_RECT_F)>,
    visible: bool,
    open: bool,
    dragging: bool,
    /// Arraste do OLE dentro da janela: o gancho solta antes do `Drop`, que ainda pode demorar.
    inside: bool,
    paths: Vec<PathBuf>,
    hover: Option<String>,
    jobs: Jobs,
    /// Início do pulso da faixa.
    pulse: Instant,
    /// Início do deslizar e o x atual do painel na tela.
    slide: Instant,
    x: i32,
    /// `DragEnter` que pode abrir o painel, para medir o primeiro quadro.
    entered: Option<Instant>,
}

impl Drawer {
    fn new(
        app: AppHandle,
        strip: HWND,
        panel: HWND,
        acrylic: bool,
        gfx: Gfx,
        rx: Receiver<Msg>,
    ) -> Self {
        Drawer {
            app,
            strip,
            panel,
            rx,
            gfx,
            bar: Bar::default(),
            acrylic,
            version: common::version_text(),
            mon: RECT::default(),
            work: RECT::default(),
            scale: 1.0,
            dark: false,
            accent: 0,
            peers: Vec::new(),
            cards: Vec::new(),
            visible: false,
            open: false,
            dragging: false,
            inside: false,
            paths: Vec::new(),
            hover: None,
            jobs: Jobs::default(),
            pulse: Instant::now(),
            slide: Instant::now(),
            x: 0,
            entered: None,
        }
    }

    /// Desenha faixa e painel uma vez, escondidos, no monitor principal: DIB, alvo de desenho,
    /// fontes e logo prontos antes do primeiro arraste.
    fn prewarm(&mut self) {
        (self.mon, self.work, self.scale) = monitor(0, 0);
        self.reload();
        self.set_dark();
        self.open = true;
        let r = self.paint_strip().and_then(|_| self.paint_panel());
        self.open = false;
        if let Err(e) = r {
            log::warn!("gaveta da borda: pré-aquecimento falhou: {e}");
        }
    }

    fn drain(&mut self) {
        let msgs: Vec<Msg> = self.rx.try_iter().collect();
        for m in msgs {
            match m {
                Msg::Strip(x, y, t0) => self.drag_started(x, y, t0),
                Msg::Released => {
                    self.dragging = false;
                    self.timer_start(CLOSE, 500);
                }
                Msg::Transfer(t) => {
                    let state = t.state.clone();
                    if let Some(finished) = self.jobs.transfer(t) {
                        self.render();
                        if finished {
                            log::info!("gaveta da borda: envio terminou ({state})");
                            self.settle();
                        }
                    }
                }
                // Aparelhos ou tema mudaram: só redesenha se a gaveta estiver na tela.
                Msg::Refresh => {
                    if self.visible {
                        self.reload();
                    }
                }
                Msg::Sent(peer, r) => {
                    self.jobs.sent(peer, r);
                    self.render();
                    self.settle();
                }
            }
        }
    }

    fn drag_started(&mut self, x: i32, y: i32, t0: Instant) {
        self.dragging = true;
        // Sem isto, um arraste que não é de arquivos logo após um envio reenviaria os anteriores.
        self.paths.clear();
        self.cancel(CLOSE);
        self.reload(); // aparelhos e tema podem ter mudado desde o último arraste
        if self.visible {
            return; // envio anterior ainda na tela: segue onde está
        }
        (self.mon, self.work, self.scale) = monitor(x, y);
        self.open = false;
        self.visible = true;
        self.start_pulse();
        self.render();
        // SAFETY: janela desta thread.
        unsafe {
            let _ = ShowWindow(self.strip, SW_SHOWNOACTIVATE);
        }
        log::info!("edge-timing faixa_ms={:.2}", ms(t0));
        log::info!("gaveta da borda: faixa mostrada em ({x}, {y})");
    }

    fn set_open(&mut self, open: bool) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.cancel(PULSE);
            // O primeiro quadro já mostra um pedaço do painel, no mesmo tick do gatilho.
            self.slide = Instant::now() - Duration::from_millis(16);
            self.place();
            self.render();
            // SAFETY: janela desta thread.
            unsafe { SendMessageW(self.panel, WM_NCACTIVATE, Some(WPARAM(1)), None) };
            self.timer_start(SLIDE, 10);
            if let Some(t0) = self.entered.take() {
                log::info!("edge-timing gaveta_ms={:.2}", ms(t0));
            }
        } else {
            self.cancel(SLIDE);
            // SAFETY: janela desta thread.
            unsafe {
                let _ = ShowWindow(self.panel, SW_HIDE);
            }
            self.start_pulse();
            self.render();
        }
    }

    /// Largura, altura e margem do painel em pixels físicos.
    fn panel_size(&self) -> (i32, i32, i32) {
        let m = (MARGIN * self.scale).round() as i32;
        let h = self.work.bottom - self.work.top - 2 * m;
        ((DRAWER_W as f32 * self.scale).round() as i32, h, m)
    }

    /// Põe o painel onde o deslizar (ease-out, da borda do monitor até a margem) está agora,
    /// logo abaixo da faixa; devolve se chegou.
    fn place(&mut self) -> bool {
        let (w, h, m) = self.panel_size();
        let t = (self.slide.elapsed().as_secs_f32() * 1000.0 / SLIDE_MS).min(1.0);
        let k = 1.0 - (1.0 - t).powi(3);
        let (from, to) = (self.mon.right, self.work.right - m - w);
        self.x = from + ((to - from) as f32 * k).round() as i32;
        // SAFETY: janelas desta thread.
        unsafe {
            let _ = SetWindowPos(
                self.panel,
                Some(self.strip),
                self.x,
                self.work.top + m,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        t >= 1.0
    }

    /// Entrou um arraste. Sem arquivos reais a gaveta nem abre: não teria o que enviar.
    fn enter(&mut self, paths: Vec<PathBuf>, pt: &POINTL, t0: Instant) -> DROPEFFECT {
        log::info!("gaveta da borda: drag enter com {} arquivos", paths.len());
        self.inside = true;
        self.paths = paths;
        self.entered = Some(t0);
        let e = self.over(pt);
        self.entered = None;
        e
    }

    fn over(&mut self, pt: &POINTL) -> DROPEFFECT {
        if self.paths.is_empty() {
            return DROPEFFECT_NONE;
        }
        self.cancel(LEAVE);
        self.cancel(CLOSE);
        self.set_open(true);
        let id = self.target_at(pt);
        let e = if id.is_some() {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        self.set_hover(id);
        e
    }

    fn leave(&mut self) {
        self.inside = false;
        self.set_hover(None);
        self.timer_start(LEAVE, 400);
    }

    /// Soltou. Fora de um cartão a origem ouve "não copiado" e a gaveta recolhe.
    fn dropped(&mut self, paths: Vec<PathBuf>, pt: &POINTL) -> DROPEFFECT {
        self.inside = false;
        let id = self.target_at(pt);
        self.set_hover(None);
        let peer = id.and_then(|id| self.peers.iter().find(|p| p.id == id).cloned());
        log::info!(
            "gaveta da borda: drop com {} arquivos em {}",
            paths.len(),
            peer.as_ref().map_or("nenhum cartão", |p| p.name.as_str())
        );
        let (Some(peer), false) = (peer, paths.is_empty()) else {
            if !self.jobs.busy() {
                self.set_open(false);
            }
            return DROPEFFECT_NONE;
        };
        self.paths = paths;
        self.jobs
            .send(&self.app, peer, self.paths.clone(), |peer, r| {
                post(Msg::Sent(peer, r))
            });
        self.render();
        DROPEFFECT_COPY
    }

    fn click(&mut self, x: i32, y: i32) {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        let r = CLOSE_BTN;
        if self.open && x >= r.left && x < r.right && y >= r.top && y < r.bottom {
            self.close();
        }
    }

    fn settle(&mut self) {
        if !self.jobs.busy() {
            self.timer_start(CLOSE, self.jobs.settle_ms() as u32);
        }
    }

    fn timer(&mut self, id: usize) {
        match id {
            PULSE => self.pulse_tick(),
            // Um tique atrasado depois de recolher não pode mostrar o painel de novo.
            SLIDE => {
                if !self.open || self.place() {
                    self.cancel(SLIDE);
                }
            }
            LEAVE => {
                self.cancel(LEAVE);
                if !self.jobs.busy() {
                    self.set_open(false);
                }
            }
            CLOSE => {
                // Com o arraste dentro, o timer segue repetindo até o Drop ou o DragLeave.
                if self.inside {
                    return;
                }
                self.cancel(CLOSE);
                if !self.dragging && !self.jobs.busy() {
                    self.close();
                }
            }
            _ => {}
        }
    }

    /// Esconde e zera o estado para o próximo arraste.
    fn close(&mut self) {
        for t in [LEAVE, CLOSE, PULSE, SLIDE] {
            self.cancel(t);
        }
        self.jobs.clear();
        self.paths.clear();
        self.hover = None;
        self.open = false;
        self.visible = false;
        // SAFETY: janelas desta thread.
        unsafe {
            let _ = ShowWindow(self.panel, SW_HIDE);
            let _ = ShowWindow(self.strip, SW_HIDE);
        }
    }

    /// Timers do Windows repetem: os de uma vez só se cancelam ao disparar.
    fn timer_start(&self, id: usize, ms: u32) {
        // SAFETY: janela desta thread; o mesmo id substitui o timer anterior.
        unsafe { SetTimer(Some(self.strip), id, ms, None) };
    }

    fn cancel(&self, id: usize) {
        // SAFETY: janela desta thread; cancelar um timer inexistente só devolve erro.
        unsafe {
            let _ = KillTimer(Some(self.strip), id);
        }
    }

    fn start_pulse(&mut self) {
        self.pulse = Instant::now();
        self.timer_start(PULSE, 40);
    }

    /* ---------- desenho ---------- */

    fn reload(&mut self) {
        let was = self.dark;
        (self.peers, self.dark) = common::load(&self.app, system_dark);
        self.accent = accent();
        if self.dark != was {
            self.set_dark();
        }
        self.render();
    }

    /// Acrílico e borda do sistema no tom do tema.
    fn set_dark(&self) {
        // SAFETY: janela desta thread.
        let _ = unsafe { dwm_set(self.panel, DWMWA_USE_IMMERSIVE_DARK_MODE, self.dark as i32) };
    }

    fn set_hover(&mut self, id: Option<String>) {
        if self.hover != id {
            self.hover = id;
            self.render();
        }
    }

    /// Aparelho do cartão sob o ponto da tela, se ele aceitar envio.
    fn target_at(&self, pt: &POINTL) -> Option<String> {
        if !self.open {
            return None;
        }
        let m = self.panel_size().2;
        let x = (pt.x - self.x) as f32 / self.scale;
        let y = (pt.y - self.work.top - m) as f32 / self.scale;
        let (id, _) = self
            .cards
            .iter()
            .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)?;
        let p = self.peers.iter().find(|p| &p.id == id)?;
        p.online.then(|| p.id.clone())
    }

    /// Opacidade da faixa: pulsa entre 100% e 55% a cada 1,6 s, como no Linux; fixa com o painel aberto.
    fn blend(&self) -> BLENDFUNCTION {
        let t = self.pulse.elapsed().as_secs_f32() / 1.6;
        let dip = if self.open {
            0.0
        } else {
            (1.0 - (t * std::f32::consts::TAU).cos()) / 2.0
        };
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: ((1.0 - 0.45 * dip) * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        }
    }

    /// Só troca a opacidade da faixa, sem redesenhar.
    fn pulse_tick(&self) {
        // SAFETY: janela desta thread; sem DC de origem o conteúdo atual é mantido.
        unsafe {
            let _ = UpdateLayeredWindow(
                self.strip,
                None,
                None,
                None,
                None,
                None,
                COLORREF(0),
                Some(&self.blend()),
                ULW_ALPHA,
            );
        }
    }

    fn render(&mut self) {
        if !self.visible {
            return;
        }
        let mut r = self.paint_strip();
        if self.open {
            r = r.and_then(|_| self.paint_panel());
        }
        if let Err(e) = r {
            log::warn!("gaveta da borda: desenho falhou: {e}");
        }
    }

    /// A faixa na cor de destaque, colada à borda direita do monitor.
    fn paint_strip(&mut self) -> windows::core::Result<()> {
        let (w, h) = (
            (STRIP_W as f32 * self.scale).round() as i32,
            self.mon.bottom - self.mon.top,
        );
        self.bar.paint(w, h, self.accent)?;
        let dst = POINT {
            x: self.mon.right - w,
            y: self.mon.top,
        };
        // SAFETY: janela desta thread; o DC de origem tem o DIB pintado acima.
        unsafe {
            UpdateLayeredWindow(
                self.strip,
                None,
                Some(&dst),
                Some(&SIZE { cx: w, cy: h }),
                Some(self.bar.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&self.blend()),
                ULW_ALPHA,
            )
        }
    }

    fn paint_panel(&mut self) -> windows::core::Result<()> {
        let s = self.scale;
        let (wpx, hpx, _) = self.panel_size();
        self.gfx.fit(wpx, hpx)?;
        let (w, h) = (wpx as f32 / s, hpx as f32 / s);
        let p = fluent(self.dark, self.accent);
        let g = &self.gfx;
        // SAFETY: alvo de desenho do painel, nesta thread.
        unsafe {
            g.rt.SetDpi(96.0 * s, 96.0 * s);
            g.rt.BeginDraw();
            // Transparente deixa o acrílico do DWM aparecer por trás.
            let bg = if self.acrylic {
                color(0, 0.0)
            } else {
                color(p.surface, 1.0)
            };
            g.rt.Clear(Some(&bg));
        }
        let cards = self.paint_content(g, w, h, &p);
        // SAFETY: fecha o BeginDraw acima.
        let end = unsafe { g.rt.EndDraw(None, None) };
        if let Err(e) = &end {
            if e.code() == D2DERR_RECREATE_TARGET {
                // Placa de vídeo trocada ou reiniciada: o próximo desenho usa um alvo novo.
                self.gfx.target(self.panel)?;
            }
        }
        self.cards = cards?;
        end
    }

    /// Conteúdo do painel; devolve onde ficou cada cartão.
    fn paint_content(
        &self,
        g: &Gfx,
        w: f32,
        h: f32,
        p: &Palette,
    ) -> windows::core::Result<Vec<(String, D2D_RECT_F)>> {
        // Cabeçalho: logo, título e o que está sendo arrastado, fechar.
        // SAFETY: bitmap criado neste mesmo alvo de desenho.
        unsafe {
            g.rt.DrawBitmap(
                &g.logo,
                Some(&rect(16.0, 24.0, 38.0, 46.0)),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        g.text(
            common::TITLE,
            &g.title,
            rect(48.0, 16.0, 268.0, 37.0),
            p.text,
            1.0,
        )?;
        let what = common::what(&self.paths);
        g.text(&what, &g.small, rect(48.0, 39.0, 268.0, 55.0), p.muted, 1.0)?;
        g.text(ICON_CLOSE, &g.glyph, CLOSE_BTN, p.muted, 1.0)?;

        // Rodapé: versão no canto e, durante um envio, o aviso de que pode fechar.
        let vt = h - 6.0 - 14.0;
        g.text(
            &self.version,
            &g.version,
            rect(10.0, vt, w - 12.0, h - 6.0),
            p.muted,
            0.7,
        )?;
        let ft = vt - 6.0 - 32.0;
        if self.jobs.busy() {
            g.text(
                common::FOOT,
                &g.foot,
                rect(16.0, ft, w - 16.0, vt - 6.0),
                p.muted,
                1.0,
            )?;
        }

        let (top, bottom) = (HEAD_H + 4.0, ft - 12.0);
        let paired = common::paired(&self.peers);
        if paired.is_empty() {
            let y = (top + bottom) / 2.0 - 20.0;
            g.text(
                common::EMPTY,
                &g.body,
                rect(20.0, y, w - 20.0, y + 40.0),
                p.muted,
                1.0,
            )?;
            return Ok(Vec::new());
        }
        // Cartões centralizados na vertical; os que não cabem ficam cortados embaixo.
        let views: Vec<CardView> = paired
            .iter()
            .map(|q| self.jobs.card(q, self.hover.as_deref()))
            .collect();
        let height = |v: &CardView| if v.bar.is_some() { 92.0 } else { 76.0 };
        let total: f32 = views.iter().map(height).sum::<f32>() + 8.0 * (views.len() - 1) as f32;
        let mut y = (top + (bottom - top - total) / 2.0).max(top);
        let mut out = Vec::new();
        for (q, v) in paired.iter().zip(&views) {
            let r = rect(12.0, y, w - 12.0, y + height(v));
            paint_card(g, p, self.dark, q, v, r)?;
            out.push((q.id.clone(), r));
            y = r.bottom + 8.0;
        }
        Ok(out)
    }
}

/// Cartão no estilo do Windows 11: preenchimento translúcido, traço fino, destaque na cor do
/// usuário; "entregue" e "falhou" valem mais que o destaque, como no Linux.
fn paint_card(
    g: &Gfx,
    p: &Palette,
    dark: bool,
    q: &PeerView,
    v: &CardView,
    r: D2D_RECT_F,
) -> windows::core::Result<()> {
    let a = if q.online { 1.0 } else { 0.5 };
    let (edge, sub) = match (v.mark, v.hover) {
        (Some(Mark::Ok), _) => (Some(p.ok), p.ok),
        (Some(Mark::Bad), _) => (Some(p.bad), p.bad),
        (_, true) => (Some(p.accent), p.accent),
        _ => (None, p.muted),
    };
    let bold = v.hover || matches!(v.mark, Some(Mark::Ok));
    g.fill_round(r, 8.0, p.surface2, if dark { 0.06 } else { 0.7 } * a)?;
    if v.hover {
        g.fill_round(r, 8.0, p.accent, 0.12)?;
    }
    match edge {
        Some(c) => g.stroke_round(inset(r, 1.0), 7.0, c, a, 2.0)?,
        None => g.stroke_round(inset(r, 0.5), 7.5, p.border, 0.08, 1.0)?,
    }

    // Avatar redondo na cor de destaque com o ícone (celular ou computador) do sistema.
    let (ax, ay) = (r.left + 16.0, r.top + 18.0);
    let av = rect(ax, ay, ax + 40.0, ay + 40.0);
    let ink = if q.online {
        g.fill_round(av, 20.0, p.accent, 1.0)?;
        p.ink
    } else {
        g.fill_round(av, 20.0, p.muted, 0.18 * a)?;
        p.muted
    };
    let icon = if common::is_phone(&q.name) {
        ICON_PHONE
    } else {
        ICON_PC
    };
    g.text(icon, &g.icon, av, ink, a)?;

    // Nome e estado, centralizados na altura do avatar.
    let (tx, tr, ty) = (ax + 52.0, r.right - 16.0, ay + 1.5);
    g.text(&q.name, &g.name, rect(tx, ty, tr, ty + 19.0), p.text, a)?;
    let f = if bold { &g.small_bold } else { &g.small };
    g.text(&v.sub, f, rect(tx, ty + 21.0, tr, ty + 37.0), sub, a)?;

    if let Some(frac) = v.bar {
        let b = rect(ax, ay + 52.0, tr, ay + 56.0);
        g.fill_round(b, 2.0, p.text, 0.12 * a)?;
        if frac > 0.0 {
            let fw = ((tr - ax) * frac as f32).max(4.0);
            g.fill_round(rect(ax, b.top, ax + fw, b.bottom), 2.0, p.accent, a)?;
        }
    }
    Ok(())
}

/// Cores do Windows 11 com o destaque do usuário. `surface` é o fundo sólido de quando não há
/// acrílico; `surface2` e `border` vão translúcidos sobre ele.
fn fluent(dark: bool, accent: u32) -> Palette {
    if dark {
        let accent = mix(accent, 0xffffff, 0.35);
        Palette {
            surface: 0x202020,
            surface2: 0xffffff,
            border: 0xffffff,
            text: 0xffffff,
            muted: 0xc5c5c5,
            accent,
            accent2: accent,
            ink: 0x000000,
            ok: 0x6ccb5f,
            bad: 0xff99a4,
        }
    } else {
        Palette {
            surface: 0xf3f3f3,
            surface2: 0xffffff,
            border: 0x000000,
            text: 0x1b1b1b,
            muted: 0x5d5d5d,
            accent,
            accent2: accent,
            ink: 0xffffff,
            ok: 0x0f7b0f,
            bad: 0xc42b1c,
        }
    }
}

/* ---------- faixa: DIB de uma cor ---------- */

#[derive(Default)]
struct Bar {
    /// DC de memória com o DIB da faixa.
    dc: HDC,
    bmp: HBITMAP,
    bits: Option<std::ptr::NonNull<u32>>,
    size: (i32, i32),
    color: Option<u32>,
}

impl Bar {
    fn paint(&mut self, w: i32, h: i32, c: u32) -> windows::core::Result<()> {
        if self.size != (w, h) {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            // SAFETY: o DIB fica selecionado no DC até ser trocado aqui; o anterior é apagado depois.
            unsafe {
                if self.dc.is_invalid() {
                    self.dc = CreateCompatibleDC(None);
                }
                let mut bits = std::ptr::null_mut();
                let bmp =
                    CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
                SelectObject(self.dc, bmp.into());
                let old = std::mem::replace(&mut self.bmp, bmp);
                if !old.is_invalid() {
                    let _ = DeleteObject(old.into());
                }
                self.bits = std::ptr::NonNull::new(bits.cast());
            }
            self.size = (w, h);
            self.color = None;
        }
        if self.color != Some(c) {
            if let Some(bits) = self.bits {
                // SAFETY: o DIB tem w×h pixels de 32 bits e vive enquanto estiver selecionado.
                let px = unsafe { std::slice::from_raw_parts_mut(bits.as_ptr(), (w * h) as usize) };
                px.fill(0xff00_0000 | c); // opaco: BGRA na memória
            }
            self.color = Some(c);
        }
        Ok(())
    }
}

/* ---------- Direct2D ---------- */

struct Gfx {
    d2d: ID2D1Factory,
    rt: ID2D1HwndRenderTarget,
    size: (i32, i32),
    title: IDWriteTextFormat,
    name: IDWriteTextFormat,
    small: IDWriteTextFormat,
    small_bold: IDWriteTextFormat,
    body: IDWriteTextFormat,
    foot: IDWriteTextFormat,
    version: IDWriteTextFormat,
    glyph: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    solid: ID2D1StrokeStyle,
    logo: ID2D1Bitmap,
}

impl Gfx {
    fn new(hwnd: HWND) -> windows::core::Result<Self> {
        // SAFETY: fábricas e recursos COM criados e usados só na thread da janela.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let (rt, logo) = target(&d2d, hwnd)?;
            let solid = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let ui = family(&dw, &[w!("Segoe UI Variable Text"), w!("Segoe UI")]);
            let icons = family(&dw, &[w!("Segoe Fluent Icons"), w!("Segoe MDL2 Assets")]);
            log::info!(
                "gaveta da borda: fontes {} e {}",
                ui.to_string().unwrap_or_default(),
                icons.to_string().unwrap_or_default()
            );
            let (semi, normal) = (DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_WEIGHT_NORMAL);
            let lead = DWRITE_TEXT_ALIGNMENT_LEADING;
            let center = DWRITE_TEXT_ALIGNMENT_CENTER;
            let near = DWRITE_PARAGRAPH_ALIGNMENT_NEAR;
            let middle = DWRITE_PARAGRAPH_ALIGNMENT_CENTER;
            Ok(Gfx {
                d2d,
                rt,
                size: (0, 0),
                title: format(&dw, ui, 16.0, semi, lead, near, false)?,
                name: format(&dw, ui, 14.0, semi, lead, near, false)?,
                small: format(&dw, ui, 12.0, normal, lead, near, false)?,
                small_bold: format(&dw, ui, 12.0, semi, lead, near, false)?,
                body: format(&dw, ui, 14.0, normal, center, middle, true)?,
                foot: format(
                    &dw,
                    ui,
                    12.0,
                    normal,
                    center,
                    DWRITE_PARAGRAPH_ALIGNMENT_FAR,
                    true,
                )?,
                version: format(
                    &dw,
                    ui,
                    10.0,
                    normal,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    near,
                    false,
                )?,
                glyph: format(&dw, icons, 12.0, normal, center, middle, false)?,
                icon: format(&dw, icons, 18.0, normal, center, middle, false)?,
                solid,
                logo,
            })
        }
    }

    /// Recria o alvo de desenho (e o logo, que pertence a ele).
    fn target(&mut self, hwnd: HWND) -> windows::core::Result<()> {
        (self.rt, self.logo) = target(&self.d2d, hwnd)?;
        self.size = (0, 0);
        Ok(())
    }

    /// Alvo do tamanho do painel em pixels físicos.
    fn fit(&mut self, w: i32, h: i32) -> windows::core::Result<()> {
        if self.size != (w, h) {
            let px = D2D_SIZE_U {
                width: w as u32,
                height: h as u32,
            };
            // SAFETY: alvo desta thread, fora de um BeginDraw.
            unsafe { self.rt.Resize(&px)? };
            self.size = (w, h);
        }
        Ok(())
    }

    fn fill_round(&self, r: D2D_RECT_F, rad: f32, c: u32, a: f32) -> windows::core::Result<()> {
        // SAFETY: entre BeginDraw e EndDraw, na thread da janela.
        unsafe {
            let b = self.rt.CreateSolidColorBrush(&color(c, a), None)?;
            self.rt.FillRoundedRectangle(&rounded(r, rad), &b);
        }
        Ok(())
    }

    fn stroke_round(
        &self,
        r: D2D_RECT_F,
        rad: f32,
        c: u32,
        a: f32,
        width: f32,
    ) -> windows::core::Result<()> {
        // SAFETY: entre BeginDraw e EndDraw, na thread da janela.
        unsafe {
            let b = self.rt.CreateSolidColorBrush(&color(c, a), None)?;
            self.rt
                .DrawRoundedRectangle(&rounded(r, rad), &b, width, &self.solid);
        }
        Ok(())
    }

    fn text(
        &self,
        s: &str,
        f: &IDWriteTextFormat,
        r: D2D_RECT_F,
        c: u32,
        a: f32,
    ) -> windows::core::Result<()> {
        let s: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: entre BeginDraw e EndDraw, na thread da janela.
        unsafe {
            let b = self.rt.CreateSolidColorBrush(&color(c, a), None)?;
            self.rt.DrawText(
                &s,
                f,
                &r,
                &b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
}

/// Alvo de desenho da janela com alfa pré-multiplicado (o acrílico aparece onde fica transparente),
/// apresentando sem esperar o vsync, e o logo do app nele.
fn target(
    d2d: &ID2D1Factory,
    hwnd: HWND,
) -> windows::core::Result<(ID2D1HwndRenderTarget, ID2D1Bitmap)> {
    // SAFETY: fábrica e janela desta thread.
    unsafe {
        let rt = d2d.CreateHwndRenderTarget(
            &D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..Default::default()
            },
            &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: 1,
                    height: 1,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
            },
        )?;
        // ClearType precisa de fundo opaco por baixo; sobre o acrílico, tons de cinza.
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let logo = logo(&rt)?;
        Ok((rt, logo))
    }
}

/// Primeira família da lista instalada no sistema; a última serve de reserva.
fn family(dw: &IDWriteFactory, names: &[PCWSTR]) -> PCWSTR {
    let mut all = None;
    // SAFETY: coleção do sistema, só consultada.
    unsafe {
        if dw.GetSystemFontCollection(&mut all, false).is_ok() {
            if let Some(all) = all {
                for &n in names {
                    let (mut i, mut found) = (0, BOOL(0));
                    if all.FindFamilyName(n, &mut i, &mut found).is_ok() && found.as_bool() {
                        return n;
                    }
                }
            }
        }
    }
    names[names.len() - 1]
}

/// Sem quebra de linha, o texto que não cabe termina em reticências.
fn format(
    dw: &IDWriteFactory,
    family: PCWSTR,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
    wrap: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    // SAFETY: fábrica e formato usados só na thread da janela.
    unsafe {
        let f = dw.CreateTextFormat(
            family,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("pt-BR"),
        )?;
        f.SetTextAlignment(align)?;
        f.SetParagraphAlignment(valign)?;
        if !wrap {
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let sign = dw.CreateEllipsisTrimmingSign(&f)?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            f.SetTrimming(&trim, &sign)?;
        }
        Ok(f)
    }
}

/// O logo do app (PNG) decodificado pelo WIC, já no formato do alvo de desenho.
fn logo(rt: &ID2D1RenderTarget) -> windows::core::Result<ID2D1Bitmap> {
    // SAFETY: COM já iniciado nesta thread pelo OleInitialize.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = SHCreateMemStream(Some(common::LOGO)).ok_or(E_OUTOFMEMORY)?;
        let dec =
            wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(
            &dec.GetFrame(0)?,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        rt.CreateBitmapFromWicBitmap(&conv, None)
    }
}

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

fn inset(r: D2D_RECT_F, d: f32) -> D2D_RECT_F {
    rect(r.left + d, r.top + d, r.right - d, r.bottom - d)
}

fn rounded(rect: D2D_RECT_F, r: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect,
        radiusX: r,
        radiusY: r,
    }
}

fn color(c: u32, a: f32) -> D2D1_COLOR_F {
    let (r, g, b) = common::rgb(c);
    D2D1_COLOR_F {
        r: r as f32,
        g: g as f32,
        b: b as f32,
        a,
    }
}

/// `mix()` do CSS do GTK: `f` de `b` e o resto de `a`.
fn mix(a: u32, b: u32, f: f64) -> u32 {
    let (x, y) = (common::rgb(a), common::rgb(b));
    let ch = |p: f64, q: f64| ((p * (1.0 - f) + q * f) * 255.0).round() as u32;
    ch(x.0, y.0) << 16 | ch(x.1, y.1) << 8 | ch(x.2, y.2)
}

fn reg_dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    // SAFETY: lê um DWORD para uma variável local de 4 bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut n),
        )
    };
    r.is_ok().then_some(v)
}

/// Tema "automático": `AppsUseLightTheme` = 0 é o modo escuro dos apps no Windows.
fn system_dark() -> bool {
    reg_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("AppsUseLightTheme"),
    ) == Some(0)
}

/// Cor de destaque do usuário (`AccentColor` do DWM, 0xAABBGGRR) em 0xRRGGBB; sem ela, o azul
/// padrão do Windows.
fn accent() -> u32 {
    reg_dword(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).map_or(0x0078d4, |v| {
        (v & 0xff) << 16 | (v & 0xff00) | (v >> 16 & 0xff)
    })
}
