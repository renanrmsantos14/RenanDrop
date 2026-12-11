//! Lista rápida (Ctrl+Alt+V). Roda em um processo filho (`renandrop --clip-popup`) que nasce com
//! o atalho e morre ao fechar: o app principal não mantém a webview viva nem muda variáveis GDK.
//! Conversa por uma linha JSON por mensagem. Filho para pai: `{id, cmd, args}`. Pai para filho:
//! `{id, ok|err}` e eventos `{ev: "close"|"history"}`.

use super::{rt, sys};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, WebviewUrl, WebviewWindowBuilder, WindowEvent};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- lado do app principal

struct Live {
    /// Fila da thread que escreve no pipe do filho: ninguém mais bloqueia nele.
    tx: Sender<Value>,
    /// Janela com foco antes de abrir (Windows), para devolver o foco ao colar.
    prev: usize,
    /// `Some(colar)` depois que a pessoa escolheu um item.
    chosen: Option<bool>,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);

fn send(tx: &Sender<Value>, v: Value) {
    let _ = tx.send(v);
}

/// Única dona do pipe: o filho travado ou lento só trava esta thread, não o atalho nem os eventos.
fn spawn_writer(mut stdin: ChildStdin, rx: Receiver<Value>) {
    let _ = std::thread::Builder::new()
        .name("clip-popup-w".into())
        .spawn(move || {
            for v in rx {
                if writeln!(stdin, "{v}").and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
        });
}

fn send_live(v: Value) {
    let s = lock(&LIVE).as_ref().map(|l| l.tx.clone());
    if let Some(s) = s {
        send(&s, v);
    }
}

/// O atalho: abre a lista; com ela aberta, fecha.
pub fn toggle(_app: &AppHandle) {
    let mut g = lock(&LIVE);
    if let Some(l) = &*g {
        send(&l.tx, json!({"ev":"close"}));
        return;
    }
    let Some(r) = rt() else { return };
    if r.engine.clip().is_none() {
        return;
    }
    let prev = sys::foreground();
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = Command::new(exe);
    cmd.arg("--clip-popup")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            log::warn!("clip: não abri a lista rápida: {e}");
            return;
        }
    };
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    log::info!("clip: lista rápida aberta (pid {})", child.id());
    let (tx, wrx) = channel();
    spawn_writer(stdin, wrx);
    *g = Some(Live {
        tx: tx.clone(),
        prev,
        chosen: None,
    });
    drop(g);
    let _ = std::thread::Builder::new()
        .name("clip-popup".into())
        .spawn(move || {
            let mut rd = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match rd.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let Ok(req) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let id = req["id"].clone();
                let reply = match handle(&req) {
                    Ok(v) => json!({"id": id, "ok": v}),
                    Err(e) => json!({"id": id, "err": e}),
                };
                send(&tx, reply);
            }
            let _ = child.wait();
            let live = lock(&LIVE).take();
            log::info!("clip: lista rápida fechada");
            if let Some(Live {
                prev,
                chosen: Some(paste),
                ..
            }) = live
            {
                // a janela do filho precisa sumir antes de devolver o foco e colar
                std::thread::sleep(Duration::from_millis(180));
                sys::refocus(prev);
                if paste {
                    std::thread::sleep(Duration::from_millis(80));
                    sys::paste();
                }
            }
        });
}

pub fn close() {
    send_live(json!({"ev":"close"}));
}

pub fn history_changed() {
    send_live(json!({"ev":"history"}));
}

fn handle(req: &Value) -> Result<Value, String> {
    let r = rt().ok_or("indisponível")?;
    let clip = r.engine.clip().ok_or("área de transferência desligada")?;
    let cmd = req["cmd"].as_str().unwrap_or("");
    let a = &req["args"];
    let id = a["id"].as_str().unwrap_or("");
    match cmd {
        "history" => {
            let items = clip
                .history(
                    a["query"].as_str().unwrap_or(""),
                    a["kind"].as_str().filter(|k| !k.is_empty()),
                    60,
                )
                .map_err(|e| e.to_string())?;
            serde_json::to_value(items).map_err(|e| e.to_string())
        }
        "thumb" => Ok(super::thumb(id).map(Value::String).unwrap_or(Value::Null)),
        "choose" => {
            super::apply_item(id)?;
            let paste = a["paste"].as_bool().unwrap_or(true) && clip.settings().auto_paste;
            if let Some(l) = lock(&LIVE).as_mut() {
                l.chosen = Some(paste);
            }
            Ok(Value::Null)
        }
        "pin" => clip
            .pin(id, a["pinned"].as_bool().unwrap_or(true))
            .map(|_| Value::Null)
            .map_err(|e| e.to_string()),
        "delete" => {
            clip.delete(id).map_err(|e| e.to_string())?;
            super::forget_cached(id);
            Ok(Value::Null)
        }
        _ => Err("comando desconhecido".into()),
    }
}

// ---------------------------------------------------------------- lado do processo filho

static PENDING: Mutex<Option<HashMap<u64, Sender<Value>>>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

#[tauri::command(async)]
fn popup_rpc(cmd: String, args: Value) -> Result<Value, String> {
    let id = NEXT.fetch_add(1, SeqCst);
    let (tx, rx) = channel();
    lock(&PENDING)
        .get_or_insert_with(HashMap::new)
        .insert(id, tx);
    {
        let mut o = std::io::stdout().lock();
        let line = json!({"id": id, "cmd": cmd, "args": args});
        if let Err(e) = writeln!(o, "{line}").and_then(|_| o.flush()) {
            lock(&PENDING).get_or_insert_with(HashMap::new).remove(&id);
            return Err(e.to_string());
        }
    }
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(v) => match v.get("err").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v.get("ok").cloned().unwrap_or(Value::Null)),
        },
        Err(_) => {
            lock(&PENDING).get_or_insert_with(HashMap::new).remove(&id);
            Err("sem resposta do app".into())
        }
    }
}

#[tauri::command]
fn popup_close(app: AppHandle) {
    app.exit(0);
}

/// Lê as mensagens do pai. Sem pai (EOF), o filho não tem o que fazer: sai.
fn read_parent(app: AppHandle) {
    let _ = std::thread::Builder::new()
        .name("popup-stdin".into())
        .spawn(move || {
            let mut rd = BufReader::new(std::io::stdin());
            let mut line = String::new();
            loop {
                line.clear();
                match rd.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                match v.get("ev").and_then(Value::as_str) {
                    Some("close") => app.exit(0),
                    Some("history") => {
                        let _ = app.emit("popup", json!({"type":"history"}));
                    }
                    _ => {
                        if let Some(id) = v.get("id").and_then(Value::as_u64) {
                            let tx = lock(&PENDING).as_mut().and_then(|m| m.remove(&id));
                            if let Some(tx) = tx {
                                let _ = tx.send(v);
                            }
                        }
                    }
                }
            }
            app.exit(0);
        });
}

/// Builder do processo filho (o contexto do Tauri é gerado uma vez só, em `main`).
pub fn builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![popup_rpc, popup_close])
        .setup(|app| {
            let h = app.handle().clone();
            read_parent(h.clone());
            let w =
                WebviewWindowBuilder::new(app, "popup", WebviewUrl::App("clip-popup.html".into()))
                    .title("RenanDrop · Área de transferência")
                    .inner_size(480.0, 540.0)
                    .decorations(false)
                    .always_on_top(true)
                    .resizable(false)
                    .skip_taskbar(true)
                    .center()
                    .focused(true)
                    .build()?;
            // fecha ao perder o foco, mas só depois de tê-lo tido (alguns gerenciadores de janela
            // entregam "sem foco" antes do primeiro "com foco")
            let had = AtomicBool::new(false);
            w.on_window_event(move |e| {
                if let WindowEvent::Focused(f) = e {
                    if *f {
                        had.store(true, SeqCst);
                    } else if had.load(SeqCst) {
                        h.exit(0);
                    }
                }
            });
            Ok(())
        })
}
