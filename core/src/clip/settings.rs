use serde::{Deserialize, Serialize};

/// Ajustes da área de transferência (JSON na tabela `settings` do histórico, chave "settings").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Dias de histórico (fixados não expiram).
    pub retention_days: i64,
    pub paused: bool,
    /// Nomes de apps (trecho, sem diferenciar maiúsculas) cujas cópias são ignoradas.
    pub ignored_apps: Vec<String>,
    pub sync_images: bool,
    pub sync_files: bool,
    pub max_blob_mb: i64,
    /// Teto do espaço de imagens e arquivos no histórico (MB).
    pub store_cap_mb: i64,
    pub hotkey: String,
    pub auto_paste: bool,
    /// Ler o texto das imagens (OCR local, sem rede) para a busca encontrar prints.
    pub ocr_images: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            retention_days: 7,
            paused: false,
            ignored_apps: [
                "keepass",
                "bitwarden",
                "1password",
                "lastpass",
                "dashlane",
                "proton pass",
                "enpass",
            ]
            .map(String::from)
            .to_vec(),
            sync_images: true,
            sync_files: true,
            max_blob_mb: 10,
            store_cap_mb: 500,
            hotkey: "Ctrl+Alt+V".into(),
            auto_paste: true,
            ocr_images: true,
        }
    }
}

impl Settings {
    pub fn is_ignored(&self, app: &str) -> bool {
        let a = app.to_lowercase();
        !a.is_empty()
            && self
                .ignored_apps
                .iter()
                .any(|x| !x.trim().is_empty() && a.contains(&x.trim().to_lowercase()))
    }
    pub fn clamp(mut self) -> Self {
        self.retention_days = self.retention_days.clamp(1, 3650);
        self.max_blob_mb = self.max_blob_mb.clamp(1, 100);
        self.store_cap_mb = self.store_cap_mb.clamp(10, 10_000);
        self
    }
    /// Teto de uma imagem ou arquivo, em bytes.
    pub fn max_blob(&self) -> usize {
        self.max_blob_mb.clamp(1, 100) as usize * 1024 * 1024
    }
}
