// Sem console no Windows.
#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod clip;
mod control;
mod edge;
mod installer;
mod integration;
mod splash;
mod updater;

use renandrop_core::engine::Event;
use renandrop_core::store::{default_profile_dir, HistoryEntry, Settings};
use renandrop_core::{Engine, EngineOptions, PeerView, TransferView};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, DragDropEvent, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_dialog::DialogExt;

const VERSION_JSON: &str = include_str!("../version.json");

fn version() -> Value {
    static V: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    V.get_or_init(|| serde_json::from_str(VERSION_JSON).unwrap_or_default())
        .clone()
}

struct App {
    engine: Engine,
    /// Pedidos de pareamento e ofertas que ainda esperam resposta da pessoa.
    pending: Mutex<Vec<Event>>,
    /// Arquivos vindos do menu de contexto, esperando a escolha dos destinos.
    staged: Mutex<Vec<String>>,
    notified: Mutex<HashSet<String>>,
    exe: PathBuf,
    /// Argumentos com que este processo foi aberto (para reabrir igual depois de atualizar).
    argv: Vec<String>,
    /// `None` em plataforma sem binário no release.
    update_cfg: Option<updater::Cfg>,
    update: Mutex<UpdateSt>,
}

#[derive(Default)]
struct UpdateSt {
    state: updater::State,
    found: Option<renandrop_core::updater::Update>,
}

#[derive(Default)]
struct Args {
    profile: Option<PathBuf>,
    port: Option<u16>,
    name: Option<String>,
    recv: Option<PathBuf>,
    ctrl_port: Option<u16>,
    discovery_off: bool,
    hidden: bool,
    relaunch: bool,
    updated_to: Option<String>,
    no_integration: bool,
    no_edge: bool,
    send: Vec<String>,
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--profile" => a.profile = it.next().map(PathBuf::from),
            "--port" => a.port = it.next().and_then(|v| v.parse().ok()),
            "--name" => a.name = it.next(),
            "--recv" => a.recv = it.next().map(PathBuf::from),
            "--ctrl-port" => a.ctrl_port = it.next().and_then(|v| v.parse().ok()),
            "--no-discovery" => a.discovery_off = true,
            "--hidden" => a.hidden = true,
            "--relaunch" => a.relaunch = true,
            // O Velopack reabre a versão antiga se não conseguir aplicar: sem isto, o visto mentiria.
            v if v.starts_with(updater::UPDATED_TO) => {
                a.updated_to = v.strip_prefix(updater::UPDATED_TO).map(Into::into)
            }
            "--no-integration" => a.no_integration = true,
            "--no-edge" => a.no_edge = true,
            // Tudo depois de --send são caminhos (o Nemo entrega vários de uma vez).
            "--send" => {
                a.send = it.by_ref().collect();
            }
            _ => {}
        }
    }
    a
}

#[derive(Serialize)]
struct Snapshot {
    id: String,
    port: u16,
    settings: Settings,
    peers: Vec<PeerView>,
    transfers: Vec<TransferView>,
    history: Vec<HistoryEntry>,
    tailscale: String,
    pending: Vec<Event>,
    version: Value,
    update: updater::State,
}

type St<'a> = State<'a, App>;
type Res<T> = Result<T, String>;
fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[tauri::command]
fn snapshot(st: St) -> Snapshot {
    let e = &st.engine;
    Snapshot {
        id: e.id(),
        port: e.port(),
        settings: e.settings(),
        peers: e.peers(),
        transfers: e.transfers(),
        history: e.history(),
        tailscale: e.tailscale_state(),
        pending: st.pending.lock().unwrap().clone(),
        version: version(),
        update: st.update.lock().unwrap().state.clone(),
    }
}

/// Itens vindos de `--send` ou do menu de contexto; entregues uma única vez à janela.
#[tauri::command]
fn take_staged(st: St) -> Vec<String> {
    std::mem::take(&mut *st.staged.lock().unwrap())
}

#[tauri::command(async)]
fn send(st: St, peer_ids: Vec<String>, paths: Vec<String>) -> Res<Vec<String>> {
    let paths = paths.into_iter().map(PathBuf::from).collect();
    st.engine.send(&peer_ids, paths).map_err(err)
}

#[tauri::command]
fn pair(st: St, peer_id: String) -> Res<()> {
    st.engine.pair(&peer_id).map_err(err)
}

#[tauri::command(async)]
fn add_remote(st: St, text: String) -> Res<PeerView> {
    st.engine.add_remote(&text).map_err(err)
}

#[tauri::command]
fn forget_remote(st: St, id: String) -> Res<()> {
    st.engine.forget_remote(&id).map_err(err)
}

#[tauri::command]
fn rename_peer(st: St, id: String, name: String) -> Res<()> {
    st.engine.rename_peer(&id, &name).map_err(err)
}

#[tauri::command]
fn set_peer_auto_accept(st: St, id: String, value: Option<bool>) -> Res<()> {
    st.engine.set_peer_auto_accept(&id, value).map_err(err)
}

#[tauri::command]
fn set_peer_browse(st: St, id: String, value: bool) -> Res<()> {
    st.engine.set_peer_browse(&id, value).map_err(err)
}

/// Pastas liberadas: devolvem a lista atualizada para a gaveta de configurações.
#[tauri::command]
fn share_dir(st: St, path: String) -> Res<Vec<renandrop_core::browse::SharedDir>> {
    st.engine.share_dir(&PathBuf::from(path)).map_err(err)?;
    Ok(st.engine.settings().shared_dirs)
}

#[tauri::command]
fn unshare_dir(st: St, id: String) -> Res<Vec<renandrop_core::browse::SharedDir>> {
    st.engine.unshare_dir(&id).map_err(err)?;
    Ok(st.engine.settings().shared_dirs)
}

#[tauri::command]
fn unpair(st: St, id: String) -> Res<()> {
    st.engine.unpair(&id).map_err(err)
}

#[tauri::command]
fn confirm_pair(st: St, req_id: String, ok: bool, clip: bool) {
    st.pending
        .lock()
        .unwrap()
        .retain(|e| !matches!(e, Event::PairPrompt { req_id: r, .. } if *r == req_id));
    st.engine.confirm_pair(&req_id, ok, clip);
}

#[tauri::command]
fn respond_offer(st: St, tid: String, accept: bool) {
    st.pending
        .lock()
        .unwrap()
        .retain(|e| !matches!(e, Event::Offer { tid: t, .. } if *t == tid));
    st.engine.respond_offer(&tid, accept);
}

#[tauri::command]
fn cancel(st: St, id: String) {
    st.engine.cancel(&id);
}

#[tauri::command(async)]
fn retry(st: St, id: String) -> Res<()> {
    st.engine.retry(&id).map_err(err)
}

#[tauri::command]
fn clear_finished(st: St) {
    st.engine.clear_finished();
}

#[tauri::command]
fn clear_history(st: St) {
    st.engine.clear_history();
}

#[tauri::command]
fn rescan(st: St) {
    st.engine.rescan();
}

#[tauri::command(async)]
fn update_settings(st: St, patch: Value) -> Res<Settings> {
    let old = st.engine.settings().autostart;
    // Aplica no sistema antes de gravar: se falhar, a configuração não fica dizendo o contrário.
    if let Some(v) = patch.get("autostart").and_then(Value::as_bool) {
        if v != old {
            integration::set_autostart(&installer::preferred(&st.exe), v).map_err(err)?;
        }
    }
    let text = |k: &str| {
        patch
            .get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let flag = |k: &str| patch.get(k).and_then(Value::as_bool);
    let s = st
        .engine
        .update_settings(|s| {
            if let Some(v) = text("device_name") {
                s.device_name = v;
            }
            if let Some(v) = text("recv_dir") {
                s.recv_dir = v.into();
            }
            if let Some(v) =
                text("theme").filter(|t| matches!(t.as_str(), "auto" | "light" | "dark"))
            {
                s.theme = v;
            }
            if let Some(v) = patch.get("lanes").and_then(Value::as_u64) {
                s.lanes = v.clamp(1, 8) as u32;
            }
            if let Some(v) = flag("auto_accept") {
                s.auto_accept = v;
            }
            if let Some(v) = flag("autostart") {
                s.autostart = v;
            }
            if let Some(v) = flag("notifications") {
                s.notifications = v;
            }
            if let Some(v) = flag("tailscale") {
                s.tailscale = v;
            }
            if let Some(v) = flag("auto_update") {
                s.auto_update = v;
            }
        })
        .map_err(err)?;
    Ok(s)
}

fn current_version() -> String {
    version()["version"].as_str().unwrap_or("0.0.0").to_string()
}

fn set_update_state(
    app: &AppHandle,
    state: updater::State,
    found: Option<renandrop_core::updater::Update>,
) {
    let st = app.state::<App>();
    {
        let mut u = st.update.lock().unwrap();
        u.state = state.clone();
        u.found = found;
    }
    if app.get_webview_window("main").is_some() {
        let _ = app.emit("rd", serde_json::json!({"type":"update","update":state}));
    }
}

/// Registra a falha na tela de configurações e devolve a mensagem.
fn update_failed(app: &AppHandle, message: String) -> String {
    set_update_state(
        app,
        updater::State::Error {
            message: message.clone(),
        },
        None,
    );
    message
}

/// Consulta o GitHub e guarda o resultado. Não mexe se uma instalação está em andamento.
fn run_update_check(app: &AppHandle) -> updater::State {
    let st = app.state::<App>();
    let Some(cfg) = st.update_cfg.clone() else {
        let message = "Atualização automática indisponível nesta plataforma.".to_string();
        return updater::State::Error {
            message: update_failed(app, message),
        };
    };
    {
        let mut u = st.update.lock().unwrap();
        if matches!(
            u.state,
            updater::State::Installing | updater::State::Checking
        ) {
            return u.state.clone();
        }
        // Dentro do lock: duas verificações não passam juntas.
        u.state = updater::State::Checking;
    }
    set_update_state(app, updater::State::Checking, None);
    let (state, found) = match updater::check(&cfg) {
        Ok(Some(u)) => (
            updater::State::Available {
                version: u.version.clone(),
            },
            Some(u),
        ),
        Ok(None) => (updater::State::UpToDate, None),
        Err(e) => {
            log::warn!("atualização: {e:#}");
            (
                updater::State::Error {
                    message: format!("Não foi possível verificar: {e}"),
                },
                None,
            )
        }
    };
    set_update_state(app, state.clone(), found);
    state
}

#[tauri::command(async)]
fn check_update(app: AppHandle) -> updater::State {
    run_update_check(&app)
}

/// Baixa, confere a assinatura, troca o executável (ou, no app instalado, entrega o pacote ao
/// Velopack) e reabre o app. Em qualquer falha nada é instalado.
#[tauri::command(async)]
fn install_update(app: AppHandle) -> Res<()> {
    let st = app.state::<App>();
    let (cfg, found) = {
        let mut u = st.update.lock().unwrap();
        let Some(found) = u.found.clone() else {
            return Err("Nenhuma atualização para instalar. Procure de novo.".into());
        };
        if matches!(u.state, updater::State::Installing) {
            return Err("A instalação já está em andamento.".into());
        }
        if matches!(u.state, updater::State::Checking) {
            return Err("Procurando atualização; tente de novo em instantes.".into());
        }
        u.state = updater::State::Installing;
        (
            st.update_cfg.clone().ok_or("Atualização indisponível.")?,
            found,
        )
    };
    set_update_state(&app, updater::State::Installing, Some(found.clone()));
    splash::installing(&app, &cfg.current, &found.version);
    let hidden = || app.get_webview_window("main").is_none();
    let root = installer::root(&st.exe);
    let installed = updater::download_verified(&cfg, &found).and_then(|bin| {
        splash::status(&app, "Instalando…");
        match &root {
            Some(root) => {
                installer::stage(root, &found.asset, &bin)?;
                let mut args = updater::relaunch_args(&st.argv, hidden());
                args.push(format!("{}{}", updater::UPDATED_TO, found.version));
                installer::apply_on_exit(&found.asset, &args)
            }
            None => updater::replace_exe(&st.exe, &bin),
        }
    });
    if let Err(e) = installed {
        log::warn!("atualização descartada: {e:#}");
        splash::close(&app);
        return Err(update_failed(
            &app,
            format!("Atualização não instalada: {e}"),
        ));
    }
    splash::status(&app, "Reiniciando…");
    if root.is_some() {
        // O Velopack espera este processo sair, aplica o pacote e reabre o app.
        quit_app(&app);
        return Ok(());
    }
    if let Err(e) = updater::relaunch(&st.exe, &st.argv, hidden()) {
        splash::close(&app);
        return Err(update_failed(
            &app,
            format!(
                "Atualizado para a versão {}; abra o RenanDrop de novo ({e}).",
                found.version
            ),
        ));
    }
    quit_app(&app);
    Ok(())
}

/// Procura ao iniciar (com o app já de pé) e a cada 6 h, se a opção estiver ligada.
fn spawn_update_checker(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(20));
        loop {
            if app.state::<App>().engine.settings().auto_update {
                run_update_check(&app);
            }
            std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
        }
    });
}

#[tauri::command]
async fn pick_paths(app: AppHandle, folder: bool) -> Vec<String> {
    let d = app.dialog().file();
    let picked = if folder {
        d.blocking_pick_folder().map(|p| vec![p])
    } else {
        d.blocking_pick_files()
    };
    picked
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
        .collect()
}

#[tauri::command]
async fn pick_recv_dir(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.display().to_string())
}

#[tauri::command]
fn open_path(path: String) {
    integration::open(&PathBuf::from(path));
}

#[tauri::command]
fn reveal_path(path: String) {
    integration::reveal(&PathBuf::from(path));
}

fn quit_app(app: &AppHandle) {
    clip::clean_exit();
    app.state::<App>().engine.shutdown();
    app.exit(0);
}

#[tauri::command]
fn quit(app: AppHandle) {
    quit_app(&app);
}

/// Abre a janela (ou traz a que já existe). A janela é criada sob demanda e destruída ao fechar:
/// com ela fechada o app fica só com o motor e a bandeja, e a memória do WebView é devolvida.
fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let built = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("RenanDrop")
        .inner_size(480.0, 760.0)
        .min_inner_size(380.0, 520.0)
        .center()
        .build();
    match built {
        Ok(w) => {
            let a = app.clone();
            w.on_window_event(move |e| {
                if let WindowEvent::DragDrop(d) = e {
                    // Windows entrega a posição em pixels físicos (divide pela escala); no Linux
                    // (GTK) o wry já entrega pixels lógicos, então a escala é 1.
                    #[cfg(windows)]
                    let scale = a
                        .get_webview_window("main")
                        .and_then(|w| w.scale_factor().ok())
                        .filter(|s| *s > 0.0)
                        .unwrap_or(1.0);
                    #[cfg(not(windows))]
                    let scale = 1.0_f64;
                    let at = |p: &tauri::PhysicalPosition<f64>| (p.x / scale, p.y / scale);
                    let ev = match d {
                        DragDropEvent::Enter { position, .. }
                        | DragDropEvent::Over { position } => {
                            let (x, y) = at(position);
                            serde_json::json!({"type":"drag","over":true,"x":x,"y":y})
                        }
                        DragDropEvent::Leave => serde_json::json!({"type":"drag","over":false}),
                        DragDropEvent::Drop { paths, position } => {
                            let (x, y) = at(position);
                            serde_json::json!({"type":"drop","paths":paths,"x":x,"y":y})
                        }
                        _ => return,
                    };
                    // Enquanto o arquivo está sobre a janela, cada movimento é emitido: o JS
                    // descobre o cartão sob o cursor e só redesenha quando ele muda.
                    let _ = a.emit("rd", ev);
                }
            });
        }
        Err(e) => log::error!("não consegui abrir a janela: {e}"),
    }
}

fn stage(app: &AppHandle, paths: Vec<String>) {
    if !paths.is_empty() {
        app.state::<App>().staged.lock().unwrap().extend(paths);
        let _ = app.emit("rd", serde_json::json!({"type":"staged"}));
    }
    show_window(app);
}

fn notify(app: &AppHandle, t: &TransferView) {
    let st = app.state::<App>();
    let s = st.engine.settings();
    if !s.notifications
        || !t.finished
        || !st
            .notified
            .lock()
            .unwrap()
            .insert(format!("{}:{}", t.id, t.state))
    {
        return;
    }
    let recv = t.dir == "recv";
    let (title, ok) = match (t.state.as_str(), recv) {
        ("done", true) => (format!("Recebido de {}", t.peer_name), true),
        ("done", false) => (format!("Enviado para {}", t.peer_name), true),
        ("failed", _) => (format!("Falha na transferência com {}", t.peer_name), false),
        _ => return,
    };
    let body = if ok {
        t.summary.clone()
    } else {
        t.error.clone().unwrap_or_else(|| t.summary.clone())
    };
    let target = t
        .path
        .clone()
        .map(PathBuf::from)
        .unwrap_or_else(|| s.recv_dir.clone());
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.summary(&title)
            .body(&body)
            .icon("document-send")
            .appname("RenanDrop");
        if recv && ok {
            n.action("open", "Abrir")
                .action("folder", "Mostrar na pasta");
        }
        let Ok(h) = n.show() else { return };
        #[cfg(all(unix, not(target_os = "macos")))]
        if recv && ok {
            h.wait_for_action(|a| match a {
                "open" => integration::open(&target),
                "folder" => integration::reveal(&target),
                _ => {}
            });
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let _ = (h, target);
    });
}

fn on_event(app: &AppHandle, ev: Event) {
    let st = app.state::<App>();
    match &ev {
        Event::PairPrompt { .. } | Event::Offer { .. } => {
            st.pending.lock().unwrap().push(ev.clone());
            show_window(app);
        }
        Event::PairDone { .. } => st
            .pending
            .lock()
            .unwrap()
            .retain(|e| !matches!(e, Event::PairPrompt { .. })),
        Event::Transfer(t) => {
            // A oferta de recebimento perdeu o sentido (aceita, recusada, expirou ou o remetente saiu).
            if t.dir == "recv" && t.state != "waiting" {
                st.pending
                    .lock()
                    .unwrap()
                    .retain(|e| !matches!(e, Event::Offer { tid, .. } if *tid == t.id));
            }
            if t.finished {
                notify(app, t);
            }
        }
        _ => {}
    }
    edge::on_event(app, &ev);
    // Com as janelas fechadas (estado normal do app) ninguém escuta: não serializa à toa.
    if !app.webview_windows().is_empty() {
        let _ = app.emit("rd", &ev);
    }
}

/// Log em arquivo, só quando `RENANDROP_LOG_FILE` aponta para um (testes ponta a ponta). Sem a
/// variável o app não escreve log nenhum, como antes.
struct FileLog(Mutex<std::fs::File>);

impl log::Log for FileLog {
    fn enabled(&self, m: &log::Metadata) -> bool {
        // Info só do próprio app; das bibliotecas, apenas avisos e erros.
        m.level() <= log::Level::Warn
            || (m.level() <= log::Level::Info && m.target().starts_with("renandrop"))
    }
    fn log(&self, r: &log::Record) {
        use std::io::Write;
        if self.enabled(r.metadata()) {
            let _ = writeln!(self.0.lock().unwrap(), "{} {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

fn init_log() {
    let Some(path) = std::env::var_os("RENANDROP_LOG_FILE") else {
        return;
    };
    if let Ok(f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        if log::set_boxed_logger(Box::new(FileLog(Mutex::new(f)))).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
    }
}

fn main() {
    init_log();
    // Primeiro de tudo: chamado pelo instalador, o processo faz o gancho e sai aqui.
    if !std::env::args().any(|a| a == "--clip-popup") {
        installer::startup();
    }
    // O contexto do Tauri é gerado uma vez só: serve ao app e à lista rápida (processo filho).
    let context = tauri::generate_context!();
    if std::env::args().any(|a| a == "--clip-popup") {
        match clip::popup::builder().build(context) {
            Ok(app) => app.run(|_, _| {}),
            Err(e) => {
                eprintln!("lista rápida não abriu: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let args = parse_args();
    let profile = args.profile.clone().unwrap_or_else(default_profile_dir);
    let clip_profile = profile.clone();
    let exe = std::env::current_exe().unwrap_or_default();
    let ctrl_port = args.ctrl_port.unwrap_or(control::DEFAULT_PORT);
    if args.relaunch {
        // Veio de uma atualização: o processo anterior ainda está saindo e segura a porta.
        control::wait_free(ctrl_port, std::time::Duration::from_secs(15));
    }
    if !args.no_integration {
        installer::take_over(&exe, ctrl_port);
    }
    // Só depois da espera: no Windows o `.old` é o executável do processo anterior até ele sair.
    updater::cleanup_old(&exe, if args.relaunch { 20 } else { 1 });

    // Sem token gravado o canal de controle fica desligado: token vazio aceitaria qualquer processo.
    let token = control::token(&profile).ok();
    let listener = match &token {
        Some(t) => match control::claim(
            ctrl_port,
            &control::Msg {
                token: t.clone(),
                paths: args.send.clone(),
                cmd: None,
            },
        ) {
            control::Claim::Forwarded => return,
            control::Claim::First(l) => Some(l),
            control::Claim::None => None,
        },
        None => None,
    };

    let (engine, rx) = match Engine::start(EngineOptions {
        profile,
        port: args.port,
        name: args.name,
        recv_dir: args.recv,
        discovery: !args.discovery_off,
    }) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("RenanDrop não conseguiu iniciar: {e:#}");
            std::process::exit(1);
        }
    };

    let autostart = engine.settings().autostart;
    if !args.no_integration {
        let exe = installer::preferred(&exe);
        std::thread::spawn(move || {
            if let Err(e) = integration::install_context_menu(&exe) {
                log::warn!("menu de contexto: {e}");
            }
            if let Err(e) = integration::set_autostart(&exe, autostart) {
                log::warn!("início com o sistema: {e}");
            }
        });
    }

    let update_cfg = updater::Cfg::production(&current_version()).map(|mut c| {
        if installer::root(&exe).is_some() {
            c.asset = installer::PACKAGE.into();
        }
        c
    });
    let start_paths = args.send;
    let edge_on = !args.no_edge;
    let hidden = args.hidden && start_paths.is_empty();
    let updated = args.relaunch
        && args
            .updated_to
            .as_ref()
            .is_none_or(|v| *v == current_version());
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(App {
            engine,
            pending: Mutex::new(Vec::new()),
            staged: Mutex::new(Vec::new()),
            notified: Mutex::new(HashSet::new()),
            exe,
            argv: std::env::args().skip(1).collect(),
            update_cfg,
            update: Mutex::new(UpdateSt::default()),
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            take_staged,
            send,
            pair,
            add_remote,
            forget_remote,
            rename_peer,
            set_peer_auto_accept,
            set_peer_browse,
            share_dir,
            unshare_dir,
            unpair,
            confirm_pair,
            respond_offer,
            cancel,
            retry,
            clear_finished,
            clear_history,
            rescan,
            update_settings,
            clip::cmds::clip_state,
            clip::cmds::clip_history,
            clip::cmds::clip_thumb,
            clip::cmds::clip_copy,
            clip::cmds::clip_pin,
            clip::cmds::clip_delete,
            clip::cmds::clip_clear,
            clip::cmds::clip_settings,
            clip::cmds::clip_set_settings,
            clip::cmds::clip_set_paused,
            clip::cmds::clip_device,
            clip::cmds::clip_retry,
            clip::cmds::clip_legacy_import,
            clip::cmds::clip_legacy_undo,
            check_update,
            install_update,
            pick_paths,
            pick_recv_dir,
            open_path,
            reveal_path,
            quit,
        ])
        .setup(move |app| {
            let h = app.handle().clone();
            std::thread::spawn({
                let h = h.clone();
                move || {
                    for ev in rx {
                        on_event(&h, ev);
                    }
                }
            });
            if let (Some(l), Some(token)) = (listener, token) {
                let h = h.clone();
                control::serve(l, token, move |m| match m.cmd {
                    // Só em build de depuração (teste ponta a ponta do instalador).
                    Some(c) if cfg!(debug_assertions) && c == "update-install" => {
                        let h = h.clone();
                        std::thread::spawn(move || {
                            run_update_check(&h);
                            if let Err(e) = install_update(h) {
                                log::warn!("update-install: {e}");
                            }
                        });
                        None
                    }
                    Some(c) => Some(clip::control(&c).to_string()),
                    // Responde antes de abrir a janela: a primeira leva segundos no Windows, e quem
                    // espera desiste e segue como um segundo RenanDrop aberto.
                    None => {
                        let h = h.clone();
                        std::thread::spawn(move || stage(&h, m.paths));
                        None
                    }
                });
            }
            if updated {
                // Veio de uma atualização: o popup do processo anterior termina aqui, com o visto.
                splash::done(&h, &current_version());
            }
            spawn_update_checker(h.clone());
            let clip_engine = h.state::<App>().engine.clone();
            clip::start(&h, clip_engine, clip_profile);
            if edge_on {
                edge::spawn(&h);
            }
            if let Err(e) = build_tray(app.handle()) {
                log::warn!("bandeja indisponível: {e}");
            }
            if !hidden {
                stage(&h, start_paths);
            }
            Ok(())
        })
        .build(context)
        .expect("erro ao iniciar o RenanDrop");

    app.run(|_, e| match e {
        // Fechar a janela não encerra o app: ele segue na bandeja recebendo arquivos.
        RunEvent::ExitRequested { api, code, .. } => {
            if code.is_none() {
                api.prevent_exit();
            }
        }
        // Toda saída limpa, inclusive a da atualização, apaga o marcador de subida da clip.
        RunEvent::Exit => clip::clean_exit(),
        _ => {}
    });
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Abrir RenanDrop", true, None::<&str>)?;
    let folder = MenuItem::with_id(
        app,
        "folder",
        "Abrir pasta de recebidos",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(
        app,
        "clip_pause",
        "Pausar área de transferência",
        true,
        false,
        None::<&str>,
    )?;
    clip::set_tray_item(pause.clone());
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &folder, &pause, &sep, &quit])?;
    TrayIconBuilder::with_id("main")
        .icon(tauri::image::Image::from_bytes(include_bytes!(
            "../icons/tray.png"
        ))?)
        .tooltip("RenanDrop")
        .menu(&menu)
        // Clique esquerdo abre a janela; o menu fica no clique direito. No Linux
        // (AppIndicator) o ícone não recebe clique e o menu continua sendo o caminho.
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                show_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show_window(app),
            "folder" => {
                let dir = app.state::<App>().engine.settings().recv_dir;
                let _ = std::fs::create_dir_all(&dir);
                integration::open(&dir);
            }
            "clip_pause" => clip::toggle_pause(),
            "quit" => quit_app(app),
            _ => {}
        })
        .build(app)?;
    // O aviso de espera pode ter surgido antes do ícone.
    clip::sync_tray();
    Ok(())
}
