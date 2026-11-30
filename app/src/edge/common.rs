//! O que a gaveta faz igual no Linux (GTK) e no Windows (Win32): envios, textos e cores.
//! Nada aqui desenha; cada lado só traduz isto para os seus widgets.

use crate::App;
use renandrop_core::{PeerView, TransferView};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

/// Larguras em pixels lógicos.
pub const STRIP_W: i32 = 6;
pub const DRAWER_W: i32 = 320;

pub const TITLE: &str = "Enviar para";
pub const EMPTY: &str = "Nenhum aparelho pareado. Abra o RenanDrop para parear.";
pub const LOGO: &[u8] = include_bytes!("../../ui/logo.png");
pub const FOOT: &str = "Pode fechar: o envio continua na bandeja.";

pub struct Job {
    tid: String,
    peer: PeerView,
    t: Option<TransferView>,
}

/// Envios que saíram da gaveta.
#[derive(Default)]
pub struct Jobs {
    list: Vec<Job>,
    /// Chamadas a `send` ainda sem resposta (a varredura de uma pasta grande demora).
    sending: u32,
    /// Avisos de transferência chegados antes da resposta de `send`.
    early: Vec<TransferView>,
}

/// Estado visual do cartão de um aparelho.
pub struct CardView {
    pub sub: String,
    pub hover: bool,
    pub mark: Option<Mark>,
    /// Fração da barra de progresso; `None` esconde a barra.
    pub bar: Option<f64>,
}

#[derive(Clone, Copy)]
pub enum Mark {
    Busy,
    Ok,
    Bad,
}

impl Jobs {
    /// Manda numa thread à parte; `done` recebe a resposta de `send`, também fora da thread da gaveta.
    pub fn send(
        &mut self,
        app: &AppHandle,
        peer: PeerView,
        paths: Vec<PathBuf>,
        done: impl FnOnce(PeerView, Result<Vec<String>, String>) + Send + 'static,
    ) {
        log::info!(
            "gaveta da borda: envio iniciado ({} itens para {})",
            paths.len(),
            peer.name
        );
        self.sending += 1;
        let (app, ids) = (app.clone(), vec![peer.id.clone()]);
        std::thread::spawn(move || {
            let r = app
                .state::<App>()
                .engine
                .send(&ids, paths)
                .map_err(|e| e.to_string());
            done(peer, r);
        });
    }

    pub fn sent(&mut self, peer: PeerView, r: Result<Vec<String>, String>) {
        self.sending -= 1;
        match r {
            Ok(ids) => {
                for tid in ids {
                    let t = self.early.iter().rev().find(|t| t.id == tid).cloned();
                    self.list.push(Job {
                        tid,
                        peer: peer.clone(),
                        t,
                    });
                }
            }
            Err(e) => self.list.push(Job {
                tid: String::new(),
                t: Some(failed(&peer, e)),
                peer,
            }),
        }
        if self.sending == 0 {
            self.early.clear();
        }
    }

    /// Aviso do motor. `Some(terminou)` se for de um envio da gaveta.
    pub fn transfer(&mut self, t: TransferView) -> Option<bool> {
        let Some(j) = self.list.iter_mut().find(|j| j.tid == t.id) else {
            // O motor avisa antes de `send` responder; um envio rápido pode até terminar nesse meio-tempo.
            if self.sending > 0 {
                self.early.push(t);
            }
            return None;
        };
        let finished = t.finished;
        j.t = Some(t);
        Some(finished)
    }

    pub fn busy(&self) -> bool {
        self.sending > 0
            || self
                .list
                .iter()
                .any(|j| j.t.as_ref().is_none_or(|t| !t.finished))
    }

    /// Com tudo encerrado, quanto esperar antes de fechar: um erro pede mais tempo de leitura.
    pub fn settle_ms(&self) -> u64 {
        let ok = self
            .list
            .iter()
            .all(|j| j.t.as_ref().is_some_and(|t| t.state == "done"));
        if ok {
            2500
        } else {
            5000
        }
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn card(&self, p: &PeerView, hover: Option<&str>) -> CardView {
        let hover = hover == Some(p.id.as_str());
        let j = self.list.iter().rev().find(|j| j.peer.id == p.id);
        let t = j.and_then(|j| j.t.as_ref());
        let mark = match t {
            Some(t) if t.finished => Some(if t.state == "done" {
                Mark::Ok
            } else {
                Mark::Bad
            }),
            _ => j.map(|_| Mark::Busy),
        };
        let bar = match t {
            Some(t) if t.finished && t.state != "done" => None,
            Some(t) if t.state == "done" => Some(1.0),
            Some(t) if t.total > 0 => Some((t.bytes as f64 / t.total as f64).min(1.0)),
            _ => j.map(|_| 0.0),
        };
        CardView {
            sub: sub(p, hover, j),
            hover,
            mark,
            bar,
        }
    }
}

fn sub(p: &PeerView, hover: bool, j: Option<&Job>) -> String {
    if hover {
        return "Soltar para enviar".into();
    }
    if let Some(j) = j {
        let Some(t) = &j.t else {
            return "Preparando…".into();
        };
        return match t.state.as_str() {
            "waiting" => format!("Confirme no {}", p.name),
            "done" => "Entregue ✓".into(),
            "declined" => "Recusado no aparelho".into(),
            "failed" | "cancelled" => t.error.clone().unwrap_or("Não foi enviado".into()),
            _ if t.total > 0 => {
                format!("{}% · {}/s", t.bytes * 100 / t.total, fmt_bytes(t.speed))
            }
            _ => "Conectando…".into(),
        };
    }
    match (p.online, p.route.as_deref()) {
        (false, _) => "Fora do ar".into(),
        (true, Some("tailnet")) => "Pelo Tailscale".into(),
        _ => "Na rede local".into(),
    }
}

fn failed(peer: &PeerView, error: String) -> TransferView {
    TransferView {
        id: String::new(),
        dir: "send".into(),
        peer_id: peer.id.clone(),
        peer_name: peer.name.clone(),
        state: "failed".into(),
        summary: String::new(),
        files: 0,
        bytes: 0,
        total: 0,
        speed: 0.0,
        error: Some(error),
        path: None,
        started: 0,
        finished: true,
        route: None,
    }
}

/// Aparelhos e tema atuais do motor; `system` diz se o sistema está escuro (tema "automático").
pub fn load(app: &AppHandle, system: fn() -> bool) -> (Vec<PeerView>, bool) {
    let e = &app.state::<App>().engine;
    let dark = match e.settings().theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => system(),
    };
    (e.peers(), dark)
}

/// Pareados, os no ar primeiro, por nome.
pub fn paired(peers: &[PeerView]) -> Vec<PeerView> {
    let mut v: Vec<PeerView> = peers.iter().filter(|p| p.paired).cloned().collect();
    v.sort_by(|a, b| {
        b.online
            .cmp(&a.online)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    v
}

/// Linha do cabeçalho com o que está sendo arrastado.
pub fn what(paths: &[PathBuf]) -> String {
    match paths {
        [] => "Solte em cima de um aparelho".into(),
        [p] => p
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default(),
        _ => format!("{} itens", paths.len()),
    }
}

pub fn is_phone(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "celular", "phone", "android", "pixel", "galaxy", "moto", "xiaomi", "redmi", "tablet",
        "ipad",
    ]
    .iter()
    .any(|k| n.contains(k))
}

pub fn fmt_bytes(n: f64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if n < 1.0 {
        return "0 B".into();
    }
    let i = ((n.ln() / 1024f64.ln()).floor() as usize).min(U.len() - 1);
    let v = n / 1024f64.powi(i as i32);
    let s = if v >= 100.0 || i == 0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    };
    format!("{s} {}", U[i]).replace('.', ",")
}

/// Selo de versão do canto: `v0.0.3 · 27/11/2026 19:32` (a data já vem no fuso de São Paulo).
pub fn version_text() -> String {
    let v = crate::version();
    let ver = v["version"].as_str().unwrap_or("0.0.0");
    let built = v["built"].as_str().unwrap_or("");
    let when = match (
        built.get(0..4),
        built.get(5..7),
        built.get(8..10),
        built.get(11..16),
    ) {
        (Some(y), Some(m), Some(d), Some(hm)) => format!(" · {d}/{m}/{y} {hm}"),
        _ => String::new(),
    };
    format!("v{ver}{when}")
}

/// As mesmas cores do app (ui/style.css), em 0xRRGGBB.
pub struct Palette {
    pub surface: u32,
    pub surface2: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    /// Fim do degradê do GTK; o Windows usa cor sólida.
    #[cfg_attr(windows, allow(dead_code))]
    pub accent2: u32,
    /// Traço do ícone sobre o degradê do avatar.
    pub ink: u32,
    pub ok: u32,
    pub bad: u32,
}

/// O Windows usa as cores do sistema (`win::fluent`).
#[cfg(target_os = "linux")]
pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            surface: 0x171b27,
            surface2: 0x1f2433,
            border: 0x2a3042,
            text: 0xeceff7,
            muted: 0x98a1ba,
            accent: 0x6b8bff,
            accent2: 0x9a79ff,
            ink: 0x0b0e17,
            ok: 0x4cd08a,
            bad: 0xff7584,
        }
    } else {
        Palette {
            surface: 0xffffff,
            surface2: 0xeef1f8,
            border: 0xdde2ee,
            text: 0x161a26,
            muted: 0x667089,
            accent: 0x3f6bff,
            accent2: 0x7a4dff,
            ink: 0xffffff,
            ok: 0x158a52,
            bad: 0xc62f3e,
        }
    }
}

/// 0xRRGGBB em componentes de 0 a 1.
pub fn rgb(h: u32) -> (f64, f64, f64) {
    (
        ((h >> 16) & 255) as f64 / 255.0,
        ((h >> 8) & 255) as f64 / 255.0,
        (h & 255) as f64 / 255.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer() -> PeerView {
        PeerView {
            id: "p".into(),
            name: "Celular".into(),
            online: true,
            paired: true,
            auto_accept: None,
            can_browse: false,
            addr: None,
            route: None,
            manual: false,
        }
    }

    fn view(state: &str, finished: bool) -> TransferView {
        TransferView {
            id: "t".into(),
            state: state.into(),
            finished,
            total: 10,
            bytes: 5,
            ..failed(&peer(), String::new())
        }
    }

    #[test]
    fn aviso_antes_da_resposta_de_send_nao_se_perde() {
        let mut j = Jobs {
            sending: 1,
            ..Default::default()
        };
        assert_eq!(j.transfer(view("waiting", false)), None);
        j.sent(peer(), Ok(vec!["t".into()]));
        let c = j.card(&peer(), None);
        assert_eq!(c.sub, "Confirme no Celular");
        assert!(matches!(c.mark, Some(Mark::Busy)));
        assert_eq!(c.bar, Some(0.5));
        assert!(j.busy());

        assert_eq!(j.transfer(view("done", true)), Some(true));
        let c = j.card(&peer(), None);
        assert_eq!(c.sub, "Entregue ✓");
        assert_eq!(c.bar, Some(1.0));
        assert!(!j.busy());
        assert_eq!(j.settle_ms(), 2500);
    }

    #[test]
    fn falha_de_send_esconde_a_barra() {
        let mut j = Jobs {
            sending: 1,
            ..Default::default()
        };
        j.sent(peer(), Err("sem rota".into()));
        let c = j.card(&peer(), None);
        assert_eq!(c.sub, "sem rota");
        assert!(matches!(c.mark, Some(Mark::Bad)));
        assert_eq!(c.bar, None);
        assert_eq!(j.settle_ms(), 5000);
    }

    #[test]
    fn bytes_em_pt_br() {
        assert_eq!(fmt_bytes(0.0), "0 B");
        assert_eq!(fmt_bytes(1536.0), "1,5 KB");
        assert_eq!(fmt_bytes(200.0 * 1024.0 * 1024.0), "200 MB");
    }
}
