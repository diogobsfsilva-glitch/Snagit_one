//! Recorte — MVP (ver `docs/03-especificacao-funcional.md` §12 e `docs/06-mvp.md`).
//!
//! Processo único com três janelas:
//! * `hud`     — barra de captura com os presets, sempre por cima e **excluída das capturas** (CAP-10b);
//! * `overlay` — camada de seleção sobre o ecrã congelado (pré-criada e oculta);
//! * `studio`  — Estúdio: biblioteca + editor (pré-criado e oculto).

mod capture;
mod claude;
#[cfg(target_os = "macos")]
mod sck;
#[cfg(target_os = "macos")]
mod ax;
mod cursor;
mod ocr;
mod share;
mod stitch;
mod fx;
mod menus;
mod multitrack;
mod pan;
mod scroll;
mod scrollcap;
mod mf;
mod wasapi;
mod recorder;
mod upload;
mod videoedit;
mod uia;
mod email;
mod hdr;
mod i18n;
mod redact;
mod slides;
mod printer;
mod thumbs;
mod snagx;
mod steps;
pub mod document;
pub mod export;
mod office;
mod policy;
pub mod library;
pub mod presets;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use capture::Frozen;
use document::{Document, Rgba, Source};
use library::Library;
use parking_lot::Mutex;
use presets::{Mode, Preset, Settings, Store};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{
    http, ipc::InvokeBody, menu::{Menu, MenuItem, PredefinedMenuItem}, tray::TrayIconBuilder, AppHandle, Emitter,
    Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const SELFTEST_RUNS: usize = 3;

// ---------------------------------------------------------------------------------------------
// Estado
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RunTimings {
    /// Gatilho → imagem em memória (inclui cursor e escolha do monitor).
    capture_ms: f64,
    /// Só a captura do monitor e só a enumeração das janelas.
    monitor_ms: f64,
    windows_ms: f64,
    overlay_visible_ms: f64,
    overlay_fetch_ms: f64,
    document_ms: f64,
    studio_visible_ms: f64,
    image: (u32, u32),
    windows_found: usize,
    cursor_captured: bool,
}

/// Captura em curso, entre o congelamento do ecrã e a confirmação da seleção.
struct Session {
    frozen: Frozen,
    preset: Preset,
    cursor: Option<cursor::CursorImage>,
    source: Source,
    started: Instant,
    /// URL do navegador (CAP-11), entregue pela análise de UI Automation em segundo plano.
    url_rx: Option<mpsc::Receiver<String>>,
}

struct OpenDoc {
    path: PathBuf,
    doc: Document,
}

enum WriteJob {
    Save { path: PathBuf, doc: Box<Document> },
    /// Guarda o texto reconhecido (OCR) no documento, aberto ou não.
    SetOcr { path: PathBuf, text: String },
    /// Responde quando todos os trabalhos anteriores terminaram.
    Flush(mpsc::Sender<()>),
}

pub struct AppState {
    store: Store,
    settings: Mutex<Settings>,
    /// Regras da organização (P7), lidas no arranque.
    policy: policy::Policy,
    presets: Mutex<Vec<Preset>>,
    hotkeys: Mutex<Vec<(Shortcut, String)>>,
    library: Mutex<Option<Library>>,
    session: Mutex<Option<Session>>,
    open_doc: Mutex<Option<OpenDoc>>,
    timings: Mutex<RunTimings>,
    selection_done: Mutex<Option<Instant>>,
    writer: Mutex<Option<mpsc::Sender<WriteJob>>>,
    busy: AtomicBool,
    seq: AtomicU32,
    selftest: bool,
    selftest_runs: Mutex<Vec<RunTimings>>,
    selftest_report: Mutex<Value>,
    /// Pasta de dados (índice SQLite da biblioteca).
    data_dir: PathBuf,
    /// Imagem à espera da janela de impressão.
    print_png: Mutex<Option<Vec<u8>>>,
    /// Documentos carregados para o diálogo «Combinar» (id da biblioteca → documento).
    combine_docs: Mutex<std::collections::HashMap<String, Document>>,
    /// Captura com rolagem: 0 a correr, 1 parar e guardar, 2 cancelar (ver `scrollcap`).
    scroll_stop: AtomicU8,
    scrolling: AtomicBool,
    /// Gravação de vídeo: preparada depois da seleção, depois a gravar (VID-01).
    video: Mutex<Option<VideoState>>,
    /// Idioma efetivo da interface (o Estúdio comunica-o ao arrancar), para as mensagens do núcleo.
    lang: Mutex<String>,
    /// Modo passos (STP-01): 0 a correr, 1 parar e guardar, 2 cancelar; e o número de passos.
    steps_ctl: AtomicU8,
    steps_count: AtomicU32,
    steps_active: AtomicBool,
    /// O vigia da impressora virtual já está a correr.
    printer_watch: AtomicBool,
    /// Narração do vídeo de imagens (VID-09): microfone a gravar e o PCM da última narração.
    narration: Mutex<Option<(wasapi::Source, Instant)>>,
    narration_pcm: Mutex<Option<Vec<i16>>>,
}

struct VideoState {
    session: Session,
    region: recorder::Region,
    point: (i32, i32),
    rec: Option<recorder::Recording>,
    /// Webcam em picture-in-picture (VID-03): lado em pontos e se ocupa a região inteira.
    cam_side: f64,
    cam_full: bool,
    /// Multipista (VID-11): pasta das pistas e a pista da câmara em curso.
    tracks: Option<PathBuf>,
    cam_track: Option<CamTrack>,
}

/// Pista da câmara: ficheiro, instante de início no vídeo e posição da janela na região (frações).
struct CamTrack {
    file: PathBuf,
    start_ms: i64,
    rect: [f32; 3],
    shape: String,
    /// Moldura escolhida na barra de gravação (P9): cor `#RRGGBB` e espessura.
    border: (String, f32),
    ended: bool,
}

#[derive(Deserialize)]
struct CamBorder {
    color: String,
    width: f32,
}

fn state(app: &AppHandle) -> State<'_, AppState> {
    app.state::<AppState>()
}

/// Idioma efetivo da interface (NF-06).
fn lang(app: &AppHandle) -> String {
    state(app).lang.lock().clone()
}

/// Traduz uma mensagem de erro conhecida para o idioma da interface.
fn loc(app: &AppHandle, e: &str) -> String {
    i18n::localize(&lang(app), e)
}

// ---------------------------------------------------------------------------------------------
// Fluxo de captura
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct OverlayPayload {
    seq: u32,
    mode: Mode,
    width: u32,
    height: u32,
    windows: Vec<capture::WinRect>,
    selftest: bool,
    /// Tamanho fixo da seleção em píxeis da imagem (CAP-13), nos modos região e vídeo.
    fixed: Option<[u32; 2]>,
    /// Tudo-em-um: sem o botão «Vídeo» quando a organização desligou o vídeo (P7).
    no_video: bool,
}

/// Inicia uma captura com um preset. Corre numa thread própria (não bloqueia o ciclo de eventos).
pub fn begin_capture(app: &AppHandle, preset_id: &str) {
    let st = state(app);
    // As predefinições novas (ex.: «passos») ficam disponíveis mesmo com uma lista gravada antiga.
    let found = st.presets.lock().iter().find(|p| p.id == preset_id).cloned();
    let Some(preset) = found.or_else(|| presets::default_presets().into_iter().find(|p| p.id == preset_id)) else { return };
    if preset.mode == Mode::Video {
        if let Err(e) = st.policy.video() {
            let _ = app.emit("capture:error", loc(app, &e));
            return;
        }
    }
    if st.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = run_capture(&app, preset) {
            eprintln!("[recorte] captura: {e}");
            state(&app).busy.store(false, Ordering::SeqCst);
            let _ = app.emit("capture:error", loc(&app, &e));
        }
    });
}

fn run_capture(app: &AppHandle, preset: Preset) -> Result<(), String> {
    let st = state(app);
    for left in (1..=preset.delay_sec).rev() {
        let _ = app.emit("capture:countdown", left);
        std::thread::sleep(Duration::from_secs(1));
    }
    if preset.delay_sec > 0 {
        let _ = app.emit("capture:countdown", 0);
    }
    if preset.mode == Mode::Steps {
        return run_steps(app, preset);
    }
    let started = Instant::now();
    let cursor_img = if preset.capture_cursor { cursor::grab() } else { None };
    let frozen = if preset.mode == Mode::AllScreens {
        capture::freeze_all_monitors()?
    } else {
        let cursor_pos = app.cursor_position().ok().map(|p| (p.x, p.y));
        capture::freeze_monitor(&capture::pick_monitor(cursor_pos)?)?
    };
    let source = source_info(&frozen, &st.settings.lock());

    let seq = st.seq.fetch_add(1, Ordering::SeqCst) + 1;
    let (monitor_ms, windows_ms) = frozen.timings();
    *st.timings.lock() = RunTimings {
        capture_ms: capture::ms(started),
        monitor_ms,
        windows_ms,
        image: (frozen.frame.width, frozen.frame.height),
        windows_found: frozen.windows.len(),
        cursor_captured: cursor_img.is_some(),
        ..Default::default()
    };
    let mode = preset.mode;
    let fixed = preset.fixed_size.filter(|_| matches!(preset.mode, Mode::Region | Mode::Video | Mode::AllInOne));
    let payload = OverlayPayload {
        seq,
        mode,
        width: frozen.frame.width,
        height: frozen.frame.height,
        windows: frozen.windows.clone(),
        selftest: st.selftest,
        fixed,
        no_video: st.policy.video().is_err(),
    };
    let (w, h) = (frozen.frame.width as i32, frozen.frame.height as i32);
    if mode == Mode::Menu {
        let rects = menu_rects(&frozen, &menus::find(false));
        if rects.is_empty() {
            return Err("Não foi encontrado nenhum menu aberto. Abra o menu durante a contagem decrescente e espere.".into());
        }
        let session = Session { frozen, preset, cursor: None, source, started, url_rx: None };
        let img = pan::compose_areas(&frame_img(&session.frozen.frame), &rects)?;
        return deliver(app, &session, &img_frame(img), None, started);
    }
    let direct = matches!(mode, Mode::Fullscreen | Mode::AllScreens);
    if !direct {
        let overlay = app.get_webview_window("overlay").ok_or("janela overlay em falta")?;
        place_over_monitor(&overlay, &frozen)?;
    }
    // UI Automation da janela de cima em segundo plano: controlos para a seleção (CAP-02) e URL do
    // navegador para os metadados (CAP-11, só se autorizado).
    let url_rx = spawn_ui_scan(app, &frozen, seq, !direct, st.settings.lock().capture_metadata.url);
    *st.session.lock() = Some(Session { frozen, preset, cursor: cursor_img, source, started, url_rx });

    if direct {
        return finish_selection_inner(app, 0, 0, w, h, None);
    }
    app.emit_to("overlay", "overlay:frame", payload).map_err(|e| e.to_string())
}

fn spawn_ui_scan(app: &AppHandle, f: &Frozen, seq: u32, elements: bool, url_allowed: bool) -> Option<mpsc::Receiver<String>> {
    // No autoteste a janela de cima pode ser de outra aplicação da pessoa: não a ler (os elementos
    // ensaiam-se em `selftest_scroll`, numa janela da própria app).
    if state(app).selftest {
        return None;
    }
    let top = f.windows.first()?;
    let want_url = url_allowed && uia::is_browser(&top.app);
    if !elements && !want_url {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let (app2, hwnd, mon_x, mon_y, scale) = (app.clone(), top.id as isize, f.mon_x, f.mon_y, f.scale);
    let phys = if cfg!(target_os = "macos") { scale } else { 1.0 };
    std::thread::spawn(move || {
        let scan = uia::scan(hwnd, want_url);
        if let Some(u) = scan.url {
            let _ = tx.send(u);
        }
        if elements && !scan.elements.is_empty() {
            let conv = |v: i32, m: i32| (((v as f64 / phys) - m as f64) * scale).round() as i32;
            let rects: Vec<[i32; 4]> = scan
                .elements
                .iter()
                .map(|r| [conv(r.x, mon_x), conv(r.y, mon_y), (r.w as f64 / phys * scale).round() as i32, (r.h as f64 / phys * scale).round() as i32])
                .collect();
            let _ = app2.emit_to("overlay", "overlay:elements", json!({ "seq": seq, "rects": rects, "truncated": scan.truncated, "ms": scan.ms }));
        }
    });
    Some(rx)
}

/// App e (opcionalmente) título da janela em primeiro plano, segundo as definições de privacidade.
fn source_info(f: &Frozen, s: &Settings) -> Source {
    let top = f.windows.first();
    Source {
        app: if s.capture_metadata.app { top.map(|w| w.app.clone()).unwrap_or_default() } else { String::new() },
        window: if s.capture_metadata.window_title { top.map(|w| w.title.clone()).unwrap_or_default() } else { String::new() },
        url: String::new(), // captura de URL de navegadores: v1 (requer UI Automation / Accessibility)
        os: os_name(),
    }
}

/// Nome e versão do sistema, para as informações da captura.
fn os_name() -> String {
    #[cfg(target_os = "macos")]
    {
        // ponytail: lê a versão do plist XML do sistema por texto; NSProcessInfo se o formato mudar.
        let v = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok().and_then(|s| {
            let r = s.split("<key>ProductVersion</key>").nth(1)?.split("<string>").nth(1)?;
            Some(r.split("</string>").next()?.trim().to_string())
        });
        v.map(|v| format!("macOS {v}")).unwrap_or_else(|| "macOS".into())
    }
    // ponytail: só o nome no Windows; a versão (RtlGetVersion) se for pedida.
    #[cfg(windows)]
    {
        "Windows".into()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::env::consts::OS.into()
    }
}

fn place_over_monitor(win: &tauri::WebviewWindow, f: &Frozen) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        win.set_position(tauri::LogicalPosition::new(f.mon_x as f64, f.mon_y as f64)).map_err(|e| e.to_string())?;
        win.set_size(tauri::LogicalSize::new(f.mon_w as f64, f.mon_h as f64)).map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        win.set_position(tauri::PhysicalPosition::new(f.mon_x, f.mon_y)).map_err(|e| e.to_string())?;
        win.set_size(tauri::PhysicalSize::new(f.mon_w, f.mon_h)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn hide_overlay(app: &AppHandle) {
    if let Some(ov) = app.get_webview_window("overlay") {
        #[cfg(target_os = "macos")]
        let _ = ov.set_simple_fullscreen(false);
        let _ = ov.hide();
    }
}

/// `as_mode`: no tudo-em-um, o tipo escolhido depois de selecionar (imagem = região, vídeo ou rolagem).
fn finish_selection_inner(app: &AppHandle, x: i32, y: i32, w: i32, h: i32, as_mode: Option<Mode>) -> Result<(), String> {
    let st = state(app);
    let mut session = st.session.lock().take().ok_or("não há captura em curso")?;
    hide_overlay(app);
    if session.preset.mode == Mode::AllInOne {
        let m = match as_mode {
            Some(m @ (Mode::Video | Mode::Scrolling)) => m,
            _ => Mode::Region,
        };
        if m == Mode::Video {
            st.policy.video()?;
        }
        session.preset.mode = m;
    }
    if session.preset.mode == Mode::Video {
        return prepare_video(app, session, x, y, w, h);
    }
    if session.preset.mode == Mode::Panorama {
        let app2 = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = run_panorama(&app2, session, x, y, w, h) {
                state(&app2).busy.store(false, Ordering::SeqCst);
                let _ = app2.emit("capture:error", loc(&app2, &e));
            }
        });
        return Ok(());
    }
    if session.preset.mode == Mode::Scrolling {
        let app2 = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = run_scrolling(&app2, session, x, y, w, h) {
                eprintln!("[recorte] rolagem: {e}");
                state(&app2).busy.store(false, Ordering::SeqCst);
                let _ = app2.emit("capture:error", loc(&app2, &e));
            }
        });
        return Ok(());
    }
    if session.preset.repeat_sec > 0 && matches!(session.preset.mode, Mode::Region | Mode::Window | Mode::Fullscreen) {
        let app2 = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = run_interval(&app2, session, x, y, w, h) {
                state(&app2).busy.store(false, Ordering::SeqCst);
                let _ = app2.emit("capture:error", loc(&app2, &e));
            }
        });
        return Ok(());
    }
    let t = Instant::now();
    let crop = capture::crop(&session.frozen.frame, x, y, w, h)?;

    // Cursor como objeto editável, se o hotspot ficar dentro do recorte (CAP-04b).
    let cursor_obj = session.cursor.as_ref().and_then(|c| {
        let f = &session.frozen;
        let phys = if cfg!(target_os = "macos") { f.scale } else { 1.0 };
        let hx = ((c.screen_x as f64 - f.mon_x as f64 * phys) * f.scale / phys).round() as i32 - x;
        let hy = ((c.screen_y as f64 - f.mon_y as f64 * phys) * f.scale / phys).round() as i32 - y;
        (hx >= 0 && hy >= 0 && hx < crop.width as i32 && hy < crop.height as i32).then(|| document::CursorObject {
            image: Rgba { width: c.width, height: c.height, data: &c.rgba },
            x: hx - c.hotspot.0,
            y: hy - c.hotspot.1,
            hotspot: c.hotspot,
        })
    });
    deliver(app, &session, &crop, cursor_obj, t)
}

/// Cria o documento de uma captura e entrega-o (área de transferência, biblioteca, OCR, Estúdio).
fn deliver(app: &AppHandle, session: &Session, crop: &capture::Frame, cursor_obj: Option<document::CursorObject>, t: Instant) -> Result<(), String> {
    let st = state(app);
    let img = Rgba { width: crop.width, height: crop.height, data: &crop.rgba };
    let mut source = session.source.clone();
    if let Some(rx) = &session.url_rx {
        if let Ok(u) = rx.recv_timeout(Duration::from_millis(400)) {
            source.url = u;
        }
    }
    let mut doc = Document::from_capture(&img, session.frozen.scale, cursor_obj, source, APP_VERSION)?;
    if let Some((_, page)) = doc.pages.first_mut() {
        page["effects"] = Value::Array(session.preset.effects.clone());
    }
    st.timings.lock().document_ms = capture::ms(t);

    if !session.preset.save_dir.trim().is_empty() || session.preset.send_to.is_some() {
        auto_output(app, &session.preset, &doc.meta.source.app, OutData::Png(document::encode_png(&img)?));
    }
    if session.preset.copy_to_clipboard {
        let image = tauri::image::Image::new_owned(crop.rgba.to_vec(), crop.width, crop.height);
        if let Err(e) = app.clipboard().write_image(&image) {
            eprintln!("[recorte] área de transferência: {e}");
        }
    }

    let path = new_library_path(&st.settings.lock().library_dir);
    queue_write(app, WriteJob::Save { path: path.clone(), doc: Box::new(doc.clone()) });
    if cfg!(any(windows, target_os = "macos")) && st.settings.lock().auto_ocr && !st.selftest {
        let (app2, path2, w, h, rgba) = (app.clone(), path.clone(), crop.width, crop.height, crop.rgba.to_vec());
        std::thread::spawn(move || match ocr::recognize(w, h, &rgba) {
            Ok(text) if !text.trim().is_empty() => queue_write(&app2, WriteJob::SetOcr { path: path2, text }),
            Ok(_) => {}
            Err(e) => eprintln!("[recorte] OCR: {e}"),
        });
    }
    let seq = st.seq.load(Ordering::SeqCst);
    *st.selection_done.lock() = Some(Instant::now());

    if session.preset.open_in_studio {
        *st.open_doc.lock() = Some(OpenDoc { path: path.clone(), doc });
        app.emit_to("studio", "studio:open", json!({ "path": path, "seq": seq, "fromCapture": true, "selftest": st.selftest }))
            .map_err(|e| e.to_string())?;
    } else {
        st.busy.store(false, Ordering::SeqCst);
        let _ = app.emit("capture:done", json!({ "path": path, "copied": session.preset.copy_to_clipboard }));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Menus, várias áreas e panorâmica manual (CAP-06, CAP-12, SCR-03)
// ---------------------------------------------------------------------------------------------

fn frame_img(f: &capture::Frame) -> pan::Img {
    pan::Img { width: f.width, height: f.height, rgba: f.rgba.to_vec() }
}

fn img_frame(i: pan::Img) -> capture::Frame {
    capture::Frame { width: i.width, height: i.height, rgba: std::sync::Arc::new(i.rgba) }
}

/// Retângulos de menus (píxeis físicos do ecrã) → píxeis da imagem do monitor congelado.
fn menu_rects(f: &Frozen, rs: &[menus::Rect]) -> Vec<(i32, i32, i32, i32)> {
    let phys = if cfg!(target_os = "macos") { f.scale } else { 1.0 };
    let conv = |v: i32, m: i32| (((v as f64 / phys) - m as f64) * f.scale).round() as i32;
    let len = |v: i32| (v as f64 / phys * f.scale).round() as i32;
    rs.iter()
        .map(|r| (conv(r.x, f.mon_x), conv(r.y, f.mon_y), len(r.w), len(r.h)))
        .filter(|&(x, y, w, h)| x + w > 0 && y + h > 0 && x < f.frame.width as i32 && y < f.frame.height as i32)
        .collect()
}

/// Várias áreas (CAP-12): a camada de seleção envia os retângulos escolhidos, em píxeis da imagem.
#[tauri::command]
async fn finish_areas(app: AppHandle, rects: Vec<[i32; 4]>) -> Result<(), String> {
    let st = state(&app);
    let session = st.session.lock().take().ok_or("não há captura em curso")?;
    hide_overlay(&app);
    let t = Instant::now();
    let rs: Vec<_> = rects.iter().take(50).map(|r| (r[0], r[1], r[2], r[3])).collect();
    let r = pan::compose_areas(&frame_img(&session.frozen.frame), &rs).and_then(|img| deliver(&app, &session, &img_frame(img), None, t));
    if r.is_err() {
        st.busy.store(false, Ordering::SeqCst);
    }
    r
}

/// PNG em `data:` (pré-visualização do HUD da panorâmica).
fn png_data_url(img: &image::RgbaImage) -> String {
    let mut png = Vec::new();
    let _ = img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::from("data:image/png;base64,");
    for c in png.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PanProgress {
    frames: u32,
    width: u32,
    height: u32,
    warn: Option<&'static str>,
    preview: Option<String>,
}

/// Ciclo da panorâmica: captura a região ~7 vezes por segundo e junta o que se deslocou.
/// `scroll` (autoteste) é chamado depois de cada fotograma; `None` = o utilizador desloca à mão.
fn pan_loop(monitor: &xcap::Monitor, r: (u32, u32, u32, u32), stop: &AtomicU8, mut scroll: Option<&mut dyn FnMut(u32) -> bool>, mut on: impl FnMut(PanProgress)) -> Result<Option<pan::Img>, String> {
    let grab = || -> Result<pan::Img, String> {
        let im = monitor.capture_region(r.0, r.1, r.2, r.3).map_err(|e| format!("capture_region: {e}"))?;
        Ok(pan::Img { width: im.width(), height: im.height(), rgba: im.into_raw() })
    };
    let mut canvas = pan::Canvas::new(grab()?);
    let t = Instant::now();
    let mut last_preview = Instant::now() - Duration::from_secs(1);
    let mut tick = 0u32;
    on(PanProgress { frames: 1, width: r.2, height: r.3, warn: None, preview: Some(png_data_url(&canvas.preview(320, 220))) });
    while stop.load(Ordering::SeqCst) == scrollcap::RUNNING && t.elapsed() < Duration::from_secs(600) {
        if let Some(f) = scroll.as_mut() {
            if !f(tick) {
                break;
            }
        }
        tick += 1;
        std::thread::sleep(Duration::from_millis(140));
        let step = canvas.push(grab()?);
        let warn = match step {
            pan::Step::Lost => Some("pan.lost"),
            pan::Step::Full => {
                stop.store(scrollcap::STOP, Ordering::SeqCst);
                Some("pan.full")
            }
            _ => None,
        };
        let changed = step == pan::Step::Added;
        if changed || warn.is_some() {
            let preview = (changed && last_preview.elapsed() > Duration::from_millis(450)).then(|| {
                last_preview = Instant::now();
                png_data_url(&canvas.preview(320, 220))
            });
            let (w, h) = canvas.size();
            on(PanProgress { frames: canvas.frames, width: w, height: h, warn, preview });
        }
    }
    if stop.load(Ordering::SeqCst) == scrollcap::CANCEL {
        return Ok(None);
    }
    Ok(Some(canvas.finish()))
}

fn run_panorama(app: &AppHandle, session: Session, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let st = state(app);
    let f = &session.frozen;
    let k = f.scale.max(0.1);
    let u = |v: i32| (v as f64 / k).round() as i32;
    let (ux, uy, uw, uh) = (u(x).max(0), u(y).max(0), u(w).max(8), u(h).max(8));
    let monitor = xcap::Monitor::from_point(f.mon_x + ux + uw / 2, f.mon_y + uy + uh / 2).map_err(|e| e.to_string())?;
    st.scroll_stop.store(scrollcap::RUNNING, Ordering::SeqCst);
    st.scrolling.store(true, Ordering::SeqCst);
    let _ = app.global_shortcut().register(escape_shortcut());
    show_pan_hud(app, f);
    std::thread::sleep(Duration::from_millis(250));
    let t = Instant::now();
    let app2 = app.clone();
    let result = pan_loop(&monitor, (ux as u32, uy as u32, uw as u32, uh as u32), &st.scroll_stop, None, move |p| {
        let _ = app2.emit_to("pan-hud", "pan:progress", p);
    });
    let _ = app.global_shortcut().unregister(escape_shortcut());
    st.scrolling.store(false, Ordering::SeqCst);
    if let Some(hud) = app.get_webview_window("pan-hud") {
        let _ = hud.close();
    }
    match result? {
        None => {
            st.busy.store(false, Ordering::SeqCst);
            let _ = app.emit("capture:cancelled", Value::Null);
            Ok(())
        }
        Some(img) => deliver(app, &session, &img_frame(img), None, t),
    }
}

/// HUD da panorâmica: pré-visualização ao vivo, Parar e Cancelar; fora das capturas.
fn show_pan_hud(app: &AppHandle, f: &Frozen) {
    if let Some(old) = app.get_webview_window("pan-hud") {
        let _ = old.close();
    }
    let (w, h) = (360.0, 330.0);
    let div = if cfg!(target_os = "macos") { 1.0 } else { app.get_webview_window("studio").and_then(|s| s.scale_factor().ok()).unwrap_or(1.0) };
    let lx = (f.mon_x as f64 + f.mon_w as f64) / div - w - 16.0;
    let ly = f.mon_y as f64 / div + 16.0;
    let built = WebviewWindowBuilder::new(app, "pan-hud", WebviewUrl::App("pan.html".into()))
        .title("Recorte — panorâmica")
        .inner_size(w, h)
        .position(lx, ly)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .content_protected(true)
        .build();
    if let Err(e) = built {
        eprintln!("[recorte] HUD da panorâmica: {e}");
    }
}

/// Autoteste da panorâmica (Windows): uma janela própria com uma página longa, deslocada pelo próprio
/// JavaScript da página (nada de rodas nem cliques); o resultado tem de crescer o que a página rolou.
fn selftest_panorama(app: &AppHandle) -> Value {
    if !cfg!(windows) {
        return json!({ "skipped": "ensaiado só no Windows" });
    }
    let run = || -> Result<Value, String> {
        let win = WebviewWindowBuilder::new(app, "pan-test", WebviewUrl::App("scrolltest.html".into()))
            .title("Recorte — ensaio de panorâmica")
            .inner_size(560.0, 420.0)
            .position(90.0, 90.0)
            .always_on_top(true)
            .build()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(2200));
        let (pos, size) = (win.inner_position().map_err(|e| e.to_string())?, win.inner_size().map_err(|e| e.to_string())?);
        let scale = win.scale_factor().unwrap_or(1.0);
        let center = (pos.x + size.width as i32 / 2, pos.y + size.height as i32 / 2);
        if !scroll::owned_by_us(center.0, center.1) {
            let _ = win.close();
            return Err("a janela de ensaio está tapada por outra janela".into());
        }
        let m = xcap::Monitor::from_point(center.0, center.1).map_err(|e| e.to_string())?;
        let (mx, my) = (m.x().unwrap_or(0), m.y().unwrap_or(0));
        // Sem a barra de deslocamento à direita (muda a cada fotograma).
        let region = ((pos.x - mx).max(0) as u32, (pos.y - my).max(0) as u32, size.width - (24.0 * scale) as u32, size.height);
        let stop = AtomicU8::new(scrollcap::RUNNING);
        const STEPS: u32 = 5;
        const BY: u32 = 110; // píxeis CSS por passo
        let w2 = win.clone();
        let mut scroller = move |tick: u32| -> bool {
            if tick >= STEPS {
                return false;
            }
            let _ = w2.eval(format!("window.scrollBy(0, {BY})"));
            true
        };
        let mut frames = 0;
        let img = pan_loop(&m, region, &stop, Some(&mut scroller), |p| frames = p.frames)?.ok_or("cancelada")?;
        let _ = win.close();
        let expected = size.height as f64 + STEPS as f64 * BY as f64 * scale;
        let ok = (img.height as f64 - expected).abs() <= 4.0 * scale && img.width == region.2;
        Ok(json!({ "frames": frames, "size": [img.width, img.height], "expectedHeight": expected.round(), "pass": ok }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

/// Autoteste dos menus (Windows): abre um menu de contexto clássico numa janela própria, procura-o e
/// compõe a captura com transparência à volta.
fn selftest_menu() -> Value {
    if !cfg!(any(windows, target_os = "macos")) {
        return json!({ "skipped": "ensaiado só no Windows e no macOS" });
    }
    let run = || -> Result<Value, String> {
        let close = menus::open_test_menu()?;
        std::thread::sleep(Duration::from_millis(700));
        let found = menus::find(true);
        close();
        let menu = found.iter().find(|r| (60..700).contains(&r.w) && (30..600).contains(&r.h)).copied();
        let Some(r) = menu else { return Ok(json!({ "found": found.len(), "pass": false })) };
        // Captura do monitor e composição (o menu já fechou: só se mede a forma do resultado).
        let (m, k) = capture::monitor_at_phys(r.x + 1, r.y + 1).ok_or("monitor do menu não encontrado")?;
        let (shot, _) = capture::grab_monitor(&m)?;
        let (mx, my) = ((m.x().unwrap_or(0) as f64 * k).round() as i32, (m.y().unwrap_or(0) as f64 * k).round() as i32);
        let src = pan::Img { width: shot.width(), height: shot.height(), rgba: shot.into_raw() };
        let out = pan::compose_areas(&src, &[(r.x - mx, r.y - my, r.w, r.h), (r.x - mx + r.w + 40, r.y - my, 20, 20)])?;
        // Entre o menu e a segunda área (na última linha) tem de ficar transparente.
        let corner_transparent = out.rgba[((out.width * (out.height - 1) + r.w as u32 + 20) * 4 + 3) as usize] == 0;
        Ok(json!({ "found": found.len(), "menu": [r.x, r.y, r.w, r.h], "composed": [out.width, out.height], "pass": corner_transparent }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

// ---------------------------------------------------------------------------------------------
// Captura com rolagem (SCR-01…05)
// ---------------------------------------------------------------------------------------------

fn escape_shortcut() -> Shortcut {
    Shortcut::new(None, tauri_plugin_global_shortcut::Code::Escape)
}

fn run_scrolling(app: &AppHandle, session: Session, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let st = state(app);
    let f = &session.frozen;
    // Seleção em píxeis da imagem → unidades do monitor (xcap) e centro em píxeis físicos do ecrã.
    let k = f.scale.max(0.1);
    let u = |v: i32| (v as f64 / k).round() as i32;
    let (ux, uy, uw, uh) = (u(x), u(y), u(w).max(1), u(h).max(1));
    let phys = if cfg!(target_os = "macos") { k } else { 1.0 };
    let (cx, cy) = (f.mon_x + ux + uw / 2, f.mon_y + uy + uh / 2);
    let center = ((cx as f64 * phys).round() as i32, (cy as f64 * phys).round() as i32);
    let monitor = xcap::Monitor::from_point(cx, cy).map_err(|e| e.to_string())?;
    let region = scrollcap::Region { x: ux.max(0) as u32, y: uy.max(0) as u32, w: uw as u32, h: uh as u32, center };

    st.scroll_stop.store(scrollcap::RUNNING, Ordering::SeqCst);
    st.scrolling.store(true, Ordering::SeqCst);
    let _ = app.global_shortcut().register(escape_shortcut());
    show_scroll_hud(app, f);
    std::thread::sleep(Duration::from_millis(250)); // a camada de seleção acabou de esconder-se
    let t = Instant::now();
    let tmp = st.data_dir.join("rolagem-tmp").join(uuid::Uuid::new_v4().to_string());
    let app2 = app.clone();
    let result = scrollcap::run(&monitor, &region, &st.scroll_stop, tmp, false, move |p| {
        let _ = app2.emit_to("scroll-hud", "scroll:progress", p);
    });
    let _ = app.global_shortcut().unregister(escape_shortcut());
    st.scrolling.store(false, Ordering::SeqCst);
    if let Some(hud) = app.get_webview_window("scroll-hud") {
        let _ = hud.close();
    }
    match result? {
        None => {
            st.busy.store(false, Ordering::SeqCst);
            let _ = app.emit("capture:cancelled", Value::Null);
            Ok(())
        }
        Some(shot) => {
            let frame = capture::Frame { width: shot.width, height: shot.height, rgba: std::sync::Arc::new(shot.rgba) };
            deliver(app, &session, &frame, None, t)
        }
    }
}

/// HUD da rolagem: no topo do monitor, sem roubar o foco e excluído das capturas.
fn show_scroll_hud(app: &AppHandle, f: &Frozen) {
    if let Some(old) = app.get_webview_window("scroll-hud") {
        let _ = old.close();
    }
    let (w, h) = (460.0, 64.0);
    // Posição lógica: no Windows `mon_*` são píxeis físicos (dividir pela escala); no macOS já são pontos.
    let div = if cfg!(target_os = "macos") { 1.0 } else { app.get_webview_window("studio").and_then(|s| s.scale_factor().ok()).unwrap_or(1.0) };
    let lx = (f.mon_x as f64 + f.mon_w as f64 / 2.0) / div - w / 2.0;
    let ly = f.mon_y as f64 / div + 12.0;
    let built = WebviewWindowBuilder::new(app, "scroll-hud", WebviewUrl::App("scroll.html".into()))
        .title("Recorte — rolagem")
        .inner_size(w, h)
        .position(lx, ly)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .content_protected(true)
        .build();
    if let Err(e) = built {
        eprintln!("[recorte] HUD da rolagem: {e}");
    }
}

/// Botões do HUD: parar e guardar (`cancel = false`) ou cancelar.
#[tauri::command]
fn scroll_stop(app: AppHandle, cancel: bool) {
    state(&app).scroll_stop.store(if cancel { scrollcap::CANCEL } else { scrollcap::STOP }, Ordering::SeqCst);
}

/// Autoteste da rolagem: uma janela própria com uma página longa, sempre por cima; a captura
/// só rola enquanto essa janela for a que está visível no ponto (nunca mexe noutras aplicações).
fn selftest_scroll(app: &AppHandle) -> Value {
    if !cfg!(any(windows, target_os = "macos")) {
        return json!({ "skipped": "rolagem automática ainda não disponível neste sistema" });
    }
    let run = || -> Result<Value, String> {
        let win = WebviewWindowBuilder::new(app, "scroll-test", WebviewUrl::App("scrolltest.html".into()))
            .title("Recorte — ensaio de rolagem")
            .inner_size(640.0, 520.0)
            .position(60.0, 60.0)
            .always_on_top(true)
            .build()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(2500));
        let (pos, size) = (win.inner_position().map_err(|e| e.to_string())?, win.inner_size().map_err(|e| e.to_string())?);
        let scale = win.scale_factor().unwrap_or(1.0);
        let center = (pos.x + size.width as i32 / 2, pos.y + size.height as i32 / 2);
        if !scroll::owned_by_us(center.0, center.1) {
            let _ = win.close();
            return Err("a janela de ensaio está tapada por outra janela".into());
        }
        // CAP-02: controlos da interface desta janela (WebView2/WebKit): UI Automation ou Acessibilidade.
        #[cfg(windows)]
        let ui_scan = win.hwnd().map(|h| uia::scan(h.0 as isize, false)).ok();
        // macOS: pela Acessibilidade, com o número da janela (o AppKit só se consulta na thread principal).
        #[cfg(target_os = "macos")]
        let ui_scan = win.ns_window().ok().map(|p| p as usize).map(|p| {
            let n = sck::on_main(move |_| unsafe { &*(p as *const objc2_app_kit::NSWindow) }.windowNumber());
            uia::scan(n as isize, false)
        });
        #[cfg(all(not(windows), not(target_os = "macos")))]
        let ui_scan: Option<uia::Scan> = None;
        let ui = ui_scan.map(|s| json!({ "elements": s.elements.len(), "truncated": s.truncated, "ms": (s.ms * 10.0).round() / 10.0 }));
        // A região vai nas unidades do xcap: píxeis físicos no Windows, pontos no macOS.
        let k = if cfg!(target_os = "macos") { scale } else { 1.0 };
        let u = |v: i32| (v as f64 / k).round() as i32;
        let m = xcap::Monitor::from_point(u(center.0), u(center.1)).map_err(|e| e.to_string())?;
        let (mx, my) = (m.x().unwrap_or(0), m.y().unwrap_or(0));
        let (rw, rh) = (u(size.width as i32) as u32, u(size.height as i32) as u32);
        let region = scrollcap::Region { x: (u(pos.x) - mx).max(0) as u32, y: (u(pos.y) - my).max(0) as u32, w: rw, h: rh, center };
        let stop = AtomicU8::new(scrollcap::RUNNING);
        let t = Instant::now();
        let mut last = None;
        let mut warnings = 0;
        let tmp = state(app).data_dir.join("rolagem-tmp").join("autoteste");
        let shot = scrollcap::run(&m, &region, &stop, tmp, true, |p| {
            if p.warn.is_some() {
                warnings += 1;
            }
            last = Some(p);
        });
        let _ = win.close();
        let shot = shot?.ok_or("cancelada")?;
        let last = last.ok_or("sem progresso")?;
        // Imagem do ensaio (só a página de teste da app), para inspeção em modo de diagnóstico.
        if std::env::var_os("RECORTE_DEBUG_SCROLL").is_some() {
            if let Some(img) = image::RgbaImage::from_raw(shot.width, shot.height, shot.rgba.clone()) {
                let _ = img.save(std::env::temp_dir().join("recorte-selftest-rolagem.png"));
            }
        }
        // RED-01 de ponta a ponta: OCR real da imagem juntada e deteção dos dados fictícios da página.
        let redaction = if cfg!(any(windows, target_os = "macos")) {
            match ocr::layout(shot.width, shot.height, &shot.rgba) {
                Ok(lines) => {
                    let mut cats: Vec<&str> = redact::detect(&lines).iter().map(|d| d.category).collect();
                    cats.sort();
                    cats.dedup();
                    let found_all = ["email", "iban", "nif", "phone"].iter().all(|c| cats.contains(c));
                    json!({ "lines": lines.len(), "categories": cats, "pass": found_all })
                }
                Err(e) => json!({ "skipped": e }),
            }
        } else {
            json!({ "skipped": "só Windows" })
        };
        // A página de ensaio tem 3 648 px CSS de altura (cabeçalho fixo de 48 + 120 linhas de 30).
        let expected = (3648.0 * scale).round();
        let err = (shot.height as f64 - expected).abs() / expected;
        Ok(json!({
            "method": last.method, "frames": last.frames, "warnings": warnings,
            "image": [shot.width, shot.height], "expected_height": expected,
            "height_error": (err * 1000.0).round() / 1000.0, "ms": capture::ms(t), "pass": err < 0.02, "ui_scan": ui, "redaction": redaction,
        }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

// ---------------------------------------------------------------------------------------------
// Gravação de vídeo (VID-01, VID-02, VID-04)
// ---------------------------------------------------------------------------------------------

/// Região selecionada → unidades do monitor e origem em píxeis físicos (como na rolagem).
fn video_region(f: &Frozen, x: i32, y: i32, w: i32, h: i32) -> (recorder::Region, (i32, i32)) {
    let k = f.scale.max(0.1);
    let u = |v: i32| (v as f64 / k).round() as i32;
    let (ux, uy, uw, uh) = (u(x).max(0), u(y).max(0), u(w).max(2), u(h).max(2));
    let phys = if cfg!(target_os = "macos") { k } else { 1.0 };
    let region = recorder::Region {
        x: ux as u32,
        y: uy as u32,
        w: uw as u32,
        h: uh as u32,
        screen_x: ((f.mon_x + ux) as f64 * phys).round() as i32,
        screen_y: ((f.mon_y + uy) as f64 * phys).round() as i32,
    };
    (region, (f.mon_x + ux + uw / 2, f.mon_y + uy + uh / 2))
}

fn prepare_video(app: &AppHandle, session: Session, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let st = state(app);
    let (region, point) = video_region(&session.frozen, x, y, w, h);
    show_rec_windows(app, &session.frozen, &region);
    *st.video.lock() = Some(VideoState { session, region, point, rec: None, cam_side: 220.0, cam_full: false, tracks: None, cam_track: None });
    Ok(())
}

/// HUD de gravação (topo do monitor) e moldura à volta da região; ambos excluídos das capturas.
fn show_rec_windows(app: &AppHandle, f: &Frozen, r: &recorder::Region) {
    for l in ["rec-hud", "rec-frame"] {
        if let Some(w) = app.get_webview_window(l) {
            let _ = w.close();
        }
    }
    let div = if cfg!(target_os = "macos") { 1.0 } else { app.get_webview_window("studio").and_then(|s| s.scale_factor().ok()).unwrap_or(1.0) };
    let (hw, hh) = (960.0, 112.0);
    let lx = (f.mon_x as f64 + f.mon_w as f64 / 2.0) / div - hw / 2.0;
    let ly = f.mon_y as f64 / div + 12.0;
    let hud = WebviewWindowBuilder::new(app, "rec-hud", WebviewUrl::App("rec.html".into()))
        .title("Recorte — gravação")
        .inner_size(hw, hh)
        .position(lx, ly)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .content_protected(true)
        .build();
    if let Err(e) = hud {
        eprintln!("[recorte] HUD de gravação: {e}");
    }
    // Moldura: 3 px fora da região, transparente e sem receber cliques.
    let pad = 3.0;
    let frame = WebviewWindowBuilder::new(app, "rec-frame", WebviewUrl::App("rec-frame.html".into()))
        .title("Recorte — região")
        .inner_size(r.w as f64 / div + pad * 2.0, r.h as f64 / div + pad * 2.0)
        .position(r.screen_x as f64 / div - pad, r.screen_y as f64 / div - pad)
        .decorations(false)
        .transparent(true)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .shadow(false)
        .content_protected(true)
        .build();
    match frame {
        Ok(w) => {
            let _ = w.set_ignore_cursor_events(true);
        }
        Err(e) => eprintln!("[recorte] moldura da gravação: {e}"),
    }
}

fn close_rec_windows(app: &AppHandle) {
    for l in ["rec-hud", "rec-frame", "rec-draw", "rec-cam"] {
        if let Some(w) = app.get_webview_window(l) {
            let _ = w.close();
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecInfo {
    width: u32,
    height: u32,
    mic: bool,
    system: bool,
    hotkey: Option<String>,
    platform_ok: bool,
    highlight: bool,
    clicks: bool,
    denoise: bool,
    multitrack: bool,
}

#[tauri::command]
fn rec_info(app: AppHandle) -> Result<RecInfo, String> {
    let st = state(&app);
    let g = st.video.lock();
    let v = g.as_ref().ok_or("nenhuma gravação preparada")?;
    let s = st.settings.lock();
    // No macOS a região vem em pontos e o vídeo fica em píxeis (como no Windows).
    let k = if cfg!(target_os = "macos") { v.session.frozen.scale } else { 1.0 };
    Ok(RecInfo {
        width: (v.region.w as f64 * k) as u32 & !1,
        height: (v.region.h as f64 * k) as u32 & !1,
        mic: s.video_mic,
        system: s.video_system,
        hotkey: v.session.preset.hotkey.clone(),
        platform_ok: cfg!(any(windows, target_os = "macos")),
        highlight: s.video_highlight,
        clicks: s.video_clicks,
        denoise: s.video_denoise,
        multitrack: s.video_multitrack,
    })
}

#[tauri::command]
fn rec_start(app: AppHandle, mic: bool, system: bool, highlight: bool, clicks: bool, denoise: bool, multitrack: Option<bool>) -> Result<(), String> {
    let multitrack = multitrack.unwrap_or(false);
    let st = state(&app);
    st.policy.video().map_err(|e| loc(&app, &e))?;
    {
        let mut s = st.settings.lock();
        s.video_mic = mic;
        s.video_system = system;
        s.video_highlight = highlight;
        s.video_clicks = clicks;
        s.video_denoise = denoise;
        s.video_multitrack = multitrack;
        let _ = st.store.save_settings(&s);
    }
    let mut g = st.video.lock();
    let v = g.as_mut().ok_or("nenhuma gravação preparada")?;
    if v.rec.is_some() {
        return Ok(());
    }
    let dir = st.settings.lock().library_dir.clone();
    let path = new_library_path(&dir).with_extension("mp4");
    let tracks = multitrack.then(|| multitrack::tracks_dir(&path));
    let opts = recorder::Options { mic, system, cursor: v.session.preset.capture_cursor, highlight, clicks, denoise, tracks: tracks.clone() };
    v.rec = Some(recorder::Recording::start(v.point, v.region.clone(), opts, path).map_err(|e| loc(&app, &e))?);
    v.tracks = tracks;
    // Multipista: a janela da câmara sai da captura (a câmara grava a sua própria pista).
    if v.tracks.is_some() {
        if let Some(w) = app.get_webview_window("rec-cam") {
            let _ = w.set_content_protected(true);
            let _ = app.emit_to("rec-cam", "cam:record", true);
        }
    }
    Ok(())
}

/// Fotograma da gravação em curso (VID-06): vai para a biblioteca sem interromper a gravação.
#[tauri::command]
async fn rec_snapshot(app: AppHandle) -> Result<String, String> {
    let (rec_snap, source) = {
        let st = state(&app);
        let g = st.video.lock();
        let v = g.as_ref().ok_or("nenhuma gravação em curso")?;
        let r = v.rec.as_ref().ok_or("a gravação ainda não começou")?;
        // A thread de gravação responde no fotograma seguinte (≤ 33 ms); não usa este cadeado.
        (r.snapshot(), v.session.source.clone())
    };
    let (w, h, px) = rec_snap?;
    let doc = Document::from_capture(&Rgba { width: w, height: h, data: &px }, 1.0, None, Source { app: format!("{} · {}", source.app, i18n::tr(&lang(&app), "fotograma", "frame")), ..source }, APP_VERSION)?;
    let path = new_library_path(&state(&app).settings.lock().library_dir);
    queue_write(&app, WriteJob::Save { path: path.clone(), doc: Box::new(doc) });
    Ok(path.to_string_lossy().to_string())
}

/// Desenho no ecrã durante a gravação (VID-05): uma janela transparente sobre a região, que entra na
/// gravação. Fora do modo de desenho deixa passar os cliques para as aplicações por baixo.
#[tauri::command]
fn rec_draw(app: AppHandle, on: bool) -> Result<(), String> {
    let st = state(&app);
    let region = st.video.lock().as_ref().map(|v| v.region.clone()).ok_or("nenhuma gravação preparada")?;
    let win = match app.get_webview_window("rec-draw") {
        Some(w) => w,
        None => {
            let div = if cfg!(target_os = "macos") { 1.0 } else { app.get_webview_window("studio").and_then(|s| s.scale_factor().ok()).unwrap_or(1.0) };
            WebviewWindowBuilder::new(&app, "rec-draw", WebviewUrl::App("draw.html".into()))
                .title("Recorte — desenho")
                .inner_size(region.w as f64 / div, region.h as f64 / div)
                .position(region.screen_x as f64 / div, region.screen_y as f64 / div)
                .decorations(false)
                .transparent(true)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .shadow(false)
                .build()
                .map_err(|e| e.to_string())?
        }
    };
    win.set_ignore_cursor_events(!on).map_err(|e| e.to_string())?;
    let _ = app.emit_to("rec-draw", "draw:mode", on);
    if on {
        let _ = win.set_focus();
    }
    Ok(())
}

/// Webcam em picture-in-picture (VID-03). `action`: show, hide, full (alternar ecrã ↔ câmara),
/// small, medium, large. A janela da câmara entra na gravação; a câmara só liga com ela aberta.
#[tauri::command]
fn rec_cam(app: AppHandle, action: String) -> Result<bool, String> {
    let st = state(&app);
    let mut g = st.video.lock();
    let v = g.as_mut().ok_or("nenhuma gravação preparada")?;
    if action == "hide" {
        if let Some(w) = app.get_webview_window("rec-cam") {
            if v.cam_track.as_ref().map(|c| !c.ended).unwrap_or(false) {
                // A pista da câmara precisa do último bloco antes de a janela fechar.
                let _ = app.emit_to("rec-cam", "cam:record", false);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1500));
                    let _ = w.close();
                });
            } else {
                let _ = w.close();
            }
        }
        return Ok(false);
    }
    match action.as_str() {
        "full" => v.cam_full = !v.cam_full,
        "small" => v.cam_side = 160.0,
        "medium" => v.cam_side = 220.0,
        "large" => v.cam_side = 320.0,
        _ => {}
    }
    let div = if cfg!(target_os = "macos") { 1.0 } else { app.get_webview_window("studio").and_then(|s| s.scale_factor().ok()).unwrap_or(1.0) };
    let r = &v.region;
    let (rx, ry, rw, rh) = (r.screen_x as f64 / div, r.screen_y as f64 / div, r.w as f64 / div, r.h as f64 / div);
    let (x, y, w, h) = if v.cam_full {
        (rx, ry, rw, rh)
    } else {
        let side = v.cam_side.min(rw * 0.6).min(rh * 0.6).max(80.0);
        let cw = side * 4.0 / 3.0;
        (rx + rw - cw - 16.0, ry + rh - side - 16.0, cw, side)
    };
    match app.get_webview_window("rec-cam") {
        Some(w0) => {
            let _ = w0.set_position(tauri::LogicalPosition::new(x, y));
            let _ = w0.set_size(tauri::LogicalSize::new(w, h));
        }
        None => {
            WebviewWindowBuilder::new(&app, "rec-cam", WebviewUrl::App("cam.html".into()))
                .title("Recorte — câmara")
                .inner_size(w, h)
                .position(x, y)
                .decorations(false)
                .transparent(true)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .shadow(false)
                .focused(false)
                .content_protected(v.tracks.is_some())
                .build()
                .map_err(|e| e.to_string())?;
            // Aberta a meio de uma gravação multipista: começa logo a pista (a página pede-o ao carregar).
        }
    }
    let _ = app.emit_to("rec-cam", "cam:full", v.cam_full);
    Ok(v.cam_full)
}

#[tauri::command]
fn rec_pause(app: AppHandle, paused: bool) {
    if let Some(r) = state(&app).video.lock().as_ref().and_then(|v| v.rec.as_ref()) {
        r.set_paused(paused);
        let _ = app.emit_to("rec-cam", "cam:pause", paused);
    }
}

/// A janela da câmara pergunta se deve gravar a sua pista (multipista com a gravação a decorrer).
#[tauri::command]
fn rec_cam_should_record(app: AppHandle) -> bool {
    state(&app).video.lock().as_ref().map(|v| v.tracks.is_some() && v.rec.is_some()).unwrap_or(false)
}

/// Começa a pista da câmara (`ext`: mp4 ou webm). Guarda o instante e a posição da janela na região.
/// Devolve `false` se já houver uma pista: só o primeiro troço da câmara é guardado (reabrir a câmara
/// a meio não apaga o que já foi gravado).
#[tauri::command]
fn rec_cam_begin(app: AppHandle, ext: String, shape: Option<String>, border: Option<CamBorder>) -> Result<bool, String> {
    let st = state(&app);
    let mut g = st.video.lock();
    let v = g.as_mut().ok_or("nenhuma gravação preparada")?;
    let (Some(dir), Some(rec)) = (&v.tracks, &v.rec) else { return Err("a gravação não é multipista".into()) };
    if v.cam_track.is_some() {
        return Ok(false);
    }
    let ext = if ext == "webm" { "webm" } else { "mp4" };
    let file = dir.join(format!("camara.{ext}"));
    std::fs::write(&file, b"").map_err(|e| e.to_string())?;
    let mut rect = [0.74f32, 0.70, 0.24];
    if let Some(w) = app.get_webview_window("rec-cam") {
        if let (Ok(p), Ok(sz)) = (w.outer_position(), w.outer_size()) {
            let r = &v.region;
            let (rw, rh) = (r.w.max(1) as f32, r.h.max(1) as f32);
            rect = [((p.x - r.screen_x) as f32 / rw).clamp(0.0, 1.0), ((p.y - r.screen_y) as f32 / rh).clamp(0.0, 1.0), (sz.width as f32 / rw).clamp(0.08, 1.0)];
        }
    }
    let shape = if shape.as_deref() == Some("circle") { "circle" } else { "rect" }.to_string();
    let border = border.map(|b| (b.color.to_uppercase(), b.width)).unwrap_or(("#FFFFFF".into(), 3.0));
    v.cam_track = Some(CamTrack { file, start_ms: rec.status().elapsed_ms as i64, rect, shape, border, ended: false });
    Ok(true)
}

/// Bloco da pista da câmara (corpo binário), acrescentado ao ficheiro.
#[tauri::command]
fn rec_cam_chunk(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let InvokeBody::Raw(bytes) = request.body() else { return Err("corpo binário esperado".into()) };
    let file = state(&app).video.lock().as_ref().and_then(|v| v.cam_track.as_ref()).map(|c| c.file.clone()).ok_or("sem pista da câmara")?;
    use std::io::Write as _;
    std::fs::OpenOptions::new().append(true).open(&file).and_then(|mut f| f.write_all(bytes)).map_err(|e| e.to_string())
}

#[tauri::command]
fn rec_cam_end(app: AppHandle) {
    if let Some(c) = state(&app).video.lock().as_mut().and_then(|v| v.cam_track.as_mut()) {
        c.ended = true;
    }
}

#[tauri::command]
fn rec_status(app: AppHandle) -> Option<recorder::Status> {
    state(&app).video.lock().as_ref().and_then(|v| v.rec.as_ref()).map(|r| r.status())
}

/// Parar (guardar) ou cancelar. Sem gravação em curso, cancela a preparação.
#[tauri::command]
async fn rec_stop(app: AppHandle, cancel: bool) -> Result<(), String> {
    // Multipista com câmara: pedir o último bloco da câmara antes de fechar a janela (até 3 s).
    let cam_running = state(&app).video.lock().as_ref().and_then(|v| v.cam_track.as_ref()).map(|c| !c.ended).unwrap_or(false);
    if cam_running {
        let _ = app.emit_to("rec-cam", "cam:record", false);
        for _ in 0..30 {
            if state(&app).video.lock().as_ref().and_then(|v| v.cam_track.as_ref()).map(|c| c.ended).unwrap_or(true) {
                break;
            }
            tokio_sleep(100).await;
        }
    }
    let v = state(&app).video.lock().take();
    close_rec_windows(&app);
    let st = state(&app);
    let Some(v) = v else { return Ok(()) };
    let outcome = match v.rec {
        Some(r) => tauri::async_runtime::spawn_blocking(move || r.finish(cancel)).await.map_err(|e| e.to_string())?,
        None => Ok(None),
    };
    st.busy.store(false, Ordering::SeqCst);
    let o = match outcome {
        Ok(Some(o)) => o,
        Ok(None) => {
            let _ = app.emit("capture:cancelled", Value::Null);
            return Ok(());
        }
        Err(e) => {
            let _ = app.emit("capture:error", loc(&app, &e));
            return Err(e);
        }
    };
    // Multipista (VID-11): juntar a pista da câmara ao projeto e compor o vídeo final das pistas.
    if let Some(dir) = &o.tracks {
        if let Ok((mut project, _)) = multitrack::load(dir) {
            if let Some(c) = &v.cam_track {
                if std::fs::metadata(&c.file).map(|m| m.len() > 0).unwrap_or(false) {
                    project.camera = Some(multitrack::Camera { file: c.file.file_name().unwrap_or_default().to_string_lossy().to_string(), start_ms: c.start_ms });
                    project.edit.camera = c.rect;
                    project.edit.camera_shape = c.shape.clone();
                    (project.edit.camera_border_color, project.edit.camera_border_width) = c.border.clone();
                    project.edit = project.edit.clone().clamped();
                }
            }
            let _ = multitrack::save_project(dir, &project);
            let _ = app.emit_to("studio", "video:composing", json!({ "progress": 0.0 }));
            let (d2, p2, e2, app2) = (dir.clone(), o.path.clone(), project.edit.clone(), app.clone());
            let r = tauri::async_runtime::spawn_blocking(move || {
                multitrack::render(&d2, &e2, &p2, |p| {
                    let _ = app2.emit_to("studio", "video:composing", json!({ "progress": p }));
                })
            })
            .await
            .map_err(|e| e.to_string())?;
            if let Err(e) = r {
                let _ = app.emit("capture:error", loc(&app, &e));
                return Err(e);
            }
        }
    }
    let thumb = document::thumbnail_png(&Rgba { width: o.width, height: o.height, data: &o.first }, 320).ok();
    let id = {
        let mut g = st.library.lock();
        let lib = g.as_mut().ok_or("biblioteca indisponível")?;
        lib.index_video(&o.path, thumb, o.width, o.height, o.duration_ms as i64, &v.session.source.app)?;
        library::item_id(&o.path)
    };
    let _ = app.emit("library:changed", o.path.clone());
    auto_output(&app, &v.session.preset, &v.session.source.app, OutData::Video(o.path.clone()));
    let payload = json!({ "id": id, "frames": o.frames, "durationMs": o.duration_ms, "hasAudio": o.has_audio });
    if v.session.preset.open_in_studio {
        let _ = app.emit_to("studio", "studio:video", payload);
        if let Some(w) = app.get_webview_window("studio") {
            let _ = w.show();
            let _ = w.set_focus();
        }
    } else {
        let _ = app.emit("capture:done", payload);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Edição de vídeo (VID-08)
// ---------------------------------------------------------------------------------------------

fn video_path(app: &AppHandle, id: &str) -> Result<PathBuf, String> {
    let p = state(app).library.lock().as_ref().and_then(|l| l.path_of(id)).ok_or("item desconhecido")?;
    if p.extension().map(|e| e.eq_ignore_ascii_case("mp4")).unwrap_or(false) { Ok(p) } else { Err("o item não é um vídeo".into()) }
}

/// Grava um vídeo produzido pela edição ao lado do original e indexa-o; devolve o id.
fn index_new_video(app: &AppHandle, path: &Path, w: u32, h: u32, dur: i64, app_name: &str) -> Result<String, String> {
    let thumb = videoedit::frame_at(path, 0).ok().and_then(|(fw, fh, f)| document::thumbnail_png(&Rgba { width: fw, height: fh, data: &f }, 320).ok());
    let st = state(app);
    let mut g = st.library.lock();
    let lib = g.as_mut().ok_or("biblioteca indisponível")?;
    lib.index_video(path, thumb, w, h, dur / 10_000, app_name)?;
    let _ = app.emit("library:changed", path.to_path_buf());
    Ok(library::item_id(path))
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut n = 1;
    loop {
        let p = dir.join(format!("{stem}-{suffix}{}.mp4", if n == 1 { String::new() } else { format!("-{n}") }));
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// Manter só os intervalos indicados (em ms): cortar ou remover segmentos. Cria um vídeo novo.
#[tauri::command]
async fn video_keep(app: AppHandle, id: String, ranges: Vec<(i64, i64)>) -> Result<String, String> {
    let src = video_path(&app, &id)?;
    let dst = sibling(&src, "editado");
    let keep: Vec<(i64, i64)> = ranges.iter().map(|&(a, b)| (a * 10_000, b * 10_000)).collect();
    let (s2, d2) = (src.clone(), dst.clone());
    let (w, h, dur) = tauri::async_runtime::spawn_blocking(move || videoedit::keep_ranges(&s2, &d2, &keep)).await.map_err(|e| e.to_string())??;
    index_new_video(&app, &dst, w, h, dur, "Edição de vídeo")
}

/// Cópia sem som (P21), ao lado do original e na biblioteca.
#[tauri::command]
async fn video_silent(app: AppHandle, id: String) -> Result<String, String> {
    let src = video_path(&app, &id)?;
    let dst = sibling(&src, &i18n::tr(&lang(&app), "sem som", "silent"));
    let (s2, d2) = (src.clone(), dst.clone());
    let (w, h, dur) = tauri::async_runtime::spawn_blocking(move || videoedit::silent_copy(&s2, &d2)).await.map_err(|e| e.to_string())??;
    index_new_video(&app, &dst, w, h, dur, "Edição de vídeo")
}

/// Juntar vídeos pela ordem dada (VID-08).
#[tauri::command]
async fn video_join(app: AppHandle, ids: Vec<String>) -> Result<String, String> {
    if ids.len() < 2 {
        return Err("escolha pelo menos dois vídeos".into());
    }
    let paths = ids.iter().map(|i| video_path(&app, i)).collect::<Result<Vec<_>, _>>()?;
    let dst = sibling(&paths[0], "junção");
    let d2 = dst.clone();
    let (w, h, dur) = tauri::async_runtime::spawn_blocking(move || {
        let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        videoedit::join(&refs, &d2)
    })
    .await
    .map_err(|e| e.to_string())??;
    index_new_video(&app, &dst, w, h, dur, "Edição de vídeo")
}

/// Narração do vídeo de imagens (VID-09): "start" liga o microfone, "stop" guarda o que foi gravado
/// e devolve a duração em segundos, "discard" apaga a narração. Só grava entre start e stop.
#[tauri::command]
fn slides_narration(app: AppHandle, action: String) -> Result<f64, String> {
    let st = state(&app);
    match action.as_str() {
        "start" => {
            let mut g = st.narration.lock();
            if g.is_some() {
                return Err("a narração já está a ser gravada".into());
            }
            *st.narration_pcm.lock() = None;
            *g = Some((wasapi::start(wasapi::Kind::Mic)?, Instant::now()));
            Ok(0.0)
        }
        "stop" => {
            let Some((src, _)) = st.narration.lock().take() else { return Err("a narração não está a ser gravada".into()) };
            let n = src.buffer.lock().unwrap().len() / 2;
            let pcm = wasapi::mix(&[src.take(n, n)]);
            drop(src);
            let secs = (pcm.len() / 2) as f64 / mf::AUDIO_RATE as f64;
            *st.narration_pcm.lock() = Some(pcm);
            Ok(secs)
        }
        _ => {
            st.narration.lock().take();
            *st.narration_pcm.lock() = None;
            Ok(0.0)
        }
    }
}

/// Cria um vídeo a partir de imagens (VID-09) e indexa-o na biblioteca; devolve o id.
/// Corpo: PNGs com o tamanho em 4 bytes (big-endian) antes de cada um. Cabeçalhos: x-durations
/// (milissegundos por imagem, separados por vírgulas), x-transition (cut|fade|push), x-trans-ms,
/// x-narration ("1" = usar a última narração gravada).
#[tauri::command]
async fn slides_make(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(body) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let pngs = unpack_pngs(body)?;
    let durs: Vec<u32> = header("x-durations").unwrap_or_default().split(',').filter_map(|d| d.trim().parse::<u32>().ok()).map(|d| d.clamp(100, 600_000)).collect();
    if durs.len() != pngs.len() {
        return Err("durações em falta".into());
    }
    let trans = slides::Transition::parse(&header("x-transition").unwrap_or_default());
    let trans_ms = header("x-trans-ms").and_then(|v| v.parse::<u32>().ok()).unwrap_or(500).min(5_000);
    let narration = if header("x-narration").as_deref() == Some("1") { state(&app).narration_pcm.lock().clone() } else { None };
    let dir = state(&app).settings.lock().library_dir.clone();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dst = new_library_path(&dir).with_extension("mp4");
    let d2 = dst.clone();
    let (w, h, dur) = tauri::async_runtime::spawn_blocking(move || -> Result<(u32, u32, i64), String> {
        let imgs = pngs.iter().map(|p| image::load_from_memory(p).map(|i| i.to_rgba8()).map_err(|e| format!("imagem inválida: {e}"))).collect::<Result<Vec<_>, _>>()?;
        slides::encode(&imgs, &durs, trans, trans_ms, narration.as_deref(), &d2)
    })
    .await
    .map_err(|e| e.to_string())?
    .inspect_err(|_| {
        let _ = std::fs::remove_file(&dst);
    })?;
    index_new_video(&app, &dst, w, h, dur, &i18n::tr(&lang(&app), "Vídeo de imagens", "Video from images"))
}

/// PNGs seguidos, cada um precedido do tamanho em 4 bytes (big-endian).
fn unpack_pngs(body: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= body.len() {
        let n = u32::from_be_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]) as usize;
        i += 4;
        if i + n > body.len() {
            return Err("imagens mal formadas".into());
        }
        out.push(body[i..i + n].to_vec());
        i += n;
    }
    if out.is_empty() {
        return Err("sem imagens".into());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Pistas (VID-11): informação, pré-visualização e novo vídeo com outra edição
// ---------------------------------------------------------------------------------------------

/// Projeto multipista de um vídeo da biblioteca (`None` se não tiver pistas).
#[tauri::command]
fn mt_info(app: AppHandle, id: String) -> Result<Option<multitrack::Project>, String> {
    let dir = multitrack::tracks_dir(&video_path(&app, &id)?);
    Ok(multitrack::load(&dir).ok().map(|(p, _)| p))
}

/// Um fotograma composto com a edição dada (PNG), para pré-visualizar no painel.
#[tauri::command]
async fn mt_preview(app: AppHandle, id: String, edit: multitrack::Edit, ms: i64) -> Result<tauri::ipc::Response, String> {
    let dir = multitrack::tracks_dir(&video_path(&app, &id)?);
    let png = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let img = multitrack::preview(&dir, &edit, ms)?;
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(png))
}

/// Compõe um vídeo novo das pistas com a edição dada (guardada como a última usada); devolve o id.
#[tauri::command]
async fn mt_render(app: AppHandle, id: String, edit: multitrack::Edit) -> Result<String, String> {
    let src = video_path(&app, &id)?;
    let dir = multitrack::tracks_dir(&src);
    let (mut project, _) = multitrack::load(&dir).map_err(|e| loc(&app, &e))?;
    project.edit = edit.clone().clamped();
    multitrack::save_project(&dir, &project)?;
    let dst = sibling(&src, "pistas");
    let (d2, dst2, app2) = (dir.clone(), dst.clone(), app.clone());
    let (w, h, dur) = tauri::async_runtime::spawn_blocking(move || {
        multitrack::render(&d2, &project.edit, &dst2, |p| {
            let _ = app2.emit_to("studio", "video:composing", json!({ "progress": p }));
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    index_new_video(&app, &dst, w, h, dur, &i18n::tr(&lang(&app), "Edição das pistas", "Track edit"))
}

/// Fotograma do instante indicado → captura nova (imagem editável).
#[tauri::command]
async fn video_frame(app: AppHandle, id: String, ms: i64) -> Result<String, String> {
    let src = video_path(&app, &id)?;
    let (w, h, f) = tauri::async_runtime::spawn_blocking(move || videoedit::frame_at(&src, ms * 10_000)).await.map_err(|e| e.to_string())??;
    let doc = Document::from_capture(&Rgba { width: w, height: h, data: &f }, 1.0, None, Source { app: "Fotograma de vídeo".into(), ..Default::default() }, APP_VERSION)?;
    Ok(open_new_document(&app, doc).to_string_lossy().to_string())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct GifRequest {
    id: String,
    start_ms: i64,
    end_ms: i64,
    fps: u32,
    width: u32,
    speed: i32,
}

/// Exportar GIF (VID-08): pede o destino e devolve o caminho.
#[tauri::command]
async fn video_gif(app: AppHandle, req: GifRequest) -> Result<Option<String>, String> {
    let src = video_path(&app, &req.id)?;
    let name = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let Some(dst) = app.dialog().file().add_filter("GIF", &["gif"]).set_file_name(format!("{name}.gif")).blocking_save_file() else { return Ok(None) };
    let dst = dst.into_path().map_err(|e| e.to_string())?;
    let o = videoedit::GifOptions { start: req.start_ms * 10_000, end: req.end_ms * 10_000, fps: req.fps, width: req.width, speed: req.speed };
    let d2 = dst.clone();
    tauri::async_runtime::spawn_blocking(move || videoedit::gif(&src, &d2, &o)).await.map_err(|e| e.to_string())??;
    Ok(Some(dst.to_string_lossy().to_string()))
}

/// Guardar uma cópia do MP4 noutro sítio.
#[tauri::command]
async fn video_export(app: AppHandle, id: String) -> Result<Option<String>, String> {
    let src = video_path(&app, &id)?;
    let name = src.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let Some(dst) = app.dialog().file().add_filter("Vídeo MP4", &["mp4"]).set_file_name(name).blocking_save_file() else { return Ok(None) };
    let dst = dst.into_path().map_err(|e| e.to_string())?;
    std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
    Ok(Some(dst.to_string_lossy().to_string()))
}

/// Região de gravação de uma janela de ensaio: nas unidades do xcap (píxeis físicos no Windows, pontos no
/// macOS), com a origem em píxeis físicos, como `video_region`; e um ponto do monitor (unidades do xcap).
fn test_region(win: &tauri::WebviewWindow, pos: tauri::PhysicalPosition<i32>, size: tauri::PhysicalSize<u32>) -> Result<(recorder::Region, (i32, i32)), String> {
    let k = if cfg!(target_os = "macos") { win.scale_factor().unwrap_or(1.0) } else { 1.0 };
    let u = |v: i32| (v as f64 / k).round() as i32;
    let point = (u(pos.x) + 10, u(pos.y) + 10);
    let m = xcap::Monitor::from_point(point.0, point.1).map_err(|e| e.to_string())?;
    let (mx, my) = (m.x().unwrap_or(0), m.y().unwrap_or(0));
    let region = recorder::Region {
        x: (u(pos.x) - mx).max(0) as u32,
        y: (u(pos.y) - my).max(0) as u32,
        w: u(size.width as i32) as u32,
        h: u(size.height as i32) as u32,
        screen_x: pos.x,
        screen_y: pos.y,
    };
    Ok((region, point))
}

/// Autoteste do vídeo: grava 2 s de uma janela da app com animação e verifica o MP4,
/// o corte e o GIF. Sem áudio: os runners de CI não têm dispositivos de som.
fn selftest_video(app: &AppHandle) -> Value {
    if !cfg!(any(windows, target_os = "macos")) {
        return json!({ "skipped": "gravação de vídeo ainda não disponível neste sistema" });
    }
    let run = || -> Result<Value, String> {
        let win = WebviewWindowBuilder::new(app, "video-test", WebviewUrl::App("scrolltest.html?anim=1".into()))
            .title("Recorte — ensaio de vídeo")
            .inner_size(480.0, 320.0)
            .position(60.0, 60.0)
            .always_on_top(true)
            .build()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(2000));
        let (pos, size) = (win.inner_position().map_err(|e| e.to_string())?, win.inner_size().map_err(|e| e.to_string())?);
        let (region, point) = test_region(&win, pos, size)?;
        // Desenho por cima (VID-05): a camada de desenho real, com um retângulo vermelho cheio.
        let scale = win.scale_factor().unwrap_or(1.0);
        let draw = WebviewWindowBuilder::new(app, "draw-test", WebviewUrl::App("draw.html".into()))
            .title("Recorte — ensaio de desenho")
            .inner_size(size.width as f64 / scale, size.height as f64 / scale)
            .position(pos.x as f64 / scale, pos.y as f64 / scale)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .shadow(false)
            .build()
            .map_err(|e| e.to_string())?;
        let _ = draw.set_ignore_cursor_events(true);
        std::thread::sleep(Duration::from_millis(1200));
        let _ = draw.eval("window.__drawShapes([{ type: 'rect', a: { x: 20, y: 20 }, b: { x: 140, y: 100 }, fill: true, color: '#E5484D' }])");
        std::thread::sleep(Duration::from_millis(300));
        let dir = state(app).data_dir.join("video-autoteste");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("gravacao.mp4");
        let t = Instant::now();
        let rec = recorder::Recording::start(point, region, recorder::Options { mic: false, system: false, cursor: true, highlight: true, clicks: true, denoise: false, tracks: None }, path.clone())?;
        std::thread::sleep(Duration::from_millis(1000));
        // Fotograma a meio da gravação (VID-06).
        let snap = rec.snapshot().map(|(sw, sh, px)| sw * sh * 4 == px.len() as u32 && sw == size.width & !1);
        // O desenho entra na gravação: o centro do retângulo (80, 60 px CSS) está vermelho no fotograma.
        let drawn = rec.snapshot().map(|(sw, _, px)| {
            let (dx, dy) = ((80.0 * scale) as u32, (60.0 * scale) as u32);
            let i = ((dy * sw + dx) * 4) as usize;
            px[i] > 180 && px[i + 1] < 120 && px[i + 2] < 120
        });
        rec.set_paused(true);
        std::thread::sleep(Duration::from_millis(1000));
        rec.set_paused(false);
        std::thread::sleep(Duration::from_millis(1000));
        let o = rec.finish(false)?.ok_or("cancelada")?;
        let _ = draw.close();
        let _ = win.close();
        let dec = mf::Decoder::open(&path, false)?;
        let (dur, w, h) = (dec.duration, dec.width, dec.height);
        drop(dec);
        let cut = dir.join("corte.mp4");
        let (_, _, cut_dur) = videoedit::keep_ranges(&path, &cut, &[(5_000_000, 15_000_000)])?;
        let gif = dir.join("a.gif");
        let gif_frames = videoedit::gif(&path, &gif, &videoedit::GifOptions { start: 0, end: 10_000_000, fps: 10, width: 240, speed: 10 })?;
        let _ = std::fs::remove_dir_all(&dir);
        // 2 s gravados (a pausa de 1 s não conta: com ela seriam ≥ 3 s), dimensões pares, vários fotogramas.
        let pass = (dur - 20_000_000).abs() < 4_500_000 && w % 2 == 0 && h % 2 == 0 && o.frames >= 10
            && (cut_dur - 10_000_000).abs() < 1_000_000 && gif_frames >= 5 && snap == Ok(true) && drawn == Ok(true);
        Ok(json!({
            "duration_ms": dur / 10_000, "size": [w, h], "frames": o.frames, "cut_ms": cut_dur / 10_000, "snapshot": snap, "drawing_recorded": drawn,
            "gif_frames": gif_frames, "ms": capture::ms(t), "pass": pass,
        }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

/// Autoteste de abrir um ficheiro de fora, mudar o nome e duplicar (P18), na biblioteca temporária do
/// autoteste: uma imagem PNG fictícia vira documento com o nome dela, que depois muda de nome e se duplica.
fn selftest_library_files(app: &AppHandle) -> Value {
    let run = || -> Result<Value, String> {
        let dir = state(app).data_dir.join("ficheiros-autoteste");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let png = dir.join("ensaio externo.png");
        image::RgbaImage::from_pixel(40, 30, image::Rgba([30, 120, 200, 255])).save(&png).map_err(|e| e.to_string())?;
        open_external(app, &png)?;
        flush_writer(app);
        let opened = state(app).open_doc.lock().as_ref().map(|o| o.path.clone()).ok_or("nada aberto")?;
        let named = opened.file_stem().map(|s| s.to_string_lossy() == "ensaio externo").unwrap_or(false);
        let st = state(app);
        let id = {
            let mut g = st.library.lock();
            let lib = g.as_mut().ok_or("biblioteca indisponível")?;
            lib.index_file(&opened)?;
            library::item_id(&opened)
        };
        let new_id = library_rename(app.clone(), id, "ensaio renomeado".into())?;
        let renamed = state(app).library.lock().as_ref().and_then(|l| l.path_of(&new_id)).ok_or("sem o renomeado")?;
        let dup_id = library_duplicate(app.clone(), new_id.clone())?;
        let dup = state(app).library.lock().as_ref().and_then(|l| l.path_of(&dup_id)).ok_or("sem a cópia")?;
        let open_follows = state(app).open_doc.lock().as_ref().map(|o| o.path == renamed).unwrap_or(false);
        let pass = named && renamed.is_file() && !opened.exists() && dup.is_file() && open_follows
            && dup.file_stem().map(|s| s.to_string_lossy().starts_with("ensaio renomeado (")).unwrap_or(false);
        for p in [&renamed, &dup] {
            let _ = std::fs::remove_file(p);
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(json!({ "named": named, "renamed": renamed.file_name().map(|n| n.to_string_lossy().to_string()), "duplicate": dup.file_name().map(|n| n.to_string_lossy().to_string()), "open_follows": open_follows, "pass": pass }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

/// Autoteste do destino automático (P11): uma imagem sintética gravada em JPG numa pasta temporária,
/// duas vezes com o mesmo nome (a segunda fica «(2)»).
fn selftest_auto_output(app: &AppHandle) -> Value {
    let run = || -> Result<Value, String> {
        let dir = state(app).data_dir.join("destino-autoteste");
        let _ = std::fs::remove_dir_all(&dir);
        let px: Vec<u8> = (0..32 * 24).flat_map(|i| [(i % 256) as u8, 120, 200, 255]).collect();
        let png = document::encode_png(&Rgba { width: 32, height: 24, data: &px })?;
        let preset = Preset { save_dir: dir.to_string_lossy().into(), save_name: "ensaio {app}".into(), save_format: "jpg".into(), ..presets::default_presets()[0].clone() };
        auto_output(app, &preset, "Recorte", OutData::Png(png.clone()));
        std::thread::sleep(Duration::from_millis(700));
        auto_output(app, &preset, "Recorte", OutData::Png(png));
        std::thread::sleep(Duration::from_millis(700));
        let mut names: Vec<String> = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        names.sort();
        let jpg = std::fs::read(dir.join("ensaio Recorte.jpg")).map(|b| b.starts_with(&[0xFF, 0xD8])).unwrap_or(false);
        let _ = std::fs::remove_dir_all(&dir);
        let pass = names == ["ensaio Recorte (2).jpg", "ensaio Recorte.jpg"] && jpg;
        Ok(json!({ "files": names, "jpeg": jpg, "pass": pass }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

/// Autoteste de sair a meio (P6): uma gravação em curso da janela de ensaio é parada e guardada pelo
/// mesmo caminho que o «Sair» (`finish_captures`); o MP4 abre, tem duração e entra na biblioteca.
fn selftest_quit(app: &AppHandle) -> Value {
    if !cfg!(any(windows, target_os = "macos")) {
        return json!({ "skipped": "gravação de vídeo ainda não disponível neste sistema" });
    }
    let run = || -> Result<Value, String> {
        let win = WebviewWindowBuilder::new(app, "quit-test", WebviewUrl::App("scrolltest.html?anim=1".into()))
            .title("Recorte — ensaio de saída")
            .inner_size(480.0, 320.0)
            .position(100.0, 100.0)
            .always_on_top(true)
            .build()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(2000));
        let (pos, size) = (win.inner_position().map_err(|e| e.to_string())?, win.inner_size().map_err(|e| e.to_string())?);
        let (region, point) = test_region(&win, pos, size)?;
        let dir = state(app).data_dir.join("sair-autoteste");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("gravacao.mp4");
        let preset = presets::default_presets().into_iter().find(|p| p.mode == Mode::Video).ok_or("sem preset de vídeo")?;
        let preset = Preset { open_in_studio: false, ..preset };
        let frame = capture::Frame { width: 2, height: 2, rgba: std::sync::Arc::new(vec![0; 16]) };
        let frozen = Frozen { frame, windows: Vec::new(), mon_x: 0, mon_y: 0, mon_w: 2, mon_h: 2, scale: 1.0, capture_ms: 0.0, windows_ms: 0.0 };
        let session = Session { frozen, preset, cursor: None, source: Source::default(), started: Instant::now(), url_rx: None };
        let opts = recorder::Options { mic: false, system: false, cursor: true, highlight: false, clicks: false, denoise: false, tracks: None };
        let rec = recorder::Recording::start(point, region.clone(), opts, path.clone())?;
        *state(app).video.lock() = Some(VideoState { session, region, point, rec: Some(rec), cam_side: 220.0, cam_full: false, tracks: None, cam_track: None });
        std::thread::sleep(Duration::from_millis(1500));
        let t = Instant::now();
        finish_captures(app);
        let ms = capture::ms(t);
        let _ = win.close();
        let dur = mf::Decoder::open(&path, false).map(|d| d.duration / 10_000).unwrap_or(0);
        let id = library::item_id(&path);
        let indexed = state(app).library.lock().as_mut().map(|l| {
            let had = l.path_of(&id).is_some();
            let _ = l.remove(&id);
            had
        });
        let _ = std::fs::remove_dir_all(&dir);
        let cleared = state(app).video.lock().is_none();
        let pass = cleared && dur > 1000 && indexed == Some(true);
        Ok(json!({ "duration_ms": dur, "indexed": indexed, "cleared": cleared, "ms": ms, "pass": pass }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

/// Autoteste multipista (VID-11): grava a janela de ensaio da própria app com pistas (sem microfone,
/// sistema nem câmara reais), junta uma pista de câmara sintética e compõe o vídeo final. Verifica os
/// ficheiros das pistas, a duração composta (30 fps fixos) e a câmara no sítio pedido.
fn selftest_multitrack(app: &AppHandle) -> Value {
    if !cfg!(any(windows, target_os = "macos")) {
        return json!({ "skipped": "gravação de vídeo ainda não disponível neste sistema" });
    }
    let run = || -> Result<Value, String> {
        let win = WebviewWindowBuilder::new(app, "mt-test", WebviewUrl::App("scrolltest.html?anim=1".into()))
            .title("Recorte — ensaio multipista")
            .inner_size(480.0, 320.0)
            .position(80.0, 80.0)
            .always_on_top(true)
            .build()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(2000));
        let (pos, size) = (win.inner_position().map_err(|e| e.to_string())?, win.inner_size().map_err(|e| e.to_string())?);
        let (region, point) = test_region(&win, pos, size)?;
        let root = state(app).data_dir.join("multipista-autoteste");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let path = root.join("gravacao.mp4");
        let dir = multitrack::tracks_dir(&path);
        let t = Instant::now();
        let opts = recorder::Options { mic: false, system: false, cursor: true, highlight: false, clicks: true, denoise: false, tracks: Some(dir.clone()) };
        let rec = recorder::Recording::start(point, region, opts, path.clone())?;
        std::thread::sleep(Duration::from_millis(2000));
        let o = rec.finish(false)?.ok_or("cancelada")?;
        let _ = win.close();
        let files = ["ecra.mp4", "cursor.json", "projeto.json"].iter().all(|f| dir.join(f).is_file());
        let (mut project, track) = multitrack::load(&dir)?;
        // Câmara sintética (verde, 1 s), a começar aos 500 ms, no canto superior esquerdo.
        let (cw, ch) = (160u32, 120u32);
        let mut ce = mf::Encoder::new(&dir.join("camara.mp4"), cw, ch, 30, false)?;
        let green: Vec<u8> = (0..cw * ch).flat_map(|_| [30u8, 200, 60, 255]).collect();
        for k in 0..30 {
            ce.write_video(&green, k * mf::SECOND / 30, mf::SECOND / 30)?;
        }
        ce.finish()?;
        project.camera = Some(multitrack::Camera { file: "camara.mp4".into(), start_ms: 500 });
        multitrack::save_project(&dir, &project)?;
        let edit = multitrack::Edit { camera: [0.05, 0.05, 0.3], ..project.edit.clone() };
        let out = root.join("composto.mp4");
        let (w, h, dur) = multitrack::render(&dir, &edit, &out, |_| {})?;
        let mut d = mf::Decoder::open(&out, false)?;
        d.select(true, false)?;
        let (mut frames, mut cam_px) = (0u32, None);
        while let Some((ts, f)) = d.next_video()? {
            frames += 1;
            if cam_px.is_none() && ts >= mf::SECOND {
                let (x, y) = ((w as f32 * 0.15) as u32, (h as f32 * 0.08) as u32);
                let i = ((y * w + x) * 4) as usize;
                cam_px = Some([f[i], f[i + 1], f[i + 2]]);
            }
        }
        drop(d);
        let _ = std::fs::remove_dir_all(&root);
        let green_ok = cam_px.map(|c| c[1] > 150 && c[0] < 90 && c[2] < 110).unwrap_or(false);
        let expect = project.duration_ms as f64 / 1000.0 * 30.0;
        let pass = files && !project.mic && !project.system && !track.samples.is_empty() && o.tracks.is_some()
            && (w, h) == (project.width, project.height) && (dur / 10_000 - project.duration_ms).abs() < 200
            && (frames as f64 - expect).abs() <= 3.0 && green_ok;
        Ok(json!({
            "duration_ms": project.duration_ms, "size": [w, h], "cursor_samples": track.samples.len(), "cursor_shapes": track.shapes.len(),
            "composed_ms": dur / 10_000, "composed_frames": frames, "camera_pixel": cam_px, "files": files, "ms": capture::ms(t), "pass": pass,
        }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

/// Autoteste do HDR (CAP-07): estado do monitor principal e validação da cadeia FP16 → sRGB contra a
/// captura GDI (num monitor SDR as duas têm de coincidir). Só números; nenhuma imagem é guardada.
fn selftest_hdr() -> Value {
    #[cfg(target_os = "macos")]
    return hdr::edr_probe().unwrap_or_else(|e| json!({ "error": e, "pass": false }));
    #[allow(unreachable_code)]
    if !cfg!(windows) {
        return json!({ "skipped": "só Windows" });
    }
    let Some(m) = xcap::Monitor::all().ok().and_then(|ms| ms.into_iter().find(|m| m.is_primary().unwrap_or(false))) else {
        return json!({ "error": "sem monitor principal" });
    };
    let (cx, cy) = (m.x().unwrap_or(0) + m.width().unwrap_or(0) as i32 / 2, m.y().unwrap_or(0) + m.height().unwrap_or(0) as i32 / 2);
    let info = hdr::info(cx, cy);
    if info.map(|i| i.hdr).unwrap_or(false) {
        return json!({ "hdr": true, "info": info, "note": "monitor em HDR: a captura usa FP16" });
    }
    let t = Instant::now();
    let fp16 = hdr::capture(cx, cy, 80.0);
    let gdi = m.capture_image();
    match (fp16, gdi) {
        (Ok((w, h, a)), Ok(g)) if (w, h) == (g.width(), g.height()) => {
            let b = g.into_raw();
            // Diferença média por canal e fração de píxeis muito diferentes (o ecrã pode mudar entre as duas).
            let (mut sum, mut far, mut n) = (0u64, 0u64, 0u64);
            for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)).step_by(7) {
                let d: i32 = (0..3).map(|i| (pa[i] as i32 - pb[i] as i32).abs()).max().unwrap_or(0);
                sum += d as u64;
                far += (d > 24) as u64;
                n += 1;
            }
            let mean = sum as f64 / n.max(1) as f64;
            let far_ratio = far as f64 / n.max(1) as f64;
            json!({ "hdr": false, "pipeline_mean_diff": (mean * 100.0).round() / 100.0, "pipeline_far_ratio": (far_ratio * 1000.0).round() / 1000.0,
                    "ms": capture::ms(t), "pass": mean < 2.0 && far_ratio < 0.02 })
        }
        (Err(e), _) => json!({ "hdr": false, "skipped": format!("duplicação FP16 indisponível: {e}") }),
        _ => json!({ "hdr": false, "skipped": "tamanhos diferentes entre FP16 e GDI" }),
    }
}

// ---------------------------------------------------------------------------------------------
// Modo passos (STP-01/02)
// ---------------------------------------------------------------------------------------------

/// Um passo: a captura da janela onde se clicou e a posição do clique dentro dela.
struct StepShot {
    img: image::RgbaImage,
    at: (i32, i32),
    /// Texto automático do passo («Clicar em «Guardar».»), a partir do elemento clicado.
    note: String,
    /// Ponteiro do rato no momento do clique, se o preset captura o cursor.
    cursor: Option<cursor::CursorImage>,
}

/// Captura a janela onde se clicou (recortada ao monitor) e a posição do clique dentro dela.
fn capture_step(c: steps::Click, allow_own: bool) -> Option<StepShot> {
    let wb = steps::window_at(c, allow_own)?;
    // Tudo em píxeis físicos: a origem do monitor (unidades do xcap) passa a físicos com o fator `k`.
    let (m, k) = capture::monitor_at_phys(c.x, c.y)?;
    let (mx, my) = ((m.x().ok()? as f64 * k).round() as i32, (m.y().ok()? as f64 * k).round() as i32);
    let (full, _) = capture::grab_monitor(&m).ok()?;
    let x0 = (wb.x - mx).clamp(0, full.width() as i32);
    let y0 = (wb.y - my).clamp(0, full.height() as i32);
    let x1 = (wb.x + wb.w - mx).clamp(0, full.width() as i32);
    let y1 = (wb.y + wb.h - my).clamp(0, full.height() as i32);
    if x1 - x0 < 8 || y1 - y0 < 8 {
        return None;
    }
    let img = image::imageops::crop_imm(&full, x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32).to_image();
    Some(StepShot { img, at: (c.x - mx - x0, c.y - my - y0), note: String::new(), cursor: None })
}

/// Captura periódica (CAP-05): a mesma zona a cada `repeat_sec` s, até `repeat_count` capturas; Esc pára
/// e guarda o que houver. Um documento com uma página por captura e a hora no texto de cada página.
/// ponytail: sem HUD de progresso (só o Esc); acrescentar um se as sessões longas o pedirem.
fn run_interval(app: &AppHandle, session: Session, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let st = state(app);
    let preset = session.preset.clone();
    let count = preset.repeat_count.clamp(1, 100) as usize;
    let f = &session.frozen;
    let mut shots = vec![(capture::crop(&f.frame, x, y, w, h)?, chrono::Local::now())];
    let monitor = xcap::Monitor::from_point(f.mon_x + 1, f.mon_y + 1).map_err(|e| e.to_string())?;
    st.scroll_stop.store(scrollcap::RUNNING, Ordering::SeqCst);
    st.scrolling.store(true, Ordering::SeqCst);
    let _ = app.global_shortcut().register(escape_shortcut());
    let (fw, fh) = (f.frame.width, f.frame.height);
    let result = interval_loop(&mut shots, count, Duration::from_secs(preset.repeat_sec as u64), &st.scroll_stop, || {
        let (img, _) = capture::grab_monitor(&monitor)?;
        if (img.width(), img.height()) != (fw, fh) {
            return Ok(None); // o ecrã mudou de resolução: guardar o que já há
        }
        let frame = capture::Frame { width: img.width(), height: img.height(), rgba: std::sync::Arc::new(img.into_raw()) };
        Ok(Some(capture::crop(&frame, x, y, w, h)?))
    });
    let _ = app.global_shortcut().unregister(escape_shortcut());
    st.scrolling.store(false, Ordering::SeqCst);
    st.busy.store(false, Ordering::SeqCst);
    result?;
    fn rgba(c: &capture::Frame) -> Rgba<'_> {
        Rgba { width: c.width, height: c.height, data: &c.rgba }
    }
    let mut doc = Document::from_capture(&rgba(&shots[0].0), 1.0, None, session.source.clone(), APP_VERSION)?;
    for (c, _) in &shots[1..] {
        doc.add_page(&rgba(c), 1.0, Vec::new())?;
    }
    for ((_, p), (_, when)) in doc.pages.iter_mut().zip(&shots) {
        p["note"] = json!(when.format("%H:%M:%S").to_string());
    }
    if preset.open_in_studio {
        open_new_document(app, doc);
    } else {
        let path = new_library_path(&st.settings.lock().library_dir);
        queue_write(app, WriteJob::Save { path, doc: Box::new(doc) });
    }
    Ok(())
}

/// Ciclo da captura periódica: espera `every`, chama `grab` e junta, até `count` capturas, `stop` deixar de
/// ser `RUNNING` (Esc) ou `grab` devolver `None`.
fn interval_loop(
    shots: &mut Vec<(capture::Frame, chrono::DateTime<chrono::Local>)>,
    count: usize,
    every: Duration,
    stop: &AtomicU8,
    mut grab: impl FnMut() -> Result<Option<capture::Frame>, String>,
) -> Result<(), String> {
    while shots.len() < count {
        let until = Instant::now() + every;
        while Instant::now() < until {
            if stop.load(Ordering::SeqCst) != scrollcap::RUNNING {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10).min(every));
        }
        match grab()? {
            Some(c) => shots.push((c, chrono::Local::now())),
            None => return Ok(()),
        }
    }
    Ok(())
}

/// Documento com uma página por passo e o marcador numerado no ponto do clique (STP-02). Com o cursor
/// (capturado só se o preset o pede), o marcador fica acima e à esquerda, para não tapar a ponta.
fn build_steps_doc(shots: &[StepShot], source: Source) -> Result<Document, String> {
    let marker = |n: usize, s: &StepShot| {
        let (mut x, mut y) = s.at;
        if s.cursor.is_some() {
            x = (x - 26).clamp(18, (s.img.width() as i32 - 18).max(18));
            y = (y - 26).clamp(18, (s.img.height() as i32 - 18).max(18));
        }
        json!({ "id": uuid::Uuid::new_v4().to_string(), "type": "step", "x": x, "y": y, "r": 18, "label": n.to_string(),
                "seq": "numeric", "color": "#E5484DFF", "textColor": "#FFFFFFFF", "shadow": true })
    };
    let first = shots.first().ok_or("nenhum passo")?;
    let rgba = |s: &StepShot| (s.img.width(), s.img.height());
    let (w, h) = rgba(first);
    let mut doc = Document::from_capture(&Rgba { width: w, height: h, data: first.img.as_raw() }, 1.0, None, source, APP_VERSION)?;
    if let Some((_, p)) = doc.pages.first_mut() {
        p["objects"] = json!([marker(1, first)]);
        p["counters"]["step.numeric"] = json!(2);
    }
    for (i, s) in shots.iter().enumerate().skip(1) {
        let (w, h) = rgba(s);
        doc.add_page(&Rgba { width: w, height: h, data: s.img.as_raw() }, 1.0, vec![marker(i + 1, s)])?;
    }
    // Cursor editável em cada passo (mover, redimensionar, apagar, trocar), com a ponta no clique.
    for (i, s) in shots.iter().enumerate() {
        if let Some(c) = &s.cursor {
            let obj = doc.cursor_object(&document::CursorObject {
                image: Rgba { width: c.width, height: c.height, data: &c.rgba },
                x: s.at.0 - c.hotspot.0,
                y: s.at.1 - c.hotspot.1,
                hotspot: c.hotspot,
            })?;
            if let Some(list) = doc.pages[i].1["objects"].as_array_mut() {
                list.push(obj);
            }
        }
    }
    // Texto de cada passo (P3): editável no Estúdio e usado nas exportações e no guia.
    for ((_, p), s) in doc.pages.iter_mut().zip(shots) {
        if !s.note.is_empty() {
            p["note"] = json!(s.note);
        }
    }
    Ok(doc)
}

/// Recolhe passos até parar/cancelar (ou 100 passos). `allow_own` só no autoteste; `with_cursor` vem do
/// «Cursor» do preset.
fn collect_steps(app: &AppHandle, hook: &steps::Hook, allow_own: bool, with_cursor: bool) -> Vec<StepShot> {
    let st = state(app);
    let mut shots = Vec::new();
    while st.steps_ctl.load(Ordering::SeqCst) == scrollcap::RUNNING && shots.len() < 100 {
        let Ok(c) = hook.clicks.recv_timeout(Duration::from_millis(100)) else { continue };
        // O elemento lê-se antes da captura: logo a seguir ao clique o ecrã pode mudar (um menu fecha…).
        let el = uia::element_at(c.x, c.y);
        let cur = if with_cursor { cursor::grab() } else { None };
        if let Some(mut s) = capture_step(c, allow_own) {
            s.note = uia::step_text(el, &lang(app));
            s.cursor = cur;
            shots.push(s);
            st.steps_count.store(shots.len() as u32, Ordering::SeqCst);
            let _ = app.emit_to("steps-hud", "steps:count", shots.len());
        }
    }
    shots
}

fn run_steps(app: &AppHandle, preset: Preset) -> Result<(), String> {
    let st = state(app);
    st.steps_ctl.store(scrollcap::RUNNING, Ordering::SeqCst);
    st.steps_count.store(0, Ordering::SeqCst);
    let hook = steps::start()?;
    st.steps_active.store(true, Ordering::SeqCst);
    show_steps_hud(app);
    let shots = collect_steps(app, &hook, false, preset.capture_cursor);
    drop(hook);
    st.steps_active.store(false, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window("steps-hud") {
        let _ = w.close();
    }
    st.busy.store(false, Ordering::SeqCst);
    if st.steps_ctl.load(Ordering::SeqCst) == scrollcap::CANCEL || shots.is_empty() {
        let _ = app.emit("capture:cancelled", Value::Null);
        return Ok(());
    }
    let source = Source { app: i18n::tr(&lang(app), "Passos", "Steps"), ..Default::default() };
    let doc = build_steps_doc(&shots, source)?;
    if preset.open_in_studio {
        open_new_document(app, doc);
    } else {
        let path = new_library_path(&st.settings.lock().library_dir);
        queue_write(app, WriteJob::Save { path, doc: Box::new(doc) });
    }
    Ok(())
}

/// HUD do modo passos: contador e botões, no topo do monitor principal, excluído das capturas.
fn show_steps_hud(app: &AppHandle) {
    if let Some(old) = app.get_webview_window("steps-hud") {
        let _ = old.close();
    }
    let (w, h) = (420.0, 64.0);
    let (lx, ly) = xcap::Monitor::all()
        .ok()
        .and_then(|ms| ms.into_iter().find(|m| m.is_primary().unwrap_or(false)))
        .map(|m| {
            let div = if cfg!(target_os = "macos") { 1.0 } else { app.get_webview_window("studio").and_then(|s| s.scale_factor().ok()).unwrap_or(1.0) };
            ((m.x().unwrap_or(0) as f64 + m.width().unwrap_or(1280) as f64 / 2.0) / div - w / 2.0, m.y().unwrap_or(0) as f64 / div + 12.0)
        })
        .unwrap_or((400.0, 12.0));
    let built = WebviewWindowBuilder::new(app, "steps-hud", WebviewUrl::App("steps.html".into()))
        .title("Recorte — passos")
        .inner_size(w, h)
        .position(lx, ly)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .content_protected(true)
        .build();
    if let Err(e) = built {
        eprintln!("[recorte] HUD dos passos: {e}");
    }
}

#[tauri::command]
fn steps_stop(app: AppHandle, cancel: bool) {
    state(&app).steps_ctl.store(if cancel { scrollcap::CANCEL } else { scrollcap::STOP }, Ordering::SeqCst);
}

#[tauri::command]
fn steps_count(app: AppHandle) -> u32 {
    state(&app).steps_count.load(Ordering::SeqCst)
}

/// Autoteste do modo passos (Windows): três cliques sintéticos numa janela da própria app; confirma
/// três páginas com o marcador no ponto de cada clique. Só clica se a janela estiver visível no ponto.
fn selftest_steps(app: &AppHandle) -> Value {
    if !cfg!(any(windows, target_os = "macos")) {
        return json!({ "skipped": "modo passos ainda não disponível neste sistema" });
    }
    let run = || -> Result<Value, String> {
        let win = WebviewWindowBuilder::new(app, "steps-test", WebviewUrl::App("scrolltest.html".into()))
            .title("Recorte — ensaio de passos")
            .inner_size(520.0, 360.0)
            .position(80.0, 80.0)
            .always_on_top(true)
            .build()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(1800));
        let (pos, size) = (win.inner_position().map_err(|e| e.to_string())?, win.inner_size().map_err(|e| e.to_string())?);
        let st = state(app);
        st.steps_ctl.store(scrollcap::RUNNING, Ordering::SeqCst);
        let hook = steps::start()?;
        let points = [(0.3, 0.3), (0.7, 0.5), (0.5, 0.8)].map(|(fx, fy)| steps::Click { x: pos.x + (size.width as f64 * fx) as i32, y: pos.y + (size.height as f64 * fy) as i32 });
        let app2 = app.clone();
        let clicker = std::thread::spawn(move || {
            let clicked = points.iter().all(|&c| {
                if !scroll::owned_by_us(c.x, c.y) {
                    return false;
                }
                steps::inject_click(c);
                std::thread::sleep(Duration::from_millis(400));
                true
            });
            std::thread::sleep(Duration::from_millis(500));
            // Parar sempre, mesmo quando não clicou (senão a recolha ficava à espera para sempre).
            state(&app2).steps_ctl.store(scrollcap::STOP, Ordering::SeqCst);
            clicked
        });
        let shots = collect_steps(app, &hook, true, false);
        drop(hook);
        let clicked = clicker.join().unwrap_or(false);
        let _ = win.close();
        if !clicked {
            return Err("a janela de ensaio está tapada por outra janela".into());
        }
        let doc = build_steps_doc(&shots, Source::default())?;
        // O marcador de cada página tem de estar no ponto do clique, relativo à janela capturada.
        let mut offsets = Vec::new();
        for ((_, page), s) in doc.pages.iter().zip(&shots) {
            let o = &page["objects"][0];
            offsets.push(json!([o["x"], o["y"], s.img.width(), s.img.height(), o["label"]]));
        }
        let labels_ok = doc.pages.iter().enumerate().all(|(i, (_, p))| p["objects"][0]["label"] == json!((i + 1).to_string()));
        // Cada marcador dentro da janela capturada e no sítio relativo do clique (±12 px: moldura).
        let inside = shots.iter().zip(&points).all(|(s, c)| {
            let (x, y) = s.at;
            let (ex, ey) = (c.x - pos.x, c.y - pos.y);
            x >= 0 && y >= 0 && (x as u32) < s.img.width() && (y as u32) < s.img.height() && (x - ex).abs() <= 12 && y >= ey && y - ey <= 60
        });
        let notes: Vec<Value> = doc.pages.iter().map(|(_, p)| p["note"].clone()).collect();
        let notes_ok = notes.iter().all(|n| n.as_str().is_some_and(|t| t.ends_with('.')));
        Ok(json!({ "pages": doc.pages.len(), "markers": offsets, "notes": notes, "pass": doc.pages.len() == 3 && labels_ok && inside && notes_ok }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

fn new_library_path(dir: &Path) -> PathBuf {
    let base = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut p = dir.join(format!("{base}.{}", document::EXTENSION));
    let mut n = 1;
    while p.exists() {
        p = dir.join(format!("{base}-{n}.{}", document::EXTENSION));
        n += 1;
    }
    p
}

// ---------------------------------------------------------------------------------------------
// Escritor único: grava documentos por ordem e atualiza o índice da biblioteca.
// ---------------------------------------------------------------------------------------------

fn start_writer(app: AppHandle) -> mpsc::Sender<WriteJob> {
    let (tx, rx) = mpsc::channel::<WriteJob>();
    std::thread::spawn(move || {
        for job in rx {
            let path = match job {
                WriteJob::Save { path, mut doc } => {
                    if let Err(e) = doc.save(&path) {
                        eprintln!("[recorte] gravar: {e}");
                        let _ = app.emit("library:error", e);
                        continue;
                    }
                    path
                }
                WriteJob::SetOcr { path, text } => {
                    if let Err(e) = set_ocr_text(&app, &path, &text) {
                        eprintln!("[recorte] OCR: {e}");
                        continue;
                    }
                    let _ = app.emit("doc:ocr", json!({ "path": path, "text": text }));
                    path
                }
                WriteJob::Flush(done) => {
                    let _ = done.send(());
                    continue;
                }
            };
            if let Some(lib) = state(&app).library.lock().as_mut() {
                let _ = lib.index_file(&path);
            }
            let _ = app.emit("library:changed", path);
        }
    });
    tx
}

/// Grava o texto do OCR: no documento aberto (se for esse) ou diretamente no ficheiro.
fn set_ocr_text(app: &AppHandle, path: &Path, text: &str) -> Result<(), String> {
    let st = state(app);
    let open = {
        let mut g = st.open_doc.lock();
        g.as_mut().filter(|o| o.path == path).map(|o| {
            o.doc.meta.ocr_text = text.to_string();
            o.doc.clone()
        })
    };
    let mut doc = match open {
        Some(d) => d,
        None => {
            let mut d = Document::load(path)?;
            d.meta.ocr_text = text.to_string();
            d
        }
    };
    doc.save(path)
}

fn queue_write(app: &AppHandle, job: WriteJob) {
    if let Some(tx) = state(app).writer.lock().as_ref() {
        let _ = tx.send(job);
    }
}

/// Espera que o escritor esvazie a fila (usado no autoteste e ao sair).
fn flush_writer(app: &AppHandle) {
    let (tx, rx) = mpsc::channel();
    let sent = state(app).writer.lock().as_ref().map(|w| w.send(WriteJob::Flush(tx)).is_ok()).unwrap_or(false);
    if sent {
        let _ = rx.recv_timeout(Duration::from_secs(10));
    }
}

// ---------------------------------------------------------------------------------------------
// Atalhos globais a partir dos presets
// ---------------------------------------------------------------------------------------------

fn register_hotkeys(app: &AppHandle) -> Vec<(String, bool)> {
    let st = state(app);
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut map = Vec::new();
    let mut report = Vec::new();
    for p in allowed_presets(app).iter() {
        let Some(k) = &p.hotkey else { continue };
        match k.parse::<Shortcut>() {
            Ok(sc) => {
                let ok = gs.register(sc).is_ok();
                if ok {
                    map.push((sc, p.id.clone()));
                }
                report.push((format!("{}: {k}", p.name), ok));
            }
            Err(_) => report.push((format!("{}: {k}", p.name), false)),
        }
    }
    *st.hotkeys.lock() = map;
    report
}

// ---------------------------------------------------------------------------------------------
// Comandos
// ---------------------------------------------------------------------------------------------

#[tauri::command]
fn start_capture(app: AppHandle, preset_id: String) {
    begin_capture(&app, &preset_id);
}

#[tauri::command]
fn overlay_ready(app: AppHandle, fetch_ms: f64) {
    if let Some(ov) = app.get_webview_window("overlay") {
        let _ = ov.show();
        #[cfg(target_os = "macos")]
        let _ = ov.set_simple_fullscreen(true);
        let _ = ov.set_focus();
    }
    let st = state(&app);
    let started = st.session.lock().as_ref().map(|s| s.started);
    let mut t = st.timings.lock();
    t.overlay_fetch_ms = (fetch_ms * 10.0).round() / 10.0;
    if let Some(s) = started {
        t.overlay_visible_ms = capture::ms(s);
    }
}

#[tauri::command]
async fn finish_selection(app: AppHandle, x: i32, y: i32, w: i32, h: i32, as_mode: Option<Mode>) -> Result<(), String> {
    // Sem captura em curso (confirmação repetida): não mexer no estado da captura que já está a ser
    // processada — libertar `busy` aqui deixaria começar outra captura ao mesmo tempo.
    if state(&app).session.lock().is_none() {
        return Err("não há captura em curso".into());
    }
    let r = finish_selection_inner(&app, x, y, w, h, as_mode);
    if r.is_err() {
        state(&app).busy.store(false, Ordering::SeqCst);
    }
    r
}

#[tauri::command]
fn cancel_selection(app: AppHandle) {
    hide_overlay(&app);
    let st = state(&app);
    *st.session.lock() = None;
    st.busy.store(false, Ordering::SeqCst);
}

/// O Estúdio desenhou a captura nova: mostrar e fechar a medição de latência.
#[tauri::command]
fn studio_shown(app: AppHandle) -> RunTimings {
    let st = state(&app);
    if let Some(w) = app.get_webview_window("studio") {
        let _ = w.show();
        let _ = w.unminimize();
        if !st.selftest {
            let _ = w.set_focus();
        }
    }
    let t = {
        let mut t = st.timings.lock();
        if let Some(s) = *st.selection_done.lock() {
            t.studio_visible_ms = capture::ms(s);
        }
        t.clone()
    };
    st.busy.store(false, Ordering::SeqCst);
    let _ = app.emit_to("hud", "capture:timings", t.clone());
    t
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DocView {
    path: PathBuf,
    /// Id na biblioteca (para mudar o nome do documento aberto).
    id: String,
    name: String,
    page: Value,
    /// Todas as páginas (STP-02); `page` é a primeira, por compatibilidade.
    pages: Vec<Value>,
    meta: document::Meta,
}

fn doc_view(o: &OpenDoc) -> Result<DocView, String> {
    Ok(DocView {
        path: o.path.clone(),
        id: library::item_id(&o.path),
        name: o.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
        page: o.doc.first_page().cloned().ok_or("documento sem páginas")?,
        pages: o.doc.pages.iter().map(|(_, p)| p.clone()).collect(),
        meta: o.doc.meta.clone(),
    })
}

/// Documento aberto no editor (o que veio da última captura ou o último aberto da biblioteca).
#[tauri::command]
fn doc_current(state: State<'_, AppState>) -> Result<Option<DocView>, String> {
    state.open_doc.lock().as_ref().map(doc_view).transpose()
}

/// Abre um item da biblioteca. Imagens simples (PNG/JPG…) são convertidas num documento novo ao lado.
#[tauri::command]
async fn doc_open(app: AppHandle, id: String) -> Result<DocView, String> {
    let st = state(&app);
    let open = load_item(&app, &id)?;
    let view = doc_view(&open)?;
    *st.open_doc.lock() = Some(open);
    Ok(view)
}

/// Carrega um item da biblioteca. Imagens simples (PNG/JPG…) são convertidas num documento novo ao lado.
fn load_item(app: &AppHandle, id: &str) -> Result<OpenDoc, String> {
    let path = state(app).library.lock().as_ref().and_then(|l| l.path_of(id)).ok_or("item desconhecido")?;
    if path.extension().map(|e| e == document::EXTENSION).unwrap_or(false) {
        return Ok(OpenDoc { doc: Document::load(&path)?, path });
    }
    let img = image::open(&path).map_err(|e| e.to_string())?.to_rgba8();
    let doc = Document::from_capture(
        &Rgba { width: img.width(), height: img.height(), data: img.as_raw() },
        1.0,
        None,
        Source::default(),
        APP_VERSION,
    )?;
    Ok(OpenDoc { path: path.with_extension(document::EXTENSION), doc })
}

// ---------------------------------------------------------------------------------------------
// Combinar capturas (TPL-01): o Estúdio renderiza cada item (com anotações e efeitos), compõe a
// disposição e devolve um PNG, que passa a ser uma captura nova.
// ---------------------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CombineItem {
    id: String,
    name: String,
    page: Value,
}

/// Carrega 2…30 itens para o diálogo «Combinar»; os recursos ficam em `frame://item/<id>/<sha>.png`.
#[tauri::command]
async fn combine_load(app: AppHandle, ids: Vec<String>) -> Result<Vec<CombineItem>, String> {
    if !(2..=30).contains(&ids.len()) {
        return Err("escolha entre 2 e 30 capturas para combinar".into());
    }
    let mut docs = std::collections::HashMap::new();
    let mut out = Vec::new();
    for id in ids {
        let o = load_item(&app, &id)?;
        let page = o.doc.first_page().cloned().ok_or("documento sem páginas")?;
        let name = o.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        out.push(CombineItem { id: id.clone(), name, page });
        docs.insert(id, o.doc);
    }
    *state(&app).combine_docs.lock() = docs;
    Ok(out)
}

/// Carrega 1…200 itens para o processamento em lote (OUT-11); mesmos recursos que o «Combinar».
#[tauri::command]
async fn items_load(app: AppHandle, ids: Vec<String>) -> Result<Vec<CombineItem>, String> {
    if ids.is_empty() || ids.len() > 200 {
        return Err("escolha entre 1 e 200 capturas".into());
    }
    let mut docs = std::collections::HashMap::new();
    let mut out = Vec::new();
    for id in ids {
        let o = load_item(&app, &id)?;
        let page = o.doc.first_page().cloned().ok_or("documento sem páginas")?;
        let name = o.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        out.push(CombineItem { id: id.clone(), name, page });
        docs.insert(id, o.doc);
    }
    *state(&app).combine_docs.lock() = docs;
    Ok(out)
}

/// Grava um resultado do lote na pasta escolhida (sem diálogo por ficheiro). Cabeçalhos: x-folder,
/// x-name (codificados em URL), x-format, x-quality. Nunca substitui: acrescenta «-2», «-3»…
#[tauri::command]
async fn batch_write(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(body) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let folder = PathBuf::from(header("x-folder").ok_or("pasta em falta")?);
    if !folder.is_dir() {
        return Err("a pasta de destino não existe".into());
    }
    let format: export::Format = serde_json::from_value(Value::String(header("x-format").unwrap_or_else(|| "png".into()))).map_err(|_| "formato desconhecido")?;
    let quality: u8 = header("x-quality").and_then(|q| q.parse().ok()).unwrap_or(90);
    let name = share::safe_name(&header("x-name").unwrap_or_else(|| "recorte".into()));
    let bytes = export::convert(body, format, quality)?;
    let mut path = folder.join(format!("{name}.{}", format.extension()));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{name}-{n}.{}", format.extension()));
        n += 1;
    }
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

/// Arquiva a biblioteca num único ficheiro ZIP (LIB-07).
#[tauri::command]
async fn library_archive(app: AppHandle) -> Result<Option<String>, String> {
    flush_writer(&app);
    let dir = state(&app).settings.lock().library_dir.clone();
    let name = format!("recorte-{}.zip", chrono::Local::now().format("%Y-%m-%d"));
    let Some(dst) = app.dialog().file().add_filter("ZIP", &["zip"]).set_file_name(name).blocking_save_file() else { return Ok(None) };
    let dst = dst.into_path().map_err(|e| e.to_string())?;
    let d2 = dst.clone();
    let n = tauri::async_runtime::spawn_blocking(move || library::archive(&dir, &d2)).await.map_err(|e| e.to_string())??;
    Ok(Some(format!("{}|{n}", dst.to_string_lossy())))
}

/// Restaura um arquivo: acrescenta à biblioteca o que falta, sem substituir nada (LIB-07).
#[tauri::command]
async fn library_restore(app: AppHandle) -> Result<Option<(usize, usize)>, String> {
    let Some(src) = app.dialog().file().add_filter("ZIP", &["zip"]).blocking_pick_file() else { return Ok(None) };
    let src = src.into_path().map_err(|e| e.to_string())?;
    let dir = state(&app).settings.lock().library_dir.clone();
    let r = tauri::async_runtime::spawn_blocking(move || library::restore(&src, &dir)).await.map_err(|e| e.to_string())??;
    if let Some(lib) = state(&app).library.lock().as_mut() {
        let _ = lib.scan();
    }
    let _ = app.emit("library:changed", Value::Null);
    Ok(Some(r))
}

#[tauri::command]
fn combine_release(app: AppHandle) {
    state(&app).combine_docs.lock().clear();
}

/// Cria uma captura nova a partir de um PNG (corpo binário) e abre-a no Estúdio.
/// Cabeçalhos: x-app (origem, codificada em URL), x-scale (pixelScale).
#[tauri::command]
async fn doc_create_from_png(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(png)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| format!("imagem inválida: {e}"))?.to_rgba8();
    let scale = header("x-scale").and_then(|s| s.parse::<f64>().ok()).filter(|s| (0.5..=4.0).contains(s)).unwrap_or(1.0);
    let source = Source { app: header("x-app").unwrap_or_else(|| "Recorte".into()).chars().take(60).collect(), ..Default::default() };
    let doc = Document::from_capture(&Rgba { width: img.width(), height: img.height(), data: img.as_raw() }, scale, None, source, APP_VERSION)?;
    Ok(open_new_document(&app, doc).to_string_lossy().to_string())
}

/// Junta um recurso PNG (corpo binário) ao documento aberto e devolve o nome `assets/<sha>.png`.
#[tauri::command]
async fn doc_put_asset(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(bytes) = request.body() else { return Err("corpo binário esperado".into()) };
    // Normalizar para PNG (aceita PNG/JPEG/WebP/BMP/GIF colados ou inseridos).
    let img = image::load_from_memory(bytes).map_err(|e| format!("imagem inválida: {e}"))?.to_rgba8();
    let png = document::encode_png(&Rgba { width: img.width(), height: img.height(), data: img.as_raw() })?;
    let name = document::asset_name(&png);
    let st = state(&app);
    let mut g = st.open_doc.lock();
    let o = g.as_mut().ok_or("nenhum documento aberto")?;
    o.doc.assets.insert(name.clone(), png);
    Ok(name)
}

#[tauri::command]
async fn doc_set_thumbnail(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let InvokeBody::Raw(bytes) = request.body() else { return Err("corpo binário esperado".into()) };
    let st = state(&app);
    if let Some(o) = st.open_doc.lock().as_mut() {
        o.doc.thumbnail = Some(bytes.clone());
    }
    Ok(())
}

/// Grava a página editada (autosave do editor, DOC-02b).
#[tauri::command]
fn doc_save(app: AppHandle, page: Value, tags: Vec<String>, index: Option<usize>) -> Result<(), String> {
    if !page.is_object() || page["size"].as_array().map(|a| a.len()) != Some(2) {
        return Err("página inválida".into());
    }
    let st = state(&app);
    let (path, doc) = {
        let mut g = st.open_doc.lock();
        let o = g.as_mut().ok_or("nenhum documento aberto")?;
        if let Some((_, p)) = o.doc.pages.get_mut(index.unwrap_or(0)) {
            *p = page;
        }
        o.doc.meta.tags = tags.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        (o.path.clone(), o.doc.clone())
    };
    queue_write(&app, WriteJob::Save { path, doc: Box::new(doc) });
    Ok(())
}

/// Reordena ou remove páginas do documento aberto (STP-02): `order` é a lista de ids a manter.
#[tauri::command]
fn doc_pages(app: AppHandle, order: Vec<String>) -> Result<Vec<Value>, String> {
    let st = state(&app);
    let (path, doc, pages) = {
        let mut g = st.open_doc.lock();
        let o = g.as_mut().ok_or("nenhum documento aberto")?;
        o.doc.reorder(&order)?;
        (o.path.clone(), o.doc.clone(), o.doc.pages.iter().map(|(_, p)| p.clone()).collect())
    };
    queue_write(&app, WriteJob::Save { path, doc: Box::new(doc) });
    Ok(pages)
}

/// Exporta várias páginas num PDF (STP-02). Corpo: PNGs seguidos, cada um precedido do tamanho em
/// 4 bytes (big-endian). Cabeçalhos: x-name (codificado em URL), x-searchable ("1" = com texto).
#[tauri::command]
async fn export_pages(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<Option<String>, String> {
    let InvokeBody::Raw(body) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let searchable = header("x-searchable").as_deref() == Some("1");
    let name = share::safe_name(&header("x-name").unwrap_or_else(|| "recorte".into()));
    let pngs = unpack_pngs(body)?;
    let Some(dst) = app.dialog().file().add_filter(export::Format::Pdf.label_for(&lang(&app)), &["pdf"]).set_file_name(format!("{name}.pdf")).blocking_save_file() else { return Ok(None) };
    let dst = dst.into_path().map_err(|e| e.to_string())?;
    let app2 = app.clone();
    let bytes = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let mut pages = Vec::new();
        for png in pngs {
            let img = image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8();
            let layer = if searchable {
                let lines = ocr::layout(img.width(), img.height(), img.as_raw()).map_err(|e| loc(&app2, &e))?;
                let words: Vec<(String, [f64; 4])> = lines.into_iter().flat_map(|l| l.words).map(|w| (w.text, w.rect)).collect();
                export::text_layer(img.height(), &words)
            } else {
                Vec::new()
            };
            pages.push((img, layer));
        }
        export::pdf_pages(&pages, 90)
    })
    .await
    .map_err(|e| e.to_string())??;
    std::fs::write(&dst, bytes).map_err(|e| e.to_string())?;
    upload::record(&state(&app).data_dir, "pdf", &name, &dst.to_string_lossy(), None);
    Ok(Some(dst.to_string_lossy().to_string()))
}

/// Exporta um documento de várias páginas (guia de passos) para Word, PowerPoint ou Markdown. Corpo: PNGs
/// como em `export_pages`. Cabeçalhos (codificados em URL): x-kind (`docx`, `pptx`, `md`), x-name,
/// x-title e x-headings (lista JSON com o título de cada página).
#[tauri::command]
async fn export_document(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<Option<String>, String> {
    let InvokeBody::Raw(body) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let kind = header("x-kind").unwrap_or_default();
    let (label, ext) = match kind.as_str() {
        "docx" => ("Word", "docx"),
        "pptx" => ("PowerPoint", "pptx"),
        "md" => ("Markdown", "md"),
        _ => return Err("formato de documento desconhecido".into()),
    };
    let name = share::safe_name(&header("x-name").unwrap_or_else(|| "recorte".into()));
    let title = header("x-title").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| name.clone());
    let headings: Vec<String> = header("x-headings").and_then(|h| serde_json::from_str(&h).ok()).unwrap_or_default();
    let pngs = unpack_pngs(body)?;
    if pngs.is_empty() {
        return Err("o documento não tem páginas".into());
    }
    let pages: Vec<office::Page> = pngs
        .into_iter()
        .enumerate()
        .map(|(i, png)| office::Page { heading: headings.get(i).cloned().unwrap_or_else(|| format!("{}", i + 1)), png })
        .collect();
    let Some(dst) = app.dialog().file().add_filter(label, &[ext]).set_file_name(format!("{name}.{ext}")).blocking_save_file() else { return Ok(None) };
    let dst = dst.into_path().map_err(|e| e.to_string())?;
    let dst2 = dst.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        match ext {
            "docx" => std::fs::write(&dst2, office::docx(&title, &pages)?).map_err(|e| e.to_string()),
            "pptx" => std::fs::write(&dst2, office::pptx(&title, &pages)?).map_err(|e| e.to_string()),
            _ => {
                // Markdown: as imagens vão para «<nome>-imagens», ao lado do ficheiro.
                let stem = dst2.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "recorte".into());
                let dir_name = format!("{stem}-imagens");
                let (text, files) = office::markdown(&title, &pages, &dir_name);
                let dir = dst2.with_file_name(&dir_name);
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                for (file, png) in files {
                    std::fs::write(dir.join(file), png).map_err(|e| e.to_string())?;
                }
                std::fs::write(&dst2, text).map_err(|e| e.to_string())
            }
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    upload::record(&state(&app).data_dir, ext, &name, &dst.to_string_lossy(), None);
    Ok(Some(dst.to_string_lossy().to_string()))
}

#[tauri::command]
fn library_query(state: State<'_, AppState>, query: library::Query) -> Result<Vec<library::Item>, String> {
    state.library.lock().as_ref().ok_or("biblioteca indisponível")?.query(&query)
}

#[tauri::command]
fn library_facets(state: State<'_, AppState>) -> Result<library::Facets, String> {
    state.library.lock().as_ref().ok_or("biblioteca indisponível")?.facets()
}

#[tauri::command]
async fn library_scan(app: AppHandle) -> Result<usize, String> {
    let st = state(&app);
    let n = st.library.lock().as_mut().ok_or("biblioteca indisponível")?.scan()?;
    Ok(n)
}

/// Move um item para a pasta oculta `.lixo` da biblioteca (recuperável; nunca apaga em definitivo).
#[tauri::command]
fn library_trash(app: AppHandle, id: String) -> Result<(), String> {
    let st = state(&app);
    let mut g = st.library.lock();
    let lib = g.as_mut().ok_or("biblioteca indisponível")?;
    let path = lib.path_of(&id).ok_or("item desconhecido")?;
    let bin = lib.dir.join(".lixo");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let dest = bin.join(path.file_name().ok_or("nome inválido")?);
    std::fs::rename(&path, &dest).map_err(|e| e.to_string())?;
    let tracks = multitrack::tracks_dir(&path);
    if tracks.is_dir() {
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let _ = std::fs::rename(&tracks, bin.join(format!("{stem}.pistas")));
    }
    lib.remove(&id)?;
    drop(g);
    let _ = app.emit("library:changed", Value::Null);
    Ok(())
}

/// Caminho livre na pasta: `base.ext`, ou `base (2).ext`, `base (3).ext`…
fn free_path(dir: &Path, base: &str, ext: &str) -> PathBuf {
    (1..10_000)
        .map(|n| dir.join(if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") }))
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{base}-{}.{ext}", uuid::Uuid::new_v4())))
}

/// Mudar o nome de uma captura na biblioteca (P18): o ficheiro (e as pistas, num vídeo) muda de nome na
/// mesma pasta. Devolve o id novo. Recusa um nome que já exista.
#[tauri::command]
fn library_rename(app: AppHandle, id: String, name: String) -> Result<String, String> {
    let st = state(&app);
    let base = share::safe_name(name.trim());
    let mut g = st.library.lock();
    let lib = g.as_mut().ok_or("biblioteca indisponível")?;
    let path = lib.path_of(&id).ok_or("item desconhecido")?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let dest = path.with_file_name(format!("{base}.{ext}"));
    if dest == path {
        return Ok(id);
    }
    if dest.exists() {
        return Err(loc(&app, "Já existe uma captura com esse nome."));
    }
    std::fs::rename(&path, &dest).map_err(|e| e.to_string())?;
    let tracks = multitrack::tracks_dir(&path);
    if tracks.is_dir() {
        let _ = std::fs::rename(&tracks, multitrack::tracks_dir(&dest));
    }
    lib.remove(&id)?;
    lib.index_file(&dest)?;
    drop(g);
    if let Some(o) = st.open_doc.lock().as_mut().filter(|o| o.path == path) {
        o.path = dest.clone();
    }
    let _ = app.emit("library:changed", Value::Null);
    Ok(library::item_id(&dest))
}

/// Duplicar uma captura (P18): cópia do ficheiro na mesma pasta, «nome (cópia)». Devolve o id da cópia.
/// ponytail: num vídeo multipista só se copia o vídeo final, não as pistas.
#[tauri::command]
fn library_duplicate(app: AppHandle, id: String) -> Result<String, String> {
    let st = state(&app);
    let mut g = st.library.lock();
    let lib = g.as_mut().ok_or("biblioteca indisponível")?;
    let path = lib.path_of(&id).ok_or("item desconhecido")?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let copy = i18n::tr(&lang(&app), "cópia", "copy");
    let dest = free_path(path.parent().ok_or("caminho sem pasta")?, &format!("{stem} ({copy})"), &ext);
    std::fs::copy(&path, &dest).map_err(|e| e.to_string())?;
    lib.index_file(&dest)?;
    drop(g);
    let _ = app.emit("library:changed", Value::Null);
    Ok(library::item_id(&dest))
}

/// Imagens que se abrem a partir do Finder/Explorador ou da linha de comandos (P18).
const OPEN_IMAGE_EXT: [&str; 8] = ["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp"];

/// Abre um ficheiro vindo de fora no Estúdio (P18): um documento `.rcx` (copiado para a biblioteca se
/// estiver fora dela) ou uma imagem, que passa a documento novo na biblioteca com o nome do ficheiro.
fn open_external(app: &AppHandle, path: &Path) -> Result<(), String> {
    let st = state(app);
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let lib_dir = st.settings.lock().library_dir.clone();
    let stem = path.file_stem().map(|s| share::safe_name(&s.to_string_lossy())).unwrap_or_else(|| "recorte".into());
    let (doc_path, doc) = if ext == document::EXTENSION {
        let doc_path = if path.starts_with(&lib_dir) {
            path.to_path_buf()
        } else {
            let dest = free_path(&lib_dir, &stem, document::EXTENSION);
            std::fs::create_dir_all(&lib_dir).map_err(|e| e.to_string())?;
            std::fs::copy(path, &dest).map_err(|e| e.to_string())?;
            dest
        };
        let doc = Document::load(&doc_path)?;
        if let Some(lib) = st.library.lock().as_mut() {
            let _ = lib.index_file(&doc_path);
        }
        (doc_path, doc)
    } else if OPEN_IMAGE_EXT.contains(&ext.as_str()) {
        let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgba8();
        let source = Source { app: i18n::tr(&lang(app), "Ficheiro", "File"), ..Default::default() };
        let doc = Document::from_capture(&Rgba { width: img.width(), height: img.height(), data: img.as_raw() }, 1.0, None, source, APP_VERSION)?;
        let doc_path = free_path(&lib_dir, &stem, document::EXTENSION);
        queue_write(app, WriteJob::Save { path: doc_path.clone(), doc: Box::new(doc.clone()) });
        (doc_path, doc)
    } else {
        return Err(loc(app, "Este tipo de ficheiro não se abre no Recorte."));
    };
    *st.open_doc.lock() = Some(OpenDoc { path: doc_path.clone(), doc });
    let seq = st.seq.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.emit_to("studio", "studio:open", json!({ "path": doc_path, "seq": seq, "fromCapture": false, "selftest": false }));
    show_studio(app.clone())
}

/// Exporta a página renderizada (PNG no corpo) para o formato pedido nos cabeçalhos.
#[tauri::command]
async fn export_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<Option<String>, String> {
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(String::from);
    let format: export::Format = serde_json::from_value(Value::String(header("x-format").unwrap_or_else(|| "png".into())))
        .map_err(|_| "formato desconhecido")?;
    let quality: u8 = header("x-quality").and_then(|q| q.parse().ok()).unwrap_or(90);
    let name = header("x-name").unwrap_or_else(|| "recorte".into());
    // OCR-04: PDF pesquisável — o texto da imagem exportada (com as anotações) fica invisível por cima.
    let bytes = if format == export::Format::Pdf && header("x-searchable").as_deref() == Some("1") {
        let img = image::load_from_memory(png).map_err(|e| e.to_string())?.to_rgba8();
        let words: Vec<(String, [f64; 4])> = match ocr::layout(img.width(), img.height(), img.as_raw()) {
            Ok(lines) => lines.into_iter().flat_map(|l| l.words).map(|w| (w.text, w.rect)).collect(),
            Err(e) => return Err(loc(&app, &e)),
        };
        export::pdf_searchable(png, quality, &words)?
    } else {
        export::convert(png, format, quality)?
    };
    let picked = app
        .dialog()
        .file()
        .add_filter(format.label_for(&lang(&app)), &[format.extension()])
        .set_file_name(format!("{name}.{}", format.extension()))
        .blocking_save_file();
    let Some(picked) = picked else { return Ok(None) };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    upload::record(&state(&app).data_dir, format.extension(), &name, &path.to_string_lossy(), None);
    Ok(Some(path.to_string_lossy().to_string()))
}

/// Copia a página renderizada (PNG no corpo) para a área de transferência (OUT-02).
#[tauri::command]
async fn clipboard_copy(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    let img = image::load_from_memory(png).map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = (img.width(), img.height());
    app.clipboard().write_image(&tauri::image::Image::new_owned(img.into_raw(), w, h)).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------
// v1: OCR, texto, partilha local e impressão
// ---------------------------------------------------------------------------------------------

/// Reconhece o texto do fundo do documento aberto e guarda-o (OCR-01/03).
#[tauri::command]
async fn ocr_current(app: AppHandle) -> Result<String, String> {
    let (path, png) = {
        let st = state(&app);
        let g = st.open_doc.lock();
        let o = g.as_ref().ok_or("nenhum documento aberto")?;
        let page = o.doc.first_page().ok_or("documento sem páginas")?;
        let name = page["background"]["asset"].as_str().unwrap_or_default().to_string();
        (o.path.clone(), o.doc.assets.get(&name).cloned().ok_or("fundo em falta")?)
    };
    let text = tauri::async_runtime::spawn_blocking(move || {
        let img = image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8();
        ocr::recognize(img.width(), img.height(), img.as_raw())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| loc(&app, &e))?;
    queue_write(&app, WriteJob::SetOcr { path, text: text.clone() });
    Ok(text)
}

/// PNG do fundo original do documento aberto.
/// Fundo (PNG) da página `index` do documento aberto (a primeira, se `None`).
fn current_background(app: &AppHandle, index: Option<usize>) -> Result<Vec<u8>, String> {
    let st = state(app);
    let g = st.open_doc.lock();
    let o = g.as_ref().ok_or("nenhum documento aberto")?;
    let page = o.doc.pages.get(index.unwrap_or(0)).map(|(_, p)| p).ok_or("documento sem páginas")?;
    let name = page["background"]["asset"].as_str().unwrap_or_default().to_string();
    o.doc.assets.get(&name).cloned().ok_or_else(|| "fundo em falta".into())
}

/// Remover o fundo de uma fotografia (só macOS, Vision no dispositivo): guarda o recorte como recurso do
/// documento aberto e devolve o nome; o editor troca o fundo (e o desfazer repõe o anterior).
#[tauri::command]
async fn subject_cutout_current(app: AppHandle, index: Option<usize>) -> Result<String, String> {
    let png = current_background(&app, index)?;
    let out = tauri::async_runtime::spawn_blocking(move || -> Result<Option<Vec<u8>>, String> {
        let img = image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8();
        let Some(cut) = ocr::subject_cutout(&img)? else { return Ok(None) };
        document::encode_png(&Rgba { width: cut.width(), height: cut.height(), data: cut.as_raw() }).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| loc(&app, &e))?;
    let png = out.ok_or_else(|| loc(&app, "Não encontrei nenhum motivo nesta imagem."))?;
    let name = document::asset_name(&png);
    state(&app).open_doc.lock().as_mut().ok_or("nenhum documento aberto")?.doc.assets.insert(name.clone(), png);
    Ok(name)
}

/// Linhas e palavras do fundo com posição, em píxeis do fundo (OCR-02/05).
#[tauri::command]
async fn ocr_layout_current(app: AppHandle, index: Option<usize>) -> Result<Vec<ocr::Line>, String> {
    let png = current_background(&app, index)?;
    tauri::async_runtime::spawn_blocking(move || {
        let img = image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8();
        ocr::layout(img.width(), img.height(), img.as_raw())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| loc(&app, &e))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RedactScan {
    detections: Vec<redact::Detection>,
    /// A deteção de rostos pode não existir no sistema; o resto continua a funcionar.
    faces_error: Option<String>,
    ms: f64,
}

/// Dados pessoais no fundo (RED-01): texto (OCR + regras PT/UE) e rostos.
#[tauri::command]
async fn redact_scan_current(app: AppHandle, index: Option<usize>) -> Result<RedactScan, String> {
    let png = current_background(&app, index)?;
    let t = Instant::now();
    let (detections, faces) = tauri::async_runtime::spawn_blocking(move || scan_png(&png)).await.map_err(|e| e.to_string())?.map_err(|e| loc(&app, &e))?;
    Ok(RedactScan { detections, faces_error: faces.err().map(|e| loc(&app, &e)), ms: capture::ms(t) })
}

/// Dados pessoais (texto e rostos) num PNG. Os rostos podem não existir no sistema: o erro vem à parte.
fn scan_png(png: &[u8]) -> Result<(Vec<redact::Detection>, Result<(), String>), String> {
    let img = image::load_from_memory(png).map_err(|e| e.to_string())?.to_rgba8();
    let lines = ocr::layout(img.width(), img.height(), img.as_raw())?;
    let mut detections = redact::detect(&lines);
    let faces = ocr::faces(img.width(), img.height(), img.as_raw()).map(|f| {
        detections.extend(f.into_iter().map(|rect| redact::Detection { category: "face", text: String::new(), rect }));
    });
    Ok((detections, faces))
}

/// Objeto «Ocultar» de uma deteção, como no editor: em coordenadas da página (fundo + `at`), com margem.
fn redact_object(d: &redact::Detection, at: (f64, f64), style: &str) -> Value {
    let [x, y, w, h] = d.rect;
    let m = (h * 0.2).max(3.0);
    json!({ "id": uuid::Uuid::new_v4().to_string(), "type": "blur", "mode": style, "strength": 12, "color": "#1C2024FF",
            "x": x + at.0 - m, "y": y + at.1 - m, "w": w + 2.0 * m, "h": h + 2.0 * m, "redact": d.category })
}

/// Substitui os objetos «Ocultar» automáticos de uma página pelos destas deteções; devolve quantos ficaram.
fn apply_redactions(page: &mut Value, detections: &[redact::Detection], style: &str) -> usize {
    let at = (page["background"]["at"][0].as_f64().unwrap_or(0.0), page["background"]["at"][1].as_f64().unwrap_or(0.0));
    let mut objects: Vec<Value> = page["objects"].as_array().cloned().unwrap_or_default().into_iter().filter(|o| o.get("redact").is_none()).collect();
    objects.extend(detections.iter().map(|d| redact_object(d, at, style)));
    page["objects"] = Value::Array(objects);
    detections.len()
}

/// Ocultar dados pessoais em várias capturas da biblioteca (`docs/11` P4): em cada página, os objetos
/// «Ocultar» automáticos anteriores dão lugar aos de uma procura nova (por isso repetir não duplica).
/// Fica de fora o documento aberto no Estúdio (o editor gravaria por cima) e as imagens soltas.
#[tauri::command]
async fn redact_items(app: AppHandle, ids: Vec<String>, style: String) -> Result<Value, String> {
    let style = match style.as_str() {
        "pixelate" | "blur" | "solid" => style,
        _ => "pixelate".to_string(),
    };
    let st = state(&app);
    let open_path = st.open_doc.lock().as_ref().map(|o| o.path.clone());
    let paths: Vec<PathBuf> = {
        let lib = st.library.lock();
        let lib = lib.as_ref().ok_or("biblioteca indisponível")?;
        ids.iter().take(200).filter_map(|id| lib.path_of(id)).collect()
    };
    let app2 = app.clone();
    let (docs, found, skipped) = tauri::async_runtime::spawn_blocking(move || -> Result<(usize, usize, usize), String> {
        let (mut docs, mut found, mut skipped) = (0, 0, 0);
        for path in paths {
            let is_doc = path.extension().map(|e| e == document::EXTENSION).unwrap_or(false);
            if !is_doc || open_path.as_deref() == Some(path.as_path()) {
                skipped += 1;
                continue;
            }
            let mut doc = Document::load(&path)?;
            let mut n = 0;
            for i in 0..doc.pages.len() {
                let asset = doc.pages[i].1["background"]["asset"].as_str().unwrap_or_default().to_string();
                let Some(png) = doc.assets.get(&asset).cloned() else { continue };
                let (detections, _) = scan_png(&png)?;
                n += apply_redactions(&mut doc.pages[i].1, &detections, &style);
            }
            found += n;
            docs += 1;
            queue_write(&app2, WriteJob::Save { path, doc: Box::new(doc) });
        }
        Ok((docs, found, skipped))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| loc(&app, &e))?;
    Ok(json!({ "docs": docs, "found": found, "skipped": skipped }))
}

#[derive(Serialize)]
struct TableOut {
    rows: Vec<Vec<String>>,
    csv: String,
    tsv: String,
}

/// Tabela do fundo (OCR-02), em CSV e TSV; `None` se o texto não tiver forma de tabela.
#[tauri::command]
async fn ocr_table_current(app: AppHandle, index: Option<usize>) -> Result<Option<TableOut>, String> {
    let lines = ocr_layout_current(app, index).await?;
    Ok(redact::table(&lines).map(|rows| TableOut { csv: redact::to_csv(&rows, ','), tsv: redact::to_csv(&rows, '\t'), rows }))
}

#[tauri::command]
fn clipboard_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

/// Guarda texto (tema ou presets exportados, PRE-02/ST-03) num ficheiro escolhido pelo utilizador.
#[tauri::command]
async fn save_text_file(app: AppHandle, name: String, content: String, filter: String, ext: String) -> Result<Option<String>, String> {
    let picked = app.dialog().file().add_filter(&filter, &[ext.as_str()]).set_file_name(format!("{}.{ext}", share::safe_name(&name))).blocking_save_file();
    let Some(p) = picked else { return Ok(None) };
    let path = p.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(Some(path.to_string_lossy().to_string()))
}

#[tauri::command]
async fn open_text_file(app: AppHandle, filter: String, ext: String) -> Result<Option<String>, String> {
    let picked = app.dialog().file().add_filter(&filter, &[ext.as_str()]).blocking_pick_file();
    let Some(p) = picked else { return Ok(None) };
    let path = p.into_path().map_err(|e| e.to_string())?;
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > 2 * 1024 * 1024 {
        return Err("ficheiro demasiado grande".into());
    }
    std::fs::read_to_string(&path).map(Some).map_err(|e| e.to_string())
}

/// Grava a imagem renderizada numa pasta de partilha temporária e devolve o caminho.
/// Partilha do sistema (P20): o menu do macOS com AirDrop, Mail, Mensagens, Notas, Fotografias…, junto
/// ao ponto (x, y em píxeis CSS da janela) onde se clicou. Cabeçalhos: x-name, x-x, x-y.
/// ponytail: no Windows (DataTransferManager) fica para quando o CI o puder compilar e ensaiar.
#[tauri::command]
async fn share_system(app: AppHandle, window: tauri::WebviewWindow, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    state(&app).policy.sharing().map_err(|e| loc(&app, &e))?;
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let name = header("x-name").unwrap_or_else(|| "recorte".into());
    let at = (header("x-x").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0), header("x-y").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0));
    let path = share_file(&app, png, &name)?;
    upload::record(&state(&app).data_dir, "system", &name, "", None);
    #[cfg(target_os = "macos")]
    {
        use objc2::AnyThread;
        use objc2_app_kit::{NSSharingServicePicker, NSWindow};
        use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};
        let ns = window.ns_window().map_err(|e| e.to_string())? as usize;
        let file = path.to_string_lossy().to_string();
        return sck::on_main(move |_| -> Result<(), String> {
            let w = unsafe { &*(ns as *const NSWindow) };
            let view = w.contentView().ok_or("janela sem vista")?;
            let url = NSURL::fileURLWithPath(&NSString::from_str(&file));
            let items = NSArray::from_retained_slice(&[objc2::rc::Retained::into_super(objc2::rc::Retained::into_super(url))]);
            let picker = unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items) };
            // As coordenadas da vista contam de baixo para cima; as do clique, de cima para baixo.
            let h = view.frame().size.height;
            let rect = NSRect::new(NSPoint::new(at.0, h - at.1), NSSize::new(1.0, 1.0));
            picker.showRelativeToRect_ofView_preferredEdge(rect, &view, NSRectEdge::MinY);
            // O menu fica aberto depois de esta função voltar: o seletor não pode ser libertado já.
            std::mem::forget(picker); // ponytail: um objeto pequeno por partilha
            Ok(())
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, at, path);
        Err("A partilha do sistema ainda não está disponível neste sistema.".into())
    }
}

fn share_file(app: &AppHandle, png: &[u8], name: &str) -> Result<PathBuf, String> {
    let dir = state(app).data_dir.join("partilha");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Limpeza simples: ficheiros de partilha com mais de um dia.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(86_400));
            if old.unwrap_or(false) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let path = dir.join(format!("{}.png", share::safe_name(name)));
    std::fs::write(&path, png).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Abre a imagem renderizada noutro programa (OUT-03). Cabeçalhos: x-name, x-program (codificado em URL).
#[tauri::command]
async fn share_open_with(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let name = header("x-name").unwrap_or_else(|| "recorte".into());
    let path = share_file(&app, png, &name)?;
    let program = header("x-program");
    share::open_with(&path, program.as_deref())?;
    upload::record(&state(&app).data_dir, "open", &name, program.as_deref().filter(|p| !p.is_empty()).unwrap_or("—"), None);
    Ok(())
}

/// Cria uma mensagem no cliente de e-mail predefinido com a imagem renderizada em anexo (OUT-04).
/// Cabeçalhos: x-name (codificado em URL). Devolve "opened" ou "cancelled".
#[tauri::command]
async fn share_email(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    let name = request.headers().get("x-name").and_then(|v| v.to_str().ok()).map(percent_decode).unwrap_or_else(|| "recorte".into());
    state(&app).policy.sharing().map_err(|e| loc(&app, &e))?;
    let path = share_file(&app, png, &name)?;
    let subject = if state(&app).lang.lock().as_str() == "en-US" { format!("Capture: {name}") } else { format!("Captura: {name}") };
    let out = tauri::async_runtime::spawn_blocking(move || email::compose(&path, &subject)).await.map_err(|e| e.to_string())?.map_err(|e| loc(&app, &e))?;
    if out != email::Outcome::Cancelled {
        upload::record(&state(&app).data_dir, "email", &name, "", None);
    }
    Ok(if out == email::Outcome::Cancelled { "cancelled".into() } else { "opened".into() })
}

// ---------------------------------------------------------------------------------------------
// Envio para servidores (OUT-06) e histórico de partilhas (OUT-08)
// ---------------------------------------------------------------------------------------------

/// Cria ou atualiza um destino. A palavra-passe (FTP) vai para o cofre do sistema, nunca para as
/// definições; `None` mantém a que já lá estava.
#[tauri::command]
fn dest_save(app: AppHandle, dest: upload::Destination, password: Option<String>) -> Result<upload::Destination, String> {
    state(&app).policy.sharing().map_err(|e| loc(&app, &e))?;
    let mut d = dest;
    upload::validate(&d).map_err(|e| loc(&app, &e))?;
    if d.id.trim().is_empty() {
        d.id = uuid::Uuid::new_v4().to_string();
    }
    if d.kind == upload::Kind::Ftp {
        if let Some(p) = password.filter(|p| !p.is_empty()) {
            upload::secret::set(&d.secret_key(), &p)?;
        }
    } else {
        upload::secret::delete(&d.secret_key());
    }
    let st = state(&app);
    let mut s = st.settings.lock();
    match s.destinations.iter_mut().find(|x| x.id == d.id) {
        Some(x) => *x = d.clone(),
        None => s.destinations.push(d.clone()),
    }
    st.store.save_settings(&s)?;
    Ok(d)
}

#[tauri::command]
fn dest_delete(app: AppHandle, id: String) -> Result<(), String> {
    let st = state(&app);
    let mut s = st.settings.lock();
    if let Some(d) = s.destinations.iter().find(|x| x.id == id) {
        upload::secret::delete(&d.secret_key());
    }
    s.destinations.retain(|x| x.id != id);
    st.store.save_settings(&s)
}

fn find_dest(app: &AppHandle, id: &str) -> Result<upload::Destination, String> {
    state(app).policy.sharing().map_err(|e| loc(app, &e))?; // teste e envio passam por aqui
    state(app).settings.lock().destinations.iter().find(|d| d.id == id).cloned().ok_or_else(|| "destino desconhecido".to_string())
}

/// Experimenta a ligação (FTP: entrar e mudar para a pasta; SFTP: `pwd`).
#[tauri::command]
async fn dest_test(app: AppHandle, id: String) -> Result<(), String> {
    let d = find_dest(&app, &id)?;
    tauri::async_runtime::spawn_blocking(move || match d.kind {
        upload::Kind::Ftp => upload::ftp_test(&d, &upload::secret::get(&d.secret_key()).unwrap_or_default()),
        upload::Kind::Sftp => upload::sftp_test(&d),
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| loc(&app, &e))
}

/// Envia a página renderizada (PNG no corpo) para um destino. Cabeçalhos: x-dest (id), x-name e
/// x-format (codificados em URL). Devolve o link público, se houver, ou o destino.
#[tauri::command]
async fn share_upload(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    let d = find_dest(&app, &header("x-dest").unwrap_or_default())?;
    let format: export::Format = serde_json::from_value(Value::String(header("x-format").unwrap_or_else(|| "png".into()))).map_err(|_| "formato desconhecido")?;
    let base = share::safe_name(&header("x-name").unwrap_or_else(|| "recorte".into()));
    let name = format!("{base}.{}", format.extension());
    let bytes = export::convert(png, format, 90)?;
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || send_bytes(&app2, &d, &name, &bytes)).await.map_err(|e| e.to_string())?.map_err(|e| loc(&app, &e))
}

/// Envia `bytes` com o nome `name` para um destino FTP/SFTP (bloqueia) e regista no histórico.
/// Devolve o link público, se houver, ou o destino.
fn send_bytes(app: &AppHandle, d: &upload::Destination, name: &str, bytes: &[u8]) -> Result<String, String> {
    let data_dir = state(app).data_dir.clone();
    match d.kind {
        upload::Kind::Ftp => upload::ftp_put(d, &upload::secret::get(&d.secret_key()).unwrap_or_default(), name, bytes)?,
        upload::Kind::Sftp => {
            let tmp = upload::temp_file(&data_dir, name, bytes)?;
            let r = upload::sftp_put(d, &tmp, name);
            if let Some(parent) = tmp.parent() {
                let _ = std::fs::remove_dir_all(parent);
            }
            r?
        }
    }
    let kind = if d.kind == upload::Kind::Ftp { "ftp" } else { "sftp" };
    let target = format!("{kind}://{}@{}/{}", d.user, d.host, d.dir.trim_matches('/'));
    let link = d.link(name);
    upload::record(&data_dir, kind, name, &target, link.clone());
    Ok(link.unwrap_or(target))
}

/// O que o destino automático entrega: a imagem capturada (PNG) ou o ficheiro de vídeo gravado.
enum OutData {
    Png(Vec<u8>),
    Video(PathBuf),
}

/// Destino automático do preset (P11), em segundo plano: uma cópia numa pasta e/ou o envio para um
/// destino FTP/SFTP. A imagem vai como foi capturada, sem os efeitos do preset (como a cópia para a
/// área de transferência). ponytail: o vídeo é lido inteiro para enviar; em blocos se pesar.
fn auto_output(app: &AppHandle, preset: &Preset, source_app: &str, data: OutData) {
    if preset.save_dir.trim().is_empty() && preset.send_to.is_none() {
        return;
    }
    let (app, preset) = (app.clone(), preset.clone());
    let base = presets::output_name(&preset.save_name, source_app, chrono::Local::now());
    std::thread::spawn(move || {
        let r = (|| -> Result<(), String> {
            let (ext, bytes) = match data {
                OutData::Png(png) => {
                    let f = if preset.save_format == "jpg" { export::Format::Jpg } else { export::Format::Png };
                    (f.extension(), export::convert(&png, f, 90)?)
                }
                OutData::Video(p) => ("mp4", std::fs::read(&p).map_err(|e| e.to_string())?),
            };
            if !preset.save_dir.trim().is_empty() {
                let dir = PathBuf::from(preset.save_dir.trim());
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let path = (1..1000)
                    .map(|n| dir.join(if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") }))
                    .find(|p| !p.exists())
                    .ok_or("demasiados ficheiros com o mesmo nome")?;
                std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                let _ = app.emit("capture:saved", path);
            }
            if let Some(id) = &preset.send_to {
                let d = find_dest(&app, id)?;
                let target = send_bytes(&app, &d, &format!("{base}.{ext}"), &bytes)?;
                let _ = app.emit("capture:sent", target);
            }
            Ok(())
        })();
        if let Err(e) = r {
            let _ = app.emit("capture:error", loc(&app, &e));
        }
    });
}

#[tauri::command]
fn share_history(app: AppHandle, limit: Option<usize>) -> Vec<upload::Entry> {
    upload::list(&state(&app).data_dir, limit.unwrap_or(500))
}

#[tauri::command]
fn share_history_clear(app: AppHandle) -> Result<(), String> {
    upload::clear(&state(&app).data_dir)
}

/// Mostra na pasta o documento aberto ou um item da biblioteca (OUT-05).
#[tauri::command]
fn reveal_in_folder(app: AppHandle, id: Option<String>) -> Result<(), String> {
    let st = state(&app);
    let path = match id {
        Some(id) => st.library.lock().as_ref().and_then(|l| l.path_of(&id)),
        None => st.open_doc.lock().as_ref().map(|o| o.path.clone()),
    }
    .ok_or("nada para mostrar")?;
    flush_writer(&app);
    share::reveal(&path)
}

/// Abre a janela de impressão com a imagem renderizada (OUT-03).
#[tauri::command]
async fn print_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    *state(&app).print_png.lock() = Some(png.clone());
    if let Some(w) = app.get_webview_window("print") {
        let _ = w.close();
    }
    WebviewWindowBuilder::new(&app, "print", WebviewUrl::App("print.html".into()))
        .title("Imprimir — Recorte")
        .inner_size(820.0, 640.0)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn print_payload(app: AppHandle) -> tauri::ipc::Response {
    tauri::ipc::Response::new(state(&app).print_png.lock().clone().unwrap_or_default())
}

#[tauri::command]
fn print_now(window: tauri::WebviewWindow) -> Result<(), String> {
    window.print().map_err(|e| e.to_string())
}

/// O Estúdio comunica o idioma efetivo (resolvido a partir de «auto») para as mensagens do núcleo.
#[tauri::command]
fn set_ui_lang(app: AppHandle, lang: String) {
    if lang == "pt-PT" || lang == "en-US" {
        *state(&app).lang.lock() = lang;
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: &'static str,
    platform: &'static str,
    selftest: bool,
    screen_permission: bool,
    hotkeys: Vec<(String, bool)>,
    config_dir: PathBuf,
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    let st = state(&app);
    let names: Vec<(String, bool)> = allowed_presets(&app)
        .iter()
        .filter_map(|p| p.hotkey.as_ref().map(|k| (format!("{}: {k}", p.name), st.hotkeys.lock().iter().any(|(_, id)| id == &p.id))))
        .collect();
    AppInfo {
        version: APP_VERSION,
        platform: std::env::consts::OS,
        selftest: st.selftest,
        screen_permission: screen_permission(false),
        hotkeys: names,
        config_dir: st.store.path().to_path_buf(),
    }
}

/// Abre um documento novo (já criado em memória): grava na biblioteca e mostra-o no Estúdio.
fn open_new_document(app: &AppHandle, doc: Document) -> PathBuf {
    let st = state(app);
    let path = new_library_path(&st.settings.lock().library_dir);
    queue_write(app, WriteJob::Save { path: path.clone(), doc: Box::new(doc.clone()) });
    *st.open_doc.lock() = Some(OpenDoc { path: path.clone(), doc });
    *st.selection_done.lock() = Some(Instant::now());
    let seq = st.seq.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = app.emit_to("studio", "studio:open", json!({ "path": path, "seq": seq, "fromCapture": false, "selftest": false }));
    path
}

// ---------------------------------------------------------------------------------------------
// Importar .snagx (OUT-10) e impressora virtual (OUT-09)
// ---------------------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportResult {
    path: String,
    pages: usize,
    skipped: usize,
}

/// Escolhe um documento .snagx, converte-o e abre-o no Estúdio (fica na biblioteca como .rcx).
#[tauri::command]
async fn import_snagx(app: AppHandle) -> Result<Option<ImportResult>, String> {
    let filter = i18n::tr(&lang(&app), "Documento de captura", "Capture document");
    let Some(p) = app.dialog().file().add_filter(&filter, &["snagx"]).blocking_pick_file() else { return Ok(None) };
    let path = p.into_path().map_err(|e| e.to_string())?;
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > 500 * 1024 * 1024 {
        return Err("ficheiro demasiado grande".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let r = tauri::async_runtime::spawn_blocking(move || snagx::import(&bytes, APP_VERSION)).await.map_err(|e| e.to_string())?.map_err(|e| loc(&app, &e))?;
    let pages = r.doc.pages.len();
    let skipped = r.skipped.values().sum();
    let out = open_new_document(&app, r.doc);
    Ok(Some(ImportResult { path: out.to_string_lossy().to_string(), pages, skipped }))
}

/// Converte cada trabalho da impressora num documento da biblioteca (uma página por página do PDF).
fn start_printer_watch(app: &AppHandle) {
    if state(app).printer_watch.swap(true, Ordering::SeqCst) {
        return;
    }
    let app2 = app.clone();
    printer::watch(state(app).data_dir.clone(), move |job| {
        let r = (|| -> Result<(), String> {
            let pages = printer::pdf_to_images_isolated(&job, 3000, &state(&app2).data_dir.join("tmp"))?;
            let source = Source { app: i18n::tr(&lang(&app2), "Impressora Recorte", "Recorte printer"), ..Default::default() };
            let first = &pages[0];
            let mut doc = Document::from_capture(&Rgba { width: first.width(), height: first.height(), data: first.as_raw() }, 2.0, None, source, APP_VERSION)?;
            for p in &pages[1..] {
                doc.add_page(&Rgba { width: p.width(), height: p.height(), data: p.as_raw() }, 2.0, Vec::new())?;
            }
            let path = new_library_path(&state(&app2).settings.lock().library_dir);
            queue_write(&app2, WriteJob::Save { path: path.clone(), doc: Box::new(doc) });
            let _ = app2.emit("capture:done", json!({ "path": path, "copied": false, "printed": pages.len() }));
            Ok(())
        })();
        if let Err(e) = r {
            let _ = app2.emit("capture:error", loc(&app2, &e));
        }
        let _ = std::fs::remove_file(&job);
    });
}

/// DLL das miniaturas: variável `RECORTE_THUMBS_DLL` (desenvolvimento e autoteste), recursos da app
/// ou ao lado do executável.
fn thumbs_dll(app: &AppHandle) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RECORTE_THUMBS_DLL").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let res = app.path().resource_dir().ok().map(|d| d.join(thumbs::DLL)).filter(|p| p.is_file());
    res.or_else(|| std::env::current_exe().ok()?.parent().map(|d| d.join(thumbs::DLL)).filter(|p| p.is_file()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ThumbsStatus {
    available: bool,
    enabled: bool,
}

#[tauri::command]
fn thumbs_status(app: AppHandle) -> ThumbsStatus {
    ThumbsStatus { available: cfg!(windows) && thumbs_dll(&app).is_some(), enabled: thumbs::registered().is_some() }
}

#[tauri::command]
fn thumbs_setup(app: AppHandle, enable: bool) -> Result<bool, String> {
    if enable {
        let dll = thumbs_dll(&app).ok_or("a biblioteca das miniaturas não foi encontrada")?;
        let copy = thumbs::installed_copy(&dll, &state(&app).data_dir, APP_VERSION).map_err(|e| loc(&app, &e))?;
        thumbs::register(&copy).map_err(|e| loc(&app, &e))?;
    } else {
        thumbs::unregister();
    }
    Ok(thumbs::registered().is_some())
}

/// Autoteste das miniaturas (Windows): regista a DLL, cria um .rcx com uma cor conhecida e pede ao
/// próprio Windows a miniatura (o mesmo caminho que o Explorador usa); no fim repõe o registo anterior.
fn selftest_thumbs(app: &AppHandle) -> Value {
    if !cfg!(windows) {
        return json!({ "skipped": "só Windows" });
    }
    let Some(dll) = thumbs_dll(app) else { return json!({ "skipped": "biblioteca das miniaturas não compilada (app/thumbs)" }) };
    let run = || -> Result<Value, String> {
        let before = thumbs::registered();
        let dll = thumbs::installed_copy(&dll, &state(app).data_dir, APP_VERSION)?;
        thumbs::register(&dll)?;
        let dir = state(app).data_dir.join("miniaturas-autoteste");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("ensaio-{}.rcx", uuid::Uuid::new_v4()));
        let img = image::RgbaImage::from_pixel(400, 300, image::Rgba([12, 150, 220, 255]));
        let mut doc = Document::from_capture(&Rgba { width: 400, height: 300, data: img.as_raw() }, 1.0, None, Source::default(), APP_VERSION)?;
        doc.save(&path)?;
        // Dois caminhos: direto ao handler pelo CLSID (registo + DLL) e pela shell (o que o Explorador faz).
        let p2 = path.clone();
        let (direct, shell) = std::thread::spawn(move || {
            #[cfg(windows)]
            return (thumbs::direct_thumbnail(&p2, 96), thumbs::shell_thumbnail(&p2, 96));
            #[cfg(not(windows))]
            return (Err::<(u32, u32, Vec<u8>), String>("só Windows".into()), Err::<(u32, u32, Vec<u8>), String>("só Windows".into()));
        })
        .join()
        .unwrap_or_else(|_| (Err("falhou".into()), Err("falhou".into())));
        match before {
            Some(b) if b != dll => { let _ = thumbs::register(&b); }
            Some(_) => {}
            None => thumbs::unregister(),
        }
        let _ = std::fs::remove_dir_all(&dir);
        let check = |r: &Result<(u32, u32, Vec<u8>), String>| -> Value {
            match r {
                Ok((w, h, px)) => {
                    let i = (((h / 2) * w + w / 2) * 4) as usize;
                    let c = [px[i], px[i + 1], px[i + 2]];
                    let ok = (c[0] as i32 - 12).abs() < 20 && (c[1] as i32 - 150).abs() < 20 && (c[2] as i32 - 220).abs() < 20 && *w == 96;
                    json!({ "size": [w, h], "center": c, "pass": ok })
                }
                Err(e) => json!({ "error": e, "pass": false }),
            }
        };
        let (d, s) = (check(&direct), check(&shell));
        // Passa se o handler responde certo pelo CLSID; a via da shell só falha onde não há Explorador.
        let pass = d["pass"] == true;
        Ok(json!({ "direct": d, "shell": s, "pass": pass }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

/// Autoteste do caminho da impressora (Windows e macOS): um PDF de duas páginas feito pela app é convertido
/// pelo processo filho, como numa impressão real (sem instalar a impressora).
fn selftest_printer(app: &AppHandle) -> Value {
    if !cfg!(any(windows, target_os = "macos")) {
        return json!({ "skipped": "só Windows" });
    }
    let run = || -> Result<Value, String> {
        let a = image::RgbaImage::from_pixel(400, 300, image::Rgba([220, 40, 40, 255]));
        let b = image::RgbaImage::from_pixel(200, 400, image::Rgba([40, 80, 220, 255]));
        let pdf = export::pdf_pages(&[(a, Vec::new()), (b, Vec::new())], 90)?;
        let dir = state(app).data_dir.join("tmp");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("impressao-{}.pdf", uuid::Uuid::new_v4()));
        std::fs::write(&path, pdf).map_err(|e| e.to_string())?;
        let t = Instant::now();
        let pages = printer::pdf_to_images_isolated(&path, 3000, &dir);
        let _ = std::fs::remove_file(&path);
        let pages = pages?;
        let ratio = |i: &image::RgbaImage| i.width() as f64 / i.height() as f64;
        let ok = pages.len() == 2 && (ratio(&pages[0]) - 4.0 / 3.0).abs() < 0.02 && (ratio(&pages[1]) - 0.5).abs() < 0.02;
        Ok(json!({ "pages": pages.len(), "sizes": pages.iter().map(|p| [p.width(), p.height()]).collect::<Vec<_>>(), "ms": capture::ms(t), "pass": ok }))
    };
    run().unwrap_or_else(|e| json!({ "error": e, "pass": false }))
}

/// Barra de captura: ajusta a largura da janela ao conteúdo, sem passar da largura do ecrã.
#[tauri::command]
fn hud_fit(app: AppHandle, width: f64) {
    if let Some(w) = app.get_webview_window("hud") {
        let max = w.current_monitor().ok().flatten().map(|m| m.size().width as f64 / m.scale_factor() - 40.0).unwrap_or(1400.0);
        let h = w.inner_size().ok().zip(w.scale_factor().ok()).map(|(s, k)| s.height as f64 / k).unwrap_or(64.0);
        let _ = w.set_size(tauri::LogicalSize::new(width.clamp(320.0, max.max(320.0)), h));
    }
}

/// Espera sem bloquear o executor assíncrono.
async fn tokio_sleep(ms: u64) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(ms))).await;
}

/// Mostra o Estúdio (restaura-o se estiver minimizado) e põe-no em primeiro plano — botão da barra
/// de captura. As páginas não têm permissão para mostrar ou focar outras janelas.
#[tauri::command]
fn show_studio(app: AppHandle) -> Result<(), String> {
    let w = app.get_webview_window("studio").ok_or("o Estúdio não está disponível")?;
    w.show().map_err(|e| e.to_string())?;
    let _ = w.unminimize();
    w.set_focus().map_err(|e| e.to_string())
}

#[tauri::command]
fn printer_status() -> bool {
    printer::installed()
}

/// Instala ou remove a impressora virtual (Windows: pede autorização de administrador; macOS: o serviço
/// de PDF na pasta pessoal).
#[tauri::command]
async fn printer_setup(app: AppHandle, install: bool) -> Result<bool, String> {
    let data_dir = state(&app).data_dir.clone();
    let port = printer::port_file(&data_dir);
    std::fs::create_dir_all(port.parent().unwrap_or(&data_dir)).map_err(|e| e.to_string())?;
    let scratch = data_dir.join("tmp");
    tauri::async_runtime::spawn_blocking(move || printer::setup(install, &port, &scratch)).await.map_err(|e| e.to_string())?.map_err(|e| loc(&app, &e))?;
    let now = printer::installed();
    if now {
        start_printer_watch(&app);
    }
    Ok(now)
}

/// CAP-09: cria uma captura nova a partir da imagem que está na área de transferência.
#[tauri::command]
async fn import_clipboard(app: AppHandle) -> Result<String, String> {
    let img = app.clipboard().read_image().map_err(|_| loc(&app, "A área de transferência não tem nenhuma imagem."))?;
    let doc = Document::from_capture(
        &Rgba { width: img.width(), height: img.height(), data: img.rgba() },
        1.0,
        None,
        Source { app: "Área de transferência".into(), ..Default::default() },
        APP_VERSION,
    )?;
    Ok(open_new_document(&app, doc).to_string_lossy().to_string())
}

/// Barra de menus nativa do macOS (P22), na língua da interface. Os itens `m:<ação>` chegam ao Estúdio
/// como `menu:action`; os atalhos são os do Estúdio (com a página a tratar a tecla, o menu não repete a ação).
#[cfg(target_os = "macos")]
fn app_menu(app: &AppHandle, ui: &str) -> tauri::Result<Menu<tauri::Wry>> {
    use tauri::menu::{Submenu, SubmenuBuilder};
    let tr = |pt: &str, en: &str| i18n::tr(ui, pt, en);
    let it = |id: &str, pt: &str, en: &str, acc: Option<&str>| MenuItem::with_id(app, format!("m:{id}"), tr(pt, en), true, acc);
    let sub = |pt: &str, en: &str| SubmenuBuilder::new(app, tr(pt, en));
    let tools: Submenu<tauri::Wry> = {
        let mut b = sub("Ferramentas", "Tools");
        for (id, pt, en, key) in [
            ("select", "Selecionar", "Select", "V"), ("arrow", "Seta", "Arrow", "A"), ("line", "Linha", "Line", "L"), ("rect", "Retângulo", "Rectangle", "R"),
            ("ellipse", "Elipse", "Ellipse", "E"), ("polygon", "Polígono", "Polygon", "O"), ("text", "Texto", "Text", "T"), ("callout", "Balão", "Callout", "K"),
            ("step", "Passo", "Step", "S"), ("highlight", "Realce", "Highlight", "H"), ("blur", "Ocultar", "Hide", "B"), ("magnify", "Lupa", "Magnifier", "M"),
            ("spotlight", "Destaque", "Spotlight", "D"), ("pen", "Caneta", "Pen", "P"), ("stamp", "Carimbo", "Stamp", "G"), ("pixsel", "Seleção de píxeis", "Pixel selection", "Q"),
            ("fill", "Balde", "Fill", "F"), ("eraser", "Borracha", "Eraser", "W"), ("erase", "Apagar", "Erase", "X"), ("smartmove", "Mover inteligente", "Smart move", "J"),
            ("textedit", "Editar texto da imagem", "Edit image text", "Y"), ("crop", "Recortar", "Crop", "C"), ("cutout", "Cortar fora", "Cut out", "U"),
        ] {
            // Sem atalho no menu (uma tecla sozinha apanharia a escrita); a tecla vai no nome.
            b = b.item(&MenuItem::with_id(app, format!("m:tool:{id}"), format!("{} ({key})", tr(pt, en)), true, None::<&str>)?);
        }
        b.build()?
    };
    let recorte = sub("Recorte", "Recorte")
        .item(&PredefinedMenuItem::about(app, Some(&tr("Acerca do Recorte", "About Recorte")), None)?)
        .separator()
        .item(&it("settings", "Definições…", "Settings…", Some("CmdOrCtrl+,"))?)
        .separator()
        .item(&PredefinedMenuItem::services(app, Some(&tr("Serviços", "Services")))?)
        .separator()
        .item(&PredefinedMenuItem::hide(app, Some(&tr("Esconder o Recorte", "Hide Recorte")))?)
        .item(&PredefinedMenuItem::hide_others(app, Some(&tr("Esconder as outras", "Hide Others")))?)
        .item(&PredefinedMenuItem::show_all(app, Some(&tr("Mostrar tudo", "Show All")))?)
        .separator()
        .item(&it("quit", "Sair do Recorte", "Quit Recorte", Some("CmdOrCtrl+Q"))?)
        .build()?;
    let file = sub("Ficheiro", "File")
        .item(&it("capture", "Capturar…", "Capture…", None)?)
        .item(&it("newimage", "Imagem nova…", "New Image…", Some("CmdOrCtrl+N"))?)
        .item(&it("clipboard", "Nova a partir da área de transferência", "New from Clipboard", None)?)
        .item(&it("webcam", "Imagem da webcam…", "Webcam Image…", None)?)
        .item(&it("templates", "Modelos…", "Templates…", None)?)
        .item(&it("importdoc", "Importar documento…", "Import Document…", None)?)
        .separator()
        .item(&it("exportpng", "Exportar como PNG", "Export as PNG", Some("CmdOrCtrl+S"))?)
        .item(&it("exportmenu", "Exportar…", "Export…", None)?)
        .item(&it("duplicate", "Duplicar", "Duplicate", None)?)
        .item(&it("revealinlib", "Mostrar na biblioteca", "Show in Library", Some("CmdOrCtrl+L"))?)
        .item(&it("reveal", "Mostrar no Finder", "Show in Finder", None)?)
        .separator()
        .item(&it("print", "Imprimir…", "Print…", Some("CmdOrCtrl+P"))?)
        .item(&PredefinedMenuItem::close_window(app, Some(&tr("Fechar janela", "Close Window")))?)
        .build()?;
    let edit = sub("Editar", "Edit")
        .item(&it("undo", "Desfazer", "Undo", Some("CmdOrCtrl+Z"))?)
        .item(&it("redo", "Refazer", "Redo", Some("CmdOrCtrl+Shift+Z"))?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, Some(&tr("Cortar", "Cut")))?)
        .item(&PredefinedMenuItem::copy(app, Some(&tr("Copiar", "Copy")))?)
        .item(&PredefinedMenuItem::paste(app, Some(&tr("Colar", "Paste")))?)
        .item(&it("pasteinplace", "Colar no mesmo lugar", "Paste in Place", Some("CmdOrCtrl+Shift+V"))?)
        .item(&it("pastestyle", "Colar com o estilo atual", "Paste with Current Style", Some("CmdOrCtrl+Alt+Shift+V"))?)
        .item(&PredefinedMenuItem::select_all(app, Some(&tr("Selecionar tudo", "Select All")))?)
        .separator()
        .item(&it("copyimage", "Copiar a imagem", "Copy Image", Some("CmdOrCtrl+Shift+C"))?)
        .item(&it("ocr", "Extrair o texto…", "Extract Text…", Some("CmdOrCtrl+Shift+T"))?)
        .item(&it("revert", "Reverter para o original", "Revert to Original", None)?)
        .separator()
        .item(&it("find", "Procurar capturas", "Find Captures", Some("CmdOrCtrl+F"))?)
        .build()?;
    let image = sub("Imagem", "Image")
        .item(&tools)
        .separator()
        .item(&it("rotl", "Rodar 90° para a esquerda", "Rotate 90° Left", None)?)
        .item(&it("rotr", "Rodar 90° para a direita", "Rotate 90° Right", None)?)
        .item(&it("fliph", "Espelhar na horizontal", "Flip Horizontally", None)?)
        .item(&it("flipv", "Espelhar na vertical", "Flip Vertically", None)?)
        .item(&it("trim", "Aparar margens", "Trim Margins", None)?)
        .item(&it("addmargin", "Acrescentar margem", "Add Margin", None)?)
        .item(&it("selinvert", "Inverter a seleção", "Invert Selection", Some("CmdOrCtrl+Shift+I"))?)
        .separator()
        .item(&it("group", "Agrupar", "Group", Some("CmdOrCtrl+G"))?)
        .item(&it("ungroup", "Desagrupar", "Ungroup", Some("CmdOrCtrl+Shift+G"))?)
        .item(&it("flatten", "Achatar", "Flatten", None)?)
        .item(&it("unflatten", "Desachatar", "Unflatten", None)?)
        .separator()
        .item(&it("redactscan", "Procurar dados pessoais", "Find Personal Data", None)?)
        .build()?;
    let video = sub("Vídeo", "Video")
        .item(&it("play", "Reproduzir ou pausar", "Play or Pause", None)?)
        .item(&it("frame", "Fotograma como imagem", "Frame as Image", None)?)
        .item(&it("gif", "Criar GIF…", "Create GIF…", None)?)
        .item(&it("silent", "Cópia sem som", "Silent Copy", None)?)
        .build()?;
    let text = sub("Texto", "Text")
        .item(&it("bold", "Negrito", "Bold", Some("CmdOrCtrl+B"))?)
        .item(&it("italic", "Itálico", "Italic", Some("CmdOrCtrl+I"))?)
        .item(&it("underline", "Sublinhado", "Underline", Some("CmdOrCtrl+U"))?)
        .item(&it("strike", "Rasurado", "Strikethrough", None)?)
        .separator()
        .item(&it("align:left", "Alinhar à esquerda", "Align Left", None)?)
        .item(&it("align:center", "Centrar", "Center", None)?)
        .item(&it("align:right", "Alinhar à direita", "Align Right", None)?)
        .build()?;
    let share = sub("Partilhar", "Share")
        .item(&it("share:system", "Partilhar com o sistema…", "Share with the System…", None)?)
        .item(&it("share:email", "Enviar por e-mail", "Send by Email", None)?)
        .item(&it("share:openwith", "Abrir com…", "Open With…", None)?)
        .separator()
        .item(&it("share:history", "Histórico de partilhas…", "Sharing History…", None)?)
        .build()?;
    let view = sub("Ver", "View")
        .item(&it("view:library", "Biblioteca", "Library", Some("CmdOrCtrl+Alt+1"))?)
        .item(&it("view:editor", "Editor", "Editor", Some("CmdOrCtrl+Alt+2"))?)
        .separator()
        .item(&it("zoomfit", "Ajustar à janela", "Zoom to Fit", Some("CmdOrCtrl+0"))?)
        .item(&it("zoom100", "Tamanho real", "Actual Size", Some("CmdOrCtrl+1"))?)
        .item(&it("zoomin", "Ampliar", "Zoom In", Some("CmdOrCtrl+="))?)
        .item(&it("zoomout", "Reduzir", "Zoom Out", Some("CmdOrCtrl+-"))?)
        .separator()
        .item(&it("capturebar", "Mostrar a barra de captura", "Show Capture Bar", None)?)
        .item(&PredefinedMenuItem::fullscreen(app, Some(&tr("Ecrã inteiro", "Full Screen")))?)
        .build()?;
    let window = sub("Janela", "Window")
        .item(&PredefinedMenuItem::minimize(app, Some(&tr("Minimizar", "Minimize")))?)
        .item(&PredefinedMenuItem::maximize(app, Some(&tr("Zoom", "Zoom")))?)
        .separator()
        .item(&it("studio", "Estúdio", "Studio", None)?)
        .build()?;
    let help = sub("Ajuda", "Help")
        .item(&it("help", "Ajuda do Recorte", "Recorte Help", Some("F1"))?)
        .build()?;
    Menu::with_items(app, &[&recorte, &file, &edit, &image, &video, &text, &share, &view, &window, &help])
}

/// Ações da barra de menus (P22): as do núcleo aqui; as outras vão para o Estúdio, que se mostra.
fn on_app_menu(app: &AppHandle, id: &str) {
    let Some(action) = id.strip_prefix("m:") else { return };
    match action {
        "quit" => return quit_gracefully(app),
        "capture" => return begin_capture(app, "tudo"),
        "capturebar" => {
            if let Some(w) = app.get_webview_window("hud") {
                let _ = w.show();
            }
            return;
        }
        "duplicate" => {
            let path = state(app).open_doc.lock().as_ref().map(|o| o.path.clone());
            if let Some(p) = path {
                flush_writer(app);
                if let Err(e) = library_duplicate(app.clone(), library::item_id(&p)) {
                    let _ = app.emit("capture:error", e);
                }
            }
            return;
        }
        "reveal" => {
            let _ = reveal_in_folder(app.clone(), None);
            return;
        }
        _ => {}
    }
    let _ = show_studio(app.clone());
    let _ = app.emit_to("studio", "menu:action", action);
}

/// Imagem nova em branco (P17): `width` × `height` px com a cor `#RRGGBBAA` (`#00000000` = transparente).
#[tauri::command]
fn new_blank_image(app: AppHandle, width: u32, height: u32, color: String) -> Result<String, String> {
    if !(1..=10_000).contains(&width) || !(1..=10_000).contains(&height) {
        return Err(loc(&app, "A imagem nova tem de ter entre 1 e 10 000 px de cada lado."));
    }
    let hex = color.trim_start_matches('#');
    let byte = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
    let px = [byte(0).unwrap_or(255), byte(2).unwrap_or(255), byte(4).unwrap_or(255), byte(6).unwrap_or(255)];
    let data: Vec<u8> = px.iter().copied().cycle().take((width * height * 4) as usize).collect();
    let source = Source { app: i18n::tr(&lang(&app), "Imagem nova", "New image"), ..Default::default() };
    let doc = Document::from_capture(&Rgba { width, height, data: &data }, 1.0, None, source, APP_VERSION)?;
    Ok(open_new_document(&app, doc).to_string_lossy().to_string())
}

/// PLT-03: abre o painel de privacidade «Gravação do ecrã» do macOS (noutros sistemas não faz nada).
#[tauri::command]
fn open_privacy_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// O macOS só aplica a permissão de Gravação do ecrã depois de a app reiniciar.
#[tauri::command]
fn restart_app(app: AppHandle) {
    flush_writer(&app);
    app.restart();
}

/// Antes de sair: pára e guarda o que estiver a capturar (vídeo, passos, captura periódica ou com
/// rolagem). Sair a meio não deixa um MP4 sem índice nem perde as capturas já feitas. Chamar fora do
/// runtime assíncrono (usa `block_on`).
fn finish_captures(app: &AppHandle) {
    let st = state(app);
    if st.video.lock().is_some() {
        let _ = tauri::async_runtime::block_on(rec_stop(app.clone(), false));
    }
    let stop = |c: &AtomicU8| c.compare_exchange(scrollcap::RUNNING, scrollcap::STOP, Ordering::SeqCst, Ordering::SeqCst).is_ok();
    if stop(&st.steps_ctl) | stop(&st.scroll_stop) {
        let until = Instant::now() + Duration::from_secs(10);
        while st.busy.load(Ordering::SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

static QUITTING: AtomicBool = AtomicBool::new(false);

/// Sai depois de guardar as capturas em curso, de o Estúdio gravar alterações pendentes e de o escritor
/// esvaziar a fila (NF-07). Também para o Cmd+Q, a Dock e o fim da sessão (`ExitRequested`).
fn quit_gracefully(app: &AppHandle) {
    if QUITTING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        finish_captures(&app);
        let _ = app.emit_to("studio", "studio:flush", ());
        std::thread::sleep(Duration::from_millis(900));
        flush_writer(&app);
        app.exit(0);
    });
}

/// Erros de JavaScript das páginas, reencaminhados para o stderr do processo (diagnóstico).
#[tauri::command]
fn log_js(window: tauri::Window, message: String) {
    eprintln!("[js:{}] {}", window.label(), message.chars().take(2000).collect::<String>());
}

/// Presets que a política deixa usar (sem os de vídeo, se o vídeo estiver desligado).
fn allowed_presets(app: &AppHandle) -> Vec<Preset> {
    let st = state(app);
    let mut list = presets::localized(&st.presets.lock(), &lang(app));
    list.retain(|p| p.mode != Mode::Video || st.policy.video().is_ok());
    list
}

#[tauri::command]
fn presets_get(app: AppHandle) -> Vec<Preset> {
    allowed_presets(&app)
}

// ---------------------------------------------------------------------------------------------
// Claude pela API (opcional): texto dos passos, título e etiquetas
// ---------------------------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AiStatus {
    enabled: bool,
    has_key: bool,
    /// Desligado pela organização (`disableAi`).
    managed: bool,
    model: &'static str,
}

#[tauri::command]
fn ai_status(app: AppHandle) -> AiStatus {
    let st = state(&app);
    let enabled = st.settings.lock().ai_enabled;
    AiStatus { enabled, has_key: claude::key().is_some(), managed: st.policy.ai().is_err(), model: claude::MODEL }
}

/// Guarda a chave no cofre do sistema (vazia: apaga).
#[tauri::command]
fn ai_set_key(app: AppHandle, key: String) -> Result<(), String> {
    state(&app).policy.ai().map_err(|e| loc(&app, &e))?;
    claude::set_key(Some(&key)).map_err(|e| loc(&app, &e))
}

/// Antes de cada pedido: a organização permite, a opção está ligada e há chave.
fn ai_allowed(app: &AppHandle) -> Result<(), String> {
    let st = state(app);
    st.policy.ai().map_err(|e| loc(app, &e))?;
    if !st.settings.lock().ai_enabled {
        return Err(loc(app, "O Claude está desligado nas Definições."));
    }
    Ok(())
}

async fn ai_call(app: &AppHandle, body: Value) -> Result<Value, String> {
    ai_allowed(app)?;
    let r = tauri::async_runtime::spawn_blocking(move || claude::call(&body)).await.map_err(|e| e.to_string())?;
    r.map_err(|e| loc(app, &e))
}

/// «Testar ligação»: não exige a opção ligada (para se poder testar antes de a ligar).
#[tauri::command]
async fn ai_test(app: AppHandle) -> Result<String, String> {
    state(&app).policy.ai().map_err(|e| loc(&app, &e))?;
    let r = tauri::async_runtime::spawn_blocking(|| claude::call(&claude::test_body())).await.map_err(|e| e.to_string())?;
    r.map(|_| claude::MODEL.to_string()).map_err(|e| loc(&app, &e))
}

/// Texto dos passos (corpo: PNG de cada página, `pack_blobs`; `x-notes`: textos atuais em JSON). Devolve
/// um texto por página (vazio onde o Claude não respondeu). Guias grandes vão em vários pedidos.
#[tauri::command]
async fn ai_step_texts(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<Vec<String>, String> {
    let InvokeBody::Raw(body) = request.body() else { return Err("corpo binário esperado".into()) };
    let notes: Vec<String> = request.headers().get("x-notes").and_then(|v| v.to_str().ok()).map(percent_decode).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let pngs = unpack_pngs(body)?;
    ai_allowed(&app)?;
    let lang = lang(&app);
    let mut out = Vec::new();
    for (k, chunk) in pngs.chunks(claude::STEPS_PER_REQUEST).enumerate() {
        let images = chunk.iter().map(|p| claude::image_block(p)).collect::<Result<Vec<_>, _>>()?;
        let hints: Vec<String> = (0..chunk.len()).map(|i| notes.get(k * claude::STEPS_PER_REQUEST + i).cloned().unwrap_or_default()).collect();
        let v = ai_call(&app, claude::steps_body(images, &hints, &lang)).await?;
        out.extend(claude::steps_from(&v, chunk.len()));
    }
    Ok(out)
}

#[derive(Serialize)]
struct AiDescription {
    title: String,
    tags: Vec<String>,
}

/// Título e etiquetas sugeridos para a imagem (corpo: PNG; `x-app`: aplicação de origem).
#[tauri::command]
async fn ai_describe(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<AiDescription, String> {
    let InvokeBody::Raw(png) = request.body() else { return Err("corpo binário esperado".into()) };
    let hint = request.headers().get("x-app").and_then(|v| v.to_str().ok()).map(percent_decode).unwrap_or_default();
    ai_allowed(&app)?;
    let body = claude::describe_body(claude::image_block(png)?, &hint, &lang(&app));
    let (title, tags) = claude::describe_from(&ai_call(&app, body).await?);
    Ok(AiDescription { title, tags })
}

/// Anotar por frase: o fundo da página e as linhas do OCR vão ao Claude, que devolve as anotações com o
/// alvo numa linha (posição exata) ou numa caixa aproximada. Devolve os alvos em píxeis do fundo.
#[tauri::command]
async fn ai_annotate(app: AppHandle, index: Option<usize>, instruction: String) -> Result<Vec<claude::Annotation>, String> {
    ai_allowed(&app)?;
    let instruction: String = instruction.trim().chars().take(500).collect();
    if instruction.is_empty() {
        return Err(loc(&app, "Escreva o que quer anotar."));
    }
    let png = current_background(&app, index)?;
    let (img, lines) = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let img = image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8();
        // Sem OCR (p. ex. noutro sistema): as anotações vêm todas por caixa aproximada.
        let lines = ocr::layout(img.width(), img.height(), img.as_raw()).unwrap_or_default();
        let block = claude::image_block(&png)?;
        Ok(((img.width() as f64, img.height() as f64, block), lines))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| loc(&app, &e))?;
    let (w, h, block) = img;
    let norm: Vec<(String, [f64; 4])> = lines.iter().map(|l| (l.text.clone(), [l.rect[0] / w, l.rect[1] / h, l.rect[2] / w, l.rect[3] / h])).collect();
    let v = ai_call(&app, claude::annotate_body(block, &norm, &instruction, &lang(&app))).await?;
    Ok(claude::annotations_from(&v, &lines, w, h))
}

/// Traduzir a captura: o fundo e as linhas do OCR vão ao Claude; devolve as linhas que mudam, com a posição
/// da original em píxeis do fundo (o editor tapa a original e escreve a tradução por cima).
#[tauri::command]
async fn ai_translate(app: AppHandle, index: Option<usize>, target: String) -> Result<Vec<claude::Translated>, String> {
    ai_allowed(&app)?;
    let target: String = target.trim().chars().take(60).collect();
    if target.is_empty() {
        return Err(loc(&app, "Escolha a língua da tradução."));
    }
    let png = current_background(&app, index)?;
    let (block, lines) = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let img = image::load_from_memory(&png).map_err(|e| e.to_string())?.to_rgba8();
        let lines = ocr::layout(img.width(), img.height(), img.as_raw())?;
        Ok((claude::image_block(&png)?, lines))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| loc(&app, &e))?;
    if lines.is_empty() {
        return Err(loc(&app, "Não há texto reconhecido nesta imagem."));
    }
    let texts: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
    let v = ai_call(&app, claude::translate_body(block, &texts, &target, &lang(&app))).await?;
    Ok(claude::translations_from(&v, &lines))
}

/// Regras da organização, para a interface fixar as opções e esconder o que não está disponível.
#[tauri::command]
fn policy_get(app: AppHandle) -> policy::Policy {
    state(&app).policy.clone()
}

#[tauri::command]
fn presets_set(app: AppHandle, presets: Vec<Preset>) -> Result<Vec<(String, bool)>, String> {
    let mut presets = presets::delocalized(&presets, &lang(&app));
    let st = state(&app);
    // Os presets de vídeo escondidos pela política continuam guardados.
    if st.policy.video().is_err() {
        presets.extend(st.presets.lock().iter().filter(|p| p.mode == Mode::Video).cloned());
    }
    st.store.save_presets(&presets)?;
    *st.presets.lock() = presets;
    let report = register_hotkeys(&app);
    let _ = app.emit("presets:changed", ());
    Ok(report)
}

#[tauri::command]
fn settings_get(state: State<'_, AppState>) -> Settings {
    state.settings.lock().clone()
}

#[tauri::command]
async fn settings_set(app: AppHandle, settings: Settings) -> Result<(), String> {
    let st = state(&app);
    let mut settings = settings;
    st.policy.apply(&mut settings); // os valores fixados pela organização não mudam
    st.store.save_settings(&settings)?;
    let lib_changed = st.settings.lock().library_dir != settings.library_dir;
    *st.settings.lock() = settings.clone();
    if lib_changed {
        let db = st.data_dir.join("library.sqlite");
        let mut lib = Library::open(&db, settings.library_dir.clone())?;
        lib.scan()?;
        *st.library.lock() = Some(lib);
        let _ = app.emit("library:changed", Value::Null);
    }
    if let Some(h) = app.get_webview_window("hud") {
        let _ = if settings.show_capture_bar { h.show() } else { h.hide() };
    }
    Ok(())
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog().file().blocking_pick_folder().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().to_string())
}

/// Autoteste: o Estúdio pede a próxima iteração ou o relatório final.
#[tauri::command]
fn selftest_next(app: AppHandle) {
    let st = state(&app);
    let t = st.timings.lock().clone();
    let n = {
        let mut r = st.selftest_runs.lock();
        r.push(t);
        r.len()
    };
    if n <= SELFTEST_RUNS {
        // 3 ciclos de região e, no fim, 1 captura de todos os ecrãs (CAP-03).
        let preset = if n < SELFTEST_RUNS { "regiao" } else { "todos" };
        let app2 = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            begin_capture(&app2, preset);
        });
    } else {
        let app2 = app.clone();
        std::thread::spawn(move || finish_selftest(&app2));
    }
}

// ---------------------------------------------------------------------------------------------
// Protocolo `frame://` — imagens para as páginas (sem base64 no IPC)
//   frozen.png        ecrã congelado (camada de seleção)
//   asset/<sha>.png   recurso do documento aberto
//   thumb/<id>        miniatura da biblioteca
// ---------------------------------------------------------------------------------------------

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Serve um ficheiro de vídeo com suporte a `Range` (o leitor do WebView pede bocados ao avançar).
fn serve_range(file: &Path, range: Option<&str>) -> http::Response<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let fail = |code: u16| http::Response::builder().status(code).header("Access-Control-Allow-Origin", "*").body(Vec::new()).unwrap();
    let Ok(mut f) = std::fs::File::open(file) else { return fail(404) };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let (start, end) = match range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')) {
        Some((a, b)) => {
            let a: u64 = a.parse().unwrap_or(0);
            let b: u64 = b.parse().unwrap_or(len.saturating_sub(1)).min(len.saturating_sub(1));
            // Bocados até 4 MiB: o leitor pede o resto depois.
            (a, b.min(a + 4 * 1024 * 1024 - 1))
        }
        None => (0, len.saturating_sub(1)),
    };
    if len == 0 || start >= len || end < start {
        return fail(416);
    }
    let mut buf = vec![0u8; (end - start + 1) as usize];
    if f.seek(SeekFrom::Start(start)).and_then(|_| f.read_exact(&mut buf)).is_err() {
        return fail(500);
    }
    http::Response::builder()
        .status(if range.is_some() { 206 } else { 200 })
        .header("Content-Type", "video/mp4")
        .header("Accept-Ranges", "bytes")
        .header("Content-Range", format!("bytes {start}-{end}/{len}"))
        .header("Access-Control-Allow-Origin", "*")
        .body(buf)
        .unwrap()
}

fn frame_protocol(app: &AppHandle, request: &http::Request<Vec<u8>>) -> http::Response<Vec<u8>> {
    let st = state(app);
    // `convertFileSrc` codifica o caminho (ex.: `asset%2F<sha>.png`): descodificar antes de interpretar.
    let path = percent_decode(request.uri().path().trim_start_matches('/'));
    let ok = |ct: &str, body: Vec<u8>| {
        http::Response::builder()
            .status(200)
            .header("Content-Type", ct)
            .header("Access-Control-Allow-Origin", "*")
            .header("Cache-Control", "no-store")
            .body(body)
            .unwrap()
    };
    let not_found = || http::Response::builder().status(404).header("Access-Control-Allow-Origin", "*").body(Vec::new()).unwrap();

    if path.starts_with("frozen") {
        let g = st.session.lock();
        let Some(s) = g.as_ref() else { return not_found() };
        // PNG rápido: ~6× menos dados do que RGBA em bruto (docs/05, descoberta 1).
        return match capture::fast_png(&s.frozen.frame) {
            Ok(png) => ok("image/png", png),
            Err(_) => not_found(),
        };
    }
    if let Some(name) = path.strip_prefix("asset/") {
        let name = format!("assets/{name}");
        if !document::is_asset_name(&name) {
            return not_found();
        }
        return st.open_doc.lock().as_ref().and_then(|o| o.doc.assets.get(&name).cloned()).map(|b| ok("image/png", b)).unwrap_or_else(not_found);
    }
    if let Some(rest) = path.strip_prefix("item/") {
        let Some((id, name)) = rest.split_once('/') else { return not_found() };
        let name = format!("assets/{name}");
        if !document::is_asset_name(&name) {
            return not_found();
        }
        return st.combine_docs.lock().get(id).and_then(|d| d.assets.get(&name).cloned()).map(|b| ok("image/png", b)).unwrap_or_else(not_found);
    }
    if let Some(id) = path.strip_prefix("video/") {
        let Some(file) = st.library.lock().as_ref().and_then(|l| l.path_of(id)) else { return not_found() };
        return serve_range(&file, request.headers().get("range").and_then(|v| v.to_str().ok()));
    }
    if let Some(id) = path.strip_prefix("thumb/") {
        return st.library.lock().as_ref().and_then(|l| l.thumbnail(id)).map(|b| ok("image/png", b)).unwrap_or_else(not_found);
    }
    not_found()
}

// ---------------------------------------------------------------------------------------------
// Permissões (macOS)
// ---------------------------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

fn screen_permission(request: bool) -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        if CGPreflightScreenCaptureAccess() {
            return true;
        }
        return request && CGRequestScreenCaptureAccess();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = request;
        true
    }
}

// ---------------------------------------------------------------------------------------------
// Autoteste (`--selftest`): usa pastas temporárias, nunca a biblioteca do utilizador.
// ---------------------------------------------------------------------------------------------

fn start_selftest(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        let st = state(&app);
        let mut report = json!({
            "version": APP_VERSION,
            "platform": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "screen_permission": screen_permission(false),
            "hotkeys": register_hotkeys(&app),
        });
        let hud = app.get_webview_window("hud");
        let control = WebviewWindowBuilder::new(&app, "control", WebviewUrl::App("hud.html?control=1".into()))
            .title("controlo")
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .inner_size(260.0, 70.0)
            .build();
        std::thread::sleep(Duration::from_millis(1500));
        let exclusion = (|| -> Result<Value, String> {
            let hud = hud.ok_or("hud em falta")?;
            let control = control.map_err(|e| e.to_string())?;
            let hp = hud.outer_position().map_err(|e| e.to_string())?;
            control.set_position(tauri::PhysicalPosition::new(hp.x, hp.y + 160)).map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_millis(700));
            let cp = control.outer_position().map_err(|e| e.to_string())?;
            let (hs, cs) = (hud.outer_size().map_err(|e| e.to_string())?, control.outer_size().map_err(|e| e.to_string())?);
            let monitor = capture::pick_monitor(Some((hp.x as f64 + 5.0, hp.y as f64 + 5.0)))?;
            let f = capture::freeze_monitor(&monitor)?;
            let phys = if cfg!(target_os = "macos") { f.scale } else { 1.0 };
            let k = f.scale / phys;
            let to_img = |x: i32, y: i32| (((x as f64 - f.mon_x as f64 * phys) * k) as i32, ((y as f64 - f.mon_y as f64 * phys) * k) as i32);
            let (hx, hy) = to_img(hp.x, hp.y);
            let (cx, cy) = to_img(cp.x, cp.y);
            let i = 8;
            let hud_frac = capture::magenta_fraction(&f.frame, hx + i, hy + i, (hs.width as f64 * k) as i32 - 2 * i, (hs.height as f64 * k) as i32 - 2 * i);
            let ctl_frac = capture::magenta_fraction(&f.frame, cx + i, cy + i, (cs.width as f64 * k) as i32 - 2 * i, (cs.height as f64 * k) as i32 - 2 * i);
            let _ = control.close();
            Ok(json!({ "hud_magenta_fraction": hud_frac, "control_magenta_fraction": ctl_frac, "pass": hud_frac < 0.05 && ctl_frac > 0.5 }))
        })();
        report["hud_exclusion"] = exclusion.unwrap_or_else(|e| json!({ "error": e, "pass": false }));
        *st.selftest_report.lock() = report;
        begin_capture(&app, "regiao");
    });
}

fn finish_selftest(app: &AppHandle) {
    let st = state(app);
    flush_writer(app);
    let mut report = st.selftest_report.lock().clone();
    let all_runs = st.selftest_runs.lock().clone();
    let (region_runs, all_screens) = all_runs.split_at(all_runs.len().min(SELFTEST_RUNS));
    // Média «a quente»: só os ciclos de região, sem o 1.º (arranque a frio).
    let avg = |f: fn(&RunTimings) -> f64| {
        let v: Vec<f64> = region_runs.iter().skip(1).map(f).collect();
        if v.is_empty() { 0.0 } else { (v.iter().sum::<f64>() / v.len() as f64 * 10.0).round() / 10.0 }
    };
    let monitors: Vec<Value> = xcap::Monitor::all()
        .map(|ms| ms.iter().map(|m| json!([m.x().unwrap_or(0), m.y().unwrap_or(0), m.width().unwrap_or(0), m.height().unwrap_or(0)])).collect())
        .unwrap_or_default();
    report["all_screens"] = json!({ "monitors": monitors, "image": all_screens.first().map(|r| r.image) });
    let all_ok = all_screens.first().map(|a| region_runs.iter().all(|r| a.image.0 >= r.image.0 && a.image.1 >= r.image.1)).unwrap_or(false);
    let runs = region_runs.to_vec();
    report["runs"] = serde_json::to_value(&runs).unwrap_or_default();
    report["warm_avg"] = json!({
        "capture_ms": avg(|r| r.capture_ms),
        "overlay_visible_ms": avg(|r| r.overlay_visible_ms),
        "studio_visible_ms": avg(|r| r.studio_visible_ms),
    });
    // Os documentos .rcx foram gravados e indexados?
    let (files, indexed, reopened) = {
        let g = st.library.lock();
        let lib = g.as_ref();
        let dir = st.settings.lock().library_dir.clone();
        let files = std::fs::read_dir(&dir).map(|r| r.flatten().filter(|e| e.path().extension().map(|x| x == "rcx").unwrap_or(false)).count()).unwrap_or(0);
        let items = lib.and_then(|l| l.query(&library::Query::default()).ok()).unwrap_or_default();
        let reopened = items.first().map(|i| Document::load(Path::new(&i.path)).is_ok()).unwrap_or(false);
        (files, items.len(), reopened)
    };
    report["library"] = json!({ "rcx_files": files, "indexed": indexed, "reopened_ok": reopened });
    report["scrolling"] = selftest_scroll(app);
    report["video"] = selftest_video(app);
    report["multitrack"] = selftest_multitrack(app);
    report["quit_while_recording"] = selftest_quit(app);
    report["auto_output"] = selftest_auto_output(app);
    report["library_files"] = selftest_library_files(app);
    report["hdr"] = selftest_hdr();
    report["steps"] = selftest_steps(app);
    report["menu"] = selftest_menu();
    report["thumbs"] = selftest_thumbs(app);
    report["printer"] = selftest_printer(app);
    report["panorama"] = selftest_panorama(app);
    let m4_ok = ["menu", "panorama", "thumbs", "printer", "multitrack", "quit_while_recording", "auto_output", "library_files"].iter().all(|k| report[*k]["skipped"].is_string() || report[*k]["pass"].as_bool().unwrap_or(false));
    let steps_ok = report["steps"]["skipped"].is_string() || report["steps"]["pass"].as_bool().unwrap_or(false);
    let video_ok = report["video"]["skipped"].is_string() || report["video"]["pass"].as_bool().unwrap_or(false);
    let hdr_ok = report["hdr"]["pass"].as_bool().unwrap_or(true);
    let scroll_ok = report["scrolling"]["skipped"].is_string() || report["scrolling"]["pass"].as_bool().unwrap_or(false);
    let redact_ok = report["scrolling"]["redaction"]["pass"].as_bool().unwrap_or(true);
    let pass = report["hud_exclusion"]["pass"].as_bool().unwrap_or(false)
        && runs.len() == SELFTEST_RUNS
        && runs.iter().all(|r| r.overlay_visible_ms > 0.0 && r.studio_visible_ms > 0.0)
        && all_ok
        && files == SELFTEST_RUNS + 1
        && indexed == SELFTEST_RUNS + 1
        && reopened
        && scroll_ok
        && video_ok
        && hdr_ok
        && redact_ok
        && steps_ok
        && m4_ok;
    report["pass"] = json!(pass);
    let out = std::env::temp_dir().join("recorte-selftest.json");
    let text = serde_json::to_string_pretty(&report).unwrap_or_default();
    let _ = std::fs::write(&out, &text);
    println!("{text}");
    // Limpeza: as pastas do autoteste são temporárias.
    let root = st.store.path().parent().map(Path::to_path_buf);
    *st.library.lock() = None;
    if let Some(r) = root.filter(|r| r.file_name().map(|n| n.to_string_lossy().starts_with("recorte-selftest-")).unwrap_or(false)) {
        let _ = std::fs::remove_dir_all(r);
    }
    app.exit(if pass { 0 } else { 1 });
}

// ---------------------------------------------------------------------------------------------
// Arranque
// ---------------------------------------------------------------------------------------------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Processo filho de conversão de PDF da impressora virtual (OUT-09): converte e sai.
    if let Some(code) = printer::pdf_child(&std::env::args().collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    let selftest = std::env::args().any(|a| a == "--selftest");

    let shortcuts = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            // Durante a gravação, o atalho do próprio preset de vídeo para e guarda (VID-01).
            let recording_key = state(app).video.lock().as_ref().filter(|v| v.rec.is_some()).and_then(|v| v.session.preset.hotkey.clone());
            if let Some(k) = recording_key {
                if k.parse::<Shortcut>().map(|s| s == *shortcut).unwrap_or(false) {
                    let app2 = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = rec_stop(app2, false).await;
                    });
                    return;
                }
            }
            if state(app).scrolling.load(Ordering::SeqCst) && *shortcut == escape_shortcut() {
                state(app).scroll_stop.store(scrollcap::STOP, Ordering::SeqCst);
                return;
            }
            let id = state(app).hotkeys.lock().iter().find(|(s, _)| s == shortcut).map(|(_, id)| id.clone());
            if let Some(id) = id {
                begin_capture(app, &id);
            }
        })
        .build();

    // O estado é criado ANTES do Builder: as janelas da configuração carregam e chamam comandos
    // logo no arranque, possivelmente antes do `setup`. Pastas segundo a convenção do Tauri
    // (`<config|data>/<identificador>`); no autoteste, uma pasta temporária própria.
    const IDENTIFIER: &str = "pt.recorte.app";
    let (config_dir, data_dir) = if selftest {
        let root = std::env::temp_dir().join(format!("recorte-selftest-{}", uuid::Uuid::new_v4()));
        (root.join("config"), root.join("data"))
    } else {
        let base = |d: Option<PathBuf>| d.unwrap_or_else(std::env::temp_dir).join(IDENTIFIER);
        (base(dirs::config_dir()), base(dirs::data_dir()))
    };
    let store = Store::new(config_dir);
    let mut settings = store.settings();
    // O autoteste corre sem regras da organização (pasta e opções próprias).
    let policy = if selftest { policy::Policy::default() } else { policy::load(&policy::path()).unwrap_or_else(|e| {
        eprintln!("[recorte] política da organização ignorada: {e}");
        policy::Policy::default()
    }) };
    policy.apply(&mut settings);
    if selftest {
        settings.library_dir = data_dir.join("biblioteca");
    }
    let library = Library::open(&data_dir.join("library.sqlite"), settings.library_dir.clone())
        .map_err(|e| eprintln!("[recorte] biblioteca: {e}"))
        .ok();
    let app_state = AppState {
        presets: Mutex::new(store.presets()),
        store,
        settings: Mutex::new(settings.clone()),
        policy,
        hotkeys: Mutex::new(Vec::new()),
        library: Mutex::new(library),
        session: Mutex::new(None),
        open_doc: Mutex::new(None),
        timings: Mutex::new(RunTimings::default()),
        selection_done: Mutex::new(None),
        writer: Mutex::new(None),
        busy: AtomicBool::new(false),
        seq: AtomicU32::new(0),
        selftest,
        selftest_runs: Mutex::new(Vec::new()),
        selftest_report: Mutex::new(Value::Null),
        data_dir,
        print_png: Mutex::new(None),
        combine_docs: Mutex::new(Default::default()),
        scroll_stop: AtomicU8::new(0),
        scrolling: AtomicBool::new(false),
        video: Mutex::new(None),
        lang: Mutex::new(i18n::resolve(&settings.lang)),
        steps_ctl: AtomicU8::new(0),
        steps_count: AtomicU32::new(0),
        steps_active: AtomicBool::new(false),
        printer_watch: AtomicBool::new(false),
        narration: Mutex::new(None),
        narration_pcm: Mutex::new(None),
    };

    tauri::Builder::default()
        .manage(app_state)
        .plugin(shortcuts)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .register_uri_scheme_protocol("frame", |ctx, request| frame_protocol(ctx.app_handle(), &request))
        .invoke_handler(tauri::generate_handler![
            start_capture,
            overlay_ready,
            finish_selection,
            cancel_selection,
            studio_shown,
            doc_current,
            doc_open,
            doc_put_asset,
            doc_set_thumbnail,
            doc_save,
            ocr_current,
            ocr_layout_current,
            redact_scan_current,
            ocr_table_current,
            combine_load,
            items_load,
            batch_write,
            library_archive,
            library_restore,
            scroll_stop,
            steps_stop,
            rec_snapshot,
            rec_draw,
            rec_cam,
            finish_areas,
            steps_count,
            doc_pages,
            export_pages,
            export_document,
            redact_items,
            slides_narration,
            slides_make,
            set_ui_lang,
            rec_info,
            rec_start,
            rec_pause,
            rec_status,
            rec_stop,
            video_keep,
            video_join,
            video_frame,
            video_gif,
            video_export,
            combine_release,
            doc_create_from_png,
            clipboard_text,
            save_text_file,
            open_text_file,
            share_open_with,
            share_email,
            share_system,
            library_rename,
            video_silent,
            new_blank_image,
            library_duplicate,
            import_snagx,
            printer_status,
            printer_setup,
            rec_cam_should_record,
            rec_cam_begin,
            subject_cutout_current,
            ai_status,
            ai_set_key,
            ai_test,
            ai_step_texts,
            ai_describe,
            ai_annotate,
            ai_translate,
            rec_cam_chunk,
            rec_cam_end,
            mt_info,
            mt_preview,
            mt_render,
            show_studio,
            hud_fit,
            thumbs_status,
            thumbs_setup,
            dest_save,
            dest_delete,
            dest_test,
            share_upload,
            share_history,
            share_history_clear,
            reveal_in_folder,
            print_image,
            print_payload,
            print_now,
            library_query,
            library_facets,
            library_scan,
            library_trash,
            export_image,
            clipboard_copy,
            app_info,
            presets_get,
            policy_get,
            presets_set,
            settings_get,
            settings_set,
            pick_folder,
            log_js,
            import_clipboard,
            open_privacy_settings,
            restart_app,
            selftest_next
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let handle = app.handle().clone();
            let settings = state(&handle).settings.lock().clone();
            *state(&handle).writer.lock() = Some(start_writer(handle.clone()));
            // Indexação inicial em segundo plano.
            let h2 = handle.clone();
            std::thread::spawn(move || {
                if let Some(l) = state(&h2).library.lock().as_mut() {
                    let _ = l.scan();
                }
                let _ = h2.emit("library:changed", Value::Null);
            });
            if !selftest {
                register_hotkeys(&handle);
                // Miniaturas no Explorador (LIB-08): depois de uma atualização, apontar para a DLL nova.
                #[cfg(windows)]
                if let (Some(reg), Some(dll)) = (thumbs::registered(), thumbs_dll(&handle)) {
                    let data_dir = state(&handle).data_dir.clone();
                    if let Ok(copy) = thumbs::installed_copy(&dll, &data_dir, APP_VERSION) {
                        if reg != copy {
                            let _ = thumbs::register(&copy);
                        }
                    }
                }
                // Impressora virtual (OUT-09): vigiar a porta se estiver instalada.
                if printer::installed() {
                    start_printer_watch(&handle);
                }
            }

            // Bandeja (Windows) / barra de menus (macOS).
            let ui = lang(app.handle());
            #[cfg(target_os = "macos")]
            {
                app.set_menu(app_menu(app.handle(), &ui)?)?;
                app.on_menu_event(|app, event| on_app_menu(app, event.id.as_ref()));
            }
            let mi_studio = MenuItem::with_id(app, "studio", i18n::tr(&ui, "Abrir o Estúdio", "Open Studio"), true, None::<&str>)?;
            let mi_region = MenuItem::with_id(app, "p:regiao", i18n::tr(&ui, "Capturar região", "Capture region"), true, None::<&str>)?;
            let mi_window = MenuItem::with_id(app, "p:janela", i18n::tr(&ui, "Capturar janela", "Capture window"), true, None::<&str>)?;
            let mi_full = MenuItem::with_id(app, "p:ecra", i18n::tr(&ui, "Capturar ecrã inteiro", "Capture full screen"), true, None::<&str>)?;
            let mi_all = MenuItem::with_id(app, "p:todos", i18n::tr(&ui, "Capturar todos os ecrãs", "Capture all screens"), true, None::<&str>)?;
            let mi_clip = MenuItem::with_id(app, "clipboard", i18n::tr(&ui, "Nova a partir da área de transferência", "New from clipboard"), true, None::<&str>)?;
            let mi_hud = MenuItem::with_id(app, "hud", i18n::tr(&ui, "Mostrar barra de captura", "Show capture bar"), true, None::<&str>)?;
            let mi_quit = MenuItem::with_id(app, "quit", i18n::tr(&ui, "Sair do Recorte", "Quit Recorte"), true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&mi_studio, &sep, &mi_region, &mi_window, &mi_full, &mi_all, &mi_clip, &sep2, &mi_hud, &mi_quit])?;
            let mut tray = TrayIconBuilder::with_id("main").tooltip("Recorte").menu(&menu).on_menu_event(|app, event| {
                let id = event.id.as_ref();
                if let Some(p) = id.strip_prefix("p:") {
                    begin_capture(app, p);
                } else if id == "studio" {
                    if let Some(w) = app.get_webview_window("studio") {
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                } else if id == "hud" {
                    if let Some(w) = app.get_webview_window("hud") {
                        let _ = w.show();
                    }
                } else if id == "clipboard" {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = import_clipboard(app.clone()).await {
                            let _ = app.emit("capture:error", loc(&app, &e));
                        }
                    });
                } else if id == "quit" {
                    quit_gracefully(app);
                }
            });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            if let Some(hud) = app.get_webview_window("hud") {
                if let Ok(Some(m)) = app.primary_monitor() {
                    let size = hud.outer_size().unwrap_or(tauri::PhysicalSize::new(720, 64));
                    let x = m.position().x + (m.size().width as i32 - size.width as i32) / 2;
                    let y = m.position().y + (m.size().height as f64 * 0.03) as i32;
                    let _ = hud.set_position(tauri::PhysicalPosition::new(x, y));
                }
                if !settings.show_capture_bar && !selftest {
                    let _ = hud.hide();
                }
            }
            if !screen_permission(true) {
                eprintln!("[recorte] sem permissão de Gravação do ecrã (macOS)");
            }
            // Ficheiros na linha de comandos (P18): `recorte imagem.png`; no Windows é assim que chega um
            // «Abrir com». Espera um pouco para o Estúdio estar carregado.
            // ponytail: sem instância única no Windows, abrir um ficheiro com a app já aberta lança outra.
            if !selftest {
                for p in std::env::args().skip(1).filter(|a| !a.starts_with('-')).map(PathBuf::from).filter(|p| p.is_file()) {
                    let h = handle.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(1500));
                        if let Err(e) = open_external(&h, &p) {
                            let _ = h.emit("capture:error", e);
                        }
                    });
                }
            }
            if selftest {
                start_selftest(handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if matches!(window.label(), "studio" | "hud") {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o Recorte")
        .run(|app, event| {
            // Saída pedida pelo sistema ou pelo utilizador (Cmd+Q, Dock, fim da sessão): guardar primeiro.
            // A do `app.exit(0)` de `quit_gracefully` traz código e segue.
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = &event {
                api.prevent_exit();
                quit_gracefully(app);
            }
            // Ficheiros abertos a partir do Finder («Abrir com», arrastar para o ícone) (P18).
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &event {
                for u in urls {
                    if let Ok(p) = u.to_file_path() {
                        if let Err(e) = open_external(app, &p) {
                            let _ = app.emit("capture:error", e);
                        }
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    /// Passos com e sem cursor: o cursor entra como objeto com a ponta no clique e o número afasta-se.
    #[test]
    fn passos_com_cursor_editavel() {
        let shot = |cursor| super::StepShot { img: image::RgbaImage::new(200, 120), at: (100, 60), note: String::new(), cursor };
        let cur = || Some(crate::cursor::CursorImage { width: 12, height: 20, rgba: vec![255; 12 * 20 * 4], hotspot: (2, 3), screen_x: 0, screen_y: 0 });
        let doc = super::build_steps_doc(&[shot(cur()), shot(None), shot(cur())], super::Source::default()).unwrap();
        let objs = |i: usize| doc.pages[i].1["objects"].as_array().unwrap().clone();
        let a = objs(0);
        assert_eq!(a.len(), 2);
        assert_eq!((a[0]["type"].as_str(), a[0]["x"].as_i64(), a[0]["y"].as_i64()), (Some("step"), Some(74), Some(34)));
        assert_eq!((a[1]["type"].as_str(), a[1]["x"].as_i64(), a[1]["y"].as_i64()), (Some("cursor"), Some(98), Some(57)));
        assert!(doc.assets.contains_key(a[1]["asset"].as_str().unwrap()));
        let b = objs(1);
        assert_eq!((b.len(), b[0]["x"].as_i64()), (1, Some(100)), "sem cursor, o número fica no clique");
        assert_eq!(objs(2)[1]["type"], "cursor");
    }

    #[test]
    fn nome_livre_na_pasta() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(super::free_path(d.path(), "a", "png"), d.path().join("a.png"));
        std::fs::write(d.path().join("a.png"), b"x").unwrap();
        std::fs::write(d.path().join("a (2).png"), b"x").unwrap();
        assert_eq!(super::free_path(d.path(), "a", "png"), d.path().join("a (3).png"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sistema_com_versao() {
        let os = super::os_name();
        assert!(os.starts_with("macOS ") && os[6..].chars().next().unwrap().is_ascii_digit(), "{os}");
    }

    #[test]
    fn ocultacoes_em_lote_substituem_as_anteriores() {
        use serde_json::json;
        let d = |cat: &'static str, rect: [f64; 4]| crate::redact::Detection { category: cat, text: String::new(), rect };
        let mut page = json!({ "background": { "asset": "a.png", "at": [10, 20] },
            "objects": [{ "type": "arrow" }, { "type": "blur", "redact": "email" }] });
        let n = super::apply_redactions(&mut page, &[d("email", [100.0, 50.0, 80.0, 20.0]), d("address", [0.0, 0.0, 30.0, 10.0])], "solid");
        assert_eq!(n, 2);
        let objs = page["objects"].as_array().unwrap();
        // A seta fica; a ocultação antiga sai; as novas vêm em coordenadas da página (fundo + `at`), com margem.
        assert_eq!(objs.len(), 3);
        assert_eq!(objs[0]["type"], "arrow");
        let e = &objs[1];
        assert_eq!((e["mode"].as_str(), e["redact"].as_str()), (Some("solid"), Some("email")));
        assert_eq!((e["x"].as_f64(), e["y"].as_f64(), e["w"].as_f64(), e["h"].as_f64()), (Some(106.0), Some(66.0), Some(88.0), Some(28.0)));
        // Repetir não duplica.
        super::apply_redactions(&mut page, &[d("email", [100.0, 50.0, 80.0, 20.0])], "blur");
        assert_eq!(page["objects"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn captura_periodica_conta_e_para() {
        use std::sync::atomic::{AtomicU8, Ordering};
        let frame = || crate::capture::Frame { width: 1, height: 1, rgba: std::sync::Arc::new(vec![0, 0, 0, 255]) };
        let stop = AtomicU8::new(crate::scrollcap::RUNNING);
        let mut shots = vec![(frame(), chrono::Local::now())];
        super::interval_loop(&mut shots, 3, std::time::Duration::from_millis(5), &stop, || Ok(Some(frame()))).unwrap();
        assert_eq!(shots.len(), 3);
        // Esc (STOP) a meio: fica o que já havia.
        let mut shots = vec![(frame(), chrono::Local::now())];
        let mut n = 0;
        super::interval_loop(&mut shots, 10, std::time::Duration::from_millis(5), &stop, || {
            n += 1;
            if n == 2 {
                stop.store(crate::scrollcap::STOP, Ordering::SeqCst);
            }
            Ok(Some(frame()))
        })
        .unwrap();
        assert_eq!(shots.len(), 3);
        // Ecrã mudou (None): pára sem erro.
        stop.store(crate::scrollcap::RUNNING, Ordering::SeqCst);
        let mut shots = vec![(frame(), chrono::Local::now())];
        super::interval_loop(&mut shots, 10, std::time::Duration::from_millis(5), &stop, || Ok(None)).unwrap();
        assert_eq!(shots.len(), 1);
    }

    use super::percent_decode;

    #[test]
    fn decodes_protocol_paths() {
        assert_eq!(percent_decode("asset%2Fab12.png"), "asset/ab12.png");
        assert_eq!(percent_decode("thumb%2F0a%2"), "thumb/0a%2");
        assert_eq!(percent_decode("Recorte%20%C3%A9"), "Recorte é");
        assert_eq!(percent_decode("frozen.png"), "frozen.png");
    }
}
