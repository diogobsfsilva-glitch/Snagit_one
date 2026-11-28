//! Gravação de ecrã (VID-01/02/04): região do monitor a 30 fps no máximo, com **frame rate variável**
//! (só se codifica um fotograma quando a imagem muda; o anterior fica no ecrã até lá), cursor
//! desenhado por cima, pausa e mistura de microfone + áudio do sistema.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use xcap::Monitor;

use crate::mf::{Encoder, AUDIO_RATE, SECOND};
use crate::wasapi::{self, Kind, Source};

pub const MAX_FPS: u32 = 30;

#[derive(Clone)]
pub struct Options {
    pub mic: bool,
    pub system: bool,
    pub cursor: bool,
    /// Realce do cursor e anéis nos cliques (VID-05).
    pub highlight: bool,
    pub clicks: bool,
    /// Redução de ruído do microfone (VID-07, clássica).
    pub denoise: bool,
    /// Gravação multipista (VID-11): pasta das pistas. O ecrã é gravado limpo (sem cursor nem efeitos),
    /// o cursor e cada fonte de áudio ficam em pistas próprias; o vídeo final é composto no fim.
    pub tracks: Option<PathBuf>,
}

/// Pedido de fotograma (VID-06): a thread de gravação responde com a imagem atual.
type SnapReq = std::sync::mpsc::Sender<(u32, u32, Vec<u8>)>;

/// Região a gravar: relativa ao monitor (unidades do xcap) e origem em píxeis físicos do ecrã.
#[derive(Clone)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub screen_x: i32,
    pub screen_y: i32,
}

#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub elapsed_ms: u64,
    pub paused: bool,
    pub frames: u32,
    pub mic_level: Option<f32>,
    pub system_level: Option<f32>,
    /// Microfone ligado mas em silêncio há mais de 5 s (VID-04).
    pub mic_silent: bool,
    /// Fontes pedidas que não arrancaram (ex.: sem microfone).
    pub warnings: Vec<String>,
}

pub struct Outcome {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
    pub frames: u32,
    pub has_audio: bool,
    /// Primeiro fotograma (RGBA), para a miniatura.
    pub first: Vec<u8>,
    /// Multipista: a pasta das pistas (o vídeo final ainda tem de ser composto).
    pub tracks: Option<PathBuf>,
}

const RUN: u8 = 0;
const STOP: u8 = 1;
const CANCEL: u8 = 2;

pub struct Recording {
    ctl: Arc<AtomicU8>,
    paused: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
    snap: Arc<Mutex<Option<SnapReq>>>,
    thread: Option<std::thread::JoinHandle<Result<Option<Outcome>, String>>>,
}

impl Recording {
    /// `point`: um ponto do monitor (píxeis do xcap), para o encontrar dentro da thread de gravação.
    pub fn start(point: (i32, i32), region: Region, opts: Options, path: PathBuf) -> Result<Recording, String> {
        let ctl = Arc::new(AtomicU8::new(RUN));
        let paused = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Status::default()));
        let snap: Arc<Mutex<Option<SnapReq>>> = Arc::new(Mutex::new(None));
        let (c2, p2, s2, n2) = (ctl.clone(), paused.clone(), status.clone(), snap.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || run(point, region, opts, path, &c2, &p2, &s2, &n2, tx));
        // Esperar que o codificador abra (erros de arranque aparecem logo, não no fim).
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(Recording { ctl, paused, status, snap, thread: Some(thread) }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("o gravador não arrancou".into()),
        }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    pub fn set_paused(&self, p: bool) {
        self.paused.store(p, Ordering::SeqCst);
    }

    /// Fotograma atual da gravação (VID-06), tal como está a ser gravado (com cursor e efeitos).
    pub fn snapshot(&self) -> Result<(u32, u32, Vec<u8>), String> {
        let (tx, rx) = std::sync::mpsc::channel();
        *self.snap.lock().unwrap() = Some(tx);
        rx.recv_timeout(Duration::from_secs(2)).map_err(|_| "a gravação não devolveu nenhum fotograma".to_string())
    }


    /// Termina e devolve o resultado (`None` se cancelada).
    pub fn finish(mut self, cancel: bool) -> Result<Option<Outcome>, String> {
        self.ctl.store(if cancel { CANCEL } else { STOP }, Ordering::SeqCst);
        self.thread.take().map(|t| t.join().unwrap_or_else(|_| Err("o gravador falhou".into()))).unwrap_or(Ok(None))
    }
}

/// Desenha o cursor (RGBA com alfa) na posição do ecrã, se estiver dentro da região.
fn draw_cursor(frame: &mut [u8], w: u32, h: u32, region: &Region, c: &crate::cursor::CursorImage) {
    let ox = c.screen_x - c.hotspot.0 - region.screen_x;
    let oy = c.screen_y - c.hotspot.1 - region.screen_y;
    for cy in 0..c.height as i32 {
        let y = oy + cy;
        if y < 0 || y >= h as i32 {
            continue;
        }
        for cx in 0..c.width as i32 {
            let x = ox + cx;
            if x < 0 || x >= w as i32 {
                continue;
            }
            let s = ((cy as u32 * c.width + cx as u32) * 4) as usize;
            let a = c.rgba[s + 3] as u32;
            if a == 0 {
                continue;
            }
            let d = ((y as u32 * w + x as u32) * 4) as usize;
            for k in 0..3 {
                frame[d + k] = ((c.rgba[s + k] as u32 * a + frame[d + k] as u32 * (255 - a)) / 255) as u8;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    point: (i32, i32),
    region: Region,
    opts: Options,
    path: PathBuf,
    ctl: &AtomicU8,
    paused: &AtomicBool,
    status: &Mutex<Status>,
    snap: &Mutex<Option<SnapReq>>,
    ready: std::sync::mpsc::Sender<Result<(), String>>,
) -> Result<Option<Outcome>, String> {
    let monitor = match Monitor::from_point(point.0, point.1) {
        Ok(m) => m,
        Err(e) => {
            let _ = ready.send(Err(e.to_string()));
            return Err(e.to_string());
        }
    };
    // Dimensões pares (exigência do H.264, VID-01). No macOS a região vem em pontos e o vídeo fica em
    // píxeis (o ScreenCaptureKit captura à escala do ecrã), como no Windows.
    let k = if cfg!(target_os = "macos") { monitor.scale_factor().unwrap_or(1.0) as f64 } else { 1.0 };
    let (w, h) = ((region.w as f64 * k).round() as u32 & !1, (region.h as f64 * k).round() as u32 & !1);
    let mut warnings = Vec::new();
    let mut sources: Vec<Source> = Vec::new();
    for (on, kind, label) in [(opts.mic, Kind::Mic, "microfone"), (opts.system, Kind::System, "áudio do sistema")] {
        if on {
            match wasapi::start(kind) {
                Ok(s) => sources.push(s),
                Err(e) => warnings.push(format!("Sem {label}: {e}")),
            }
        }
    }
    // Multipista: o codificador recebe o ecrã limpo e o áudio vai para pistas WAV próprias.
    let multi = opts.tracks.clone();
    if let Some(dir) = &multi {
        if let Err(e) = std::fs::create_dir_all(dir) {
            let _ = ready.send(Err(e.to_string()));
            return Err(e.to_string());
        }
    }
    let enc_path = multi.as_ref().map(|d| d.join("ecra.mp4")).unwrap_or_else(|| path.clone());
    let mut wavs: Vec<Option<crate::multitrack::WavWriter>> = Vec::new();
    if let Some(dir) = &multi {
        for s in &sources {
            let name = if s.kind == Kind::Mic { "microfone.wav" } else { "sistema.wav" };
            wavs.push(crate::multitrack::WavWriter::create(&dir.join(name)).ok());
        }
    }
    let mut track = crate::multitrack::CursorTrack::default();
    let mut shape_ids: std::collections::HashMap<u64, i32> = std::collections::HashMap::new();
    let mut enc = match Encoder::new(&enc_path, w, h, MAX_FPS, multi.is_none() && !sources.is_empty()) {
        Ok(e) => e,
        Err(e) => {
            let _ = ready.send(Err(e.clone()));
            return Err(e);
        }
    };
    status.lock().unwrap().warnings = warnings;
    let _ = ready.send(Ok(()));

    let grab = || -> Result<Vec<u8>, String> {
        #[cfg(target_os = "macos")]
        let img = crate::sck::capture_rect(monitor.id().map_err(|e| e.to_string())?, region.x as f64, region.y as f64, region.w as f64, region.h as f64)?;
        #[cfg(not(target_os = "macos"))]
        let img = monitor.capture_region(region.x, region.y, region.w, region.h).map_err(|e| e.to_string())?;
        let (iw, ih) = (img.width(), img.height());
        let raw = img.into_raw();
        if (iw, ih) == (w, h) {
            return Ok(raw);
        }
        // Recortar para dimensões pares.
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h.min(ih) {
            let s = (y * iw * 4) as usize;
            out.extend_from_slice(&raw[s..s + (w.min(iw) * 4) as usize]);
        }
        Ok(out)
    };

    let tick = Duration::from_nanos(1_000_000_000 / MAX_FPS as u64);
    let start = Instant::now();
    let mut paused_total = Duration::ZERO;
    let mut pause_since: Option<Instant> = None;
    let mut pending: Option<(i64, Vec<u8>)> = None; // escrito quando chega o seguinte (duração exata)
    let mut first = Vec::new();
    let (mut frames, mut audio_written) = (0u32, 0u64);
    let mut silent_since = Instant::now();
    let mut next = Instant::now();
    let now_ts = |paused_total: Duration| -> i64 { ((start.elapsed() - paused_total).as_nanos() / 100) as i64 };
    // Efeitos (VID-05) e redução de ruído (VID-07).
    let mut clicks: Vec<(Instant, f32, f32)> = Vec::new();
    let mut was_down = false;
    let mut denoiser = opts.denoise.then(crate::fx::Denoiser::new);

    loop {
        let c = ctl.load(Ordering::SeqCst);
        if c != RUN {
            if c == CANCEL {
                drop(enc);
                drop(wavs);
                let _ = std::fs::remove_file(&path);
                if let Some(dir) = &multi {
                    let _ = std::fs::remove_dir_all(dir);
                }
                return Ok(None);
            }
            break;
        }
        // Pausa: o tempo não avança e as fontes de áudio são esvaziadas.
        if paused.load(Ordering::SeqCst) {
            pause_since.get_or_insert_with(Instant::now);
            for s in &sources {
                s.clear();
            }
            status.lock().unwrap().paused = true;
            std::thread::sleep(Duration::from_millis(30));
            continue;
        }
        if let Some(p) = pause_since.take() {
            paused_total += p.elapsed();
            silent_since = Instant::now();
        }
        let ts = now_ts(paused_total);

        // Vídeo: só se escreve quando a imagem muda.
        let mut img = grab()?;
        let cur = if multi.is_some() || opts.cursor || opts.highlight || opts.clicks { crate::cursor::grab() } else { None };
        if let Some(dir) = &multi {
            // Pista do cursor: posição e forma a cada fotograma; formas guardadas uma vez cada.
            let t_ms = ts / 10_000;
            match &cur {
                Some(c) => {
                    let mut hsh = std::collections::hash_map::DefaultHasher::new();
                    std::hash::Hash::hash(&(c.width, c.height, c.hotspot, &c.rgba), &mut hsh);
                    let key = std::hash::Hasher::finish(&hsh);
                    let s = match shape_ids.get(&key) {
                        Some(s) => *s,
                        None => {
                            let n = track.shapes.len() as i32;
                            let file = format!("cursor-{n}.png");
                            let _ = image::save_buffer(dir.join(&file), &c.rgba, c.width, c.height, image::ExtendedColorType::Rgba8);
                            track.shapes.push(crate::multitrack::Shape { file, hotspot: [c.hotspot.0, c.hotspot.1] });
                            shape_ids.insert(key, n);
                            n
                        }
                    };
                    let (cx, cy) = ((c.screen_x - region.screen_x) as f32, (c.screen_y - region.screen_y) as f32);
                    track.samples.push(crate::multitrack::Sample { t: t_ms, x: cx, y: cy, s });
                    let down = crate::fx::left_down();
                    if down && !was_down {
                        track.clicks.push([t_ms as f64, cx as f64, cy as f64]);
                    }
                    was_down = down;
                }
                None => track.samples.push(crate::multitrack::Sample { t: t_ms, x: 0.0, y: 0.0, s: -1 }),
            }
        } else if let Some(c) = &cur {
            let (cx, cy) = ((c.screen_x - region.screen_x) as f32, (c.screen_y - region.screen_y) as f32);
            if opts.clicks {
                let down = crate::fx::left_down();
                if down && !was_down {
                    clicks.push((Instant::now(), cx, cy));
                }
                was_down = down;
                clicks.retain(|(t0, _, _)| t0.elapsed().as_millis() < crate::fx::CLICK_MS as u128);
            }
            if opts.highlight {
                crate::fx::highlight(&mut img, w, h, cx, cy);
            }
            for (t0, x, y) in &clicks {
                crate::fx::click_ring(&mut img, w, h, *x, *y, t0.elapsed().as_millis() as u64);
            }
            if opts.cursor {
                draw_cursor(&mut img, w, h, &region, c);
            }
        }
        if let Some(tx) = snap.lock().unwrap().take() {
            // O fotograma pedido leva o cursor, mesmo em multipista (onde a pista do ecrã é limpa).
            let mut shot = img.clone();
            if let (Some(_), Some(c)) = (&multi, &cur) {
                if opts.cursor {
                    draw_cursor(&mut shot, w, h, &region, c);
                }
            }
            let _ = tx.send((w, h, shot));
        }
        let changed = pending.as_ref().map(|(_, p)| *p != img).unwrap_or(true);
        if changed {
            if let Some((pts, pimg)) = pending.take() {
                enc.write_video(&pimg, pts, ts - pts)?;
            }
            if first.is_empty() {
                first = img.clone();
            }
            pending = Some((ts, img));
            frames += 1;
        }

        // Áudio: misturar o que corresponde ao tempo decorrido (as fontes completam com silêncio).
        // Multipista: cada fonte vai para o seu WAV, sem misturar.
        if enc.has_audio() || (multi.is_some() && !sources.is_empty()) {
            let due = (ts.max(0) as u64 * AUDIO_RATE as u64 / SECOND as u64).saturating_sub(audio_written) as usize;
            if due > 0 {
                let parts: Vec<Vec<f32>> = sources
                    .iter()
                    .map(|s| {
                        let v = s.take(due, AUDIO_RATE as usize / 4);
                        match (&mut denoiser, s.kind) {
                            // Microfone: mono → redutor → estéreo.
                            (Some(d), Kind::Mic) => {
                                let mono: Vec<f32> = v.chunks_exact(2).map(|p| (p[0] + p[1]) * 0.5).collect();
                                d.process(&mono).into_iter().flat_map(|x| [x, x]).collect()
                            }
                            _ => v,
                        }
                    })
                    .collect();
                if multi.is_some() {
                    for (part, wav) in parts.iter().zip(wavs.iter_mut()) {
                        if let Some(wv) = wav {
                            let _ = wv.write(&wasapi::mix(std::slice::from_ref(part)));
                        }
                    }
                } else {
                    let pcm = wasapi::mix(&parts);
                    enc.write_audio(&pcm, (audio_written as i64) * SECOND / AUDIO_RATE as i64)?;
                }
                audio_written += due as u64;
            }
        }

        {
            let mic = sources.iter().find(|s| s.kind == Kind::Mic).map(|s| s.level());
            if mic.map(|l| l > 0.003).unwrap_or(true) {
                silent_since = Instant::now();
            }
            let mut st = status.lock().unwrap();
            st.elapsed_ms = (ts / 10_000).max(0) as u64;
            st.paused = false;
            st.frames = frames;
            st.mic_level = mic;
            st.system_level = sources.iter().find(|s| s.kind == Kind::System).map(|s| s.level());
            st.mic_silent = mic.is_some() && silent_since.elapsed() > Duration::from_secs(5);
        }

        next += tick;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now; // atrasado (região grande): não acumular atraso
        }
    }

    let end = now_ts(paused_total);
    if let Some((pts, pimg)) = pending.take() {
        enc.write_video(&pimg, pts, (end - pts).max(SECOND / MAX_FPS as i64))?;
    }
    let has_audio = enc.has_audio() || (multi.is_some() && !sources.is_empty());
    enc.finish()?;
    let duration_ms = (end / 10_000).max(0) as u64;
    if let Some(dir) = &multi {
        let mut has = (false, false);
        for (src, wav) in sources.iter().zip(wavs) {
            if let Some(wv) = wav {
                if wv.finish().is_ok() {
                    if src.kind == Kind::Mic { has.0 = true } else { has.1 = true }
                }
            }
        }
        std::fs::write(dir.join("cursor.json"), serde_json::to_vec(&track).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let edit = crate::multitrack::Edit { cursor_visible: opts.cursor, highlight: opts.highlight, clicks: opts.clicks, ..Default::default() };
        let project = crate::multitrack::Project { version: 1, width: w, height: h, duration_ms: duration_ms as i64, mic: has.0, system: has.1, camera: None, edit };
        crate::multitrack::save_project(dir, &project)?;
    }
    Ok(Some(Outcome { path, width: w, height: h, duration_ms, frames, has_audio, first, tracks: multi }))
}
