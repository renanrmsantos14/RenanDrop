//! Popup animado da atualização (ui/splash.html): o ícone do app com a seta caindo na bandeja e
//! uma barra correndo, no lugar de só um texto na tela de configurações.
//!
//! Mesma ideia do RenanDock (uma janela própria cobre a troca de versão), adaptada ao atualizador
//! daqui: como é o próprio app que baixa, confere e troca o executável, não há cópia do exe em
//! pasta temporária. O processo antigo mostra o popup enquanto baixa e instala; o novo, aberto com
//! `--relaunch`, mostra o fim (o visto) por um instante e fecha sozinho.
//!
//! A animação é CSS/SVG no WebView que o app já tem: nenhum GIF ou WebP no binário. A janela não
//! tem permissão de IPC (capabilities/ só libera a "main"); o texto chega por `eval`.

use serde_json::json;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const LABEL: &str = "update-splash";
/// Quanto o fim fica na tela no processo novo.
const DONE_FOR: std::time::Duration = std::time::Duration::from_millis(1800);

/// Estado inicial da página, gravado antes de ela carregar.
fn init_script(state: &serde_json::Value) -> String {
    format!("window.__SPLASH = {state};")
}

fn open(app: &AppHandle, state: serde_json::Value) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        set(&w, &state);
        return Some(w);
    }
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("splash.html".into()))
        .title("Atualizando o RenanDrop")
        .inner_size(340.0, 260.0)
        .center()
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .initialization_script(&init_script(&state))
        .build()
        .map_err(|e| log::warn!("popup de atualização: {e}"))
        .ok()
}

fn set(w: &WebviewWindow, state: &serde_json::Value) {
    let _ = w.eval(format!("window.splashSet && splashSet({state})"));
}

/// Abre o popup do processo que vai se atualizar (`from` → `to`).
pub fn installing(app: &AppHandle, from: &str, to: &str) {
    open(
        app,
        json!({"mode": "installing", "status": format!("Baixando a versão {to}…"), "from": from, "version": to}),
    );
}

/// Troca o texto do popup já aberto (ex.: "Instalando…").
pub fn status(app: &AppHandle, text: &str) {
    if let Some(w) = app.get_webview_window(LABEL) {
        set(&w, &json!({ "status": text }));
    }
}

/// Fecha o popup (a atualização falhou; o erro aparece nas configurações).
pub fn close(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.close();
    }
}

/// No processo novo: mostra o fim com a versão e fecha sozinho.
pub fn done(app: &AppHandle, version: &str) {
    if open(
        app,
        json!({"mode": "done", "status": "Pronto! Versão nova aberta.", "version": version}),
    )
    .is_none()
    {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(DONE_FOR);
        close(&app);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estado_vai_como_json_escapado() {
        // Versão vem do release; nada nela pode sair da string JS.
        let s = init_script(&json!({"version": "1.0\"; alert(1); //"}));
        assert_eq!(s, r#"window.__SPLASH = {"version":"1.0\"; alert(1); //"};"#);
    }

    #[test]
    fn pagina_e_estilo_existem_e_se_ligam() {
        let html = include_str!("../ui/splash.html");
        assert!(html.contains(r#"href="splash.css""#) && html.contains(r#"src="splash.js""#));
        // Sem script inline: a CSP (script-src 'self') bloquearia.
        assert!(!html.contains("<script>"));
        let js = include_str!("../ui/splash.js");
        assert!(js.contains("window.splashSet") && js.contains("__SPLASH"));
        for id in ["card", "status", "ver"] {
            assert!(html.contains(&format!(r#"id="{id}""#)), "{id}");
        }
    }
}
