//! Formato de documento `.rcx` (ver `docs/03-especificacao-funcional.md` §11).
//!
//! Contentor ZIP:
//! ```text
//! manifest.json        { format, schema, app, pages[], createdAt, modifiedAt }
//! meta.json            { kind, createdAt, source{app,window,url}, tags[], ocrText }
//! thumbnail.png        miniatura (≤ 320 px)
//! pages/<id>.json      página (esquema definido pelo editor; o Rust trata-a como JSON opaco)
//! assets/<sha256>.png  recursos binários referenciados pelas páginas por `assets/<sha256>.png`
//! ```
//! Sem caminhos absolutos nem dados específicos do SO (PLT-06, NF-04). Escrita atómica (NF-07).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const FORMAT: &str = "recorte-doc";
pub const SCHEMA: u32 = 1;
pub const EXTENSION: &str = "rcx";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: String,
    pub schema: u32,
    pub app: String,
    pub pages: Vec<String>,
    pub created_at: String,
    pub modified_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub window: String,
    #[serde(default)]
    pub url: String,
    /// Sistema onde se capturou (ex.: «macOS 15.2»), para as informações da captura.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub os: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub kind: String,
    pub created_at: String,
    #[serde(default)]
    pub source: Source,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub ocr_text: String,
}

#[derive(Clone, Debug)]
pub struct Document {
    pub manifest: Manifest,
    pub meta: Meta,
    /// Páginas por ordem: (id, JSON).
    pub pages: Vec<(String, Value)>,
    /// `assets/<sha>.png` → bytes.
    pub assets: BTreeMap<String, Vec<u8>>,
    pub thumbnail: Option<Vec<u8>>,
}

/// Imagem RGBA mínima usada para criar documentos.
pub struct Rgba<'a> {
    pub width: u32,
    pub height: u32,
    pub data: &'a [u8],
}

pub struct CursorObject<'a> {
    pub image: Rgba<'a>,
    /// Canto superior esquerdo do cursor em píxeis da captura.
    pub x: i32,
    pub y: i32,
    pub hotspot: (i32, i32),
}

fn now() -> String {
    chrono::Local::now().to_rfc3339()
}

pub fn encode_png(img: &Rgba) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Default,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(img.data, img.width, img.height, image::ExtendedColorType::Rgba8)
    .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Nome de recurso derivado do conteúdo (deduplicação natural).
pub fn asset_name(bytes: &[u8]) -> String {
    let h = Sha256::digest(bytes);
    let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
    format!("assets/{hex}.png")
}

/// Miniatura PNG com o lado maior ≤ `max`.
pub fn thumbnail_png(img: &Rgba, max: u32) -> Result<Vec<u8>, String> {
    let buf = image::RgbaImage::from_raw(img.width, img.height, img.data.to_vec()).ok_or("imagem inválida")?;
    let scale = (max as f64 / img.width.max(img.height) as f64).min(1.0);
    let (tw, th) = (((img.width as f64 * scale).round() as u32).max(1), ((img.height as f64 * scale).round() as u32).max(1));
    let small = image::imageops::resize(&buf, tw, th, image::imageops::FilterType::Triangle);
    encode_png(&Rgba { width: tw, height: th, data: small.as_raw() })
}

/// Objeto `cursor` editável (CAP-04b), com a imagem guardada nos recursos.
fn cursor_json(assets: &mut BTreeMap<String, Vec<u8>>, c: &CursorObject) -> Result<Value, String> {
    let png = encode_png(&c.image)?;
    let name = asset_name(&png);
    assets.insert(name.clone(), png);
    Ok(json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "type": "cursor",
        "asset": name,
        "x": c.x, "y": c.y, "w": c.image.width, "h": c.image.height,
        "hotspot": [c.hotspot.0, c.hotspot.1],
    }))
}

impl Document {
    /// Objeto cursor para uma página já existente (passos do guia); guarda a imagem nos recursos.
    pub fn cursor_object(&mut self, c: &CursorObject) -> Result<Value, String> {
        cursor_json(&mut self.assets, c)
    }

    /// Cria um documento a partir de uma captura (fundo + cursor opcional como objeto editável, CAP-04b).
    pub fn from_capture(
        img: &Rgba,
        pixel_scale: f64,
        cursor: Option<CursorObject>,
        source: Source,
        app_version: &str,
    ) -> Result<Self, String> {
        let mut assets = BTreeMap::new();
        let bg = encode_png(img)?;
        let bg_name = asset_name(&bg);
        assets.insert(bg_name.clone(), bg);

        let mut objects = Vec::new();
        if let Some(c) = cursor {
            objects.push(cursor_json(&mut assets, &c)?);
        }
        let page_id = format!("p-{}", uuid::Uuid::new_v4());
        let page = json!({
            "id": page_id,
            "size": [img.width, img.height],
            "pixelScale": pixel_scale,
            "dpi": (96.0 * pixel_scale).round(),
            "background": { "asset": bg_name, "size": [img.width, img.height] },
            "crop": null,
            "canvas": { "fill": "#00000000", "padding": 0 },
            "objects": objects,
            "effects": [],
            "counters": { "step.numeric": 1, "step.lower": 1, "step.upper": 1 }
        });
        let created = now();
        Ok(Document {
            manifest: Manifest {
                format: FORMAT.into(),
                schema: SCHEMA,
                app: app_version.into(),
                pages: vec![page_id.clone()],
                created_at: created.clone(),
                modified_at: created.clone(),
            },
            meta: Meta { kind: "image".into(), created_at: created, source, tags: vec![], ocr_text: String::new() },
            pages: vec![(page_id, page)],
            thumbnail: Some(thumbnail_png(img, 320)?),
            assets,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("ZIP inválido: {e}"))?;
        let read = |zip: &mut zip::ZipArchive<std::fs::File>, name: &str| -> Result<Vec<u8>, String> {
            let mut f = zip.by_name(name).map_err(|_| format!("falta {name}"))?;
            let mut v = Vec::new();
            f.read_to_end(&mut v).map_err(|e| e.to_string())?;
            Ok(v)
        };
        let manifest: Manifest =
            serde_json::from_slice(&read(&mut zip, "manifest.json")?).map_err(|e| format!("manifest.json: {e}"))?;
        if manifest.format != FORMAT {
            return Err(format!("formato desconhecido: {}", manifest.format));
        }
        if manifest.schema > SCHEMA {
            return Err(format!("documento criado por uma versão mais recente (esquema {})", manifest.schema));
        }
        let meta: Meta = serde_json::from_slice(&read(&mut zip, "meta.json")?).map_err(|e| format!("meta.json: {e}"))?;
        let mut pages = Vec::new();
        for id in &manifest.pages {
            if !is_safe_id(id) {
                return Err(format!("id de página inválido: {id}"));
            }
            let v: Value = serde_json::from_slice(&read(&mut zip, &format!("pages/{id}.json"))?).map_err(|e| e.to_string())?;
            pages.push((id.clone(), v));
        }
        let mut assets = BTreeMap::new();
        let names: Vec<String> = zip
            .file_names()
            .filter_map(|n| n.ok().map(|n| n.to_string()))
            .filter(|n| n.starts_with("assets/"))
            .collect();
        for n in names {
            if is_asset_name(&n) {
                assets.insert(n.clone(), read(&mut zip, &n)?);
            }
        }
        let thumbnail = read(&mut zip, "thumbnail.png").ok();
        Ok(Document { manifest, meta, pages, assets, thumbnail })
    }

    /// Acrescenta uma página com o fundo `img` e os objetos dados (STP-01/02). Devolve o id.
    pub fn add_page(&mut self, img: &Rgba, pixel_scale: f64, objects: Vec<Value>) -> Result<String, String> {
        let bg = encode_png(img)?;
        let bg_name = asset_name(&bg);
        self.assets.insert(bg_name.clone(), bg);
        let id = format!("p-{}", uuid::Uuid::new_v4());
        let page = json!({
            "id": id,
            "size": [img.width, img.height],
            "pixelScale": pixel_scale,
            "dpi": (96.0 * pixel_scale).round(),
            "background": { "asset": bg_name, "size": [img.width, img.height] },
            "crop": null,
            "canvas": { "fill": "#00000000", "padding": 0 },
            "objects": objects,
            "effects": [],
            "counters": { "step.numeric": 1, "step.lower": 1, "step.upper": 1 }
        });
        self.pages.push((id.clone(), page));
        Ok(id)
    }

    /// Reordena as páginas pela lista de ids; as que não aparecem são removidas (fica pelo menos uma).
    pub fn reorder(&mut self, ids: &[String]) -> Result<(), String> {
        let mut next = Vec::new();
        for id in ids {
            if let Some(i) = self.pages.iter().position(|(pid, _)| pid == id) {
                next.push(self.pages.remove(i));
            }
        }
        if next.is_empty() {
            return Err("o documento tem de ficar com pelo menos uma página".into());
        }
        self.pages = next;
        Ok(())
    }

    /// Grava de forma atómica (ficheiro temporário na mesma pasta + rename).
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        self.gc_assets();
        self.manifest.modified_at = now();
        self.manifest.pages = self.pages.iter().map(|(id, _)| id.clone()).collect();
        let dir = path.parent().ok_or("caminho sem pasta")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let tmp = dir.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
        let res = (|| -> Result<(), String> {
            let f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            let mut z = zip::ZipWriter::new(f);
            let json_opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            let raw_opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            let put = |z: &mut zip::ZipWriter<std::fs::File>, name: &str, bytes: &[u8], o| -> Result<(), String> {
                z.start_file(name, o).map_err(|e| e.to_string())?;
                z.write_all(bytes).map_err(|e| e.to_string())
            };
            put(&mut z, "manifest.json", &serde_json::to_vec_pretty(&self.manifest).unwrap(), json_opts)?;
            put(&mut z, "meta.json", &serde_json::to_vec_pretty(&self.meta).unwrap(), json_opts)?;
            if let Some(t) = &self.thumbnail {
                put(&mut z, "thumbnail.png", t, raw_opts)?;
            }
            for (id, page) in &self.pages {
                put(&mut z, &format!("pages/{id}.json"), &serde_json::to_vec_pretty(page).unwrap(), json_opts)?;
            }
            for (name, bytes) in &self.assets {
                put(&mut z, name, bytes, raw_opts)?; // PNG já vem comprimido
            }
            z.finish().map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(e) = res {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        replace_file(&tmp, path)
    }

    /// Remove recursos que já nenhuma página referencia.
    pub fn gc_assets(&mut self) {
        let text: String = self.pages.iter().map(|(_, p)| p.to_string()).collect();
        self.assets.retain(|name, _| text.contains(name.as_str()));
    }

    pub fn first_page(&self) -> Option<&Value> {
        self.pages.first().map(|(_, p)| p)
    }

    pub fn size(&self) -> (u32, u32) {
        let p = self.first_page();
        let get = |i| p.and_then(|p| p["size"][i].as_u64()).unwrap_or(0) as u32;
        (get(0), get(1))
    }
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn is_asset_name(n: &str) -> bool {
    n.strip_prefix("assets/")
        .and_then(|r| r.strip_suffix(".png"))
        .map(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or(false)
}

pub fn replace_file(tmp: &Path, dest: &Path) -> Result<(), String> {
    // `rename` substitui de forma atómica em Windows (MoveFileEx com REPLACE_EXISTING) e em Unix. Numa
    // pasta sincronizada (OneDrive, Dropbox) o cliente pode ter o destino aberto por instantes: repete
    // com esperas crescentes (~1,5 s no total) antes de desistir.
    let mut last = None;
    for wait in [0, 50, 100, 200, 400, 800] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        match std::fs::rename(tmp, dest) {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
    }
    let _ = std::fs::remove_file(tmp);
    Err(format!("gravar {}: {}", dest.display(), last.unwrap()))
}

/// Lê só o manifesto, metadados e miniatura (para indexar sem carregar os recursos).
pub fn peek(path: &Path) -> Result<(Manifest, Meta, Option<Vec<u8>>, (u32, u32)), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let mut f = zip.by_name(name).ok()?;
        let mut v = Vec::new();
        f.read_to_end(&mut v).ok()?;
        Some(v)
    };
    let manifest: Manifest = serde_json::from_slice(&read("manifest.json").ok_or("sem manifest")?).map_err(|e| e.to_string())?;
    let meta: Meta = serde_json::from_slice(&read("meta.json").ok_or("sem meta")?).map_err(|e| e.to_string())?;
    let thumb = read("thumbnail.png");
    let size = manifest
        .pages
        .first()
        .and_then(|id| read(&format!("pages/{id}.json")))
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .map(|p| (p["size"][0].as_u64().unwrap_or(0) as u32, p["size"][1].as_u64().unwrap_or(0) as u32))
        .unwrap_or((0, 0));
    Ok((manifest, meta, thumb, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varias_paginas() {
        let px = vec![200u8; 4 * 4 * 4];
        let img = Rgba { width: 4, height: 4, data: &px };
        let mut d = Document::from_capture(&img, 1.0, None, Source::default(), "t").unwrap();
        let first = d.pages[0].0.clone();
        let p2 = d.add_page(&img, 1.0, vec![json!({ "id": "o1", "type": "step", "x": 1, "y": 1, "r": 2, "label": "2" })]).unwrap();
        let p3 = d.add_page(&img, 1.0, vec![]).unwrap();
        let path = std::env::temp_dir().join(format!("recorte-pag-{}.rcx", uuid::Uuid::new_v4()));
        d.save(&path).unwrap();
        let mut l = Document::load(&path).unwrap();
        assert_eq!(l.pages.iter().map(|p| p.0.clone()).collect::<Vec<_>>(), vec![first.clone(), p2.clone(), p3.clone()]);
        assert_eq!(l.pages[1].1["objects"][0]["label"], "2");
        l.reorder(&[p3.clone(), first.clone()]).unwrap();
        assert_eq!(l.pages.iter().map(|p| p.0.clone()).collect::<Vec<_>>(), vec![p3, first]);
        assert!(l.reorder(&[]).is_err());
        let _ = std::fs::remove_file(&path);
    }

    fn img(w: u32, h: u32, v: u8) -> Vec<u8> {
        vec![v; (w * h * 4) as usize]
    }

    #[test]
    fn roundtrip_with_cursor_and_gc() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.rcx");
        let data = img(40, 30, 200);
        let cur = img(8, 8, 10);
        let mut doc = Document::from_capture(
            &Rgba { width: 40, height: 30, data: &data },
            1.25,
            Some(CursorObject { image: Rgba { width: 8, height: 8, data: &cur }, x: 3, y: 4, hotspot: (1, 1) }),
            Source { app: "Teste".into(), ..Default::default() },
            "0.0.0",
        )
        .unwrap();
        assert_eq!(doc.assets.len(), 2);
        doc.assets.insert(asset_name(b"orfao"), b"orfao".to_vec());
        doc.save(&path).unwrap();
        assert_eq!(doc.assets.len(), 2, "recurso órfão removido");

        let back = Document::load(&path).unwrap();
        assert_eq!(back.size(), (40, 30));
        assert_eq!(back.meta.source.app, "Teste");
        assert_eq!(back.first_page().unwrap()["objects"][0]["type"], "cursor");
        assert_eq!(back.first_page().unwrap()["dpi"], 120.0);
        let (m, _, thumb, size) = peek(&path).unwrap();
        assert_eq!(m.format, FORMAT);
        assert!(thumb.is_some());
        assert_eq!(size, (40, 30));
        // Sem ficheiros temporários deixados para trás.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejects_bad_names() {
        assert!(is_asset_name(&asset_name(b"x")));
        assert!(!is_asset_name("assets/../x.png"));
        assert!(!is_safe_id("../evil"));
    }
}
