//! Importar `.snagx` (OUT-10): leitor **clean-room**, escrito só a partir do esquema descrito em
//! `docs/02-formatos-de-ficheiro.md` §1 (contentor ZIP, `index.json`, `metadata.json`, uma página JSON
//! por GUID com o PNG de fundo). Só lê; nunca escreve neste formato.
//!
//! Converte o fundo, os metadados e as anotações que têm equivalente (seta, linha, forma, realce,
//! ocultar, passo, texto, balão, lupa e imagens PNG). O resto (imagens PDF, zonas de modelo,
//! simplificação…) é ignorado e contado, para a interface avisar.

use crate::document::{asset_name, encode_png, Document, Rgba, Source};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};

pub struct Imported {
    pub doc: Document,
    /// Tipos de objeto ignorados e quantos.
    pub skipped: BTreeMap<String, usize>,
}

/// Limites de segurança (ficheiros vindos de fora).
const MAX_ENTRY: u64 = 200 * 1024 * 1024;
const MAX_SIDE: u32 = 20_000;

fn entry(z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let mut f = z.by_name(name).ok()?;
    if f.size() > MAX_ENTRY {
        return None;
    }
    let mut v = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

/// «#AARRGGBB» → «#RRGGBBAA».
fn color(v: &Value) -> Option<String> {
    let s = v.as_str()?.trim();
    let h = s.strip_prefix('#')?;
    match h.len() {
        8 if h.chars().all(|c| c.is_ascii_hexdigit()) => Some(format!("#{}{}", h[2..].to_uppercase(), h[..2].to_uppercase())),
        6 if h.chars().all(|c| c.is_ascii_hexdigit()) => Some(format!("#{}FF", h.to_uppercase())),
        _ => None,
    }
}
fn visible(c: &Option<String>) -> bool {
    c.as_ref().map(|c| !c.ends_with("00")).unwrap_or(false)
}

/// «x,y» → (x, y).
fn point(v: &Value) -> Option<(f64, f64)> {
    let s = v.as_str()?;
    let (a, b) = s.split_once(',')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

fn num(o: &Value, k: &str) -> Option<f64> {
    o.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}

/// Base64 padrão (com ou sem `=`); ignora espaços.
pub fn base64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let clean: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// Texto simples a partir de RTF: grupos de destino (tabelas de fontes, cores, `\*…`) ignorados,
/// `\par`/`\line` → quebra, `\'hh` em cp1252, `\uN` em Unicode (saltando o carácter alternativo).
pub fn rtf_to_text(rtf: &str) -> String {
    let b = rtf.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    let mut depth = 0i32;
    let mut skip_depth: Option<i32> = None;
    let mut uc = 1usize;
    let mut pending_skip = 0usize;
    let mut high: Option<u32> = None; // metade alta de um par substituto (\u com emojis)
    let cp1252 = |x: u8| -> char {
        const HI: [u16; 32] = [0x20AC, 0x81, 0x201A, 0x192, 0x201E, 0x2026, 0x2020, 0x2021, 0x2C6, 0x2030, 0x160, 0x2039, 0x152, 0x8D, 0x17D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x2DC, 0x2122, 0x161, 0x203A, 0x153, 0x9D, 0x17E, 0x178];
        if (0x80..0xA0).contains(&x) { char::from_u32(HI[(x - 0x80) as usize] as u32).unwrap_or('?') } else { x as char }
    };
    while i < b.len() {
        let c = b[i];
        let skipping = skip_depth.is_some();
        match c {
            b'{' => {
                depth += 1;
                i += 1;
                // Grupos de destino que não são texto.
                let rest = &rtf[i..];
                if skip_depth.is_none() && (rest.starts_with("\\*") || ["\\fonttbl", "\\colortbl", "\\stylesheet", "\\info", "\\pict", "\\header", "\\footer"].iter().any(|k| rest.starts_with(k))) {
                    skip_depth = Some(depth);
                }
            }
            b'}' => {
                if skip_depth == Some(depth) {
                    skip_depth = None;
                }
                depth -= 1;
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= b.len() {
                    break;
                }
                let n = b[i];
                if n == b'\'' && i + 2 < b.len() {
                    if let Ok(v) = u8::from_str_radix(&rtf[i + 1..i + 3], 16) {
                        if !skipping {
                            if pending_skip > 0 { pending_skip -= 1 } else { out.push(cp1252(v)) }
                        }
                    }
                    i += 3;
                } else if n.is_ascii_alphabetic() {
                    let s = i;
                    while i < b.len() && b[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = &rtf[s..i];
                    let ns = i;
                    if i < b.len() && (b[i] == b'-' || b[i].is_ascii_digit()) {
                        i += 1;
                        while i < b.len() && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let param: Option<i64> = rtf[ns..i].parse().ok();
                    if i < b.len() && b[i] == b' ' {
                        i += 1;
                    }
                    if skipping {
                        continue;
                    }
                    match word {
                        "par" | "line" => out.push('\n'),
                        "tab" => out.push('\t'),
                        "uc" => uc = param.unwrap_or(1).max(0) as usize,
                        "u" => {
                            let v = param.unwrap_or(0);
                            let v = if v < 0 { v + 65536 } else { v } as u32;
                            match (high.take(), v) {
                                (_, 0xD800..=0xDBFF) => high = Some(v),
                                (Some(h), 0xDC00..=0xDFFF) => out.extend(char::from_u32(0x10000 + ((h - 0xD800) << 10) + (v - 0xDC00))),
                                (_, v) => out.extend(char::from_u32(v)),
                            }
                            pending_skip = uc;
                        }
                        _ => {}
                    }
                } else {
                    // Símbolos escapados: \\ \{ \} e outros.
                    if !skipping && matches!(n, b'\\' | b'{' | b'}') {
                        out.push(n as char);
                    }
                    i += 1;
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                if !skipping {
                    if pending_skip > 0 {
                        pending_skip -= 1;
                    } else {
                        // Carácter UTF-8 completo.
                        let ch = rtf[i..].chars().next().unwrap_or(' ');
                        out.push(ch);
                        i += ch.len_utf8();
                        continue;
                    }
                }
                i += 1;
            }
        }
    }
    out.trim_end_matches('\n').to_string()
}

fn uid() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Converte um objeto; devolve `None` (e o tipo) se não tiver equivalente.
fn convert(o: &Value, assets: &mut BTreeMap<String, Vec<u8>>) -> Result<Value, String> {
    let mode = o.get("ToolMode").and_then(|v| v.as_str()).unwrap_or("?").to_string();
    let pts: Vec<(f64, f64)> = o.get("PointsArray").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(point).collect()).unwrap_or_default();
    let (a, b) = match (pts.first(), pts.last()) {
        (Some(a), Some(b)) => (*a, *b),
        _ => match (o.get("StartPoint").and_then(point), o.get("EndPoint").and_then(point)) {
            (Some(a), Some(b)) => (a, b),
            _ => return Err(mode),
        },
    };
    let (x, y, w, h) = (a.0.min(b.0), a.1.min(b.1), (b.0 - a.0).abs(), (b.1 - a.1).abs());
    let fg = o.get("ForegroundColor").and_then(color);
    let bgc = o.get("BackgroundColor").and_then(color);
    let width = num(o, "StrokeWidth").unwrap_or(4.0).clamp(0.5, 100.0);
    let opacity = (num(o, "Opacity").unwrap_or(100.0) / 100.0).clamp(0.05, 1.0);
    let shadow = o.get("DropShadowEnabled").and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|n| n != 0))).unwrap_or(false);
    let dash = if o.get("DashType").and_then(|v| v.as_str()) == Some("Dash") { "dash" } else { "solid" };
    let stroke = json!({ "color": fg.clone().unwrap_or("#E5484DFF".into()), "width": width, "dash": dash });
    let shape = o.get("ToolShape").and_then(|v| v.as_str()).unwrap_or("Rectangle");
    let head = |k: &str| match o.get(k).and_then(|v| v.as_str()) {
        Some(s) if s.contains("Arrow") => "arrow",
        _ => "none",
    };
    let font = || {
        let fam = o.get("FontFamily").or_else(|| o.get("FontName")).and_then(|v| v.as_str()).unwrap_or("system-ui");
        json!({ "family": fam, "size": num(o, "FontSize").unwrap_or(20.0).clamp(6.0, 400.0), "bold": o.get("TextSelectionBold").and_then(|v| v.as_bool()).unwrap_or(false), "italic": o.get("TextSelectionItalic").and_then(|v| v.as_bool()).unwrap_or(false) })
    };
    let text = || {
        o.get("RTFEncodedText").and_then(|v| v.as_str()).and_then(base64).map(|b| rtf_to_text(&String::from_utf8_lossy(&b)))
            .or_else(|| o.get("PlainText").and_then(|v| v.as_str()).map(String::from)).unwrap_or_default()
    };
    let align = match o.get("ToolHorizontalAlign").and_then(|v| v.as_str()) {
        Some("Center") => "center",
        Some("Right") => "right",
        _ => "left",
    };
    let id = uid();
    Ok(match mode.as_str() {
        "Arrow" => {
            let end = if o.get("ArrowEnd").is_none() { "arrow" } else { head("ArrowEnd") };
            json!({ "id": id, "type": "arrow", "a": [a.0, a.1], "b": [b.0, b.1], "stroke": stroke, "heads": { "start": head("ArrowStart"), "end": end }, "shadow": shadow, "opacity": opacity })
        }
        "Line" => json!({ "id": id, "type": "line", "a": [a.0, a.1], "b": [b.0, b.1], "stroke": stroke, "heads": { "start": head("ArrowStart"), "end": head("ArrowEnd") }, "shadow": shadow, "opacity": opacity }),
        "Shape" => {
            let fill = if visible(&bgc) { bgc.clone() } else { None };
            let ty = if shape == "Ellipse" { "ellipse" } else { "rect" };
            let radius = if shape == "RoundedRectangle" { (num(o, "CornerRadiusRatio").unwrap_or(0.2) * w.min(h) / 2.0).round() } else { 0.0 };
            json!({ "id": id, "type": ty, "x": x, "y": y, "w": w, "h": h, "stroke": stroke, "fill": fill, "radius": radius, "shadow": shadow, "opacity": opacity })
        }
        "Highlight" => json!({ "id": id, "type": "highlight", "x": x, "y": y, "w": w, "h": h, "color": bgc.or(fg).unwrap_or("#FFE629FF".into()), "opacity": opacity.min(0.6) }),
        "Blur" => {
            let solid = o.get("BlurType").and_then(|v| v.as_str()).map(|t| t.starts_with("Solid")).unwrap_or(false);
            json!({ "id": id, "type": "blur", "x": x, "y": y, "w": w, "h": h, "mode": if solid { "solid" } else { "blur" },
                    "strength": num(o, "BlurIntensity").unwrap_or(12.0).clamp(3.0, 40.0), "color": o.get("FillColor").and_then(color).unwrap_or("#1C2024FF".into()) })
        }
        "Step" => {
            let label = text();
            let seq = if label.chars().all(|c| c.is_ascii_digit()) { "numeric" } else if label.chars().all(|c| c.is_ascii_lowercase()) { "lower" } else { "upper" };
            let fill = if visible(&bgc) { bgc } else { fg };
            json!({ "id": id, "type": "step", "x": x + w / 2.0, "y": y + h / 2.0, "r": (w.min(h) / 2.0).max(8.0), "label": label, "seq": seq, "color": fill.unwrap_or("#E5484DFF".into()), "textColor": "#FFFFFFFF", "shadow": shadow })
        }
        "Text" => {
            let tc = o.get("TextSelectionColor").and_then(color).or(fg).unwrap_or("#1C2024FF".into());
            json!({ "id": id, "type": "text", "x": x, "y": y, "w": w, "text": text(), "font": font(), "color": tc,
                    "background": if visible(&bgc) { bgc } else { None }, "outline": false, "align": align, "opacity": opacity })
        }
        "Callout" => {
            let fill = if visible(&bgc) { bgc.unwrap() } else { "#FFFFFFFF".into() };
            let tc = o.get("TextSelectionColor").and_then(color).unwrap_or("#1C2024FF".into());
            let shp = if o.get("CalloutShape").and_then(|v| v.as_str()).map(|s| s.contains("Balloon")).unwrap_or(false) { "ellipse" } else { "rounded" };
            json!({ "id": id, "type": "callout", "x": x, "y": y, "w": w, "h": h, "shape": shp, "fill": fill, "stroke": stroke, "text": text(), "font": font(), "color": tc, "align": align, "shadow": shadow, "opacity": opacity })
        }
        "Magnify" => json!({ "id": id, "type": "magnify", "x": x, "y": y, "w": w, "h": h, "scale": (num(o, "MagnifyScale").unwrap_or(200.0) / 100.0).clamp(1.2, 5.0),
                             "shape": if shape == "Ellipse" { "ellipse" } else { "rect" }, "stroke": { "color": fg.unwrap_or("#FFFFFFFF".into()), "width": width, "dash": "solid" }, "shadow": shadow }),
        "Image" | "Stamp" => {
            let bytes = o.get("Image").and_then(|v| v.as_str()).and_then(base64).ok_or(mode.clone())?;
            if !bytes.starts_with(b"\x89PNG") {
                return Err(format!("{mode} (PDF)"));
            }
            let img = image::load_from_memory(&bytes).map_err(|_| mode.clone())?.to_rgba8();
            let png = encode_png(&Rgba { width: img.width(), height: img.height(), data: img.as_raw() }).map_err(|_| mode.clone())?;
            let name = asset_name(&png);
            assets.insert(name.clone(), png);
            json!({ "id": id, "type": "image", "asset": name, "x": x, "y": y, "w": w.max(1.0), "h": h.max(1.0), "opacity": opacity })
        }
        _ => return Err(mode),
    })
}

/// Fundo da página do tamanho da tela: cor da tela e, por cima, o PNG de fundo na sua posição.
fn page_background(page: &Value, png: Option<Vec<u8>>) -> Result<image::RgbaImage, String> {
    let bg = png.map(|b| image::load_from_memory(&b).map(|i| i.to_rgba8())).transpose().map_err(|e| format!("imagem de fundo inválida: {e}"))?;
    let cw = num(page, "CaptureCanvasWidth").map(|v| v.round() as u32).or(bg.as_ref().map(|b| b.width())).unwrap_or(800).clamp(1, MAX_SIDE);
    let ch = num(page, "CaptureCanvasHeight").map(|v| v.round() as u32).or(bg.as_ref().map(|b| b.height())).unwrap_or(600).clamp(1, MAX_SIDE);
    let fill = page.get("CaptureBackgroundColor").and_then(color).unwrap_or("#FFFFFFFF".into());
    let px = |i: usize| u8::from_str_radix(&fill[1 + i * 2..3 + i * 2], 16).unwrap_or(255);
    let mut canvas = image::RgbaImage::from_pixel(cw, ch, image::Rgba([px(0), px(1), px(2), px(3)]));
    if let Some(bg) = bg {
        let (lx, ly) = page.get("CaptureBackgroundLocation").and_then(point).unwrap_or((0.0, 0.0));
        let size = page.get("BackgroundSize").and_then(point);
        let bg = match size {
            Some((w, h)) if (w.round() as u32, h.round() as u32) != bg.dimensions() && w >= 1.0 && h >= 1.0 => image::imageops::resize(&bg, w.round() as u32, h.round() as u32, image::imageops::FilterType::Triangle),
            _ => bg,
        };
        image::imageops::overlay(&mut canvas, &bg, lx.round() as i64, ly.round() as i64);
    }
    Ok(canvas)
}

pub fn import(bytes: &[u8], app_version: &str) -> Result<Imported, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "este ficheiro não é um documento .snagx válido".to_string())?;
    let index: Value = entry(&mut z, "index.json").and_then(|b| serde_json::from_slice(&b).ok()).ok_or("este ficheiro não é um documento .snagx válido")?;
    let meta: Value = entry(&mut z, "metadata.json").and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({}));
    let pages: Vec<String> = index.get("Pages").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|p| p.as_str().map(String::from)).collect()).unwrap_or_default();
    if pages.is_empty() {
        return Err("o documento não tem páginas".into());
    }
    let s = |k: &str| meta.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let source = Source { app: s("AppName"), window: s("WindowName"), url: s("WebURL"), ..Default::default() };
    let mut skipped = BTreeMap::new();
    let mut doc: Option<Document> = None;
    for p in pages.iter().take(200) {
        let page: Value = entry(&mut z, p).and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| format!("página em falta: {p}"))?;
        let png = page.get("CaptureBackgroundImage").and_then(|v| v.as_str()).and_then(|n| entry(&mut z, n));
        let bg = page_background(&page, png)?;
        let dpi = num(&page, "DPI").unwrap_or(96.0);
        let scale = if dpi > 96.0 { (dpi / 96.0).clamp(1.0, 4.0) } else { 1.0 };
        let mut assets = BTreeMap::new();
        let mut objects = Vec::new();
        for o in page.get("CaptureObjects").and_then(|v| v.as_array()).into_iter().flatten() {
            match convert(o, &mut assets) {
                Ok(v) => objects.push(v),
                Err(kind) => *skipped.entry(kind).or_insert(0) += 1,
            }
        }
        let img = Rgba { width: bg.width(), height: bg.height(), data: bg.as_raw() };
        match doc.as_mut() {
            None => {
                let mut d = Document::from_capture(&img, scale, None, source.clone(), app_version)?;
                if let Some((_, pg)) = d.pages.first_mut() {
                    pg["objects"] = Value::Array(objects);
                }
                doc = Some(d);
            }
            Some(d) => {
                d.add_page(&img, scale, objects)?;
            }
        }
        if let Some(d) = doc.as_mut() {
            d.assets.extend(assets);
        }
    }
    let mut doc = doc.ok_or("o documento não tem páginas")?;
    // Passos: o contador continua a seguir ao maior número importado.
    for (_, pg) in doc.pages.iter_mut() {
        let max = pg["objects"].as_array().into_iter().flatten().filter(|o| o["type"] == "step").filter_map(|o| o["label"].as_str()?.parse::<i64>().ok()).max().unwrap_or(0);
        pg["counters"]["step.numeric"] = json!(max + 1);
    }
    if let Some(tags) = meta.get("Tags").and_then(|v| v.as_array()) {
        doc.meta.tags = tags.iter().filter_map(|t| t.as_str().map(String::from)).take(50).collect();
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(&s("CaptureDate"), "%Y-%m-%d %H:%M:%S") {
        if let Some(local) = dt.and_local_timezone(chrono::Local).single() {
            doc.meta.created_at = local.to_rfc3339();
        }
    }
    Ok(Imported { doc, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    fn b64(b: &[u8]) -> String {
        let mut s = String::new();
        for c in b.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for k in 0..4 {
                s.push(if k <= c.len() { B64[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
            }
        }
        s
    }
    fn png(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(c));
        encode_png(&Rgba { width: w, height: h, data: img.as_raw() }).unwrap()
    }

    /// Documento sintético, construído aqui a partir do esquema documentado (nenhum ficheiro real).
    fn sample() -> Vec<u8> {
        let page = json!({
            "Version": "1.0", "DPI": 120, "CaptureCanvasWidth": 300, "CaptureCanvasHeight": 200,
            "CaptureBackgroundImage": "{AAAA-1}.png", "CaptureBackgroundLocation": "20,10", "BackgroundSize": "200,100",
            "CaptureBackgroundColor": "#FF102030",
            "CaptureObjects": [
                { "ToolMode": "Arrow", "PointsArray": ["10.5,20", "110,80.25"], "ForegroundColor": "#FFE5484D", "StrokeWidth": 6, "ArrowStart": "Flat", "ArrowEnd": "RoundedArrow", "Opacity": 100, "DropShadowEnabled": true },
                { "ToolMode": "Shape", "ToolShape": "RoundedRectangle", "PointsArray": ["150,20", "250,120"], "ForegroundColor": "#FF0090FF", "BackgroundColor": "#00000000", "StrokeWidth": 3, "DashType": "Dash", "CornerRadiusRatio": 0.5 },
                { "ToolMode": "Text", "PointsArray": ["30,150", "200,180"], "FontFamily": "Arial", "FontSize": 18, "TextSelectionColor": "#FF111111",
                  "RTFEncodedText": b64(br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}{\colortbl;\red0\green0\blue0;}\f0 Ol\'e1 mundo\par Linha 2 \u8364? fim}"), "ToolHorizontalAlign": "Center" },
                { "ToolMode": "Step", "PointsArray": ["260,140", "290,170"], "PlainText": "3", "BackgroundColor": "#FF30A46C" },
                { "ToolMode": "Image", "PointsArray": ["5,5", "25,25"], "Image": b64(&png(4, 4, [9, 9, 9, 255])) },
                { "ToolMode": "Stamp", "PointsArray": ["5,5", "25,25"], "Image": b64(b"%PDF-1.4 ...") },
                { "ToolMode": "DropZone", "PointsArray": ["0,0", "10,10"] }
            ]
        });
        let meta = json!({ "Version": "1.0", "CaptureDate": "2026-03-12 14:05:09", "Tags": ["fatura", "projeto"], "AppName": "Navegador", "WindowName": "Página", "WebURL": "https://exemplo.pt" });
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut buf));
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("index.json", o).unwrap();
            z.write_all(json!({ "Pages": ["{AAAA-1}.json"], "Version": "1.0" }).to_string().as_bytes()).unwrap();
            z.start_file("metadata.json", o).unwrap();
            z.write_all(meta.to_string().as_bytes()).unwrap();
            z.start_file("{AAAA-1}.json", o).unwrap();
            z.write_all(page.to_string().as_bytes()).unwrap();
            z.start_file("{AAAA-1}.png", o).unwrap();
            z.write_all(&png(100, 50, [200, 10, 10, 255])).unwrap();
            z.finish().unwrap();
        }
        buf
    }

    #[test]
    fn rtf_e_base64() {
        assert_eq!(base64("T2zDoQ==").unwrap(), "Olá".as_bytes());
        assert_eq!(rtf_to_text(r"{\rtf1{\fonttbl{\f0 Arial;}}\b Ol\'e1\b0  \{x\}\par fim}"), "Olá {x}\nfim");
        // \uN com o carácter alternativo saltado; um emoji vem como par substituto (D83D DE00).
        assert_eq!(rtf_to_text(r"{\rtf1\uc1 pre\u231?o \u-10179?\u-8704?}"), "preço \u{1F600}");
    }

    #[test]
    fn importa_documento_sintetico() {
        let r = import(&sample(), "t").unwrap();
        let d = r.doc;
        assert_eq!(d.pages.len(), 1);
        let p = &d.pages[0].1;
        assert_eq!(p["size"], json!([300, 200]));
        assert_eq!(p["pixelScale"], json!(1.25));
        let o = p["objects"].as_array().unwrap();
        assert_eq!(o.len(), 5, "{o:#?}");
        // Seta: pontos, cor reordenada, cabeças.
        assert_eq!(o[0]["type"], "arrow");
        assert_eq!(o[0]["a"], json!([10.5, 20.0]));
        assert_eq!(o[0]["stroke"]["color"], "#E5484DFF");
        assert_eq!(o[0]["heads"], json!({ "start": "none", "end": "arrow" }));
        assert_eq!(o[0]["shadow"], true);
        // Retângulo arredondado tracejado sem preenchimento.
        assert_eq!(o[1]["type"], "rect");
        assert_eq!((o[1]["w"].as_f64(), o[1]["radius"].as_f64(), o[1]["fill"].clone()), (Some(100.0), Some(25.0), Value::Null));
        assert_eq!(o[1]["stroke"]["dash"], "dash");
        // Texto do RTF, com acentos, quebra e o símbolo do euro.
        assert_eq!(o[2]["text"], "Olá mundo\nLinha 2 € fim");
        assert_eq!(o[2]["align"], "center");
        assert_eq!(o[2]["font"]["family"], "Arial");
        // Passo 3 centrado; o contador continua no 4.
        assert_eq!((o[3]["type"].as_str(), o[3]["x"].as_f64(), o[3]["label"].as_str()), (Some("step"), Some(275.0), Some("3")));
        assert_eq!(p["counters"]["step.numeric"], 4);
        // Imagem PNG embebida vira recurso.
        assert_eq!(o[4]["type"], "image");
        assert!(d.assets.contains_key(o[4]["asset"].as_str().unwrap()));
        // Ignorados: o carimbo em PDF e a zona de modelo.
        assert_eq!(r.skipped.values().sum::<usize>(), 2);
        // Metadados.
        assert_eq!(d.meta.tags, vec!["fatura", "projeto"]);
        assert_eq!(d.meta.source.url, "https://exemplo.pt");
        assert!(d.meta.created_at.starts_with("2026-03-12T14:05:09"));
        // Fundo: cor da tela e a imagem na posição indicada, ampliada para BackgroundSize.
        let bg = d.assets.get(p["background"]["asset"].as_str().unwrap()).unwrap();
        let img = image::load_from_memory(bg).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(5, 5).0, [0x10, 0x20, 0x30, 0xFF]);
        assert_eq!(img.get_pixel(120, 60).0, [200, 10, 10, 255]);
        assert_eq!(img.get_pixel(230, 60).0, [0x10, 0x20, 0x30, 0xFF]);
    }

    #[test]
    fn rejeita_ficheiros_invalidos() {
        assert!(import(b"isto nao e zip", "t").is_err());
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut buf));
            z.start_file("index.json", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"{\"Pages\":[]}").unwrap();
            z.finish().unwrap();
        }
        assert!(import(&buf, "t").is_err());
    }
}
