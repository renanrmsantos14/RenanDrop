//! Área de transferência do sistema: ler (texto, imagem, arquivo), aplicar e miniaturas.
//! Nada aqui entra em pânico: o app é compilado com `panic = "abort"`.

use super::sys;
use arboard::{Clipboard, ImageData};
use base64::Engine as _;
use renandrop_core::clip::proto::{png_pixels, MAX_PIXELS};
use renandrop_core::clip::{LocalCopy, Payload};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static CB: OnceLock<Mutex<Option<Clipboard>>> = OnceLock::new();

fn with_cb<T>(f: impl FnOnce(&mut Clipboard) -> Result<T, arboard::Error>) -> Result<T, String> {
    let m = CB.get_or_init(|| Mutex::new(None));
    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(Clipboard::new().map_err(|e| e.to_string())?);
    }
    match g.as_mut() {
        Some(c) => f(c).map_err(|e| e.to_string()),
        None => Err("área de transferência indisponível".into()),
    }
}

fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut wr = enc.write_header().ok()?;
    wr.write_image_data(rgba).ok()?;
    wr.finish().ok()?;
    Some(out)
}

/// PNG para pixels RGBA 8 bits. Quem chama confere antes os pixels declarados (`MAX_PIXELS`).
fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some((info.width, info.height, rgba))
}

/// Miniatura em data URL (lado maior = `max`). Imagem grande demais não é decodificada.
pub fn thumbnail(png_bytes: &[u8], max: u32) -> Option<String> {
    static CACHE: OnceLock<Mutex<HashMap<u64, String>>> = OnceLock::new();
    if png_pixels(png_bytes)? > 16_000_000 {
        return None;
    }
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        png_bytes.hash(&mut h);
        h.finish()
    };
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Some(v.clone());
    }
    let (w, h, rgba) = decode_png(png_bytes)?;
    if w == 0 || h == 0 {
        return None;
    }
    let big = w.max(h);
    let (tw, th) = if big <= max {
        (w, h)
    } else {
        (
            ((w as u64 * max as u64) / big as u64).max(1) as u32,
            ((h as u64 * max as u64) / big as u64).max(1) as u32,
        )
    };
    let mut out = Vec::with_capacity((tw * th * 4) as usize);
    for y in 0..th {
        let sy = ((y as u64 * h as u64) / th as u64).min(h as u64 - 1) as usize;
        for x in 0..tw {
            let sx = ((x as u64 * w as u64) / tw as u64).min(w as u64 - 1) as usize;
            let i = (sy * w as usize + sx) * 4;
            out.extend_from_slice(rgba.get(i..i + 4)?);
        }
    }
    let small = encode_png(tw, th, &out)?;
    let url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(small)
    );
    let mut g = cache.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() >= 64 {
        g.clear();
    }
    g.insert(key, url.clone());
    Some(url)
}

fn mime_of(name: &str) -> &'static str {
    match name.rsplit('.').next().map(|e| e.to_lowercase()).as_deref() {
        Some("txt") => "text/plain",
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("zip") => "application/zip",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

/// Nome de arquivo vindo da rede reduzido a um componente sem caracteres que o Windows recusa.
fn safe_file(n: &str) -> String {
    let base = n.rsplit(['/', '\\']).next().unwrap_or("arquivo");
    let s: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // O Windows ignora ponto e espaço no fim do nome.
    let s = s.trim_end_matches(['.', ' ']).to_string();
    if s.trim().is_empty() {
        return "arquivo".into();
    }
    // Nomes reservados (CON, NUL, aux.txt, COM1…) valem com qualquer extensão.
    let stem = s.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let reservado = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || {
        let mut ch = stem.chars();
        let pre: String = ch.by_ref().take(3).collect();
        let n = ch.next();
        (pre == "COM" || pre == "LPT")
            && ch.next().is_none()
            && matches!(n, Some('1'..='9' | '¹' | '²' | '³'))
    };
    if reservado {
        format!("_{s}")
    } else {
        s
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Text,
    Image,
    Files,
}

/// O que está na área de transferência agora, já filtrado por tipo e tamanho.
pub fn read_current(kind: Kind, cap_bytes: u64) -> Option<LocalCopy> {
    match kind {
        Kind::Text => {
            let t = with_cb(|c| c.get_text()).ok()?;
            Some(LocalCopy::text(t))
        }
        Kind::Image => {
            let img = with_cb(|c| c.get_image()).ok()?;
            let (w, h) = (img.width as u64, img.height as u64);
            if w == 0 || h == 0 || w * h > MAX_PIXELS || (img.bytes.len() as u64) > cap_bytes * 8 {
                return None; // RGBA enorme: nem tenta codificar
            }
            Some(LocalCopy::image(encode_png(
                img.width as u32,
                img.height as u32,
                &img.bytes,
            )?))
        }
        Kind::Files => {
            let list = with_cb(|c| c.get().file_list()).ok()?;
            let path = list.into_iter().find(|p| p.is_file())?;
            if std::fs::metadata(&path).ok()?.len() > cap_bytes {
                return None;
            }
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(LocalCopy::file(
                name.clone(),
                mime_of(&name),
                std::fs::read(&path).ok()?,
            ))
        }
    }
}

/// Coloca o conteúdo na área de transferência do sistema. A alteração fica registrada como do
/// próprio app (número de sequência no Windows, dono da seleção no Linux): o observador a ignora.
pub fn apply(p: &Payload, cache_dir: &Path, id: &str) -> Result<(), String> {
    enum Pronto {
        Texto(String),
        Imagem(ImageData<'static>),
        Arquivo(std::path::PathBuf),
    }
    // Tudo que pode falhar ou demorar (decodificar, gravar) vem antes da guarda: ela só cobre a
    // troca do conteúdo da área de transferência, para o intervalo de eco ser o mais curto possível.
    let pronto = match p {
        Payload::Text(t) => Pronto::Texto(t.clone()),
        Payload::Image { png } => {
            // recusa antes de decodificar: o tamanho vem do cabeçalho
            match png_pixels(png) {
                Some(n) if n > 0 && n <= MAX_PIXELS => {}
                _ => return Err("imagem recusada (inválida ou grande demais)".into()),
            }
            let (w, h, rgba) = decode_png(png).ok_or("imagem inválida")?;
            Pronto::Imagem(ImageData {
                width: w as usize,
                height: h as usize,
                bytes: Cow::Owned(rgba),
            })
        }
        Payload::File { name, bytes, .. } => {
            // A pasta leva o id do item: apagar o item apaga o arquivo (`remove_cached`).
            let tag = cache_tag(id)
                .unwrap_or_else(|| hex::encode(&renandrop_core::crypto::sha256(&[bytes])[..6]));
            let dir = cache_dir.join(tag);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = dir.join(safe_file(name));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            Pronto::Arquivo(path)
        }
    };
    let _own = sys::OwnChange::begin();
    match pronto {
        Pronto::Texto(t) => with_cb(|c| c.set_text(t)),
        Pronto::Imagem(img) => with_cb(|c| c.set_image(img)),
        Pronto::Arquivo(path) => with_cb(|c| c.set().file_list(&[path])),
    }
}

fn cache_tag(id: &str) -> Option<String> {
    (!id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| id.to_ascii_lowercase())
}

/// Apaga o arquivo que `apply` deixou para este item.
pub fn remove_cached(cache_dir: &Path, id: &str) {
    if let Some(tag) = cache_tag(id) {
        let _ = std::fs::remove_dir_all(cache_dir.join(tag));
    }
}

/// Depois de limpar o histórico: só ficam as pastas dos itens que continuam nele.
pub fn keep_only_cached(cache_dir: &Path, keep: &std::collections::HashSet<String>) {
    if let Ok(rd) = std::fs::read_dir(cache_dir) {
        for e in rd.flatten() {
            let nome = e.file_name().to_string_lossy().to_ascii_lowercase();
            if !keep.contains(&nome) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

/// Apaga arquivos recebidos com mais de `days` dias (cache de itens aplicados).
pub fn clean_cache(cache_dir: &Path, days: u64) {
    let limit = std::time::Duration::from_secs(days.saturating_mul(86_400));
    if let Ok(rd) = std::fs::read_dir(cache_dir) {
        for e in rd.flatten() {
            if e.metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|a| a > limit)
            {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amostra() -> Vec<u8> {
        encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 128]).unwrap()
    }

    #[test]
    fn png_ida_e_volta() {
        let (w, h, rgba) = decode_png(&amostra()).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, vec![255, 0, 0, 255, 0, 255, 0, 128]);
        assert!(decode_png(b"nao e png").is_none());
    }

    #[test]
    fn miniatura_cabe_no_lado_pedido() {
        let (w, h) = (300u32, 100u32);
        let rgba = vec![200u8; (w * h * 4) as usize];
        let big = encode_png(w, h, &rgba).unwrap();
        let url = thumbnail(&big, 96).unwrap();
        let b64 = url.strip_prefix("data:image/png;base64,").unwrap();
        let small = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        let (tw, th, _) = decode_png(&small).unwrap();
        assert_eq!((tw, th), (96, 32));
        assert!(thumbnail(b"nao e png", 96).is_none());
    }

    #[test]
    fn nome_de_arquivo_seguro() {
        assert_eq!(safe_file("../../etc/passwd"), "passwd");
        assert_eq!(safe_file("a<b>.txt"), "a_b_.txt");
        assert_eq!(safe_file(".."), "arquivo");
        for ruim in [
            "CON", "nul", "aux.txt", "Com1.log", "LPT9", "prn.", "con .txt",
        ] {
            let s = safe_file(ruim);
            assert!(s.starts_with('_'), "{ruim} -> {s}");
        }
        assert_eq!(safe_file("relatorio."), "relatorio");
        assert_eq!(safe_file("nota.txt  "), "nota.txt");
        assert_eq!(safe_file("console.txt"), "console.txt");
        assert_eq!(safe_file("COM0"), "COM0");
        assert_eq!(safe_file("confusao"), "confusao");
        assert_eq!(mime_of("x.PDF"), "application/pdf");
    }
}
