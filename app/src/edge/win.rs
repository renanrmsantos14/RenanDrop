//! A gaveta no Windows: janela Win32 em camadas, desenhada com Direct2D e DirectWrite.
//!
//! Três origens de aviso: o gancho de mouse (`WH_MOUSE_LL`, thread própria, só botão e posição)
//! avisa quando um arraste chega à borda; o `IDropTarget` (OLE) recebe entrada, movimento e
//! soltura na janela; o motor manda o progresso de qualquer thread. Tudo vira `Msg` no canal da
//! thread da janela, a única que mexe no estado.
//!
//! A janela é `WS_EX_LAYERED` sem `WM_PAINT`: o desenho vai para um DIB de 32 bits com alfa por
//! pixel e entra na tela por `UpdateLayeredWindow`. Recolhida, ela tem só a largura da faixa;
//! abrir é redimensionar para a esquerda (o OLE, ao contrário do XDND, não manda um "saiu" falso).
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
use std::time::Instant;
use tauri::AppHandle;
use windows::core::{implement, w, Ref};
use windows::Win32::Foundation::{
    COLORREF, E_OUTOFMEMORY, HWND, LPARAM, LRESULT, POINT, POINTL, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory, ID2D1StrokeStyle,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_DASH, D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_FAR,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteObject, GetMonitorInfoW, MonitorFromPoint,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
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
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Shell::{DragQueryFileW, SHCreateMemStream, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
    GetSystemMetrics, KillTimer, PostMessageW, RegisterClassW, SetTimer, SetWindowsHookExW,
    ShowWindow, UpdateLayeredWindow, HC_ACTION, MSG, MSLLHOOKSTRUCT, SM_CXDRAG, SM_CYDRAG, SW_HIDE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WH_MOUSE_LL, WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows_numerics::Vector2;

/// Distância da borda direita (pixels físicos) em que um arraste mostra a faixa.
const EDGE_PX: i32 = 40;
/// Há mensagens no canal.
const WM_EDGE: u32 = WM_APP + 1;
const LEAVE: usize = 1;
const CLOSE: usize = 2;
const PULSE: usize = 3;
/// Altura do cabeçalho em pixels lógicos (16 + 39 de conteúdo + 12).
const HEAD_H: f32 = 67.0;
/// Botão fechar, em pixels lógicos da janela aberta.
const CLOSE_BTN: D2D_RECT_F = D2D_RECT_F {
    left: 278.0,
    top: 21.5,
    right: 306.0,
    bottom: 49.5,
};

enum Msg {
    /// Arraste com o botão pressionado chegou perto da borda (pixels físicos da tela).
    Strip(i32, i32),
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

fn with<R>(f: impl FnOnce(&mut Drawer) -> R) -> Option<R> {
    D.with(|d| d.borrow_mut().as_mut().map(f))
}

fn run(app: AppHandle) -> windows::core::Result<()> {
    // SAFETY: tudo nesta thread; a janela e o alvo OLE vivem até o fim do processo.
    unsafe {
        // Pixels reais de cada monitor, os mesmos do gancho e do OLE.
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        let inst = GetModuleHandleW(None)?;
        let class = w!("RenanDropEdge");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            lpszClassName: class,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            class,
            w!("RenanDrop: enviar para"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(inst.into()),
            None,
        )?;
        let (tx, rx) = channel();
        let dr = Drawer::new(app, hwnd, Gfx::new()?, rx);
        D.with(|d| *d.borrow_mut() = Some(dr));
        let target: IDropTarget = Target.into();
        RegisterDragDrop(hwnd, &target)?;
        let _ = SINK.set(Sink {
            tx,
            hwnd: hwnd.0 as isize,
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
        // SAFETY: repassa a mensagem recebida tal como veio.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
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
                    post(Msg::Strip(pt.x, pt.y));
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

/// Retângulo e escala (DPI / 96) do monitor sob o ponto, em pixels físicos.
fn monitor(x: i32, y: i32) -> (RECT, f32) {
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
        (mi.rcMonitor, dx as f32 / 96.0)
    }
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
        let paths = data.as_ref().map(files).unwrap_or_default();
        let e = with(|d| d.enter(paths, pt)).unwrap_or(DROPEFFECT_NONE);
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
    hwnd: HWND,
    rx: Receiver<Msg>,
    gfx: Gfx,
    version: String,
    /// Monitor onde o arraste chegou à borda, em pixels físicos, e a escala dele.
    area: RECT,
    scale: f32,
    dark: bool,
    peers: Vec<PeerView>,
    /// Cartões do último desenho, em pixels lógicos da janela.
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
}

impl Drawer {
    fn new(app: AppHandle, hwnd: HWND, gfx: Gfx, rx: Receiver<Msg>) -> Self {
        Drawer {
            app,
            hwnd,
            rx,
            gfx,
            version: common::version_text(),
            area: RECT::default(),
            scale: 1.0,
            dark: false,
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
        }
    }

    fn drain(&mut self) {
        let msgs: Vec<Msg> = self.rx.try_iter().collect();
        for m in msgs {
            match m {
                Msg::Strip(x, y) => self.drag_started(x, y),
                Msg::Released => {
                    self.dragging = false;
                    self.timer_start(CLOSE, 500);
                }
                Msg::Transfer(t) => {
                    if let Some(finished) = self.jobs.transfer(t) {
                        self.render();
                        if finished {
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

    fn drag_started(&mut self, x: i32, y: i32) {
        self.dragging = true;
        // Sem isto, um arraste que não é de arquivos logo após um envio reenviaria os anteriores.
        self.paths.clear();
        self.cancel(CLOSE);
        self.reload(); // aparelhos e tema podem ter mudado desde o último arraste
        if self.visible {
            return; // envio anterior ainda na tela: segue onde está
        }
        log::info!("gaveta da borda: faixa mostrada em ({x}, {y})");
        (self.area, self.scale) = monitor(x, y);
        self.open = false;
        self.visible = true;
        self.start_pulse();
        self.render();
        // SAFETY: janela desta thread.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }

    fn set_open(&mut self, open: bool) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.cancel(PULSE);
        } else {
            self.start_pulse();
        }
        self.render();
    }

    /// Entrou um arraste. Sem arquivos reais a gaveta nem abre: não teria o que enviar.
    fn enter(&mut self, paths: Vec<PathBuf>, pt: &POINTL) -> DROPEFFECT {
        log::info!("gaveta da borda: drag enter com {} arquivos", paths.len());
        self.inside = true;
        self.paths = paths;
        self.over(pt)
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
        for t in [LEAVE, CLOSE, PULSE] {
            self.cancel(t);
        }
        self.jobs.clear();
        self.paths.clear();
        self.hover = None;
        self.open = false;
        self.visible = false;
        // SAFETY: janela desta thread.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Timers do Windows repetem: os de uma vez só se cancelam ao disparar.
    fn timer_start(&self, id: usize, ms: u32) {
        // SAFETY: janela desta thread; o mesmo id substitui o timer anterior.
        unsafe { SetTimer(Some(self.hwnd), id, ms, None) };
    }

    fn cancel(&self, id: usize) {
        // SAFETY: janela desta thread; cancelar um timer inexistente só devolve erro.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), id);
        }
    }

    fn start_pulse(&mut self) {
        self.pulse = Instant::now();
        self.timer_start(PULSE, 40);
    }

    /* ---------- desenho ---------- */

    fn reload(&mut self) {
        (self.peers, self.dark) = common::load(&self.app, system_dark);
        self.render();
    }

    fn set_hover(&mut self, id: Option<String>) {
        if self.hover != id {
            self.hover = id;
            self.render();
        }
    }

    /// Aparelho do cartão sob o ponto da tela, se ele aceitar envio.
    fn target_at(&self, pt: &POINTL) -> Option<String> {
        let x = (pt.x - (self.area.right - self.width_px())) as f32 / self.scale;
        let y = (pt.y - self.area.top) as f32 / self.scale;
        let (id, _) = self
            .cards
            .iter()
            .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)?;
        let p = self.peers.iter().find(|p| &p.id == id)?;
        p.online.then(|| p.id.clone())
    }

    fn width_px(&self) -> i32 {
        let w = if self.open { DRAWER_W } else { STRIP_W };
        (w as f32 * self.scale).round() as i32
    }

    /// Opacidade da faixa: pulsa entre 100% e 55% a cada 1,6 s, como no Linux.
    fn alpha(&self) -> u8 {
        if self.open {
            return 255;
        }
        let t = self.pulse.elapsed().as_secs_f32() / 1.6;
        let dip = (1.0 - (t * std::f32::consts::TAU).cos()) / 2.0;
        ((1.0 - 0.45 * dip) * 255.0) as u8
    }

    fn blend(&self) -> BLENDFUNCTION {
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: self.alpha(),
            AlphaFormat: AC_SRC_ALPHA as u8,
        }
    }

    /// Só troca a opacidade da janela, sem redesenhar.
    fn pulse_tick(&self) {
        // SAFETY: janela desta thread; sem DC de origem o conteúdo atual é mantido.
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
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
        if let Err(e) = self.paint() {
            log::warn!("gaveta da borda: desenho falhou: {e}");
        }
    }

    fn paint(&mut self) -> windows::core::Result<()> {
        let s = self.scale;
        let (wpx, hpx) = (self.width_px(), self.area.bottom - self.area.top);
        self.gfx.fit((DRAWER_W as f32 * s).round() as i32, hpx)?;
        let (w, h) = (wpx as f32 / s, hpx as f32 / s);
        let p = common::palette(self.dark);
        let g = &self.gfx;
        // SAFETY: o DC e o DIB são do `Gfx`, vivos durante todo o desenho.
        unsafe {
            g.rt.BindDC(
                g.dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: wpx,
                    bottom: hpx,
                },
            )?;
            g.rt.SetDpi(96.0 * s, 96.0 * s);
            g.rt.BeginDraw();
            g.rt.Clear(Some(&color(0, 0.0)));
        }
        let cards = if self.open {
            self.paint_panel(g, w, h, &p)
        } else {
            g.fill_grad(rect(0.0, 0.0, w, h), 0.0, &p, (0.0, 0.0), (0.0, h))
                .map(|_| Vec::new())
        };
        // SAFETY: fecha o BeginDraw acima.
        unsafe { g.rt.EndDraw(None, None)? };
        self.cards = cards?;
        let dst = POINT {
            x: self.area.right - wpx,
            y: self.area.top,
        };
        // SAFETY: janela desta thread; o DC de origem tem o DIB desenhado acima.
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&dst),
                Some(&SIZE { cx: wpx, cy: hpx }),
                Some(self.gfx.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&self.blend()),
                ULW_ALPHA,
            )
        }
    }

    /// Gaveta aberta; devolve onde ficou cada cartão.
    fn paint_panel(
        &self,
        g: &Gfx,
        w: f32,
        h: f32,
        p: &Palette,
    ) -> windows::core::Result<Vec<(String, D2D_RECT_F)>> {
        g.fill(rect(0.0, 0.0, w, h), p.surface, 1.0)?;
        g.fill(rect(0.0, 0.0, 1.0, h), p.border, 1.0)?;

        // Cabeçalho: logo, título e o que está sendo arrastado, fechar.
        // SAFETY: bitmap criado neste mesmo alvo de desenho.
        unsafe {
            g.rt.DrawBitmap(
                &g.logo,
                Some(&rect(15.0, 24.5, 37.0, 46.5)),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        g.text(
            common::TITLE,
            &g.title,
            rect(47.0, 16.0, 268.0, 37.0),
            p.text,
            1.0,
        )?;
        let what = common::what(&self.paths);
        g.text(&what, &g.small, rect(47.0, 39.0, 268.0, 55.0), p.muted, 1.0)?;
        g.text("✕", &g.glyph, CLOSE_BTN, p.muted, 1.0)?;

        // Rodapé: versão no canto e, durante um envio, o aviso de que pode fechar.
        let vt = h - 6.0 - 14.0;
        g.text(
            &self.version,
            &g.version,
            rect(10.0, vt, w - 10.0, h - 6.0),
            p.muted,
            0.7,
        )?;
        let ft = vt - 6.0 - 32.0;
        if self.jobs.busy() {
            g.text(
                common::FOOT,
                &g.foot,
                rect(15.0, ft, w - 14.0, vt - 6.0),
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
                rect(21.0, y, w - 20.0, y + 40.0),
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
        let total: f32 = views.iter().map(height).sum::<f32>() + 10.0 * (views.len() - 1) as f32;
        let mut y = (top + (bottom - top - total) / 2.0).max(top);
        let mut out = Vec::new();
        for (q, v) in paired.iter().zip(&views) {
            let r = rect(13.0, y, w - 12.0, y + height(v));
            paint_card(g, p, q, v, r)?;
            out.push((q.id.clone(), r));
            y = r.bottom + 10.0;
        }
        Ok(out)
    }
}

/// Mesmo cartão do Linux: borda tracejada que fica sólida e colorida conforme o estado.
fn paint_card(
    g: &Gfx,
    p: &Palette,
    q: &PeerView,
    v: &CardView,
    r: D2D_RECT_F,
) -> windows::core::Result<()> {
    let a = if q.online { 1.0 } else { 0.5 };
    // Como no CSS do Linux, "entregue" e "falhou" valem mais que o destaque.
    let (edge, sub) = match (v.mark, v.hover) {
        (Some(Mark::Ok), _) => (p.ok, p.ok),
        (Some(Mark::Bad), _) => (p.bad, p.bad),
        (_, true) => (p.accent, p.accent),
        _ => (p.border, p.muted),
    };
    let bold = v.hover || matches!(v.mark, Some(Mark::Ok));
    let bg = if v.hover {
        mix(p.accent, p.surface, 0.88)
    } else {
        p.surface2
    };
    g.fill_round(r, 14.0, bg, a)?;
    let dashed = !v.hover && v.mark.is_none();
    let inner = rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0);
    let style = if dashed { &g.dash } else { &g.solid };
    g.stroke_round(inner, 13.0, edge, a, 2.0, style)?;

    // Avatar com o degradê do app e o ícone (celular ou computador) em traço.
    let (ax, ay) = (r.left + 16.0, r.top + 16.0);
    let av = rect(ax, ay, ax + 44.0, ay + 44.0);
    let ink = if q.online {
        g.fill_grad(av, 12.0, p, (ax, ay), (ax + 44.0, ay + 44.0))?;
        p.ink
    } else {
        g.fill_round(av, 12.0, p.muted, 0.18 * a)?;
        p.muted
    };
    let (ox, oy) = (ax + 10.0, ay + 10.0);
    if common::is_phone(&q.name) {
        g.stroke_round(
            rect(ox + 7.0, oy + 2.5, ox + 17.0, oy + 21.5),
            2.5,
            ink,
            a,
            1.8,
            &g.solid,
        )?;
        g.line((ox + 11.0, oy + 18.5), (ox + 13.0, oy + 18.5), ink, a)?;
    } else {
        g.stroke_round(
            rect(ox + 3.0, oy + 4.0, ox + 21.0, oy + 16.0),
            2.0,
            ink,
            a,
            1.8,
            &g.solid,
        )?;
        g.line((ox + 8.0, oy + 20.0), (ox + 16.0, oy + 20.0), ink, a)?;
        g.line((ox + 12.0, oy + 16.0), (ox + 12.0, oy + 20.0), ink, a)?;
    }

    // Nome e estado, centralizados na altura do avatar.
    let (tx, tr, ty) = (ax + 56.0, r.right - 16.0, ay + 3.5);
    g.text(&q.name, &g.name, rect(tx, ty, tr, ty + 19.0), p.text, a)?;
    let f = if bold { &g.small_bold } else { &g.small };
    g.text(&v.sub, f, rect(tx, ty + 21.0, tr, ty + 37.0), sub, a)?;

    if let Some(frac) = v.bar {
        let b = rect(ax, ay + 54.0, tr, ay + 60.0);
        g.fill_round(b, 3.0, p.text, 0.12 * a)?;
        if frac > 0.0 {
            let fw = ((tr - ax) * frac as f32).max(6.0);
            g.fill_grad(
                rect(ax, b.top, ax + fw, b.bottom),
                3.0,
                p,
                (ax, 0.0),
                (tr, 0.0),
            )?;
        }
    }
    Ok(())
}

/* ---------- Direct2D ---------- */

struct Gfx {
    rt: ID2D1DCRenderTarget,
    /// DC de memória com o DIB onde se desenha.
    dc: HDC,
    bmp: HBITMAP,
    size: (i32, i32),
    title: IDWriteTextFormat,
    name: IDWriteTextFormat,
    small: IDWriteTextFormat,
    small_bold: IDWriteTextFormat,
    body: IDWriteTextFormat,
    foot: IDWriteTextFormat,
    version: IDWriteTextFormat,
    glyph: IDWriteTextFormat,
    solid: ID2D1StrokeStyle,
    dash: ID2D1StrokeStyle,
    logo: ID2D1Bitmap,
}

impl Gfx {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: fábricas e recursos COM criados e usados só na thread da janela.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            // Em software: janela pequena, sem depender da placa de vídeo nem perder o alvo.
            let rt = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..Default::default()
            })?;
            // ClearType precisa de fundo opaco por baixo; com alfa por pixel, tons de cinza.
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let stroke = |cap, dash| {
                d2d.CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: cap,
                        endCap: cap,
                        dashCap: cap,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 10.0,
                        dashStyle: dash,
                        dashOffset: 0.0,
                    },
                    None,
                )
            };
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let lead = DWRITE_TEXT_ALIGNMENT_LEADING;
            let center = DWRITE_TEXT_ALIGNMENT_CENTER;
            let near = DWRITE_PARAGRAPH_ALIGNMENT_NEAR;
            Ok(Gfx {
                dc: CreateCompatibleDC(None),
                bmp: HBITMAP::default(),
                size: (0, 0),
                title: format(&dw, 16.0, true, lead, near, false)?,
                name: format(&dw, 14.0, true, lead, near, false)?,
                small: format(&dw, 12.0, false, lead, near, false)?,
                small_bold: format(&dw, 12.0, true, lead, near, false)?,
                body: format(
                    &dw,
                    14.0,
                    false,
                    center,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    true,
                )?,
                foot: format(
                    &dw,
                    12.0,
                    false,
                    center,
                    DWRITE_PARAGRAPH_ALIGNMENT_FAR,
                    true,
                )?,
                version: format(
                    &dw,
                    10.0,
                    false,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    near,
                    false,
                )?,
                glyph: format(
                    &dw,
                    14.0,
                    false,
                    center,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                )?,
                solid: stroke(D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID)?,
                dash: stroke(D2D1_CAP_STYLE_FLAT, D2D1_DASH_STYLE_DASH)?,
                logo: logo(&rt)?,
                rt,
            })
        }
    }

    /// Garante um DIB de `w`×`h`: a gaveta inteira na altura do monitor (a faixa usa o começo).
    fn fit(&mut self, w: i32, h: i32) -> windows::core::Result<()> {
        if self.size == (w, h) {
            return Ok(());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // de cima para baixo, como o Direct2D
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: o DIB fica selecionado no DC até ser trocado aqui; o anterior é apagado depois.
        unsafe {
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            SelectObject(self.dc, bmp.into());
            let old = std::mem::replace(&mut self.bmp, bmp);
            if !old.is_invalid() {
                let _ = DeleteObject(old.into());
            }
        }
        self.size = (w, h);
        Ok(())
    }

    fn fill(&self, r: D2D_RECT_F, c: u32, a: f32) -> windows::core::Result<()> {
        // SAFETY: entre BeginDraw e EndDraw, na thread da janela.
        unsafe {
            let b = self.rt.CreateSolidColorBrush(&color(c, a), None)?;
            self.rt.FillRectangle(&r, &b);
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

    /// Preenche com o degradê do app (accent → accent2) de `from` a `to`.
    fn fill_grad(
        &self,
        r: D2D_RECT_F,
        rad: f32,
        p: &Palette,
        from: (f32, f32),
        to: (f32, f32),
    ) -> windows::core::Result<()> {
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color(p.accent, 1.0),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color(p.accent2, 1.0),
            },
        ];
        // SAFETY: entre BeginDraw e EndDraw, na thread da janela.
        unsafe {
            let sc = self.rt.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let b = self.rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 {
                        X: from.0,
                        Y: from.1,
                    },
                    endPoint: Vector2 { X: to.0, Y: to.1 },
                },
                None,
                &sc,
            )?;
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
        style: &ID2D1StrokeStyle,
    ) -> windows::core::Result<()> {
        // SAFETY: entre BeginDraw e EndDraw, na thread da janela.
        unsafe {
            let b = self.rt.CreateSolidColorBrush(&color(c, a), None)?;
            self.rt
                .DrawRoundedRectangle(&rounded(r, rad), &b, width, style);
        }
        Ok(())
    }

    fn line(&self, p0: (f32, f32), p1: (f32, f32), c: u32, a: f32) -> windows::core::Result<()> {
        // SAFETY: entre BeginDraw e EndDraw, na thread da janela.
        unsafe {
            let b = self.rt.CreateSolidColorBrush(&color(c, a), None)?;
            self.rt.DrawLine(
                Vector2 { X: p0.0, Y: p0.1 },
                Vector2 { X: p1.0, Y: p1.1 },
                &b,
                1.8,
                &self.solid,
            );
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

/// Fonte do sistema; sem quebra de linha, o texto que não cabe termina em reticências.
fn format(
    dw: &IDWriteFactory,
    size: f32,
    bold: bool,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
    wrap: bool,
) -> windows::core::Result<IDWriteTextFormat> {
    let weight = if bold {
        DWRITE_FONT_WEIGHT_BOLD
    } else {
        DWRITE_FONT_WEIGHT_NORMAL
    };
    // SAFETY: fábrica e formato usados só na thread da janela.
    unsafe {
        let f = dw.CreateTextFormat(
            w!("Segoe UI"),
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
fn logo(rt: &ID2D1DCRenderTarget) -> windows::core::Result<ID2D1Bitmap> {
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

/// Tema "automático": `AppsUseLightTheme` = 0 é o modo escuro dos apps no Windows.
fn system_dark() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    // SAFETY: lê um DWORD para uma variável local de 4 bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut n),
        )
    };
    r.is_ok() && v == 0
}
