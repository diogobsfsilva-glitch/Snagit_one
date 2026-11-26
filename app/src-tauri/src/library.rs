//! Biblioteca (LIB-01…06): ficheiros numa pasta normal + índice SQLite próprio, reconstruível a
//! partir dos ficheiros (a original depende do Windows Search; aqui funciona igual em Windows e macOS).

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::document;

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub path: String,
    pub name: String,
    pub kind: String,
    pub created_at: String,
    pub modified_at: i64,
    pub width: u32,
    pub height: u32,
    pub app: String,
    pub tags: Vec<String>,
    /// Duração (vídeos), em milissegundos.
    pub duration_ms: i64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct Facets {
    pub apps: Vec<(String, u32)>,
    pub tags: Vec<(String, u32)>,
    pub total: u32,
}

pub struct Library {
    conn: Connection,
    pub dir: PathBuf,
}

pub fn item_id(path: &Path) -> String {
    let h = Sha256::digest(path.to_string_lossy().as_bytes());
    h.iter().take(12).map(|b| format!("{b:02x}")).collect()
}

impl Library {
    pub fn open(db_path: &Path, dir: PathBuf) -> Result<Self, String> {
        if let Some(p) = db_path.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS items(
               id TEXT PRIMARY KEY, path TEXT UNIQUE NOT NULL, name TEXT NOT NULL, kind TEXT NOT NULL,
               created_at TEXT NOT NULL, modified_at INTEGER NOT NULL, width INTEGER, height INTEGER,
               app TEXT NOT NULL DEFAULT '', title TEXT NOT NULL DEFAULT '', url TEXT NOT NULL DEFAULT '',
               tags TEXT NOT NULL DEFAULT '[]', ocr_text TEXT NOT NULL DEFAULT '', thumb BLOB);
             CREATE INDEX IF NOT EXISTS items_created ON items(created_at DESC);",
        )
        .map_err(|e| e.to_string())?;
        // Migração (M5): duração dos vídeos.
        let has_duration: bool = conn
            .prepare("SELECT 1 FROM pragma_table_info('items') WHERE name='duration_ms'")
            .and_then(|mut s| s.exists([]))
            .map_err(|e| e.to_string())?;
        if !has_duration {
            conn.execute_batch("ALTER TABLE items ADD COLUMN duration_ms INTEGER NOT NULL DEFAULT 0;").map_err(|e| e.to_string())?;
        }
        Ok(Library { conn, dir })
    }

    /// Sincroniza o índice com a pasta: indexa novos/alterados e remove os que desapareceram.
    pub fn scan(&mut self) -> Result<usize, String> {
        let mut seen = Vec::new();
        let mut changed = 0;
        for path in walk(&self.dir) {
            let Some(ext) = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) else { continue };
            if ext != document::EXTENSION && !IMAGE_EXT.contains(&ext.as_str()) && ext != "mp4" {
                continue;
            }
            let mtime = mtime(&path);
            let id = item_id(&path);
            seen.push(id.clone());
            let known: Option<i64> = self
                .conn
                .query_row("SELECT modified_at FROM items WHERE id=?1", [&id], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            if known == Some(mtime) {
                continue;
            }
            if self.index_file(&path).is_ok() {
                changed += 1;
            }
        }
        // Apagar entradas de ficheiros que já não existem.
        let ids: Vec<String> = {
            let mut st = self.conn.prepare("SELECT id FROM items").map_err(|e| e.to_string())?;
            let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            rows.filter_map(Result::ok).collect()
        };
        for id in ids.iter().filter(|id| !seen.contains(id)) {
            self.conn.execute("DELETE FROM items WHERE id=?1", [id]).map_err(|e| e.to_string())?;
            changed += 1;
        }
        Ok(changed)
    }

/// Indexa um vídeo encontrado na pasta (miniatura e duração lidas do próprio ficheiro).
    fn index_mp4(&mut self, path: &Path) -> Result<(), String> {
        let (w, h, dur, thumb) = match crate::mf::Decoder::open(path, false) {
            Ok(mut d) => {
                let (w, h, dur) = (d.width, d.height, d.duration / 10_000);
                let thumb = d.next_video().ok().flatten().and_then(|(_, f)| {
                    document::thumbnail_png(&document::Rgba { width: w, height: h, data: &f }, 320).ok()
                });
                (w, h, dur, thumb)
            }
            Err(_) => (0, 0, 0, None), // sistema sem descodificador: entra sem miniatura
        };
        self.index_video(path, thumb, w, h, dur, "")
    }

    /// Regista um vídeo (depois de gravar, cortar ou juntar).
    pub fn index_video(&mut self, path: &Path, thumb: Option<Vec<u8>>, w: u32, h: u32, duration_ms: i64, app: &str) -> Result<(), String> {
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let created = std::fs::metadata(path)
            .and_then(|m| m.created().or_else(|_| m.modified()))
            .map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339())
            .unwrap_or_default();
        self.conn
            .execute(
                "INSERT INTO items(id,path,name,kind,created_at,modified_at,width,height,app,thumb,duration_ms)
                 VALUES(?1,?2,?3,'video',?4,?5,?6,?7,?8,?9,?10)
                 ON CONFLICT(id) DO UPDATE SET path=?2,name=?3,kind='video',created_at=?4,modified_at=?5,width=?6,height=?7,
                   app=CASE WHEN ?8='' THEN app ELSE ?8 END,thumb=?9,duration_ms=?10",
                params![item_id(path), path.to_string_lossy(), name, created, mtime(path), w, h, app, thumb, duration_ms],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// (Re)indexa um ficheiro. Usado no scan e depois de cada gravação.
    pub fn index_file(&mut self, path: &Path) -> Result<(), String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mtime = mtime(path);
        if ext == "mp4" {
            return self.index_mp4(path);
        }
        let (kind, created, w, h, app, title, url, tags, ocr, thumb) = if ext == document::EXTENSION {
            let (_m, meta, thumb, (w, h)) = document::peek(path)?;
            (meta.kind, meta.created_at, w, h, meta.source.app, meta.source.window, meta.source.url, meta.tags, meta.ocr_text, thumb)
        } else {
            let img = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
            let thumb = document::thumbnail_png(&document::Rgba { width: img.width(), height: img.height(), data: img.as_raw() }, 320).ok();
            let created = std::fs::metadata(path)
                .and_then(|m| m.created().or_else(|_| m.modified()))
                .map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339())
                .unwrap_or_default();
            ("image".to_string(), created, img.width(), img.height(), String::new(), String::new(), String::new(), vec![], String::new(), thumb)
        };
        self.conn
            .execute(
                "INSERT INTO items(id,path,name,kind,created_at,modified_at,width,height,app,title,url,tags,ocr_text,thumb)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
                 ON CONFLICT(id) DO UPDATE SET path=?2,name=?3,kind=?4,created_at=?5,modified_at=?6,width=?7,height=?8,
                   app=?9,title=?10,url=?11,tags=?12,ocr_text=?13,thumb=?14",
                params![
                    item_id(path),
                    path.to_string_lossy(),
                    name,
                    kind,
                    created,
                    mtime,
                    w,
                    h,
                    app,
                    title,
                    url,
                    serde_json::to_string(&tags).unwrap(),
                    ocr,
                    thumb
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn query(&self, q: &Query) -> Result<Vec<Item>, String> {
        let like = format!("%{}%", q.text.trim());
        let mut st = self
            .conn
            .prepare(
                "SELECT id,path,name,kind,created_at,modified_at,width,height,app,tags,duration_ms FROM items
                 WHERE (?1 = '%%' OR name LIKE ?1 OR app LIKE ?1 OR title LIKE ?1 OR url LIKE ?1 OR tags LIKE ?1 OR ocr_text LIKE ?1)
                   AND (?2 IS NULL OR kind = ?2) AND (?3 IS NULL OR app = ?3)
                   AND (?4 IS NULL OR tags LIKE '%\"' || ?4 || '\"%')
                 ORDER BY created_at DESC LIMIT ?5",
            )
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map(params![like, q.kind, q.app, q.tag, q.limit.unwrap_or(500)], |r| {
                Ok(Item {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    name: r.get(2)?,
                    kind: r.get(3)?,
                    created_at: r.get(4)?,
                    modified_at: r.get(5)?,
                    width: r.get::<_, Option<u32>>(6)?.unwrap_or(0),
                    height: r.get::<_, Option<u32>>(7)?.unwrap_or(0),
                    app: r.get(8)?,
                    tags: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
                    duration_ms: r.get::<_, Option<i64>>(10)?.unwrap_or(0),
                })
            })
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn facets(&self) -> Result<Facets, String> {
        let mut apps = Vec::new();
        let mut st = self
            .conn
            .prepare("SELECT app, COUNT(*) FROM items WHERE app <> '' GROUP BY app ORDER BY COUNT(*) DESC")
            .map_err(|e| e.to_string())?;
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?))).map_err(|e| e.to_string())? {
            apps.push(r.map_err(|e| e.to_string())?);
        }
        let mut counts = std::collections::BTreeMap::<String, u32>::new();
        let mut st = self.conn.prepare("SELECT tags FROM items").map_err(|e| e.to_string())?;
        for r in st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())? {
            for t in serde_json::from_str::<Vec<String>>(&r.map_err(|e| e.to_string())?).unwrap_or_default() {
                *counts.entry(t).or_default() += 1;
            }
        }
        let total = self.conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        Ok(Facets { apps, tags: counts.into_iter().collect(), total })
    }

    pub fn thumbnail(&self, id: &str) -> Option<Vec<u8>> {
        self.conn
            .query_row("SELECT thumb FROM items WHERE id=?1", [id], |r| r.get::<_, Option<Vec<u8>>>(0))
            .optional()
            .ok()
            .flatten()
            .flatten()
    }

    pub fn path_of(&self, id: &str) -> Option<PathBuf> {
        self.conn
            .query_row("SELECT path FROM items WHERE id=?1", [id], |r| r.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()
            .map(PathBuf::from)
    }

    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        self.conn.execute("DELETE FROM items WHERE id=?1", [id]).map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn mtime(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Percorre a pasta (até 4 níveis), ignorando ficheiros e pastas ocultos.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with('.')).unwrap_or(true) {
                continue;
            }
            if p.is_dir() {
                if depth < 4 {
                    stack.push((p, depth + 1));
                }
            } else {
                out.push(p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Document, Rgba, Source};

    #[test]
    fn scan_query_and_removal() {
        let dir = tempfile::tempdir().unwrap();
        let lib_dir = dir.path().join("lib");
        let mut lib = Library::open(&dir.path().join("idx.sqlite"), lib_dir.clone()).unwrap();
        let px = vec![120u8; 16 * 16 * 4];
        let mut doc = Document::from_capture(
            &Rgba { width: 16, height: 16, data: &px },
            1.0,
            None,
            Source { app: "Navegador".into(), ..Default::default() },
            "t",
        )
        .unwrap();
        doc.meta.tags = vec!["fatura".into()];
        doc.save(&lib_dir.join("a.rcx")).unwrap();
        image::RgbaImage::from_raw(16, 16, px.clone()).unwrap().save(lib_dir.join("b.png")).unwrap();
        std::fs::write(lib_dir.join(".oculto.rcx"), b"x").unwrap();

        assert_eq!(lib.scan().unwrap(), 2);
        assert_eq!(lib.scan().unwrap(), 0, "segundo scan sem alterações");
        assert_eq!(lib.query(&Query::default()).unwrap().len(), 2);
        let q = Query { text: "naveg".into(), ..Default::default() };
        assert_eq!(lib.query(&q).unwrap().len(), 1);
        let q = Query { tag: Some("fatura".into()), ..Default::default() };
        assert_eq!(lib.query(&q).unwrap()[0].name, "a");
        let f = lib.facets().unwrap();
        assert_eq!((f.total, f.apps[0].0.as_str(), f.tags[0].0.as_str()), (2, "Navegador", "fatura"));
        assert!(lib.thumbnail(&item_id(&lib_dir.join("a.rcx"))).is_some());

        std::fs::remove_file(lib_dir.join("b.png")).unwrap();
        lib.scan().unwrap();
        assert_eq!(lib.query(&Query::default()).unwrap().len(), 1);
    }
}
