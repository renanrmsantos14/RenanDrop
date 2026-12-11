//! Histórico do RenanClip antigo. O original só é lido, para copiá-lo: quem o SQLite abre é a
//! cópia. A importação inteira é uma transação: ou entra tudo, ou não entra nada.

use super::settings::Settings;
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::Value;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Chave em `settings` que marca a primeira importação (os ajustes só vêm nela).
pub const MARCA: &str = "renanclip_importado";

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Imported {
    /// Itens vivos no RenanClip.
    pub achados: i64,
    /// Itens que entraram agora.
    pub trazidos: i64,
    /// Itens vivos no RenanClip que já estavam aqui, ou já tinham vindo antes.
    pub existentes: i64,
    /// Itens que ficaram fixados por esta importação.
    pub fixados: i64,
    /// Registros de itens apagados no RenanClip.
    pub lapides: i64,
    /// Foi a primeira vez: os ajustes vieram junto.
    pub ajustes: bool,
}

fn parte(db: &Path, sufixo: &str) -> PathBuf {
    let mut p = db.as_os_str().to_owned();
    p.push(sufixo);
    p.into()
}

type Retrato = Vec<Option<(u64, Option<SystemTime>)>>;

/// Tamanho e data do banco e do diário: mudaram durante a cópia, ela não vale.
fn retrato(db: &Path) -> Result<Retrato> {
    ["", "-wal"]
        .iter()
        .map(|s| match std::fs::metadata(parte(db, s)) {
            Ok(m) => Ok(Some((m.len(), m.modified().ok()))),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).context("lendo o histórico do RenanClip"),
        })
        .collect()
}

/// Copia `.db`, `-wal` e `-shm` para `area` (esvaziada antes) e devolve o banco copiado.
pub(crate) fn copiar(db: &Path, area: &Path) -> Result<PathBuf> {
    if area.exists() {
        std::fs::remove_dir_all(area).context("limpando a área de importação")?;
    }
    std::fs::create_dir_all(area).context("criando a área de importação")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(area, std::fs::Permissions::from_mode(0o700))?;
    }
    let antes = retrato(db)?;
    ensure!(
        antes.first().is_some_and(Option::is_some),
        "não achei o histórico do RenanClip"
    );
    let copia = area.join("renanclip.db");
    for s in ["", "-wal", "-shm"] {
        match std::fs::copy(parte(db, s), parte(&copia, s)) {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound && !s.is_empty() => {}
            Err(e) => return Err(e).context("copiando o histórico do RenanClip"),
        }
    }
    ensure!(
        retrato(db)? == antes,
        "o histórico do RenanClip mudou durante a cópia"
    );
    Ok(copia)
}

/// Abre a cópia, confere se está inteira e a deixa num arquivo só, pronta para o `ATTACH`.
pub(crate) fn conferir(copia: &Path) -> Result<()> {
    let c = Connection::open_with_flags(
        copia,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .context("abrindo a cópia do histórico do RenanClip")?;
    let achado: String = c
        .query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))
        .context("o histórico do RenanClip está danificado")?;
    ensure!(
        achado == "ok",
        "o histórico do RenanClip está danificado: {achado}"
    );
    let colunas = |tabela: &str| -> Result<Vec<String>> {
        let mut st = c.prepare("SELECT name FROM pragma_table_info(?)")?;
        let v = st
            .query_map([tabela], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    };
    let itens = colunas("items")?;
    let tem = |v: &[String], nomes: &[&str]| nomes.iter().all(|n| v.iter().any(|x| x == n));
    ensure!(
        tem(
            &itens,
            &[
                "id",
                "kind",
                "name",
                "mime",
                "size",
                "text",
                "ts",
                "pinned",
                "deleted",
                "deleted_at",
                "origin"
            ]
        ) && tem(&colunas("blobs")?, &["id", "data"])
            && tem(&colunas("settings")?, &["k", "v"]),
        "o histórico do RenanClip está num formato que não conheço"
    );
    if !tem(&itens, &["ocr"]) {
        c.execute_batch("ALTER TABLE items ADD COLUMN ocr TEXT")?;
    }
    // Linha com tipo estranho entraria aqui e quebraria a leitura da lista inteira.
    let estranhas: i64 = c.query_row(
        "SELECT count(*) FROM items WHERE typeof(id)<>'text' OR typeof(kind)<>'text'
           OR typeof(name)<>'text' OR typeof(mime)<>'text' OR typeof(origin)<>'text'
           OR typeof(size)<>'integer' OR typeof(ts)<>'integer' OR typeof(pinned)<>'integer'
           OR typeof(deleted)<>'integer' OR typeof(deleted_at)<>'integer'
           OR typeof(text) NOT IN ('text','null') OR typeof(ocr) NOT IN ('text','null')",
        [],
        |r| r.get(0),
    )?;
    ensure!(
        estranhas == 0,
        "o histórico do RenanClip tem {estranhas} itens ilegíveis"
    );
    c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    c.query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))?;
    c.close().map_err(|(_, e)| e)?;
    Ok(())
}

/// Traz tudo de `copia` numa transação. Devolve também os ajustes novos, se mudaram.
pub(crate) fn importar(
    c: &mut Connection,
    copia: &Path,
    me: &str,
    atual: &Settings,
    agora: i64,
) -> Result<(Imported, Option<Settings>)> {
    let Some(caminho) = copia.to_str() else {
        bail!("caminho da cópia fora do UTF-8");
    };
    // Sobra de uma importação que não chegou a soltar; sem sobra, falha e não importa.
    let _ = c.execute_batch("DETACH DATABASE antigo");
    c.execute("ATTACH DATABASE ?1 AS antigo", [caminho])
        .context("abrindo a cópia do histórico do RenanClip")?;
    let r: Result<_> = (|| {
        let tx = c.transaction()?;
        let r = transacao(&tx, me, atual, agora)?;
        tx.commit()?;
        Ok(r)
    })();
    if let Err(e) = c.execute_batch("DETACH DATABASE antigo") {
        log::warn!("área de transferência: não soltei a cópia importada: {e}");
    }
    r
}

fn transacao(
    tx: &Transaction,
    me: &str,
    atual: &Settings,
    agora: i64,
) -> Result<(Imported, Option<Settings>)> {
    let conta = |sql: &str| -> Result<i64> { Ok(tx.query_row(sql, [], |r| r.get(0))?) };
    let antigo = |k: &str| -> Result<Option<String>> {
        Ok(tx
            .query_row("SELECT v FROM antigo.settings WHERE k=?", [k], |r| r.get(0))
            .optional()?)
    };
    let mut res = Imported {
        achados: conta("SELECT count(*) FROM antigo.items WHERE deleted=0")?,
        ..Default::default()
    };

    tx.execute_batch(
        "DROP TABLE IF EXISTS temp.novos;
         CREATE TEMP TABLE novos(id TEXT PRIMARY KEY, vivo INTEGER NOT NULL);
         INSERT INTO temp.novos SELECT id, deleted=0 FROM antigo.items
          WHERE id NOT IN (SELECT id FROM main.importados) AND id NOT IN (SELECT id FROM main.items);",
    )?;
    // O que já existe aqui, vivo ou apagado, vence; só o "fixado" soma.
    let fixados = tx.execute(
        "UPDATE main.items SET pinned=1 WHERE deleted=0 AND pinned=0
           AND id IN (SELECT id FROM antigo.items WHERE deleted=0 AND pinned<>0)
           AND id NOT IN (SELECT id FROM main.importados)",
        [],
    )? as i64;
    // `copiado_aqui` fica nulo: o importado nunca é enviado a ninguém.
    let dono = antigo("device_id")?.unwrap_or_default();
    tx.execute(
        "INSERT INTO main.items(id,kind,name,mime,size,text,ts,pinned,deleted,deleted_at,origin,ocr,copiado_aqui)
         SELECT id,kind,name,mime,size, CASE WHEN deleted=0 THEN text END, ts,
                deleted=0 AND pinned<>0, deleted<>0, deleted_at,
                CASE WHEN origin=?1 THEN ?2 ELSE origin END,
                CASE WHEN deleted=0 THEN ocr END, NULL
           FROM antigo.items WHERE id IN (SELECT id FROM temp.novos)",
        params![dono.trim_matches('"'), me],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO main.blobs(id,data) SELECT id,data FROM antigo.blobs
          WHERE id IN (SELECT id FROM temp.novos WHERE vivo=1)",
        [],
    )
    .context("o histórico do RenanClip tem uma imagem ou arquivo ilegível")?;
    tx.execute(
        "INSERT INTO main.importados SELECT id FROM antigo.items
          WHERE id NOT IN (SELECT id FROM main.importados)",
        [],
    )?;

    // Conferência antes de valer: nada pode ter ficado pelo caminho.
    let faltou = conta(
        "SELECT (SELECT count(*) FROM antigo.items a
                  WHERE NOT EXISTS (SELECT 1 FROM main.importados i WHERE i.id=a.id))
              + (SELECT count(*) FROM temp.novos n
                  WHERE NOT EXISTS (SELECT 1 FROM main.items i WHERE i.id=n.id))
              + (SELECT count(*) FROM temp.novos n JOIN antigo.blobs b ON b.id=n.id
                  WHERE n.vivo=1 AND NOT EXISTS (SELECT 1 FROM main.blobs m WHERE m.id=n.id AND m.data=b.data))",
    )?;
    ensure!(
        faltou == 0,
        "{faltou} itens do RenanClip não vieram inteiros"
    );

    res.trazidos = conta("SELECT count(*) FROM temp.novos WHERE vivo=1")?;
    res.lapides = conta("SELECT count(*) FROM temp.novos WHERE vivo=0")?;
    res.existentes = res.achados - res.trazidos;
    res.fixados = fixados
        + conta(
            "SELECT count(*) FROM main.items WHERE pinned=1 AND id IN (SELECT id FROM temp.novos)",
        )?;

    let marcada: Option<String> = tx
        .query_row("SELECT v FROM main.settings WHERE k=?", [MARCA], |r| {
            r.get(0)
        })
        .optional()?;
    let mut novos = None;
    if marcada.is_none() {
        res.ajustes = true;
        let grava = "INSERT OR REPLACE INTO main.settings(k,v) VALUES(?,?)";
        tx.execute(grava, params![MARCA, agora.to_string()])?;
        let dele = antigo("settings")?.and_then(|j| serde_json::from_str::<Value>(&j).ok());
        if let Some(dele) = dele {
            let s = somar(atual, &dele);
            if s != *atual {
                tx.execute(grava, params!["settings", serde_json::to_string(&s)?])?;
                novos = Some(s);
            }
        }
    }
    tx.execute_batch("DROP TABLE temp.novos")?;
    Ok((res, novos))
}

/// Ajustes daqui somados aos do RenanClip: o que a pessoa já mudou aqui fica.
fn somar(atual: &Settings, dele: &Value) -> Settings {
    let padrao = Settings::default();
    let mut s = atual.clone();
    let liga = |k: &str| dele.get(k).and_then(Value::as_bool);
    let num = |k: &str| dele.get(k).and_then(Value::as_i64);
    for (campo, base, k) in [
        (&mut s.sync_images, padrao.sync_images, "sync_images"),
        (&mut s.sync_files, padrao.sync_files, "sync_files"),
        (&mut s.auto_paste, padrao.auto_paste, "auto_paste"),
        (&mut s.ocr_images, padrao.ocr_images, "ocr_images"),
    ] {
        if *campo == base {
            *campo = liga(k).unwrap_or(base);
        }
    }
    if s.max_blob_mb == padrao.max_blob_mb {
        s.max_blob_mb = num("max_blob_mb").unwrap_or(s.max_blob_mb);
    }
    if s.hotkey == padrao.hotkey {
        if let Some(k) = dele.get("hotkey").and_then(Value::as_str).map(str::trim) {
            if !k.is_empty() {
                s.hotkey = k.to_string();
            }
        }
    }
    s.retention_days = s
        .retention_days
        .max(num("retention_days").unwrap_or_default());
    s.store_cap_mb = s.store_cap_mb.max(num("store_cap_mb").unwrap_or_default());
    for a in dele
        .get("ignored_apps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
    {
        if !a.is_empty() && !s.ignored_apps.iter().any(|x| x.eq_ignore_ascii_case(a)) {
            s.ignored_apps.push(a.to_string());
        }
    }
    s.clamp()
}
