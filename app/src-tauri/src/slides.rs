//! Vídeo a partir de imagens (VID-09): cada imagem é um diapositivo com a sua duração, com
//! transições (corte, desvanecer ou empurrar) e narração opcional gravada pelo microfone.
//! A linha temporal é pura e testada; a codificação usa o mesmo codificador H.264/AAC da gravação.

use crate::mf::{Encoder, AUDIO_RATE, SECOND};
use image::RgbaImage;
use std::path::Path;

pub const FPS: u32 = 30;
pub const MAX_SLIDES: usize = 200;
const MAX_SIDE: (u32, u32) = (1920, 1080);
/// Intervalo máximo entre fotogramas repetidos de um diapositivo parado (procura e compatibilidade).
const HOLD_STEP: i64 = SECOND / 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    Cut,
    Fade,
    Push,
}

impl Transition {
    pub fn parse(s: &str) -> Transition {
        match s {
            "fade" => Transition::Fade,
            "push" => Transition::Push,
            _ => Transition::Cut,
        }
    }
}

/// Um troço do vídeo: o diapositivo `from` (e, numa transição, o `to` com progresso `t` ∈ ]0,1[),
/// visível de `ts` durante `dur` (unidades de 100 ns).
#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub from: usize,
    pub to: Option<usize>,
    pub t: f32,
    pub ts: i64,
    pub dur: i64,
}

/// Linha temporal: a transição ocupa o fim de cada diapositivo (a duração total é a soma das
/// durações) e fica limitada a metade do mais curto dos dois diapositivos.
pub fn timeline(durs_ms: &[u32], trans: Transition, trans_ms: u32, fps: u32) -> Vec<Seg> {
    let ms = |m: u32| m as i64 * SECOND / 1000;
    let frame = SECOND / fps as i64;
    let mut out = Vec::new();
    let mut ts = 0i64;
    for (i, &d) in durs_ms.iter().enumerate() {
        let d = ms(d.max(100));
        let next = durs_ms.get(i + 1).map(|&n| ms(n.max(100)));
        let tr = match (trans, next) {
            (Transition::Cut, _) | (_, None) => 0,
            (_, Some(n)) => (ms(trans_ms).min(d / 2).min(n / 2) / frame) * frame,
        };
        // parte parada, em passos de no máximo HOLD_STEP
        let hold_end = ts + d - tr;
        while ts < hold_end {
            let dur = (hold_end - ts).min(HOLD_STEP);
            out.push(Seg { from: i, to: None, t: 0.0, ts, dur });
            ts += dur;
        }
        // transição, um fotograma de cada vez
        let n = tr / frame;
        for k in 0..n {
            out.push(Seg { from: i, to: Some(i + 1), t: (k + 1) as f32 / (n + 1) as f32, ts, dur: frame });
            ts += frame;
        }
    }
    out
}

/// Tamanho do vídeo: o maior diapositivo, reduzido para caber em 1920×1080, com lados pares.
pub fn video_size(sizes: &[(u32, u32)]) -> (u32, u32) {
    let w = sizes.iter().map(|s| s.0).max().unwrap_or(2).max(2);
    let h = sizes.iter().map(|s| s.1).max().unwrap_or(2).max(2);
    let k = (MAX_SIDE.0 as f64 / w as f64).min(MAX_SIDE.1 as f64 / h as f64).min(1.0);
    let even = |v: f64| ((v.round() as u32) / 2 * 2).max(2);
    (even(w as f64 * k), even(h as f64 * k))
}

/// Diapositivo centrado numa tela `w`×`h` de fundo escuro, sem distorção.
pub fn letterbox(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let k = (w as f64 / img.width() as f64).min(h as f64 / img.height() as f64);
    let (sw, sh) = (((img.width() as f64 * k).round() as u32).clamp(1, w), ((img.height() as f64 * k).round() as u32).clamp(1, h));
    let scaled = if (sw, sh) == img.dimensions() { img.clone() } else { image::imageops::resize(img, sw, sh, image::imageops::FilterType::Triangle) };
    let mut out = RgbaImage::from_pixel(w, h, image::Rgba([17, 17, 17, 255]));
    // compor sobre o fundo (imagens com transparência)
    let (ox, oy) = ((w - sw) / 2, (h - sh) / 2);
    for (x, y, p) in scaled.enumerate_pixels() {
        let a = p[3] as u32;
        let d = out.get_pixel_mut(x + ox, y + oy);
        for c in 0..3 {
            d[c] = ((p[c] as u32 * a + d[c] as u32 * (255 - a)) / 255) as u8;
        }
    }
    out
}

/// Fotograma de uma transição entre `a` e `b` (do mesmo tamanho).
pub fn blend(a: &RgbaImage, b: &RgbaImage, trans: Transition, t: f32) -> RgbaImage {
    let (w, h) = a.dimensions();
    match trans {
        Transition::Push => {
            let off = ((w as f32) * t).round() as u32;
            let mut out = RgbaImage::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    let sx = x + off;
                    let p = if sx < w { *a.get_pixel(sx, y) } else { *b.get_pixel(sx - w, y) };
                    out.put_pixel(x, y, p);
                }
            }
            out
        }
        _ => {
            let k = (t.clamp(0.0, 1.0) * 256.0) as u32;
            let mut out = a.clone();
            for (o, p) in out.as_mut().iter_mut().zip(b.as_raw()) {
                *o = ((*o as u32 * (256 - k) + *p as u32 * k) >> 8) as u8;
            }
            out
        }
    }
}

/// Codifica o vídeo. `narration`: PCM 16 bits estéreo a 48 kHz (ajustado à duração do vídeo).
/// Devolve (largura, altura, duração em 100 ns).
pub fn encode(slides: &[RgbaImage], durs_ms: &[u32], trans: Transition, trans_ms: u32, narration: Option<&[i16]>, dst: &Path) -> Result<(u32, u32, i64), String> {
    if slides.is_empty() || slides.len() != durs_ms.len() {
        return Err("sem imagens para o vídeo".into());
    }
    if slides.len() > MAX_SLIDES {
        return Err(format!("no máximo {MAX_SLIDES} imagens"));
    }
    let (w, h) = video_size(&slides.iter().map(|s| s.dimensions()).collect::<Vec<_>>());
    let segs = timeline(durs_ms, trans, trans_ms, FPS);
    let total = segs.last().map(|s| s.ts + s.dur).unwrap_or(0);
    let mut enc = Encoder::new(dst, w, h, FPS, narration.is_some())?;
    // Só os diapositivos em uso ficam na memória (o atual e o seguinte).
    let mut cache: Vec<(usize, RgbaImage)> = Vec::new();
    let get = |i: usize, cache: &mut Vec<(usize, RgbaImage)>| -> RgbaImage {
        if let Some((_, img)) = cache.iter().find(|(k, _)| *k == i) {
            return img.clone();
        }
        let img = letterbox(&slides[i], w, h);
        cache.retain(|(k, _)| *k + 1 >= i);
        cache.push((i, img.clone()));
        img
    };
    for s in &segs {
        let a = get(s.from, &mut cache);
        let frame = match s.to {
            Some(to) => blend(&a, &get(to, &mut cache), trans, s.t),
            None => a,
        };
        enc.write_video(frame.as_raw(), s.ts, s.dur)?;
    }
    if let Some(pcm) = narration {
        let want = (total as i128 * AUDIO_RATE as i128 / SECOND as i128) as usize * 2;
        let mut pcm = pcm.to_vec();
        pcm.resize(want, 0);
        const BLOCK: usize = 960 * 2; // 20 ms
        for (k, chunk) in pcm.chunks(BLOCK).enumerate() {
            enc.write_audio(chunk, (k * 960) as i64 * SECOND / AUDIO_RATE as i64)?;
        }
    }
    enc.finish()?;
    Ok((w, h, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linha_temporal() {
        let f = SECOND / 30;
        // Corte: só partes paradas, em passos de 0,5 s; duração total = soma.
        let t = timeline(&[1200, 500], Transition::Cut, 400, 30);
        assert!(t.iter().all(|s| s.to.is_none() && s.dur <= HOLD_STEP));
        assert_eq!(t.last().map(|s| s.ts + s.dur), Some(17 * SECOND / 10));
        assert_eq!(t.iter().filter(|s| s.from == 0).map(|s| s.dur).sum::<i64>(), 12 * SECOND / 10);
        // Desvanecer: 300 ms = 9 fotogramas no fim do primeiro, com progresso crescente.
        let t = timeline(&[1000, 1000, 1000], Transition::Fade, 300, 30);
        let tr: Vec<&Seg> = t.iter().filter(|s| s.to == Some(1)).collect();
        assert_eq!(tr.len(), 9);
        assert!(tr.windows(2).all(|w| w[0].t < w[1].t && w[1].ts == w[0].ts + f));
        assert!(tr[0].t > 0.0 && tr[8].t < 1.0);
        assert!(t.iter().all(|s| s.to != Some(3)), "sem transição depois do último");
        assert_eq!(t.last().map(|s| s.ts + s.dur), Some(3 * SECOND));
        // Sem buracos nem sobreposições.
        assert!(t.windows(2).all(|w| w[1].ts == w[0].ts + w[0].dur));
        // Transição limitada a metade do diapositivo mais curto.
        let t = timeline(&[2000, 200], Transition::Push, 1000, 30);
        assert_eq!(t.iter().filter(|s| s.to.is_some()).count(), 3);
    }

    #[test]
    fn tamanho_e_composicao() {
        assert_eq!(video_size(&[(800, 600), (1023, 401)]), (1022, 600));
        assert_eq!(video_size(&[(3840, 1000)]), (1920, 500));
        assert_eq!(video_size(&[(1000, 4000)]), (270, 1080));
        let img = RgbaImage::from_pixel(100, 50, image::Rgba([200, 0, 0, 255]));
        let lb = letterbox(&img, 200, 200);
        assert_eq!(lb.get_pixel(100, 100)[0], 200, "centro com a imagem");
        assert_eq!(lb.get_pixel(100, 10)[0], 17, "faixas de fundo");
        let a = RgbaImage::from_pixel(4, 2, image::Rgba([0, 0, 0, 255]));
        let b = RgbaImage::from_pixel(4, 2, image::Rgba([200, 200, 200, 255]));
        assert!((95..=105).contains(&blend(&a, &b, Transition::Fade, 0.5).get_pixel(0, 0)[0]));
        let p = blend(&a, &b, Transition::Push, 0.5);
        assert_eq!((p.get_pixel(1, 0)[0], p.get_pixel(2, 0)[0]), (0, 200));
    }

    /// Vídeo a partir de três imagens sintéticas (sem áudio): duração, tamanho e cores no tempo certo.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn video_de_imagens() {
        use crate::mf::Decoder;
        let colors = [[220u8, 40, 40, 255], [40, 180, 60, 255], [40, 80, 220, 255]];
        let slides: Vec<RgbaImage> = colors.iter().enumerate().map(|(i, c)| RgbaImage::from_pixel(320 + i as u32 * 40, 240, image::Rgba(*c))).collect();
        let path = std::env::temp_dir().join(format!("recorte-slides-{}.mp4", uuid::Uuid::new_v4()));
        let (w, h, dur) = encode(&slides, &[600, 600, 600], Transition::Fade, 300, None, &path).unwrap();
        assert_eq!((w, h), (400, 240));
        assert_eq!(dur, 18 * SECOND / 10);
        let mut dec = Decoder::open(&path, false).unwrap();
        assert_eq!((dec.width, dec.height), (400, 240));
        assert!((dec.duration - dur).abs() < SECOND / 10, "duração {}", dec.duration);
        assert!(!dec.has_audio);
        let mut seen = Vec::new();
        while let Some((ts, f)) = dec.next_video().unwrap() {
            let i = ((h / 2 * w + w / 2) * 4) as usize;
            seen.push((ts, [f[i], f[i + 1], f[i + 2]]));
        }
        let at = |t: i64| seen.iter().rev().find(|(ts, _)| *ts <= t).map(|s| s.1).unwrap();
        let close = |p: [u8; 3], c: [u8; 4]| (0..3).all(|k| (p[k] as i32 - c[k] as i32).abs() < 30);
        assert!(close(at(SECOND / 10), colors[0]), "início: {:?}", at(SECOND / 10));
        assert!(close(at(SECOND * 9 / 10), colors[1]), "meio: {:?}", at(SECOND * 9 / 10));
        assert!(close(at(SECOND * 17 / 10), colors[2]), "fim: {:?}", at(SECOND * 17 / 10));
        // A meio da primeira transição a cor está entre as duas.
        let mid = at(SECOND * 9 / 20 + SECOND / 15);
        assert!(!close(mid, colors[0]) && !close(mid, colors[1]), "transição: {mid:?}");
        drop(dec);
        let _ = std::fs::remove_file(&path);
    }
}
