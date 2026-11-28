//! Captura de ecrã e normalização de coordenadas, comum a Windows e macOS.
//!
//! O `xcap` devolve as coordenadas de monitores e janelas em **píxeis físicos** no Windows e em
//! **pontos** no macOS, mas a imagem capturada vem sempre em píxeis físicos. Por isso convertemos
//! tudo para «píxeis da imagem do monitor» com `scale = largura_da_imagem / largura_do_monitor`.
//! No macOS os píxeis vêm do ScreenCaptureKit (`sck.rs`), em sRGB; o `xcap` dá só a geometria.

use std::time::Instant;

use serde::Serialize;
use xcap::{Monitor, Window};

/// Moldura de imagem RGBA (8 bits por canal, sem pré-multiplicação).
#[derive(Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: std::sync::Arc<Vec<u8>>,
}

/// Retângulo de uma janela já convertido para píxeis da imagem do monitor.
#[derive(Clone, Serialize)]
pub struct WinRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub app: String,
    /// Título da janela (só usado se o utilizador o permitir nas definições).
    #[serde(skip)]
    pub title: String,
    /// Identificador nativo da janela (HWND no Windows), para a UI Automation.
    #[serde(skip)]
    pub id: u32,
}

/// Resultado de uma captura «congelada» de um monitor, antes da seleção.
pub struct Frozen {
    pub frame: Frame,
    pub windows: Vec<WinRect>,
    /// Posição e tamanho do monitor nas unidades nativas do `xcap` (físicas no Windows, pontos no macOS).
    pub mon_x: i32,
    pub mon_y: i32,
    pub mon_w: u32,
    pub mon_h: u32,
    /// Píxeis da imagem por unidade do monitor (1.0 no Windows; 2.0 num ecrã Retina).
    pub scale: f64,
    /// Tempos parciais (diagnóstico): captura do monitor e enumeração das janelas.
    pub capture_ms: f64,
    pub windows_ms: f64,
}

impl Frozen {
    pub fn timings(&self) -> (f64, f64) {
        (self.capture_ms, self.windows_ms)
    }
}

/// Fator que converte unidades do `xcap` em píxeis físicos do ecrã (para comparar com o cursor do Tauri).
fn units_to_physical(m: &Monitor) -> f64 {
    if cfg!(target_os = "macos") {
        m.scale_factor().unwrap_or(1.0) as f64
    } else {
        1.0
    }
}

/// Captura um monitor inteiro. No macOS usa o ScreenCaptureKit e devolve também os números das janelas
/// de aplicação (camadas 0–19), para filtrar a lista de janelas; nos outros sistemas, o `xcap`.
pub fn grab_monitor(m: &Monitor) -> Result<(image::RgbaImage, Option<Vec<u32>>), String> {
    #[cfg(target_os = "macos")]
    {
        let id = m.id().map_err(|e| format!("Monitor::id: {e}"))?;
        crate::sck::capture_display(id).map(|(img, ids)| (img, Some(ids)))
    }
    #[cfg(not(target_os = "macos"))]
    m.capture_image().map(|img| (img, None)).map_err(|e| format!("capture_image: {e}"))
}

/// Monitor que contém o ponto `x`, `y` em píxeis físicos do ecrã (como o Tauri e os cliques) e o fator
/// entre píxeis físicos e unidades do `xcap` (a escala do ecrã no macOS, 1 no Windows).
pub fn monitor_at_phys(x: i32, y: i32) -> Option<(Monitor, f64)> {
    for m in Monitor::all().ok()? {
        let s = units_to_physical(&m);
        let (mx, my) = (m.x().unwrap_or(0) as f64 * s, m.y().unwrap_or(0) as f64 * s);
        let (mw, mh) = (m.width().unwrap_or(0) as f64 * s, m.height().unwrap_or(0) as f64 * s);
        if (x as f64) >= mx && (y as f64) >= my && (x as f64) < mx + mw && (y as f64) < my + mh {
            return Some((m, s));
        }
    }
    None
}

/// Escolhe o monitor onde está o cursor (coordenadas físicas do Tauri); recurso: monitor principal.
pub fn pick_monitor(cursor: Option<(f64, f64)>) -> Result<Monitor, String> {
    let monitors = Monitor::all().map_err(|e| format!("Monitor::all: {e}"))?;
    if monitors.is_empty() {
        return Err("Nenhum monitor encontrado".into());
    }
    if let Some((cx, cy)) = cursor {
        for m in &monitors {
            let s = units_to_physical(m);
            let (x, y) = (m.x().unwrap_or(0) as f64 * s, m.y().unwrap_or(0) as f64 * s);
            let (w, h) = (m.width().unwrap_or(0) as f64 * s, m.height().unwrap_or(0) as f64 * s);
            if cx >= x && cy >= y && cx < x + w && cy < y + h {
                return Ok(m.clone());
            }
        }
    }
    let primary = monitors.iter().find(|m| m.is_primary().unwrap_or(false)).cloned();
    Ok(primary.unwrap_or_else(|| monitors[0].clone()))
}

/// Captura o monitor inteiro e enumera as janelas visíveis desse monitor (mais acima primeiro).
pub fn freeze_monitor(m: &Monitor) -> Result<Frozen, String> {
    let t = Instant::now();
    let (mut img, normal) = grab_monitor(m)?;
    // CAP-07: num monitor em modo HDR, a captura GDI sai lavada; usar FP16 com mapeamento de tons.
    if cfg!(windows) {
        let (cx, cy) = (m.x().unwrap_or(0) + m.width().unwrap_or(0) as i32 / 2, m.y().unwrap_or(0) + m.height().unwrap_or(0) as i32 / 2);
        if let Some(info) = crate::hdr::info(cx, cy).filter(|i| i.hdr) {
            match crate::hdr::capture(cx, cy, info.sdr_white_nits) {
                Ok((w, h, rgba)) if (w, h) == (img.width(), img.height()) => {
                    img = image::RgbaImage::from_raw(w, h, rgba).unwrap_or(img);
                }
                Ok(_) => eprintln!("[recorte] HDR: tamanho diferente (monitor rodado?), a usar a captura GDI"),
                Err(e) => eprintln!("[recorte] HDR: {e}; a usar a captura GDI"),
            }
        }
    }
    let capture_ms = ms(t);

    let (mon_x, mon_y) = (m.x().unwrap_or(0), m.y().unwrap_or(0));
    let (mon_w, mon_h) = (m.width().unwrap_or(img.width()), m.height().unwrap_or(img.height()));
    let scale = if mon_w > 0 { img.width() as f64 / mon_w as f64 } else { 1.0 };

    let t = Instant::now();
    let windows = list_windows(mon_x, mon_y, scale, img.width() as i32, img.height() as i32, normal.as_deref());
    let windows_ms = ms(t);

    let (width, height) = (img.width(), img.height());
    Ok(Frozen {
        frame: Frame { width, height, rgba: std::sync::Arc::new(img.into_raw()) },
        windows,
        mon_x,
        mon_y,
        mon_w,
        mon_h,
        scale,
        capture_ms,
        windows_ms,
    })
}

/// Captura de um monitor posicionada no ecrã virtual (unidades do `xcap`).
pub struct Tile {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub img: image::RgbaImage,
}

/// Junta várias capturas numa só imagem do ecrã virtual, à escala `scale` (px por unidade).
/// Devolve a moldura e a origem/tamanho do ecrã virtual em unidades. Zonas sem monitor ficam transparentes.
pub fn compose_tiles(tiles: &[Tile], scale: f64) -> (Frame, i32, i32, u32, u32) {
    let min_x = tiles.iter().map(|t| t.x).min().unwrap_or(0);
    let min_y = tiles.iter().map(|t| t.y).min().unwrap_or(0);
    let max_x = tiles.iter().map(|t| t.x + t.w as i32).max().unwrap_or(0);
    let max_y = tiles.iter().map(|t| t.y + t.h as i32).max().unwrap_or(0);
    let (uw, uh) = ((max_x - min_x).max(1) as u32, (max_y - min_y).max(1) as u32);
    let (pw, ph) = ((uw as f64 * scale).round() as u32, (uh as f64 * scale).round() as u32);
    let mut canvas = image::RgbaImage::new(pw, ph);
    for t in tiles {
        let (tw, th) = ((t.w as f64 * scale).round() as u32, (t.h as f64 * scale).round() as u32);
        let img = if (t.img.width(), t.img.height()) == (tw, th) {
            t.img.clone()
        } else {
            image::imageops::resize(&t.img, tw, th, image::imageops::FilterType::Triangle)
        };
        let ox = ((t.x - min_x) as f64 * scale).round() as i64;
        let oy = ((t.y - min_y) as f64 * scale).round() as i64;
        image::imageops::replace(&mut canvas, &img, ox, oy);
    }
    let frame = Frame { width: pw, height: ph, rgba: std::sync::Arc::new(canvas.into_raw()) };
    (frame, min_x, min_y, uw, uh)
}

/// Captura TODOS os monitores numa só imagem (CAP-03 «todos os monitores»).
/// Com escalas diferentes (macOS), usa a maior e amplia os restantes.
pub fn freeze_all_monitors() -> Result<Frozen, String> {
    let t = Instant::now();
    let monitors = Monitor::all().map_err(|e| format!("Monitor::all: {e}"))?;
    let mut tiles = Vec::new();
    let mut scale: f64 = 1.0;
    let mut normal: Option<Vec<u32>> = None;
    for m in &monitors {
        let (img, ids) = grab_monitor(m)?;
        if let Some(ids) = ids {
            normal.get_or_insert_with(Vec::new).extend(ids);
        }
        let (w, h) = (m.width().unwrap_or(img.width()), m.height().unwrap_or(img.height()));
        if w > 0 {
            scale = scale.max(img.width() as f64 / w as f64);
        }
        tiles.push(Tile { x: m.x().unwrap_or(0), y: m.y().unwrap_or(0), w, h, img });
    }
    if tiles.is_empty() {
        return Err("Nenhum monitor encontrado".into());
    }
    let (frame, mon_x, mon_y, mon_w, mon_h) = compose_tiles(&tiles, scale);
    let capture_ms = ms(t);
    let t = Instant::now();
    let windows = list_windows(mon_x, mon_y, scale, frame.width as i32, frame.height as i32, normal.as_deref());
    Ok(Frozen { frame, windows, mon_x, mon_y, mon_w, mon_h, scale, capture_ms, windows_ms: ms(t) })
}

/// Lista as janelas de topo que intersetam o monitor, em coordenadas da imagem.
/// A ordem do `xcap` segue a ordem Z (a primeira é a de cima). As janelas desta app são excluídas.
/// Com `only` (macOS), ficam só essas janelas: sem barra de menus, Dock nem Central de notificações.
fn list_windows(mon_x: i32, mon_y: i32, scale: f64, img_w: i32, img_h: i32, only: Option<&[u32]>) -> Vec<WinRect> {
    let own_pid = std::process::id();
    let Ok(all) = Window::all() else { return Vec::new() };
    let mut out = Vec::new();
    for w in all {
        if w.pid().map(|p| p == own_pid).unwrap_or(false) || w.is_minimized().unwrap_or(false) {
            continue;
        }
        if only.is_some_and(|ids| !ids.contains(&w.id().unwrap_or(0))) {
            continue;
        }
        let (Ok(x), Ok(y), Ok(ww), Ok(wh)) = (w.x(), w.y(), w.width(), w.height()) else { continue };
        if ww < 8 || wh < 8 {
            continue;
        }
        let rx = ((x - mon_x) as f64 * scale).round() as i32;
        let ry = ((y - mon_y) as f64 * scale).round() as i32;
        let rw = (ww as f64 * scale).round() as i32;
        let rh = (wh as f64 * scale).round() as i32;
        // Recortar ao monitor; ignorar as que ficam fora.
        let (x0, y0) = (rx.max(0), ry.max(0));
        let (x1, y1) = ((rx + rw).min(img_w), (ry + rh).min(img_h));
        if x1 - x0 < 8 || y1 - y0 < 8 {
            continue;
        }
        out.push(WinRect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
            app: w.app_name().unwrap_or_default(),
            title: w.title().unwrap_or_default(),
            id: w.id().unwrap_or(0),
        });
    }
    out
}

/// Recorta um retângulo (em píxeis da imagem) da moldura congelada, limitado aos bordos.
pub fn crop(frame: &Frame, x: i32, y: i32, w: i32, h: i32) -> Result<Frame, String> {
    let x0 = x.clamp(0, frame.width as i32) as u32;
    let y0 = y.clamp(0, frame.height as i32) as u32;
    let x1 = (x + w).clamp(0, frame.width as i32) as u32;
    let y1 = (y + h).clamp(0, frame.height as i32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return Err("Seleção vazia".into());
    }
    let (cw, ch) = (x1 - x0, y1 - y0);
    let stride = frame.width as usize * 4;
    let mut out = Vec::with_capacity(cw as usize * ch as usize * 4);
    for row in y0..y1 {
        let start = row as usize * stride + x0 as usize * 4;
        out.extend_from_slice(&frame.rgba[start..start + cw as usize * 4]);
    }
    Ok(Frame { width: cw, height: ch, rgba: std::sync::Arc::new(out) })
}

/// Fração de píxeis (amostrados) próximos de magenta puro dentro de um retângulo — usada no autoteste
/// para provar que as janelas protegidas não aparecem na captura.
pub fn magenta_fraction(frame: &Frame, x: i32, y: i32, w: i32, h: i32) -> f64 {
    let (mut hits, mut total) = (0u64, 0u64);
    let step = 3;
    let mut yy = y.max(0);
    while yy < (y + h).min(frame.height as i32) {
        let mut xx = x.max(0);
        while xx < (x + w).min(frame.width as i32) {
            let i = (yy as usize * frame.width as usize + xx as usize) * 4;
            let (r, g, b) = (frame.rgba[i], frame.rgba[i + 1], frame.rgba[i + 2]);
            if r > 230 && g < 30 && b > 230 {
                hits += 1;
            }
            total += 1;
            xx += step;
        }
        yy += step;
    }
    if total == 0 { 0.0 } else { hits as f64 / total as f64 }
}

/// PNG de compressão rápida (filtro Sub) para levar a imagem às páginas: as capturas de ecrã
/// comprimem muito, por isso transfere ~6× menos dados do que o RGBA em bruto (docs/05).
pub fn fast_png(frame: &Frame) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut out = Vec::with_capacity(frame.rgba.len() / 6);
    image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    )
    .write_image(&frame.rgba, frame.width, frame.height, image::ExtendedColorType::Rgba8)
    .map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn ms(t: Instant) -> f64 {
    (t.elapsed().as_secs_f64() * 1000.0 * 10.0).round() / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32) -> Frame {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                v.extend_from_slice(&[x as u8, y as u8, 0, 255]);
            }
        }
        Frame { width: w, height: h, rgba: std::sync::Arc::new(v) }
    }

    #[test]
    fn crop_copies_the_right_pixels() {
        let f = frame(10, 8);
        let c = crop(&f, 2, 3, 4, 2).unwrap();
        assert_eq!((c.width, c.height), (4, 2));
        assert_eq!(&c.rgba[0..4], &[2, 3, 0, 255]);
        assert_eq!(&c.rgba[c.rgba.len() - 4..], &[5, 4, 0, 255]);
    }

    #[test]
    fn crop_is_clamped_to_the_frame() {
        let f = frame(10, 8);
        let c = crop(&f, -5, -5, 8, 8).unwrap();
        assert_eq!((c.width, c.height), (3, 3));
        assert!(crop(&f, 20, 20, 5, 5).is_err());
    }

    #[test]
    fn tiles_compose_into_the_virtual_desktop() {
        // Monitor A 4×2 em (0,0); monitor B 2×2 em (4,-1) com o dobro da densidade (Retina).
        let a = image::RgbaImage::from_pixel(4, 2, image::Rgba([255, 0, 0, 255]));
        let b = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 255, 255]));
        let tiles = [Tile { x: 0, y: 0, w: 4, h: 2, img: a }, Tile { x: 4, y: -1, w: 2, h: 2, img: b }];
        let (f, ox, oy, uw, uh) = compose_tiles(&tiles, 2.0);
        assert_eq!((ox, oy, uw, uh), (0, -1, 6, 3));
        assert_eq!((f.width, f.height), (12, 6));
        let px = |x: u32, y: u32| &f.rgba[((y * f.width + x) * 4) as usize..((y * f.width + x) * 4 + 4) as usize];
        assert_eq!(px(0, 2), &[255, 0, 0, 255]); // A ampliado, deslocado 1 unidade para baixo
        assert_eq!(px(9, 0), &[0, 0, 255, 255]); // B
        assert_eq!(px(0, 0)[3], 0); // zona sem monitor: transparente
    }

    #[test]
    fn magenta_detection() {
        let mut f = frame(12, 12);
        let v = std::sync::Arc::make_mut(&mut f.rgba);
        for px in v.chunks_mut(4) {
            px.copy_from_slice(&[255, 0, 255, 255]);
        }
        assert!(magenta_fraction(&f, 0, 0, 12, 12) > 0.99);
        assert_eq!(magenta_fraction(&frame(12, 12), 0, 0, 12, 12), 0.0);
    }
}
