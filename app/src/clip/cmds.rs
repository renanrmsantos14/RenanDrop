//! Comandos Tauri da área de transferência, chamados pela janela principal. Eventos no canal
//! "rd": `{"type":"clip_history"}`, `{"type":"clip_state"}` e `{"type":"clip_ocr","id":...}`.

use super::{ocr, rt};
use renandrop_core::clip::{Clip, Item};
use serde_json::Value;

type Res<T> = Result<T, String>;

fn clip() -> Res<Clip> {
    rt().and_then(|r| r.engine.clip())
        .ok_or_else(|| "A área de transferência está desligada.".to_string())
}

#[tauri::command]
pub fn clip_state() -> Value {
    super::state()
}

/// `kind`: "text", "image" ou "file" (vazio = todos).
#[tauri::command(async)]
pub fn clip_history(
    query: Option<String>,
    kind: Option<String>,
    limit: Option<usize>,
) -> Res<Vec<Item>> {
    clip()?
        .history(
            query.as_deref().unwrap_or(""),
            kind.as_deref().filter(|k| !k.is_empty()),
            limit.unwrap_or(100).min(500),
        )
        .map_err(|e| e.to_string())
}

/// Miniatura de imagem como data URL (PNG de até 96 px).
#[tauri::command(async)]
pub fn clip_thumb(id: String) -> Option<String> {
    super::thumb(&id)
}

/// Põe o item na área de transferência do sistema (sem colar) e o sobe ao topo.
#[tauri::command(async)]
pub fn clip_copy(id: String) -> Res<()> {
    super::apply_item(&id)
}

#[tauri::command(async)]
pub fn clip_pin(id: String, pinned: bool) -> Res<()> {
    clip()?.pin(&id, pinned).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn clip_delete(id: String) -> Res<()> {
    clip()?.delete(&id).map_err(|e| e.to_string())?;
    super::forget_cached(&id);
    Ok(())
}

/// Apaga tudo que não está fixado; devolve quantos itens saíram.
#[tauri::command(async)]
pub fn clip_clear() -> Res<usize> {
    let n = clip()?.clear().map_err(|e| e.to_string())?;
    super::forget_cleared();
    Ok(n)
}

#[tauri::command]
pub fn clip_settings() -> Res<Value> {
    serde_json::to_value(clip()?.settings()).map_err(|e| e.to_string())
}

/// Mescla parcial: só os campos enviados mudam. Atalho inválido recusa tudo e devolve o motivo.
#[tauri::command(async)]
pub fn clip_set_settings(patch: Value) -> Res<Value> {
    let c = clip()?;
    let before = c.settings();
    if let Some(k) = patch.get("hotkey").and_then(Value::as_str) {
        if k != before.hotkey {
            super::set_hotkey(k.trim())?;
        }
    }
    let flag = |k: &str| patch.get(k).and_then(Value::as_bool);
    let num = |k: &str| patch.get(k).and_then(Value::as_i64);
    let s = c
        .update_settings(|s| {
            if let Some(v) = num("retention_days") {
                s.retention_days = v;
            }
            if let Some(v) = num("max_blob_mb") {
                s.max_blob_mb = v;
            }
            if let Some(v) = num("store_cap_mb") {
                s.store_cap_mb = v;
            }
            if let Some(v) = flag("paused") {
                s.paused = v;
            }
            if let Some(v) = flag("sync_images") {
                s.sync_images = v;
            }
            if let Some(v) = flag("sync_files") {
                s.sync_files = v;
            }
            if let Some(v) = flag("auto_paste") {
                s.auto_paste = v;
            }
            if let Some(v) = flag("ocr_images") {
                s.ocr_images = v;
            }
            if let Some(v) = patch.get("ignored_apps").and_then(Value::as_array) {
                s.ignored_apps = v
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect();
            }
            if let Some(v) = patch
                .get("hotkey")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|k| !k.is_empty())
            {
                s.hotkey = v.to_string();
            }
        })
        .map_err(|e| e.to_string())?;
    if before.ocr_images && !s.ocr_images {
        let _ = c.store().clear_ocr();
    } else if !before.ocr_images && s.ocr_images {
        ocr::wake();
    }
    super::sync_tray();
    serde_json::to_value(s).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn clip_set_paused(paused: bool) -> Res<()> {
    let r = clip()?.set_paused(paused).map_err(|e| e.to_string());
    super::sync_tray();
    r
}

/// Liga ou desliga a área de transferência com um aparelho pareado.
#[tauri::command(async)]
pub fn clip_device(id: String, on: bool) -> Res<()> {
    clip()?.set_device(&id, on).map_err(|e| e.to_string())
}

/// "Tentar de novo" depois de uma falha ao abrir.
#[tauri::command]
pub fn clip_retry() -> Res<()> {
    super::retry()
}

/// Encerra o RenanClip antigo e traz o histórico dele. O andamento vem em `clip_state().legacy`.
/// Fora da thread principal: mexe na bandeja e no atalho.
#[tauri::command(async)]
pub fn clip_legacy_import() -> Res<()> {
    super::legacy::importar()
}

/// Devolve o RenanClip ao início automático.
#[tauri::command(async)]
pub fn clip_legacy_undo() -> Res<()> {
    super::legacy::desfazer()
}
