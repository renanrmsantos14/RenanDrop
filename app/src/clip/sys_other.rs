//! Plataformas sem observador (macOS): a área de transferência compartilhada fica sem captura.

use super::board::Kind;

pub struct OwnChange;

impl OwnChange {
    pub fn begin() -> Self {
        OwnChange
    }
}

pub fn watch(_handler: impl Fn(Kind, Option<String>, bool, &dyn Fn() -> bool) + Send + 'static) {}
pub fn paste() {}
pub fn foreground() -> usize {
    0
}
pub fn refocus(_w: usize) {}
