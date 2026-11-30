//! Gravação multipista (VID-11): o ecrã (sem cursor), a pista do cursor (posições, formas e cliques),
//! o microfone, o áudio do sistema e a câmara ficam separados numa pasta de pistas, para editar depois.
//! O vídeo final compõe-se a partir das pistas com uma «edição» (cursor maior/suavizado/deslocado,
//! realce, cliques, volumes, câmara) — a mesma composição serve o fim da gravação e as edições.
//!
//! Pasta: `<pasta do vídeo>/.pistas/<nome>/` (o ponto esconde-a do índice da biblioteca), com
//! `projeto.json`, `ecra.mp4`, `cursor.json`, `cursor-N.png`, `microfone.wav`, `sistema.wav`,
//! `camara.mp4|webm`.

use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const FPS: u32 = 30;
const MS: i64 = 10_000; // unidades de 100 ns por milissegundo

/// Pasta das pistas de um vídeo da biblioteca.
pub fn tracks_dir(video: &Path) -> PathBuf {
    let stem = video.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    video.parent().unwrap_or(Path::new(".")).join(".pistas").join(stem)
}

// ---------------------------------------------------------------------------------------------
// Formato
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shape {
    pub file: String,
    pub hotspot: [i32; 2],
}

/// Amostra do cursor: tempo (ms), posição na região (px) e forma (-1 = escondido).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sample {
    pub t: i64,
    pub x: f32,
    pub y: f32,
    pub s: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CursorTrack {
    pub shapes: Vec<Shape>,
    pub samples: Vec<Sample>,
    /// Cliques: tempo (ms) e posição.
    pub clicks: Vec<[f64; 3]>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Camera {
    pub file: String,
    /// Instante do vídeo (ms) em que a câmara começou.
    pub start_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Edit {
    pub cursor_visible: bool,
    /// 0,5–4 × o tamanho original.
    pub cursor_scale: f32,
    /// 0 (como gravado) a 1 (muito suave).
    pub smooth: f32,
    /// Deslocamento do cursor (px), para corrigir ou reposicionar.
    pub dx: f32,
    pub dy: f32,
    /// Esconder o cursor quando está parado há mais de 1,5 s.
    pub hide_idle: bool,
    pub highlight: bool,
    pub clicks: bool,
    /// 0–2 (1 = como gravado).
    pub mic_volume: f32,
    pub system_volume: f32,
    pub camera_visible: bool,
    /// Retângulo da câmara em frações do vídeo: x, y, largura (a altura segue a proporção da câmara).
    pub camera: [f32; 3],
    /// "rect" ou "circle".
    pub camera_shape: String,
    /// Moldura da câmara (P9): cor `#RRGGBB` e espessura em píxeis do vídeo (0 = sem moldura).
    pub camera_border_color: String,
    pub camera_border_width: f32,
}

impl Default for Edit {
    fn default() -> Self {
        Edit {
            cursor_visible: true,
            cursor_scale: 1.0,
            smooth: 0.0,
            dx: 0.0,
            dy: 0.0,
            hide_idle: false,
            highlight: false,
            clicks: true,
            mic_volume: 1.0,
            system_volume: 1.0,
            camera_visible: true,
            camera: [0.74, 0.70, 0.24],
            camera_shape: "rect".into(),
            camera_border_color: "#FFFFFF".into(),
            camera_border_width: 3.0,
        }
    }
}

impl Edit {
    /// Valores dentro dos limites (vêm da interface).
    pub fn clamped(mut self) -> Edit {
        self.cursor_scale = self.cursor_scale.clamp(0.5, 4.0);
        self.smooth = self.smooth.clamp(0.0, 1.0);
        self.dx = self.dx.clamp(-2000.0, 2000.0);
        self.dy = self.dy.clamp(-2000.0, 2000.0);
        self.mic_volume = self.mic_volume.clamp(0.0, 2.0);
        self.system_volume = self.system_volume.clamp(0.0, 2.0);
        self.camera[2] = self.camera[2].clamp(0.08, 1.0);
        self.camera[0] = self.camera[0].clamp(0.0, 1.0 - self.camera[2].min(1.0));
        self.camera[1] = self.camera[1].clamp(0.0, 0.98);
        if self.camera_shape != "circle" {
            self.camera_shape = "rect".into();
        }
        if hex_rgb(&self.camera_border_color).is_none() {
            self.camera_border_color = "#FFFFFF".into();
        }
        self.camera_border_width = self.camera_border_width.clamp(0.0, 40.0);
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub duration_ms: i64,
    #[serde(default)]
    pub mic: bool,
    #[serde(default)]
    pub system: bool,
    #[serde(default)]
    pub camera: Option<Camera>,
    pub edit: Edit,
}

pub fn load(dir: &Path) -> Result<(Project, CursorTrack), String> {
    let p: Project = serde_json::from_slice(&std::fs::read(dir.join("projeto.json")).map_err(|_| "esta gravação não tem pistas".to_string())?).map_err(|e| e.to_string())?;
    let c: CursorTrack = std::fs::read(dir.join("cursor.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    Ok((p, c))
}

pub fn save_project(dir: &Path, p: &Project) -> Result<(), String> {
    std::fs::write(dir.join("projeto.json"), serde_json::to_vec_pretty(p).unwrap()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------
// Cursor: suavização, posição no tempo e repouso
// ---------------------------------------------------------------------------------------------

/// Suavização gaussiana no tempo (σ até 180 ms). As posições escondidas não entram nem mudam.
pub fn smooth(samples: &[Sample], strength: f32) -> Vec<Sample> {
    if strength <= 0.01 || samples.len() < 3 {
        return samples.to_vec();
    }
    let sigma = 180.0 * strength as f64;
    let reach = (sigma * 2.5) as i64;
    let mut out = samples.to_vec();
    let mut lo = 0usize;
    for (i, s) in samples.iter().enumerate() {
        if s.s < 0 {
            continue;
        }
        while samples[lo].t < s.t - reach {
            lo += 1;
        }
        let (mut wx, mut wy, mut wsum) = (0.0f64, 0.0f64, 0.0f64);
        for q in &samples[lo..] {
            if q.t > s.t + reach {
                break;
            }
            if q.s < 0 {
                continue;
            }
            let d = (q.t - s.t) as f64 / sigma;
            let w = (-d * d / 2.0).exp();
            wx += q.x as f64 * w;
            wy += q.y as f64 * w;
            wsum += w;
        }
        out[i].x = (wx / wsum) as f32;
        out[i].y = (wy / wsum) as f32;
    }
    out
}

/// Posição e forma do cursor no instante `t` (interpolação linear entre amostras).
pub fn at(samples: &[Sample], t: i64) -> Option<(f32, f32, i32)> {
    if samples.is_empty() {
        return None;
    }
    let i = samples.partition_point(|s| s.t <= t);
    if i == 0 {
        let s = samples[0];
        return (s.s >= 0).then_some((s.x, s.y, s.s));
    }
    let a = samples[i - 1];
    if a.s < 0 {
        return None;
    }
    let Some(b) = samples.get(i).filter(|b| b.s >= 0) else { return Some((a.x, a.y, a.s)) };
    let k = ((t - a.t) as f32 / (b.t - a.t).max(1) as f32).clamp(0.0, 1.0);
    Some((a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k, a.s))
}

/// Opacidade do cursor com «esconder quando parado»: 1 em movimento, desvanece depois de 1,5 s parado.
pub fn idle_alpha(samples: &[Sample], clicks: &[[f64; 3]], t: i64) -> f32 {
    const IDLE: i64 = 1500;
    const FADE: i64 = 300;
    let i = samples.partition_point(|s| s.t <= t);
    let Some(cur) = (i > 0).then(|| samples[i - 1]) else { return 1.0 };
    // Último instante em que o cursor se mexeu (ou houve um clique) até `t`.
    let mut moved = samples[..i].iter().rev().find(|s| (s.x - cur.x).abs() > 1.0 || (s.y - cur.y).abs() > 1.0).map(|s| s.t).unwrap_or(samples[0].t);
    if let Some(c) = clicks.iter().filter(|c| c[0] as i64 <= t).map(|c| c[0] as i64).max() {
        moved = moved.max(c);
    }
    let still = t - moved;
    if still <= IDLE { 1.0 } else { (1.0 - (still - IDLE) as f32 / FADE as f32).max(0.0) }
}

// ---------------------------------------------------------------------------------------------
// WAV (PCM 16 bits estéreo, 48 kHz)
// ---------------------------------------------------------------------------------------------

pub struct WavWriter {
    f: std::fs::File,
    samples: u32,
}

impl WavWriter {
    pub fn create(path: &Path) -> Result<WavWriter, String> {
        let mut f = std::fs::File::create(path).map_err(|e| e.to_string())?;
        f.write_all(&wav_header(0)).map_err(|e| e.to_string())?;
        Ok(WavWriter { f, samples: 0 })
    }
    /// Amostras intercaladas (L, R, L, R…).
    pub fn write(&mut self, pcm: &[i16]) -> Result<(), String> {
        let bytes: Vec<u8> = pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.f.write_all(&bytes).map_err(|e| e.to_string())?;
        self.samples += pcm.len() as u32;
        Ok(())
    }
    pub fn finish(mut self) -> Result<(), String> {
        self.f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        self.f.write_all(&wav_header(self.samples * 2)).map_err(|e| e.to_string())
    }
}

fn wav_header(data_bytes: u32) -> Vec<u8> {
    let rate = 48_000u32;
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes()); // PCM
    h.extend_from_slice(&2u16.to_le_bytes()); // estéreo
    h.extend_from_slice(&rate.to_le_bytes());
    h.extend_from_slice(&(rate * 4).to_le_bytes());
    h.extend_from_slice(&4u16.to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data_bytes.to_le_bytes());
    h
}

/// Lê um WAV escrito por `WavWriter` (amostras intercaladas).
pub fn read_wav(path: &Path) -> Result<Vec<i16>, String> {
    let mut b = Vec::new();
    std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut b)).map_err(|e| e.to_string())?;
    if b.len() < 44 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("WAV inválido".into());
    }
    // Procura o bloco «data» (cabeçalhos com blocos extra).
    let mut i = 12;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]]) as usize;
        if id == b"data" {
            let end = (i + 8 + len).min(b.len());
            return Ok(b[i + 8..end].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect());
        }
        i += 8 + len + (len & 1);
    }
    Err("WAV sem dados".into())
}

/// Mistura com volumes (soma com limite).
pub fn mix(tracks: &[(Vec<i16>, f32)], len: usize) -> Vec<i16> {
    (0..len)
        .map(|i| {
            let v: f32 = tracks.iter().map(|(t, g)| t.get(i).copied().unwrap_or(0) as f32 * g).sum();
            v.clamp(-32768.0, 32767.0) as i16
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Desenho
// ---------------------------------------------------------------------------------------------

/// Sobrepõe `img` (RGBA, alfa direto) em `frame` com o canto em (ox, oy) e opacidade `alpha`.
pub fn blit(frame: &mut [u8], fw: u32, fh: u32, img: &image::RgbaImage, ox: i32, oy: i32, alpha: f32) {
    for (x, y, p) in img.enumerate_pixels() {
        let (dx, dy) = (ox + x as i32, oy + y as i32);
        if dx < 0 || dy < 0 || dx >= fw as i32 || dy >= fh as i32 {
            continue;
        }
        let a = p[3] as f32 / 255.0 * alpha;
        if a <= 0.0 {
            continue;
        }
        let i = ((dy as u32 * fw + dx as u32) * 4) as usize;
        for c in 0..3 {
            frame[i + c] = (frame[i + c] as f32 * (1.0 - a) + p[c] as f32 * a).round() as u8;
        }
    }
}

/// `#RRGGBB` → [r, g, b].
pub fn hex_rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Câmara num retângulo, com cantos arredondados ou em círculo, e uma orla `border` px da cor `color`.
#[allow(clippy::too_many_arguments)]
pub fn draw_camera(frame: &mut [u8], fw: u32, fh: u32, cam: &image::RgbaImage, x: i32, y: i32, w: u32, h: u32, circle: bool, border: f32, color: [u8; 3]) {
    let scaled = image::imageops::resize(cam, w.max(1), h.max(1), image::imageops::FilterType::Triangle);
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let r = cx.min(cy);
    let radius = if circle { r } else { (w.min(h) as f32 * 0.08).max(4.0) };
    for (px, py, p) in scaled.enumerate_pixels() {
        let (dx, dy) = (x + px as i32, y + py as i32);
        if dx < 0 || dy < 0 || dx >= fw as i32 || dy >= fh as i32 {
            continue;
        }
        // Distância à orla (positiva por dentro).
        let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
        let inside = if circle {
            r - ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt()
        } else {
            let qx = (fx - cx).abs() - (cx - radius);
            let qy = (fy - cy).abs() - (cy - radius);
            radius - (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() - qx.max(qy).min(0.0)
        };
        if inside <= 0.0 {
            continue;
        }
        let cover = inside.min(1.0);
        let c: [u8; 3] = if inside < border { color } else { [p[0], p[1], p[2]] };
        let i = ((dy as u32 * fw + dx as u32) * 4) as usize;
        for k in 0..3 {
            frame[i + k] = (frame[i + k] as f32 * (1.0 - cover) + c[k] as f32 * cover).round() as u8;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Composição
// ---------------------------------------------------------------------------------------------

struct Shapes {
    imgs: Vec<(image::RgbaImage, [i32; 2])>,
    scaled: Option<(f32, Vec<(image::RgbaImage, [i32; 2])>)>,
}

impl Shapes {
    fn load(dir: &Path, track: &CursorTrack) -> Shapes {
        let imgs = track
            .shapes
            .iter()
            .map(|s| (image::open(dir.join(&s.file)).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1)), s.hotspot))
            .collect();
        Shapes { imgs, scaled: None }
    }
    fn get(&mut self, i: i32, scale: f32) -> Option<&(image::RgbaImage, [i32; 2])> {
        if self.scaled.as_ref().map(|(s, _)| (*s - scale).abs() > 1e-3).unwrap_or(true) {
            let v = self
                .imgs
                .iter()
                .map(|(img, hs)| {
                    if (scale - 1.0).abs() < 1e-3 {
                        return (img.clone(), *hs);
                    }
                    let (w, h) = (((img.width() as f32 * scale).round() as u32).max(1), ((img.height() as f32 * scale).round() as u32).max(1));
                    (image::imageops::resize(img, w, h, image::imageops::FilterType::Triangle), [(hs[0] as f32 * scale).round() as i32, (hs[1] as f32 * scale).round() as i32])
                })
                .collect();
            self.scaled = Some((scale, v));
        }
        self.scaled.as_ref().and_then(|(_, v)| v.get(i.max(0) as usize))
    }
}

/// Desenha cursor, realce e cliques num fotograma no instante `t_ms`.
fn draw_cursor_layer(frame: &mut [u8], w: u32, h: u32, track: &CursorTrack, smoothed: &[Sample], shapes: &mut Shapes, e: &Edit, t_ms: i64) {
    let pos = at(smoothed, t_ms);
    if let Some((x, y, _)) = pos {
        if e.highlight {
            crate::fx::highlight(frame, w, h, x + e.dx, y + e.dy);
        }
    }
    if e.clicks {
        for c in &track.clicks {
            let dt = t_ms - c[0] as i64;
            if (0..crate::fx::CLICK_MS as i64).contains(&dt) {
                crate::fx::click_ring(frame, w, h, c[1] as f32 + e.dx, c[2] as f32 + e.dy, dt as u64);
            }
        }
    }
    if !e.cursor_visible {
        return;
    }
    let Some((x, y, s)) = pos else { return };
    let alpha = if e.hide_idle { idle_alpha(&track.samples, &track.clicks, t_ms) } else { 1.0 };
    if alpha <= 0.0 {
        return;
    }
    if let Some((img, hs)) = shapes.get(s, e.cursor_scale) {
        blit(frame, w, h, img, (x + e.dx).round() as i32 - hs[0], (y + e.dy).round() as i32 - hs[1], alpha);
    }
}

/// Um fotograma da composição (pré-visualização no painel «Pistas»).
pub fn preview(dir: &Path, edit: &Edit, t_ms: i64) -> Result<image::RgbaImage, String> {
    let (p, track) = load(dir)?;
    let e = edit.clone().clamped();
    let mut dec = crate::mf::Decoder::open(&dir.join("ecra.mp4"), false)?;
    dec.select(true, false)?;
    // Saltar para o fotograma-chave anterior ao instante (evita ler o vídeo desde o início).
    let _ = dec.seek(t_ms * MS);
    let mut frame: Option<Vec<u8>> = None;
    while let Some((ts, f)) = dec.next_video()? {
        if frame.is_some() && ts > t_ms * MS {
            break;
        }
        frame = Some(f);
    }
    let (w, h) = (dec.width, dec.height);
    let mut frame = frame.ok_or("vídeo sem fotogramas")?;
    if let (Some(cam), true) = (&p.camera, e.camera_visible) {
        if let Ok(mut cd) = crate::mf::Decoder::open(&dir.join(&cam.file), false) {
            let _ = cd.select(true, false);
            let target = (t_ms - cam.start_ms).max(0) * MS;
            let _ = cd.seek(target);
            let mut last = None;
            while let Ok(Some((ts, f))) = cd.next_video() {
                if last.is_some() && ts > target {
                    break;
                }
                last = Some(f);
            }
            if let Some(f) = last.and_then(|f| image::RgbaImage::from_raw(cd.width, cd.height, f)) {
                place_camera(&mut frame, w, h, &f, &e);
            }
        }
    }
    let smoothed = smooth(&track.samples, e.smooth);
    let mut shapes = Shapes::load(dir, &track);
    draw_cursor_layer(&mut frame, w, h, &track, &smoothed, &mut shapes, &e, t_ms);
    image::RgbaImage::from_raw(w, h, frame).ok_or_else(|| "fotograma inválido".into())
}

fn place_camera(frame: &mut [u8], w: u32, h: u32, cam: &image::RgbaImage, e: &Edit) {
    let cw = (e.camera[2] * w as f32).round().max(8.0) as u32;
    let ch = if e.camera_shape == "circle" { cw } else { ((cw as f32) * cam.height() as f32 / cam.width().max(1) as f32).round().max(8.0) as u32 };
    // Círculo: recorta o centro da câmara para ficar quadrado.
    let src = if e.camera_shape == "circle" {
        let side = cam.width().min(cam.height());
        image::imageops::crop_imm(cam, (cam.width() - side) / 2, (cam.height() - side) / 2, side, side).to_image()
    } else {
        cam.clone()
    };
    let x = (e.camera[0] * w as f32).round() as i32;
    let y = (e.camera[1] * h as f32).round().min((h as f32 - ch as f32).max(0.0)) as i32;
    let color = hex_rgb(&e.camera_border_color).unwrap_or([255, 255, 255]);
    draw_camera(frame, w, h, &src, x, y, cw, ch, e.camera_shape == "circle", e.camera_border_width, color);
}

/// Compõe o vídeo final das pistas com a `edit` dada. Devolve (largura, altura, duração em 100 ns).
pub fn render(dir: &Path, edit: &Edit, dst: &Path, mut progress: impl FnMut(f32)) -> Result<(u32, u32, i64), String> {
    use crate::mf::{Decoder, Encoder, AUDIO_RATE, SECOND};
    let (p, track) = load(dir)?;
    let e = edit.clone().clamped();
    let mut screen = Decoder::open(&dir.join("ecra.mp4"), false)?;
    screen.select(true, false)?;
    let (w, h) = (screen.width & !1, screen.height & !1);
    let duration = (p.duration_ms * MS).max(screen.duration).max(SECOND / FPS as i64);
    let mut cam = match (&p.camera, e.camera_visible) {
        (Some(c), true) => Decoder::open(&dir.join(&c.file), false).ok().map(|mut d| {
            let _ = d.select(true, false);
            (d, c.start_ms * MS)
        }),
        _ => None,
    };
    // Áudio: pistas com volume; sem nenhuma, o vídeo sai sem som.
    let mut audio_tracks = Vec::new();
    if p.mic && e.mic_volume > 0.0 {
        if let Ok(v) = read_wav(&dir.join("microfone.wav")) {
            audio_tracks.push((v, e.mic_volume));
        }
    }
    if p.system && e.system_volume > 0.0 {
        if let Ok(v) = read_wav(&dir.join("sistema.wav")) {
            audio_tracks.push((v, e.system_volume));
        }
    }
    let mut enc = Encoder::new(dst, w, h, FPS, !audio_tracks.is_empty())?;
    let smoothed = smooth(&track.samples, e.smooth);
    let mut shapes = Shapes::load(dir, &track);

    let frame_dur = SECOND / FPS as i64;
    let mut cur: Option<Vec<u8>> = None;
    let mut next = screen.next_video()?;
    let (mut cam_img, mut cam_next): (Option<image::RgbaImage>, Option<(i64, Vec<u8>)>) = (None, None);
    if let Some((d, _)) = cam.as_mut() {
        cam_next = d.next_video()?;
    }
    let n = (duration / frame_dur).max(1);
    for k in 0..n {
        let ts = k * frame_dur;
        // Ecrã: o último fotograma até `ts` (a gravação só guarda fotogramas quando a imagem muda).
        while let Some((t, _)) = &next {
            if *t > ts && cur.is_some() {
                break;
            }
            let (_, f) = next.take().unwrap();
            cur = Some(f);
            next = screen.next_video()?;
        }
        let Some(base) = cur.as_ref() else { break };
        let mut frame = crop_even(base, screen.width, w, h);
        if let Some((d, start)) = cam.as_mut() {
            while let Some((t, _)) = &cam_next {
                if *t + *start > ts {
                    break;
                }
                let (_, f) = cam_next.take().unwrap();
                cam_img = image::RgbaImage::from_raw(d.width, d.height, f);
                cam_next = d.next_video()?;
            }
            if let Some(ci) = &cam_img {
                place_camera(&mut frame, w, h, ci, &e);
            }
        }
        draw_cursor_layer(&mut frame, w, h, &track, &smoothed, &mut shapes, &e, ts / MS);
        enc.write_video(&frame, ts, frame_dur)?;
        if k % 15 == 0 {
            progress(k as f32 / n as f32);
        }
    }
    if !audio_tracks.is_empty() {
        let want = (duration as i128 * AUDIO_RATE as i128 / SECOND as i128) as usize * 2;
        let pcm = mix(&audio_tracks, want);
        for (i, chunk) in pcm.chunks(960 * 2).enumerate() {
            enc.write_audio(chunk, (i * 960) as i64 * SECOND / AUDIO_RATE as i64)?;
        }
    }
    enc.finish()?;
    progress(1.0);
    Ok((w, h, n * frame_dur))
}

/// Copia o fotograma para dimensões pares (o H.264 exige-as).
fn crop_even(src: &[u8], src_w: u32, w: u32, h: u32) -> Vec<u8> {
    if src.len() == (w * h * 4) as usize {
        return src.to_vec();
    }
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let s = (y * src_w * 4) as usize;
        out.extend_from_slice(&src[s..s + (w * 4) as usize]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: i64, x: f32, y: f32) -> Sample {
        Sample { t, x, y, s: 0 }
    }

    #[test]
    fn interpolacao_e_esconder() {
        let v = vec![s(0, 0.0, 0.0), s(100, 100.0, 50.0), Sample { t: 200, x: 0.0, y: 0.0, s: -1 }, s(300, 10.0, 10.0)];
        assert_eq!(at(&v, 50), Some((50.0, 25.0, 0)));
        assert_eq!(at(&v, 150), Some((100.0, 50.0, 0)), "antes de um escondido: fica na última posição");
        assert_eq!(at(&v, 250), None);
        assert_eq!(at(&v, 400), Some((10.0, 10.0, 0)));
    }

    #[test]
    fn suavizacao_tira_tremor_e_mantem_o_percurso() {
        // Linha reta com tremor de ±6 px a cada amostra.
        let v: Vec<Sample> = (0..120).map(|i| s(i * 33, i as f32 * 5.0, 200.0 + if i % 2 == 0 { 6.0 } else { -6.0 })).collect();
        let sm = smooth(&v, 0.6);
        let jitter = |a: &[Sample]| a[20..100].windows(2).map(|w| (w[1].y - w[0].y).abs()).fold(0.0f32, f32::max);
        assert!(jitter(&sm) < 1.0, "tremor depois: {}", jitter(&sm));
        // O percurso continua no sítio (a meio, x igual e y no centro do tremor).
        assert!((sm[60].x - 300.0).abs() < 1.0 && (sm[60].y - 200.0).abs() < 1.0);
        assert_eq!(smooth(&v, 0.0), v);
    }

    #[test]
    fn repouso_desvanece_depois_de_parado() {
        let mut v: Vec<Sample> = (0..10).map(|i| s(i * 100, i as f32 * 10.0, 0.0)).collect(); // move até 900 ms
        v.extend((10..60).map(|i| s(i * 100, 90.0, 0.0))); // parado até 5,9 s
        assert_eq!(idle_alpha(&v, &[], 1500), 1.0);
        assert!(idle_alpha(&v, &[], 2550) > 0.0 && idle_alpha(&v, &[], 2550) < 1.0, "a desvanecer");
        assert_eq!(idle_alpha(&v, &[], 4000), 0.0);
        // Um clique conta como atividade.
        assert_eq!(idle_alpha(&v, &[[3500.0, 90.0, 0.0]], 4000), 1.0);
    }

    #[test]
    fn wav_ida_e_volta_e_mistura() {
        let path = std::env::temp_dir().join(format!("recorte-wav-{}.wav", uuid::Uuid::new_v4()));
        let mut w = WavWriter::create(&path).unwrap();
        w.write(&[1000, -1000, 2000, -2000]).unwrap();
        w.write(&[30000, 30000]).unwrap();
        w.finish().unwrap();
        let v = read_wav(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(v, vec![1000, -1000, 2000, -2000, 30000, 30000]);
        let m = mix(&[(v.clone(), 0.5), (vec![1000; 6], 2.0)], 8);
        assert_eq!(&m[..4], &[2500, 1500, 3000, 1000]);
        assert_eq!(m[4], 17000);
        assert_eq!(&m[6..], &[0, 0], "completa com silêncio");
        assert_eq!(mix(&[(vec![30000], 2.0)], 1), vec![32767], "limite");
    }

    #[test]
    fn camara_em_circulo_com_orla() {
        let (w, h) = (200u32, 120u32);
        let mut f = vec![0u8; (w * h * 4) as usize];
        let cam = image::RgbaImage::from_pixel(64, 48, image::Rgba([200, 30, 30, 255]));
        draw_camera(&mut f, w, h, &cam, 100, 20, 60, 60, true, 3.0, [255, 255, 255]);
        let px = |f: &[u8], x: u32, y: u32| f[((y * w + x) * 4) as usize..((y * w + x) * 4 + 3) as usize].to_vec();
        assert_eq!(px(&f, 130, 50), [200, 30, 30], "centro");
        assert_eq!(px(&f, 101, 21), [0, 0, 0], "canto fora do círculo");
        assert!(px(&f, 130, 21).iter().all(|&c| c > 200), "orla branca em cima");
        // Moldura personalizada (P9): mais grossa e verde; com 0 não há moldura.
        let mut g = vec![0u8; (w * h * 4) as usize];
        draw_camera(&mut g, w, h, &cam, 100, 20, 60, 60, true, 8.0, [0, 200, 0]);
        assert_eq!(px(&g, 130, 26), [0, 200, 0], "orla verde a 6 px da borda");
        let mut z = vec![0u8; (w * h * 4) as usize];
        draw_camera(&mut z, w, h, &cam, 100, 20, 60, 60, true, 0.0, [0, 200, 0]);
        assert_eq!(px(&z, 130, 23), [200, 30, 30], "sem moldura");
        assert_eq!(hex_rgb("#00C800"), Some([0, 200, 0]));
        assert_eq!(Edit { camera_border_color: "verde".into(), camera_border_width: 99.0, ..Edit::default() }.clamped().camera_border_color, "#FFFFFF");
    }

    /// Pistas sintéticas → composição real: o cursor aparece onde a pista manda (e onde a edição o
    /// A janela da câmara grava com o MediaRecorder do WebView2 (MP4 fragmentado, H.264): o Media Foundation
    /// tem de o ler. A amostra foi gravada pelo Chromium: fundo azul com um quadrado amarelo a mexer.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn le_mp4_fragmentado_do_mediarecorder() {
        let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests-data/camara-mediarecorder.mp4");
        let mut d = crate::mf::Decoder::open(&f, false).unwrap();
        assert_eq!((d.width, d.height), (320, 240));
        let mut n = 0;
        let mut first = None;
        while let Some((_, fr)) = d.next_video().unwrap() {
            if first.is_none() {
                first = Some(fr);
            }
            n += 1;
        }
        assert!(n >= 10, "fotogramas: {n}");
        let fr = first.unwrap();
        let [r, g, b] = [fr[0] as i32, fr[1] as i32, fr[2] as i32];
        assert!(b > r + 60 && b > g + 30, "canto azul: {r},{g},{b}");
    }

    /// desloca), a câmara no canto e o áudio com o volume pedido.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn compoe_video_das_pistas() {
        use crate::mf::{Decoder, Encoder, SECOND};
        let dir = std::env::temp_dir().join(format!("recorte-pistas-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (320u32, 240u32);
        // Ecrã: cinzento, gravado só com 2 fotogramas (como a gravação real, que só guarda mudanças).
        let mut enc = Encoder::new(&dir.join("ecra.mp4"), w, h, 30, false).unwrap();
        let grey = vec![128u8; (w * h * 4) as usize].chunks(4).flat_map(|_| [128u8, 128, 128, 255]).collect::<Vec<_>>();
        enc.write_video(&grey, 0, SECOND).unwrap();
        enc.write_video(&grey, SECOND, SECOND).unwrap();
        enc.finish().unwrap();
        // Câmara: azul, começa aos 500 ms.
        let mut ce = Encoder::new(&dir.join("camara.mp4"), 160, 120, 30, false).unwrap();
        let blue: Vec<u8> = (0..160 * 120).flat_map(|_| [20u8, 40, 220, 255]).collect();
        for k in 0..45 {
            ce.write_video(&blue, k * SECOND / 30, SECOND / 30).unwrap();
        }
        ce.finish().unwrap();
        // Cursor: um quadrado vermelho 12×12 (ponta no canto) que vai de x=20 a x=220 em 2 s.
        image::RgbaImage::from_pixel(12, 12, image::Rgba([230, 20, 20, 255])).save(dir.join("cursor-0.png")).unwrap();
        let track = CursorTrack {
            shapes: vec![Shape { file: "cursor-0.png".into(), hotspot: [0, 0] }],
            samples: (0..=60).map(|i| s(i * 2000 / 60, 20.0 + i as f32 * 200.0 / 60.0, 100.0)).collect(),
            clicks: vec![],
        };
        std::fs::write(dir.join("cursor.json"), serde_json::to_vec(&track).unwrap()).unwrap();
        // Microfone: tom de 1 s.
        let mut ww = WavWriter::create(&dir.join("microfone.wav")).unwrap();
        let tone: Vec<i16> = (0..48_000).flat_map(|i| { let v = ((i as f32 * 0.0575).sin() * 8000.0) as i16; [v, v] }).collect();
        ww.write(&tone).unwrap();
        ww.finish().unwrap();
        let p = Project { version: 1, width: w, height: h, duration_ms: 2000, mic: true, system: false, camera: Some(Camera { file: "camara.mp4".into(), start_ms: 500 }), edit: Edit::default() };
        save_project(&dir, &p).unwrap();

        let out = dir.join("final.mp4");
        let e = Edit { cursor_scale: 2.0, dx: 0.0, dy: 20.0, camera: [0.7, 0.05, 0.25], ..Edit::default() };
        let mut last = 0.0;
        let (ow, oh, dur) = render(&dir, &e, &out, |p| last = p).unwrap();
        assert_eq!((ow, oh), (w, h));
        assert!((dur - 2 * SECOND).abs() < SECOND / 10 && last == 1.0);
        let mut d = Decoder::open(&out, true).unwrap();
        assert!(d.has_audio, "áudio do microfone");
        d.select(true, false).unwrap();
        let mut frames = Vec::new();
        while let Some((ts, f)) = d.next_video().unwrap() {
            frames.push((ts, f));
        }
        assert!(frames.len() >= 55, "30 fps fixos: {}", frames.len());
        let px = |f: &[u8], x: u32, y: u32| [f[((y * w + x) * 4) as usize], f[((y * w + x) * 4 + 1) as usize], f[((y * w + x) * 4 + 2) as usize]];
        let near = |a: [u8; 3], b: [u8; 3]| (0..3).all(|k| (a[k] as i32 - b[k] as i32).abs() < 40);
        // Ao 1 s: cursor em x≈120, y=100+20 (deslocado), com o dobro do tamanho (24 px).
        let (_, f1) = frames.iter().find(|(ts, _)| *ts >= SECOND).unwrap();
        assert!(near(px(f1, 130, 130), [230, 20, 20]), "cursor: {:?}", px(f1, 130, 130));
        assert!(near(px(f1, 130, 110), [128, 128, 128]), "acima do cursor deslocado é ecrã");
        // Câmara azul no canto superior direito depois dos 500 ms, e não antes.
        assert!(near(px(f1, 270, 30), [20, 40, 220]), "câmara: {:?}", px(f1, 270, 30));
        assert!(near(px(&frames[3].1, 270, 30), [128, 128, 128]), "antes dos 500 ms não há câmara");
        drop(d);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
