//! Quem participa da área de transferência (`clip/aparelhos.json`). Na dúvida, ninguém.

use crate::crypto::random_bytes;
use crate::store::write_atomic;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    /// Só itens copiados aqui a partir desta marca vão para o aparelho.
    pub desde: i64,
    /// Sorteado a cada vez que a chave é ligada aqui; vai na abertura do canal.
    pub codigo: String,
    /// Último código recebido do outro lado.
    #[serde(default)]
    pub visto: Option<String>,
}

impl Entry {
    pub fn new(desde: i64) -> Self {
        Entry {
            desde,
            codigo: hex::encode(random_bytes::<16>()),
            visto: None,
        }
    }
}

/// Código de 32 caracteres hexadecimais minúsculos.
pub fn valid_code(c: &str) -> bool {
    c.len() == 32
        && c.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

type Map = BTreeMap<String, Entry>;

pub struct Devices {
    path: PathBuf,
    map: Map,
    /// Por que a lista não pôde ser lida (ninguém ligado), para mostrar na tela.
    pub warning: Option<String>,
}

pub enum Loaded {
    Read,
    /// Primeira abertura: o arquivo nunca existiu.
    First,
    /// Sumiu ou está ilegível: ninguém ligado.
    Lost,
}

impl Devices {
    /// `first` = nada indica que o arquivo já existiu.
    pub fn load(path: &Path, first: bool) -> (Devices, Loaded) {
        let mut d = Devices {
            path: path.to_path_buf(),
            map: Map::new(),
            warning: None,
        };
        let problem = match std::fs::read(path) {
            Ok(b) => match serde_json::from_slice(&b) {
                Ok(m) => {
                    d.map = m;
                    return (d, Loaded::Read);
                }
                Err(_) => "a lista de aparelhos está ilegível",
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if first {
                    return (d, Loaded::First);
                }
                "a lista de aparelhos sumiu"
            }
            Err(_) => "não consegui ler a lista de aparelhos",
        };
        d.warning = Some(format!(
            "{problem}; a área de transferência está desligada em todos. Ligue de novo os que quiser."
        ));
        (d, Loaded::Lost)
    }

    fn write(&self, m: &Map) -> Result<()> {
        write_atomic(&self.path, &serde_json::to_vec_pretty(m)?, true)
            .context("não consegui gravar a lista de aparelhos")
    }

    /// Entrada que vale: existe e o "desde" não é anterior ao pareamento.
    pub fn valid(&self, id: &str, paired_at: i64) -> Option<&Entry> {
        self.map.get(id).filter(|e| e.desde >= paired_at)
    }

    pub fn max_since(&self) -> i64 {
        self.map.values().map(|e| e.desde).max().unwrap_or(0)
    }

    /// Liga ou altera: só passa a valer depois de gravado.
    pub fn change(&mut self, f: impl FnOnce(&mut Map)) -> Result<()> {
        let mut m = self.map.clone();
        f(&mut m);
        self.write(&m)?;
        self.map = m;
        self.warning = None;
        Ok(())
    }

    /// Desliga: vale na hora, mesmo que a gravação falhe. Nesse caso tenta apagar o arquivo, para
    /// o aparelho não voltar ligado na próxima abertura.
    pub fn remove(&mut self, id: &str) -> Result<()> {
        if self.map.remove(id).is_none() {
            return Ok(());
        }
        let r = self.write(&self.map);
        if r.is_err() {
            let _ = std::fs::remove_file(&self.path);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn na_duvida_ninguem() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("aparelhos.json");
        assert!(matches!(Devices::load(&p, true).1, Loaded::First));
        let (d, l) = Devices::load(&p, false);
        assert!(matches!(l, Loaded::Lost) && d.warning.is_some());
        std::fs::write(&p, "{ lixo").unwrap();
        // Ilegível nunca conta como primeira abertura.
        let (mut d, l) = Devices::load(&p, true);
        assert!(matches!(l, Loaded::Lost) && d.valid("a", 0).is_none());
        // Ligar de novo conserta.
        d.change(|m| {
            m.insert("a".into(), Entry::new(10));
        })
        .unwrap();
        assert!(d.warning.is_none());
        let (d, l) = Devices::load(&p, false);
        assert!(matches!(l, Loaded::Read));
        assert!(d.valid("a", 10).is_some());
        assert!(
            d.valid("a", 11).is_none(),
            "desde anterior ao pareamento não vale"
        );
    }

    #[test]
    fn desligar_vale_mesmo_sem_gravar() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("sub").join("aparelhos.json");
        std::fs::create_dir_all(t.path().join("sub")).unwrap();
        let (mut d, _) = Devices::load(&p, true);
        d.change(|m| {
            m.insert("a".into(), Entry::new(10));
        })
        .unwrap();
        // O temporário da gravação vira uma pasta: gravar falha.
        std::fs::create_dir_all(p.with_extension("tmp")).unwrap();
        assert!(d.remove("a").is_err());
        assert!(d.valid("a", 0).is_none());
        assert!(!p.exists(), "não pode voltar ligado na próxima abertura");
    }

    #[test]
    fn codigo_sorteado() {
        let (a, b) = (Entry::new(1), Entry::new(1));
        assert!(valid_code(&a.codigo) && a.codigo != b.codigo);
        assert!(!valid_code("abc") && !valid_code(&"Z".repeat(32)));
    }
}
