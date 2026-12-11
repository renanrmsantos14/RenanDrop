//! Linux (X11, inclusive via XWayland): o XFixes avisa a troca de dono da seleção CLIPBOARD, sem
//! polling. Eco: a alteração feita pelo próprio app (dono da seleção = janela do app) é ignorada.

use super::board::Kind;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    self, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

/// Janelas que já foram dono da seleção por ordem deste app (as últimas).
static OWN_OWNERS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static APPLYING: AtomicBool = AtomicBool::new(false);

fn atom(c: &RustConnection, name: &str) -> Option<u32> {
    Some(
        c.intern_atom(false, name.as_bytes())
            .ok()?
            .reply()
            .ok()?
            .atom,
    )
}

fn clipboard_owner() -> Option<u32> {
    let (c, _) = RustConnection::connect(None).ok()?;
    let cb = atom(&c, "CLIPBOARD")?;
    let o = c.get_selection_owner(cb).ok()?.reply().ok()?.owner;
    (o != 0).then_some(o)
}

/// Guarda aberta durante uma aplicação feita por este app; ao fechar, anota quem virou dono.
pub struct OwnChange;

impl OwnChange {
    pub fn begin() -> Self {
        APPLYING.store(true, SeqCst);
        OwnChange
    }
}

impl Drop for OwnChange {
    fn drop(&mut self) {
        if let Some(o) = clipboard_owner() {
            let mut v = OWN_OWNERS.lock().unwrap_or_else(|e| e.into_inner());
            v.retain(|x| *x != o);
            v.push(o);
            if v.len() > 8 {
                v.remove(0);
            }
        }
        APPLYING.store(false, SeqCst);
    }
}

fn is_own(owner: u32) -> bool {
    OWN_OWNERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&owner)
}

fn proc_name(pid: u32) -> Option<String> {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()?
        .trim()
        .to_string();
    let cmd = std::fs::read(format!("/proc/{pid}/cmdline"))
        .ok()
        .and_then(|b| {
            b.split(|&x| x == 0)
                .next()
                .map(|s| String::from_utf8_lossy(s).into_owned())
        })
        .unwrap_or_default();
    let base = cmd.rsplit('/').next().unwrap_or("").to_string();
    Some(format!("{comm} {base}"))
}

/// Formatos (TARGETS) oferecidos pelo dono atual da seleção.
fn targets(c: &RustConnection, win: u32, clipboard: u32) -> Vec<String> {
    let (Some(t), Some(prop)) = (atom(c, "TARGETS"), atom(c, "RENANDROP_TARGETS")) else {
        return vec![];
    };
    if c.convert_selection(win, clipboard, t, prop, CURRENT_TIME)
        .is_err()
        || c.flush().is_err()
    {
        return vec![];
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(600) {
        match c.poll_for_event() {
            Ok(Some(Event::SelectionNotify(n))) if n.requestor == win => {
                if n.property == 0 {
                    return vec![];
                }
                let Ok(Ok(r)) = c
                    .get_property(true, win, prop, AtomEnum::ATOM, 0, 1024)
                    .map(|x| x.reply())
                else {
                    return vec![];
                };
                return r
                    .value32()
                    .map(|it| {
                        it.filter_map(|a| {
                            c.get_atom_name(a)
                                .ok()?
                                .reply()
                                .ok()
                                .map(|n| String::from_utf8_lossy(&n.name).into_owned())
                        })
                        .collect()
                    })
                    .unwrap_or_default();
            }
            Ok(Some(_)) => {}
            Ok(None) => std::thread::sleep(Duration::from_millis(8)),
            Err(_) => return vec![],
        }
    }
    vec![]
}

/// `handler(tipo, app de origem, sensível, ainda_vale)` é chamado a cada cópia feita por outro
/// programa. `ainda_vale()` diz se o dono da seleção continua o da notificação: o handler a confere
/// antes e depois de ler, e descarta o que leu se mudou.
pub fn watch(handler: impl Fn(Kind, Option<String>, bool, &dyn Fn() -> bool) + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name("clip-watch".into())
        .spawn(move || {
            if let Err(e) = run(handler) {
                log::warn!("área de transferência: observador parou: {e}");
            }
        });
}

fn run(
    handler: impl Fn(Kind, Option<String>, bool, &dyn Fn() -> bool),
) -> Result<(), Box<dyn std::error::Error>> {
    let (c, n) = RustConnection::connect(None)?;
    let root = c.setup().roots.get(n).ok_or("sem tela")?.root;
    let win = c.generate_id()?;
    c.create_window(
        COPY_DEPTH_FROM_PARENT,
        win,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?;
    let clipboard = atom(&c, "CLIPBOARD").ok_or("sem atom CLIPBOARD")?;
    let pid_atom = atom(&c, "_NET_WM_PID");
    c.xfixes_query_version(5, 0)?.reply()?;
    c.xfixes_select_selection_input(
        win,
        clipboard,
        xfixes::SelectionEventMask::SET_SELECTION_OWNER,
    )?;
    c.flush()?;
    let me = std::process::id();
    // Dono novo visto depois da leitura de uma cópia: é tratado na volta, sem esperar o evento
    // (que `targets` pode ter engolido enquanto esperava a resposta).
    let mut carry: Option<u32> = None;
    loop {
        let first = match carry.take() {
            Some(o) => o,
            None => {
                let Event::XfixesSelectionNotify(ev) = c.wait_for_event()? else {
                    continue;
                };
                if ev.selection != clipboard || ev.owner == 0 {
                    continue;
                }
                ev.owner
            }
        };
        // junta rajadas (gerenciadores de área de transferência reafirmam a posse)
        std::thread::sleep(Duration::from_millis(120));
        let mut owner = first;
        while let Some(e) = c.poll_for_event()? {
            if let Event::XfixesSelectionNotify(e2) = e {
                owner = e2.owner;
            }
        }
        if owner == 0 {
            continue;
        }
        // uma aplicação do app em andamento: espera terminar para saber quem é o dono
        let t0 = Instant::now();
        while APPLYING.load(SeqCst) && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        if is_own(owner) {
            continue; // fomos nós que aplicamos
        }
        let pid = pid_atom.and_then(|a| {
            c.get_property(false, owner, a, AtomEnum::CARDINAL, 0, 1)
                .ok()?
                .reply()
                .ok()?
                .value32()?
                .next()
        });
        if pid == Some(me) {
            continue;
        }
        let app = pid.and_then(proc_name);
        let t = targets(&c, win, clipboard);
        let sensitive = t.iter().any(|x| x == "x-kde-passwordManagerHint");
        let has = |names: &[&str]| t.iter().any(|x| names.contains(&x.as_str()));
        let kind = if has(&["text/uri-list", "x-special/gnome-copied-files"]) {
            Kind::Files
        } else if has(&["image/png"]) {
            Kind::Image
        } else {
            Kind::Text
        };
        let ainda_vale = move || clipboard_owner() == Some(owner);
        handler(kind, app, sensitive, &ainda_vale);
        // Se a seleção trocou de dono nesse meio-tempo, a cópia nova também tem que ser lida.
        if let Some(now) = clipboard_owner().filter(|o| *o != owner) {
            carry = Some(now);
        }
    }
}

/// Janela com foco agora (não usada no X11: o foco volta sozinho ao fechar o seletor).
pub fn foreground() -> usize {
    0
}
pub fn refocus(_w: usize) {}

/// Ctrl+V sintético (XTEST) na janela com foco.
pub fn paste() {
    let r = (|| -> Result<(), Box<dyn std::error::Error>> {
        let (c, n) = RustConnection::connect(None)?;
        let root = c.setup().roots.get(n).ok_or("sem tela")?.root;
        let (min, max) = (c.setup().min_keycode, c.setup().max_keycode);
        let map = c.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let per = map.keysyms_per_keycode as usize;
        if per == 0 {
            return Err("sem mapa de teclado".into());
        }
        let find = |sym: u32| {
            map.keysyms
                .chunks(per)
                .position(|k| k.contains(&sym))
                .map(|i| min + i as u8)
        };
        let (ctrl, v) = (
            find(0xffe3).ok_or("sem Control_L")?,
            find(0x76).ok_or("sem v")?,
        );
        for (ty, key) in [
            (xproto::KEY_PRESS_EVENT, ctrl),
            (xproto::KEY_PRESS_EVENT, v),
            (xproto::KEY_RELEASE_EVENT, v),
            (xproto::KEY_RELEASE_EVENT, ctrl),
        ] {
            c.xtest_fake_input(ty, key, 0, root, 0, 0, 0)?;
        }
        c.flush()?;
        c.get_input_focus()?.reply()?;
        Ok(())
    })();
    if let Err(e) = r {
        log::warn!("área de transferência: não consegui colar: {e}");
    }
}
