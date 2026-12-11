//! Plataformas sem RenanClip (macOS).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Dono {
    pub pid: u32,
}

pub fn donos(_trava: &Path) -> Result<Vec<Dono>, String> {
    Ok(vec![])
}

pub struct Alvo;

impl Alvo {
    pub fn abrir(_d: &Dono) -> Result<Self, String> {
        Err("sem suporte".into())
    }
    pub fn exe(&self) -> Option<PathBuf> {
        None
    }
    pub fn encerrar(&self, _forcar: bool) -> Result<(), String> {
        Err("sem suporte".into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inicio {
    pub tipo: u32,
    pub dados: Vec<u8>,
}

impl Inicio {
    pub fn ler() -> Result<Option<Self>, String> {
        Ok(None)
    }
    pub fn gravar(&self) -> Result<(), String> {
        Err("sem suporte".into())
    }
    pub fn remover() -> Result<(), String> {
        Ok(())
    }
}
