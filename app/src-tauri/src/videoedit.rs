//! Editor de vídeo mínimo (VID-08): manter/remover segmentos, juntar clips, extrair fotograma e
//! exportar GIF. Recodifica com a Media Foundation (simples e robusto para clips de ecrã curtos).
//! Tempos em unidades de 100 ns.

use std::path::Path;

use crate::mf::{Decoder, Encoder, AUDIO_RATE, SECOND};

/// Escreve fotogramas com frame rate variável: cada um dura até ao seguinte.
struct VideoOut {
    pending: Option<(i64, Vec<u8>)>,
}

impl VideoOut {
    fn push(&mut self, enc: &mut Encoder, ts: i64, frame: Vec<u8>) -> Result<(), String> {
        if let Some((p, f)) = self.pending.take() {
            if ts > p {
                enc.write_video(&f, p, ts - p)?;
            }
        }
        self.pending = Some((ts, frame));
        Ok(())
    }
    fn flush(&mut self, enc: &mut Encoder, end: i64) -> Result<(), String> {
        if let Some((p, f)) = self.pending.take() {
            enc.write_video(&f, p, (end - p).max(SECOND / 30))?;
        }
        Ok(())
    }
}

/// Ajusta um fotograma RGBA a `w`×`h` (proporção mantida, barras pretas).
fn fit(frame: Vec<u8>, fw: u32, fh: u32, w: u32, h: u32) -> Vec<u8> {
    if (fw, fh) == (w, h) {
        return frame;
    }
    let img = image::RgbaImage::from_raw(fw, fh, frame).unwrap_or_default();
    let k = (w as f64 / fw as f64).min(h as f64 / fh as f64);
    let (nw, nh) = (((fw as f64 * k).round() as u32).max(1), ((fh as f64 * k).round() as u32).max(1));
    let small = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
    let mut out = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 255]));
    image::imageops::overlay(&mut out, &small, ((w - nw) / 2) as i64, ((h - nh) / 2) as i64);
    out.into_raw()
}

/// Normaliza intervalos: ordenados, sem sobreposições, dentro de `[0, dur)`.
pub fn normalize(ranges: &[(i64, i64)], dur: i64) -> Vec<(i64, i64)> {
    let mut r: Vec<(i64, i64)> = ranges.iter().map(|&(a, b)| (a.clamp(0, dur), b.clamp(0, dur))).filter(|(a, b)| b > a).collect();
    r.sort();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (a, b) in r {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Copia os intervalos `keep` de `dec` para `enc` a partir de `offset`; devolve o novo `offset`.
fn copy_ranges(dec: &mut Decoder, enc: &mut Encoder, keep: &[(i64, i64)], mut offset: i64, size: (u32, u32)) -> Result<i64, String> {
    let (w, h) = size;
    let (dw, dh) = (dec.width, dec.height);
    for &(a, b) in keep {
        // Vídeo
        dec.select(true, false)?;
        dec.seek(a)?;
        let mut out = VideoOut { pending: None };
        let mut before: Option<Vec<u8>> = None;
        while let Some((ts, f)) = dec.next_video()? {
            if ts >= b {
                break;
            }
            let f = fit(f, dw, dh, w, h);
            if ts < a {
                before = Some(f); // o fotograma que está no ecrã no instante `a`
                continue;
            }
            if let Some(bf) = before.take() {
                if ts > a {
                    out.push(enc, offset, bf)?;
                }
            }
            out.push(enc, offset + ts - a, f)?;
        }
        if let Some(bf) = before.take() {
            out.push(enc, offset, bf)?;
        }
        out.flush(enc, offset + b - a)?;

        // Áudio (silêncio se a origem não tiver e o destino tiver)
        if enc.has_audio() {
            let (sa, sb) = (a * AUDIO_RATE as i64 / SECOND, b * AUDIO_RATE as i64 / SECOND);
            let base = offset * AUDIO_RATE as i64 / SECOND;
            let mut written = 0i64;
            if dec.has_audio {
                dec.select(false, true)?;
                dec.seek(a)?;
                while let Some((ts, pcm)) = dec.next_audio()? {
                    let s0 = ts * AUDIO_RATE as i64 / SECOND;
                    let n = (pcm.len() / 2) as i64;
                    if s0 >= sb {
                        break;
                    }
                    let (from, to) = ((sa - s0).clamp(0, n), (sb - s0).clamp(0, n));
                    // Manter a continuidade: o destino avança sempre a partir de `written`.
                    let start = s0 + from - sa;
                    if start < written || to <= from {
                        continue;
                    }
                    if start > written {
                        enc.write_audio(&vec![0i16; ((start - written) * 2) as usize], (base + written) * SECOND / AUDIO_RATE as i64)?;
                        written = start;
                    }
                    enc.write_audio(&pcm[(from * 2) as usize..(to * 2) as usize], (base + written) * SECOND / AUDIO_RATE as i64)?;
                    written += to - from;
                }
            }
            let total = sb - sa;
            if written < total {
                enc.write_audio(&vec![0i16; ((total - written) * 2) as usize], (base + written) * SECOND / AUDIO_RATE as i64)?;
            }
        }
        offset += b - a;
    }
    Ok(offset)
}

/// Novo vídeo só com os intervalos `keep` de `src`. Devolve (largura, altura, duração).
pub fn keep_ranges(src: &Path, dst: &Path, keep: &[(i64, i64)]) -> Result<(u32, u32, i64), String> {
    let mut dec = Decoder::open(src, true)?;
    let keep = normalize(keep, dec.duration);
    if keep.is_empty() {
        return Err("a seleção está vazia".into());
    }
    let size = (dec.width & !1, dec.height & !1);
    let mut enc = Encoder::new(dst, size.0, size.1, 30, dec.has_audio)?;
    let dur = copy_ranges(&mut dec, &mut enc, &keep, 0, size)?;
    enc.finish()?;
    Ok((size.0, size.1, dur))
}

/// Cópia sem som (P21): o vídeo inteiro, sem a faixa de áudio.
pub fn silent_copy(src: &Path, dst: &Path) -> Result<(u32, u32, i64), String> {
    let mut dec = Decoder::open(src, false)?;
    let size = (dec.width & !1, dec.height & !1);
    let mut enc = Encoder::new(dst, size.0, size.1, 30, false)?;
    let dur = dec.duration;
    let out = copy_ranges(&mut dec, &mut enc, &[(0, dur)], 0, size)?;
    enc.finish()?;
    Ok((size.0, size.1, out))
}

/// Junta vídeos pela ordem dada; o tamanho é o do primeiro (os outros ajustam-se com barras).
pub fn join(srcs: &[&Path], dst: &Path) -> Result<(u32, u32, i64), String> {
    let mut decs = srcs.iter().map(|p| Decoder::open(p, true)).collect::<Result<Vec<_>, _>>()?;
    let first = decs.first().ok_or("nada para juntar")?;
    let size = (first.width & !1, first.height & !1);
    let audio = decs.iter().any(|d| d.has_audio);
    let mut enc = Encoder::new(dst, size.0, size.1, 30, audio)?;
    let mut offset = 0;
    for d in decs.iter_mut() {
        let dur = d.duration;
        offset = copy_ranges(d, &mut enc, &[(0, dur)], offset, size)?;
    }
    enc.finish()?;
    Ok((size.0, size.1, offset))
}

/// Fotograma visível no instante `t` (RGBA).
pub fn frame_at(src: &Path, t: i64) -> Result<(u32, u32, Vec<u8>), String> {
    let mut dec = Decoder::open(src, false)?;
    dec.seek(t)?;
    let mut cur = None;
    while let Some((ts, f)) = dec.next_video()? {
        if ts > t && cur.is_some() {
            break;
        }
        cur = Some(f);
    }
    cur.map(|f| (dec.width, dec.height, f)).ok_or_else(|| "sem fotogramas".into())
}

/// Opções do GIF (VID-08): intervalo, fps, largura e qualidade da paleta (1 = melhor, 30 = mais rápido).
pub struct GifOptions {
    pub start: i64,
    pub end: i64,
    pub fps: u32,
    pub width: u32,
    pub speed: i32,
}

/// Exporta GIF; fotogramas repetidos são fundidos (atraso maior) para reduzir o tamanho.
pub fn gif(src: &Path, dst: &Path, o: &GifOptions) -> Result<u32, String> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame};
    let mut dec = Decoder::open(src, false)?;
    let (a, b) = (o.start.clamp(0, dec.duration), o.end.clamp(0, dec.duration));
    if b <= a {
        return Err("intervalo vazio".into());
    }
    let fps = o.fps.clamp(1, 30) as i64;
    let w = o.width.clamp(16, dec.width.max(16));
    let h = ((dec.height as f64 * w as f64 / dec.width as f64).round() as u32).max(1);
    let file = std::fs::File::create(dst).map_err(|e| e.to_string())?;
    let mut enc = GifEncoder::new_with_speed(std::io::BufWriter::new(file), o.speed.clamp(1, 30));
    enc.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;

    dec.seek(a)?;
    let step = SECOND / fps;
    let mut t = a;
    let mut cur: Option<Vec<u8>> = None;
    let mut next_frame = dec.next_video()?;
    let mut held: Option<(Vec<u8>, i64)> = None; // fotograma à espera e quantos passos dura
    let mut written = 0u32;
    let mut emit = |enc: &mut GifEncoder<_>, img: Vec<u8>, steps: i64| -> Result<(), String> {
        let rgba = image::RgbaImage::from_raw(dec_w(&img, w, h), h, img).ok_or("fotograma inválido")?;
        let ms = (steps * 1000 / fps) as u32;
        enc.encode_frame(Frame::from_parts(rgba, 0, 0, Delay::from_numer_denom_ms(ms.max(20), 1))).map_err(|e| e.to_string())?;
        written += 1;
        Ok(())
    };
    while t < b {
        while let Some((ts, _)) = &next_frame {
            if *ts > t && cur.is_some() {
                break;
            }
            let (_, f) = next_frame.take().unwrap();
            cur = Some(f);
            next_frame = dec.next_video()?;
        }
        let Some(f) = &cur else { break };
        let small = image::imageops::resize(&image::RgbaImage::from_raw(dec.width, dec.height, f.clone()).ok_or("fotograma inválido")?, w, h, image::imageops::FilterType::Triangle).into_raw();
        match &mut held {
            Some((img, n)) if *img == small => *n += 1,
            _ => {
                if let Some((img, n)) = held.take() {
                    emit(&mut enc, img, n)?;
                }
                held = Some((small, 1));
            }
        }
        t += step;
    }
    if let Some((img, n)) = held.take() {
        emit(&mut enc, img, n)?;
    }
    Ok(written)
}

fn dec_w(img: &[u8], w: u32, h: u32) -> u32 {
    if img.len() == (w * h * 4) as usize { w } else { (img.len() / 4) as u32 / h.max(1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_intervalos() {
        assert_eq!(normalize(&[(50, 80), (0, 10), (5, 20), (90, 200)], 100), vec![(0, 20), (50, 80), (90, 100)]);
        assert!(normalize(&[(30, 30), (-5, 0)], 100).is_empty());
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn cortar_juntar_e_gif() {
        let dir = std::env::temp_dir().join(format!("recorte-edit-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.mp4");
        // 2 s, 30 fps, um número de fotograma codificado na cor; áudio: tom contínuo.
        let (w, h) = (160, 96);
        let mut enc = Encoder::new(&src, w, h, 30, true).unwrap();
        for k in 0..60u32 {
            let c = (k * 4) as u8;
            let f: Vec<u8> = (0..w * h).flat_map(|_| [c, 255 - c, 128, 255]).collect();
            enc.write_video(&f, k as i64 * SECOND / 30, SECOND / 30).unwrap();
        }
        let tone: Vec<i16> = (0..AUDIO_RATE as usize * 2).flat_map(|i| {
            let v = ((i as f64 * 330.0 * std::f64::consts::TAU / AUDIO_RATE as f64).sin() * 6000.0) as i16;
            [v, v]
        }).collect();
        for (i, chunk) in tone.chunks(1920).enumerate() {
            enc.write_audio(chunk, (i * 960) as i64 * SECOND / AUDIO_RATE as i64).unwrap();
        }
        enc.finish().unwrap();

        // Remover o meio (0,5–1,5 s): ficam 1 s.
        let cut = dir.join("cut.mp4");
        let (_, _, dur) = keep_ranges(&src, &cut, &[(0, SECOND / 2), (SECOND * 3 / 2, SECOND * 2)]).unwrap();
        assert!((dur - SECOND).abs() < SECOND / 20, "duração {dur}");
        let d = Decoder::open(&cut, true).unwrap();
        assert!((d.duration - SECOND).abs() < SECOND / 10, "duração lida {}", d.duration);
        assert!(d.has_audio);
        drop(d);
        // O fotograma a 0,6 s do corte é o de 1,6 s da origem (k≈48 → vermelho ≈ 192).
        let (_, _, f) = frame_at(&cut, SECOND * 6 / 10).unwrap();
        assert!((f[0] as i32 - 192).abs() < 24, "vermelho {}", f[0]);

        // Cópia sem som: a mesma duração, sem áudio.
        let mute = dir.join("mute.mp4");
        let (_, _, md) = silent_copy(&src, &mute).unwrap();
        let d = Decoder::open(&mute, true).unwrap();
        assert!(!d.has_audio && (md - SECOND * 2).abs() < SECOND / 10, "sem som: áudio {} duração {md}", d.has_audio);
        drop(d);

        // Juntar a origem com o corte: 3 s.
        let joined = dir.join("j.mp4");
        let (_, _, jd) = join(&[&src, &cut], &joined).unwrap();
        assert!((jd - SECOND * 3).abs() < SECOND / 10, "junção {jd}");

        // GIF de 1 s a 10 fps, 80 px de largura.
        let g = dir.join("a.gif");
        let n = gif(&src, &g, &GifOptions { start: 0, end: SECOND, fps: 10, width: 80, speed: 10 }).unwrap();
        assert!((8..=10).contains(&n), "fotogramas do GIF: {n}");
        let gi = image::open(&g).unwrap();
        assert_eq!(gi.width(), 80);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
