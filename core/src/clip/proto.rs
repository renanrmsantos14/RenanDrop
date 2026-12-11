//! Mensagens do canal (dentro da sessão cifrada) e os tipos que o app usa. Ver docs/protocolo.md.

use serde::{Deserialize, Serialize};

/// Bloco de imagem ou arquivo: quadro tipo 2 = id(16) ‖ offset(u32 BE) ‖ dados.
pub const CHUNK: usize = 256 * 1024;
pub const CHUNK_HEAD: usize = 20;
pub const MAX_TEXT: usize = 1024 * 1024;
pub const INVENTORY: usize = 200;
/// Imagem recebida acima disso é recusada antes de alguém decodificar.
pub const MAX_PIXELS: u64 = 50_000_000;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ClipMeta {
    pub id: String,
    pub ts: i64,
    pub kind: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: i64,
    /// true = acabou de ser copiado (aplicar na área de transferência); false = reposição.
    #[serde(default)]
    pub live: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Msg {
    Inv {
        items: Vec<(String, i64)>,
    },
    Want {
        ids: Vec<String>,
    },
    Clip(ClipMeta),
    Ping,
    Pong,
    /// Mensagem de versão futura: ignorada.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Payload {
    Text(String),
    Image {
        png: Vec<u8>,
    },
    File {
        name: String,
        mime: String,
        bytes: Vec<u8>,
    },
}

/// Avisos para o app. `State`: mudou pausa, espera, chave de aparelho ou conexão.
#[derive(Clone, Debug)]
pub enum Event {
    History,
    /// Colocar na área de transferência do sistema (o app ignora a mudança que ele mesmo causou).
    Apply {
        id: String,
        payload: Payload,
    },
    State,
}

#[derive(Clone, Debug)]
pub struct LocalCopy {
    /// text, image ou file
    pub kind: String,
    pub name: String,
    pub mime: String,
    pub text: Option<String>,
    pub bytes: Option<Vec<u8>>,
    pub source_app: Option<String>,
    pub sensitive: bool,
}

impl LocalCopy {
    fn new(kind: &str, name: String, mime: String) -> Self {
        Self {
            kind: kind.into(),
            name,
            mime,
            text: None,
            bytes: None,
            source_app: None,
            sensitive: false,
        }
    }
    pub fn text(t: impl Into<String>) -> Self {
        Self {
            text: Some(t.into()),
            ..Self::new("text", String::new(), "text/plain".into())
        }
    }
    pub fn image(png: Vec<u8>) -> Self {
        Self {
            bytes: Some(png),
            ..Self::new("image", String::new(), "image/png".into())
        }
    }
    pub fn file(name: impl Into<String>, mime: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            bytes: Some(bytes),
            ..Self::new("file", name.into(), mime.into())
        }
    }
}

/// Nome de arquivo vindo da rede: só um componente, sem nada que vire caminho ou fluxo no Windows.
pub fn safe_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 255
        && n != "."
        && n != ".."
        && !n
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
}

/// Pixels declarados no cabeçalho de um PNG (`None` = não é PNG).
pub fn png_pixels(b: &[u8]) -> Option<u64> {
    if b.get(..8)? != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let n = |r: std::ops::Range<usize>| -> Option<u64> {
        Some(u32::from_be_bytes(b.get(r)?.try_into().ok()?) as u64)
    };
    Some(n(16..20)? * n(20..24)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formato_das_mensagens() {
        let j = |m: &Msg| serde_json::to_string(m).unwrap();
        assert_eq!(j(&Msg::Ping), r#"{"t":"ping"}"#);
        assert_eq!(
            j(&Msg::Inv {
                items: vec![("ab".into(), 7)]
            }),
            r#"{"t":"inv","items":[["ab",7]]}"#
        );
        let m: Msg = serde_json::from_str(
            r#"{"t":"clip","id":"ab","ts":1,"kind":"text","text":"oi","novo":1}"#,
        )
        .unwrap();
        assert!(matches!(m, Msg::Clip(c) if c.text.as_deref() == Some("oi") && !c.live));
        let m: Msg = serde_json::from_str(r#"{"t":"do_futuro","x":[1]}"#).unwrap();
        assert_eq!(m, Msg::Other);
    }

    #[test]
    fn nome_de_arquivo_nao_vira_caminho() {
        assert!(safe_name("nota fiscal.pdf"));
        for n in ["", "..", "a/b", "..\\x", "a:b", "a\nb"] {
            assert!(!safe_name(n), "{n:?}");
        }
    }

    #[test]
    fn pixels_do_png() {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(10_000u32.to_be_bytes());
        b.extend(6_000u32.to_be_bytes());
        assert_eq!(png_pixels(&b), Some(60_000_000));
        assert_eq!(png_pixels(&b[..20]), None);
        assert_eq!(png_pixels(b"jpeg"), None);
    }
}
