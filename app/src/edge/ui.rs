//! A gaveta em si: janela GTK nativa, criada no primeiro arraste e só escondida depois.
//!
//! Recolhida, a janela já tem a largura da gaveta mas só `STRIP_W` px ficam dentro do monitor;
//! abrir é mover a janela, não redimensionar (o GTK não entrega um arraste a uma janela que
//! cresceu depois de ele começar). Tudo aqui roda na thread principal (a do GTK).
//!
//! Nenhuma chamada ao GTK que possa disparar outro sinal na mesma pilha (`drag_get_data`,
//! `drag_finish`) acontece com o estado emprestado: os sinais voltam a pegar o estado e um
//! empréstimo duplo derrubaria o app.

use super::common::{self, Jobs, Mark, DRAWER_W, STRIP_W};
use gtk::prelude::*;
use gtk::{cairo, gdk, gdk_pixbuf, glib, pango};
use renandrop_core::{PeerView, TransferView};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::AppHandle;

const URI_LIST: &str = "text/uri-list";
const LOGO: &[u8] = include_bytes!("../../ui/logo.png");

struct Card {
    id: String,
    root: gtk::Grid,
    avatar: gtk::DrawingArea,
    sub: gtk::Label,
    bar: gtk::DrawingArea,
    frac: Rc<Cell<f64>>,
}

struct Drawer {
    app: AppHandle,
    win: gtk::Window,
    strip: gtk::Box,
    panel: gtk::Box,
    list: gtk::Box,
    what: gtk::Label,
    foot: gtk::Label,
    css: gtk::CssProvider,
    dark: Option<bool>,
    cards: Vec<Card>,
    /// Monitor onde o arraste começou, em pixels lógicos.
    area: gdk::Rectangle,
    peers: Vec<PeerView>,
    open: bool,
    dragging: bool,
    paths: Vec<PathBuf>,
    /// Já pedimos ao programa de origem a lista do que está sendo arrastado.
    asked: bool,
    /// Soltou em (x, y); o envio sai quando a lista de arquivos chegar.
    dropped: Option<(i32, i32)>,
    hover: Option<String>,
    jobs: Jobs,
    leave_timer: Option<glib::SourceId>,
    close_timer: Option<glib::SourceId>,
}

/// Tema em uso, lido pelos desenhos em cairo (avatar e barra).
static DARK: AtomicBool = AtomicBool::new(false);

thread_local! {
    static D: RefCell<Option<Drawer>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Drawer) -> R) -> Option<R> {
    D.with(|d| d.borrow_mut().as_mut().map(f))
}

/* ---------- entradas (thread principal) ---------- */

pub fn drag_started(app: &AppHandle, x: i32, y: i32) {
    if D.with(|d| d.borrow().is_none()) {
        let dr = build(app);
        D.with(|d| *d.borrow_mut() = Some(dr));
    }
    with(|d| d.drag_started(x, y));
}

pub fn drag_ended() {
    with(|d| {
        d.dragging = false;
        d.maybe_close(500);
    });
}

pub fn transfer(t: TransferView) {
    with(|d| d.transfer(t));
}

/// Aparelhos ou tema mudaram: só redesenha se a gaveta estiver na tela.
pub fn refresh() {
    with(|d| {
        if d.win.is_visible() {
            d.reload();
        }
    });
}

/* ---------- janela ---------- */

fn build(app: &AppHandle) -> Drawer {
    let win = gtk::Window::new(gtk::WindowType::Toplevel);
    win.set_title("RenanDrop: enviar para");
    win.set_decorated(false);
    win.set_resizable(false);
    // Como "dock" o gerenciador de janelas não puxa a janela de volta para dentro da tela nem
    // lhe dá foco, e ela fica na camada acima das janelas comuns.
    win.set_type_hint(gdk::WindowTypeHint::Dock);
    win.set_keep_above(true);
    win.set_skip_taskbar_hint(true);
    win.set_skip_pager_hint(true);
    win.set_accept_focus(false);
    win.set_focus_on_map(false);
    win.stick();
    win.style_context().add_class("edge");

    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let strip = gtk::Box::new(gtk::Orientation::Vertical, 0);
    strip.set_size_request(STRIP_W, -1);
    strip.style_context().add_class("strip");
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    panel.set_hexpand(true);
    panel.style_context().add_class("panel");
    root.pack_start(&strip, false, false, 0);
    root.pack_start(&panel, true, true, 0);
    win.add(&root);

    // Cabeçalho: logo, título e o que está sendo arrastado, fechar.
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    head.style_context().add_class("head");
    let logo = gtk::Image::new();
    if let Ok(pb) = gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(LOGO)) {
        if let Some(pb) = pb.scale_simple(22, 22, gdk_pixbuf::InterpType::Bilinear) {
            logo.set_from_pixbuf(Some(&pb));
        }
    }
    let titles = gtk::Box::new(gtk::Orientation::Vertical, 2);
    titles.set_hexpand(true);
    let title = label(common::TITLE, &["title"]);
    let what = label(&common::what(&[]), &["muted", "small"]);
    titles.pack_start(&title, false, false, 0);
    titles.pack_start(&what, false, false, 0);
    let close = gtk::Button::with_label("✕");
    close.set_tooltip_text(Some("Fechar"));
    close.style_context().add_class("close");
    close.set_valign(gtk::Align::Center);
    close.connect_clicked(|_| {
        with(|d| d.close());
    });
    head.pack_start(&logo, false, false, 0);
    head.pack_start(&titles, true, true, 0);
    head.pack_start(&close, false, false, 0);

    let list = gtk::Box::new(gtk::Orientation::Vertical, 10);
    list.set_valign(gtk::Align::Center);
    list.style_context().add_class("targets");
    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_vexpand(true);
    scroll.add(&list);

    let foot = label("", &["muted", "small", "foot"]);
    foot.set_xalign(0.5);
    foot.set_line_wrap(true);
    let version = label(&common::version_text(), &["version"]);
    version.set_xalign(1.0);

    panel.pack_start(&head, false, false, 0);
    panel.pack_start(&scroll, true, true, 0);
    panel.pack_start(&foot, false, false, 0);
    panel.pack_start(&version, false, false, 0);
    root.show_all();
    panel.hide();

    let css = gtk::CssProvider::new();
    if let Some(screen) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    // O próprio GTK faz o lado de destino do XDND; nós decidimos aceitar e o que fazer.
    let targets = [gtk::TargetEntry::new(
        URI_LIST,
        gtk::TargetFlags::OTHER_APP | gtk::TargetFlags::SAME_APP,
        0,
    )];
    win.drag_dest_set(gtk::DestDefaults::empty(), &targets, gdk::DragAction::COPY);
    win.connect_drag_motion(|w, ctx, x, y, time| {
        ctx.drag_status(gdk::DragAction::COPY, time);
        if with(|d| d.motion(x, y)).unwrap_or(false) {
            w.drag_get_data(ctx, &gdk::Atom::intern(URI_LIST), time);
        }
        true
    });
    win.connect_drag_leave(|_, _, _| {
        with(|d| d.leave());
    });
    win.connect_drag_drop(|w, ctx, x, y, time| {
        with(|d| {
            d.cancel_leave();
            d.dropped = Some((x, y));
        });
        w.drag_get_data(ctx, &gdk::Atom::intern(URI_LIST), time);
        true
    });
    win.connect_drag_data_received(|_, ctx, _, _, data, _, time| {
        let paths: Vec<PathBuf> = data
            .uris()
            .iter()
            .filter_map(|u| glib::filename_from_uri(u).ok().map(|(p, _)| p))
            .collect();
        if let Some(ok) = with(|d| d.received(paths)).flatten() {
            ctx.drag_finish(ok, false, time);
        }
    });

    Drawer {
        app: app.clone(),
        win,
        strip,
        panel,
        list,
        what,
        foot,
        css,
        dark: None,
        cards: Vec::new(),
        area: gdk::Rectangle::new(0, 0, 1, 1),
        peers: Vec::new(),
        open: false,
        dragging: false,
        paths: Vec::new(),
        asked: false,
        dropped: None,
        hover: None,
        jobs: Jobs::default(),
        leave_timer: None,
        close_timer: None,
    }
}

impl Drawer {
    fn drag_started(&mut self, x: i32, y: i32) {
        self.dragging = true;
        self.asked = false;
        // Sem isto, um arraste sem `uri-list` logo após um envio reenviaria os arquivos anteriores.
        self.paths.clear();
        self.cancel_close();
        self.reload(); // aparelhos e tema podem ter mudado desde o último arraste
        if self.win.is_visible() {
            return; // envio anterior ainda na tela: segue onde está
        }
        self.area = monitor_at(x, y);
        self.set_open(false);
        // Tamanho fixo: com `set_resizable(false)` o GTK ignoraria `resize` e encolheria a janela.
        self.win.set_size_request(DRAWER_W, self.area.height());
        self.place();
        self.win.show();
        // Reposiciona depois de mapeada: quem iniciou o arraste guarda a geometria das janelas e
        // só a atualiza com um ConfigureNotify posterior ao mapeamento.
        glib::timeout_add_local_once(Duration::from_millis(150), || {
            with(|d| d.place());
        });
    }

    fn place(&self) {
        let visible = if self.open { DRAWER_W } else { STRIP_W };
        let a = &self.area;
        self.win.move_(a.x() + a.width() - visible, a.y());
    }

    fn set_open(&mut self, open: bool) {
        if self.open == open {
            return;
        }
        self.open = open;
        let sc = self.win.style_context();
        if open {
            sc.add_class("open");
        } else {
            sc.remove_class("open");
        }
        self.strip.set_visible(!open);
        self.panel.set_visible(open);
        self.place();
        if open {
            self.draw();
        }
    }

    /// Ponteiro sobre a janela. Devolve se é hora de pedir a lista do que está sendo arrastado.
    fn motion(&mut self, x: i32, y: i32) -> bool {
        self.cancel_leave();
        self.cancel_close();
        self.set_open(true);
        let id = self.target_at(x, y);
        self.set_hover(id);
        !std::mem::replace(&mut self.asked, true)
    }

    fn leave(&mut self) {
        self.set_hover(None);
        // O GTK também avisa "saiu" logo antes de "soltou", e mover a janela pode gerar um falso.
        self.cancel_leave();
        self.leave_timer = Some(glib::timeout_add_local_once(
            Duration::from_millis(400),
            || {
                with(|d| {
                    d.leave_timer = None;
                    if !d.busy() {
                        d.set_open(false);
                    }
                });
            },
        ));
    }

    /// Chegou a lista de arquivos. `None` se não era de uma soltura; senão, se o envio saiu
    /// (a origem é avisada: soltar fora de um cartão não conta como sucesso).
    fn received(&mut self, paths: Vec<PathBuf>) -> Option<bool> {
        if !paths.is_empty() {
            self.paths = paths;
            self.draw_what();
        }
        let (x, y) = self.dropped.take()?;
        let id = self.target_at(x, y);
        self.set_hover(None);
        let peer = id.and_then(|id| self.peers.iter().find(|p| p.id == id).cloned());
        let (Some(peer), false) = (peer, self.paths.is_empty()) else {
            if !self.busy() {
                self.set_open(false);
            }
            return Some(false);
        };
        let app = self.app.clone();
        self.jobs
            .send(&self.app, peer, self.paths.clone(), move |peer, r| {
                let _ = app.run_on_main_thread(move || {
                    with(|d| d.sent(peer, r));
                });
            });
        self.draw();
        Some(true)
    }

    fn sent(&mut self, peer: PeerView, r: Result<Vec<String>, String>) {
        self.jobs.sent(peer, r);
        self.draw();
        self.settle();
    }

    fn transfer(&mut self, t: TransferView) {
        let Some(finished) = self.jobs.transfer(t) else {
            return;
        };
        self.draw();
        if finished {
            self.settle();
        }
    }

    fn busy(&self) -> bool {
        // `dropped`: soltou, mas a origem ainda não entregou a lista (pasta grande, navegador).
        self.jobs.busy() || self.dropped.is_some()
    }

    /// Com todos os envios encerrados, fecha depois de dar tempo de ler o resultado.
    fn settle(&mut self) {
        if self.busy() {
            return;
        }
        self.maybe_close(self.jobs.settle_ms());
    }

    /// Esconde a janela quando não há arraste nem envio para mostrar.
    fn maybe_close(&mut self, ms: u64) {
        self.cancel_close();
        self.close_timer = Some(glib::timeout_add_local_once(
            Duration::from_millis(ms),
            || {
                with(|d| {
                    d.close_timer = None;
                    if !d.dragging && !d.busy() {
                        d.close();
                    }
                });
            },
        ));
    }

    /// Esconde e zera o estado para o próximo arraste.
    fn close(&mut self) {
        self.cancel_close();
        self.cancel_leave();
        self.jobs.clear();
        self.paths.clear();
        self.hover = None;
        self.dropped = None;
        self.set_open(false);
        self.win.hide();
    }

    fn cancel_leave(&mut self) {
        if let Some(t) = self.leave_timer.take() {
            t.remove();
        }
    }

    fn cancel_close(&mut self) {
        if let Some(t) = self.close_timer.take() {
            t.remove();
        }
    }

    /* ---------- desenho ---------- */

    /// Relê aparelhos e tema do motor.
    fn reload(&mut self) {
        let (peers, dark) = common::load(&self.app, system_dark);
        self.peers = peers;
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            DARK.store(dark, Ordering::Relaxed);
            let _ = self.css.load_from_data(css(dark).as_bytes());
        }
        self.draw();
    }

    fn set_hover(&mut self, id: Option<String>) {
        if self.hover != id {
            self.hover = id;
            self.draw();
        }
    }

    /// Aparelho do cartão sob o ponteiro (coordenadas da janela), se ele aceitar envio.
    fn target_at(&self, x: i32, y: i32) -> Option<String> {
        let c = self.cards.iter().find(|c| {
            let a = c.root.allocation();
            c.root
                .translate_coordinates(&self.win, 0, 0)
                .is_some_and(|(cx, cy)| {
                    x >= cx && x < cx + a.width() && y >= cy && y < cy + a.height()
                })
        })?;
        let p = self.peers.iter().find(|p| p.id == c.id)?;
        p.online.then(|| p.id.clone())
    }

    fn draw_what(&self) {
        self.what.set_text(&common::what(&self.paths));
    }

    fn draw(&mut self) {
        if !self.open {
            return;
        }
        let paired = common::paired(&self.peers);
        // Recria os cartões só quando a lista muda: recriar sob o ponteiro apagaria o destaque.
        let same = paired.len() == self.cards.len()
            && paired.iter().zip(&self.cards).all(|(p, c)| p.id == c.id);
        if !same || paired.is_empty() {
            for w in self.list.children() {
                self.list.remove(&w);
            }
            self.cards = paired.iter().map(card).collect();
            for c in &self.cards {
                self.list.pack_start(&c.root, false, false, 0);
            }
            if paired.is_empty() {
                let e = label(common::EMPTY, &["muted", "empty"]);
                e.set_xalign(0.5);
                e.set_line_wrap(true);
                self.list.pack_start(&e, false, false, 0);
            }
            self.list.show_all();
        }
        for (p, c) in paired.iter().zip(&self.cards) {
            let v = self.jobs.card(p, self.hover.as_deref());
            let sc = c.root.style_context();
            for k in ["off", "hover", "ok", "bad", "busy"] {
                sc.remove_class(k);
            }
            if !p.online {
                sc.add_class("off");
            }
            if v.hover {
                sc.add_class("hover");
            }
            if let Some(m) = v.mark {
                sc.add_class(match m {
                    Mark::Busy => "busy",
                    Mark::Ok => "ok",
                    Mark::Bad => "bad",
                });
            }
            c.sub.set_text(&v.sub);
            c.bar.set_visible(v.bar.is_some());
            c.frac.set(v.bar.unwrap_or(0.0));
            c.bar.queue_draw();
            c.avatar.queue_draw();
        }
        self.draw_what();
        self.foot
            .set_text(if self.busy() { common::FOOT } else { "" });
    }
}

/* ---------- peças ---------- */

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_ellipsize(pango::EllipsizeMode::End);
    for c in classes {
        l.style_context().add_class(c);
    }
    l
}

fn card(p: &PeerView) -> Card {
    let root = gtk::Grid::new();
    root.set_column_spacing(12);
    root.set_row_spacing(10);
    root.style_context().add_class("target");

    let avatar = gtk::DrawingArea::new();
    avatar.set_size_request(44, 44);
    avatar.set_valign(gtk::Align::Center);
    avatar.style_context().add_class("avatar");
    let phone = common::is_phone(&p.name);
    avatar.connect_draw(move |w, cr| {
        draw_avatar(w, cr, phone);
        glib::Propagation::Stop
    });

    let texts = gtk::Box::new(gtk::Orientation::Vertical, 2);
    texts.set_hexpand(true);
    texts.set_valign(gtk::Align::Center);
    let name = label(&p.name, &["name"]);
    let sub = label("", &["sub"]);
    texts.pack_start(&name, false, false, 0);
    texts.pack_start(&sub, false, false, 0);

    // Barra desenhada à mão: a `ProgressBar` do tema crescia até 40 px antes do primeiro progresso.
    let frac = Rc::new(Cell::new(0.0));
    let bar = gtk::DrawingArea::new();
    bar.set_no_show_all(true);
    bar.set_size_request(-1, 6);
    bar.connect_draw({
        let frac = frac.clone();
        move |w, cr| {
            draw_bar(w, cr, frac.get());
            glib::Propagation::Stop
        }
    });
    root.attach(&avatar, 0, 0, 1, 1);
    root.attach(&texts, 1, 0, 1, 1);
    root.attach(&bar, 0, 1, 2, 1);
    Card {
        id: p.id.clone(),
        root,
        avatar,
        sub,
        bar,
        frac,
    }
}

/// Quadrado com o degradê do app e o ícone (celular ou computador) em traço, como no app.
fn draw_bar(w: &gtk::DrawingArea, cr: &cairo::Context, frac: f64) {
    let (wd, ht) = (w.allocated_width() as f64, w.allocated_height() as f64);
    let sc = w.style_context();
    let ink = sc.color(sc.state());
    rounded(cr, 0.0, 0.0, wd, ht, ht / 2.0);
    cr.set_source_rgba(ink.red(), ink.green(), ink.blue(), 0.12);
    let _ = cr.fill();
    if frac > 0.0 {
        let fw = (wd * frac).max(ht);
        let (a, b) = accents(DARK.load(Ordering::Relaxed));
        let g = cairo::LinearGradient::new(0.0, 0.0, wd, 0.0);
        g.add_color_stop_rgb(0.0, a.0, a.1, a.2);
        g.add_color_stop_rgb(1.0, b.0, b.1, b.2);
        rounded(cr, 0.0, 0.0, fw, ht, ht / 2.0);
        let _ = cr.set_source(&g);
        let _ = cr.fill();
    }
}

fn draw_avatar(w: &gtk::DrawingArea, cr: &cairo::Context, phone: bool) {
    let (wd, ht) = (w.allocated_width() as f64, w.allocated_height() as f64);
    let sc = w.style_context();
    let off = w
        .parent()
        .is_some_and(|p| p.style_context().has_class("off"));
    let ink = sc.color(sc.state());
    rounded(cr, 0.0, 0.0, wd, ht, 12.0);
    if off {
        cr.set_source_rgba(ink.red(), ink.green(), ink.blue(), 0.18);
    } else {
        let (a, b) = accents(DARK.load(Ordering::Relaxed));
        let g = cairo::LinearGradient::new(0.0, 0.0, wd, ht);
        g.add_color_stop_rgb(0.0, a.0, a.1, a.2);
        g.add_color_stop_rgb(1.0, b.0, b.1, b.2);
        let _ = cr.set_source(&g);
    }
    let _ = cr.fill();

    // Ícone desenhado numa grade de 24 px, centralizado.
    cr.translate((wd - 24.0) / 2.0, (ht - 24.0) / 2.0);
    cr.set_source_rgba(ink.red(), ink.green(), ink.blue(), ink.alpha());
    cr.set_line_width(1.8);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    if phone {
        rounded(cr, 7.0, 2.5, 10.0, 19.0, 2.5);
        cr.move_to(11.0, 18.5);
        cr.line_to(13.0, 18.5);
    } else {
        rounded(cr, 3.0, 4.0, 18.0, 12.0, 2.0);
        cr.move_to(8.0, 20.0);
        cr.line_to(16.0, 20.0);
        cr.move_to(12.0, 16.0);
        cr.line_to(12.0, 20.0);
    }
    let _ = cr.stroke();
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// Monitor sob o ponteiro (coordenadas do X, em pixels do aparelho), em pixels lógicos.
fn monitor_at(x: i32, y: i32) -> gdk::Rectangle {
    let Some(dpy) = gdk::Display::default() else {
        return gdk::Rectangle::new(0, 0, 1920, 1080);
    };
    let mons: Vec<gdk::Monitor> = (0..dpy.n_monitors())
        .filter_map(|i| dpy.monitor(i))
        .collect();
    let hit = mons.iter().find(|m| {
        let (g, s) = (m.geometry(), m.scale_factor().max(1));
        let (lx, ly) = (x / s, y / s);
        lx >= g.x() && lx < g.x() + g.width() && ly >= g.y() && ly < g.y() + g.height()
    });
    hit.cloned()
        .or_else(|| dpy.primary_monitor())
        .or_else(|| mons.first().cloned())
        .map(|m| m.geometry())
        .unwrap_or_else(|| gdk::Rectangle::new(0, 0, 1920, 1080))
}

/// Tema "automático": segue o tema escuro do GTK.
fn system_dark() -> bool {
    gtk::Settings::default().is_some_and(|s| {
        s.is_gtk_application_prefer_dark_theme()
            || s.gtk_theme_name()
                .is_some_and(|n| n.to_lowercase().contains("dark"))
    })
}

fn accents(dark: bool) -> ((f64, f64, f64), (f64, f64, f64)) {
    let p = common::palette(dark);
    (common::rgb(p.accent), common::rgb(p.accent2))
}

/// As cores do app só para a janela `.edge`.
fn css(dark: bool) -> String {
    let p = common::palette(dark);
    let hex = |c: u32| format!("#{c:06x}");
    let (surface, surface2, border, text, muted) = (
        hex(p.surface),
        hex(p.surface2),
        hex(p.border),
        hex(p.text),
        hex(p.muted),
    );
    let (accent, accent2, ink, ok, bad) = (
        hex(p.accent),
        hex(p.accent2),
        hex(p.ink),
        hex(p.ok),
        hex(p.bad),
    );
    format!(
        "window.edge {{ background: transparent; color: {text}; }}
window.edge.open {{ background: {surface}; }}
window.edge .strip {{
  background-image: linear-gradient(180deg, {accent}, {accent2});
  animation: edge-pulse 1.6s ease-in-out infinite;
}}
@keyframes edge-pulse {{ 50% {{ opacity: .55; }} }}
window.edge .panel {{ border-left: 1px solid {border}; background: {surface}; }}
window.edge .head {{ padding: 16px 14px 12px; }}
window.edge .title {{ font-weight: bold; font-size: 16px; }}
window.edge .muted {{ color: {muted}; }}
window.edge .small {{ font-size: 12px; }}
window.edge .foot {{ padding: 0 14px 6px; }}
window.edge .version {{ color: {muted}; font-size: 10px; opacity: .7; padding: 0 10px 6px; }}
window.edge .targets {{ padding: 4px 12px 12px; }}
window.edge .empty {{ padding: 24px 8px; }}
window.edge button.close {{
  background: none; border: none; box-shadow: none; color: {muted};
  min-width: 28px; min-height: 28px; padding: 0; border-radius: 10px;
}}
window.edge button.close:hover {{ background: {surface2}; color: {text}; }}
window.edge .target {{
  padding: 14px; border-radius: 14px; border: 2px dashed {border}; background: {surface2};
  transition: border-color .12s ease, background-color .12s ease;
}}
window.edge .target .avatar {{ color: {ink}; }}
window.edge .target.off .avatar {{ color: {muted}; }}
window.edge .target.off {{ opacity: .5; }}
window.edge .target .name {{ font-weight: bold; }}
window.edge .target .sub {{ font-size: 12px; color: {muted}; }}
window.edge .target.hover {{ border-style: solid; border-color: {accent}; background: mix({accent}, {surface}, .88); }}
window.edge .target.hover .sub {{ color: {accent}; font-weight: bold; }}
window.edge .target.busy {{ border-style: solid; }}
window.edge .target.ok {{ border-style: solid; border-color: {ok}; }}
window.edge .target.ok .sub {{ color: {ok}; font-weight: bold; }}
window.edge .target.bad {{ border-style: solid; border-color: {bad}; }}
window.edge .target.bad .sub {{ color: {bad}; }}
"
    )
}
