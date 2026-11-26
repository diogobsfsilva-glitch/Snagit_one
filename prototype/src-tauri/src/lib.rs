//! Protótipo técnico do «Recorte» (nome de trabalho).
//!
//! Objetivo: validar, em Windows e macOS, a pilha Rust + Tauri 2 para
//! (1) atalho global → (2) captura congelada do monitor → (3) seleção de região/janela numa camada
//! por cima do ecrã → (4) abertura numa tela de edição, com (5) as janelas de controlo excluídas das
//! capturas, medindo a latência de cada passo. Ver `docs/05-prototipo-tecnico.md`.

mod capture;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use capture::{Frame, Frozen};
use parking_lot::Mutex;
use serde::Serialize;
use tauri::{
    http, ipc::InvokeBody, menu::{Menu, MenuItem, PredefinedMenuItem}, tray::TrayIconBuilder, AppHandle,
    Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Region,
    Window,
    Fullscreen,
}

#[derive(Clone, Serialize, Default, Debug)]
struct RunTimings {
    /// Do gatilho (atalho, bandeja ou HUD) até a imagem do monitor estar em memória.
    capture_ms: f64,
    /// Enumeração das janelas (para o realce de janela sob o cursor).
    windows_ms: f64,
    /// Do gatilho até a camada de seleção estar visível com a imagem desenhada.
    overlay_visible_ms: f64,
    /// Na camada de seleção: transferência da imagem pelo protocolo `frame://` e desenho no canvas.
    overlay_fetch_ms: f64,
    overlay_draw_ms: f64,
    /// Recorte da seleção.
    crop_ms: f64,
    /// Da confirmação da seleção até o editor estar visível com a imagem desenhada.
    editor_visible_ms: f64,
    image: (u32, u32),
    windows_found: usize,
}

#[derive(Default)]
struct Pending {
    started: Option<Instant>,
    selection_done: Option<Instant>,
    timings: RunTimings,
}

#[derive(Default)]
struct AppState {
    frozen: Mutex<Option<Frozen>>,
    current: Mutex<Option<Frame>>,
    pending: Mutex<Pending>,
    busy: AtomicBool,
    seq: AtomicU32,
    selftest: AtomicBool,
    selftest_runs: Mutex<Vec<RunTimings>>,
    selftest_report: Mutex<serde_json::Value>,
    shortcuts: Mutex<Vec<(String, bool)>>,
    last_library_file: Mutex<Option<String>>,
    /// Ficheiros criados pelo autoteste, apagados no fim.
    selftest_files: Mutex<Vec<String>>,
}

#[derive(Clone, Serialize)]
struct OverlayPayload {
    seq: u32,
    mode: Mode,
    width: u32,
    height: u32,
    windows: Vec<capture::WinRect>,
    selftest: bool,
}

#[derive(Clone, Serialize)]
struct EditorPayload {
    seq: u32,
    width: u32,
    height: u32,
    pixel_scale: f64,
    library_file: Option<String>,
    timings: RunTimings,
    selftest: bool,
}

const SELFTEST_RUNS: usize = 3;

fn library_dir() -> PathBuf {
    dirs::document_dir().unwrap_or_else(std::env::temp_dir).join("Recorte")
}

fn shortcut_region() -> Shortcut {
    Shortcut::new(Some(primary_modifier() | Modifiers::SHIFT), Code::Digit2)
}
fn shortcut_window() -> Shortcut {
    Shortcut::new(Some(primary_modifier() | Modifiers::SHIFT), Code::Digit1)
}
fn primary_modifier() -> Modifiers {
    if cfg!(target_os = "macos") { Modifiers::SUPER } else { Modifiers::CONTROL }
}

// ---------------------------------------------------------------------------------------------
// Pipeline de captura
// ---------------------------------------------------------------------------------------------

/// Inicia uma captura. Corre numa thread própria para não bloquear o ciclo de eventos.
fn begin_capture(app: &AppHandle, mode: Mode) {
    let state = app.state::<AppState>();
    if state.busy.swap(true, Ordering::SeqCst) {
        return; // já há uma captura em curso
    }
    let started = Instant::now();
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = run_capture(&app, mode, started) {
            eprintln!("[recorte] erro na captura: {e}");
            app.state::<AppState>().busy.store(false, Ordering::SeqCst);
            let _ = app.emit_to("hud", "hud:error", e);
        }
    });
}

fn run_capture(app: &AppHandle, mode: Mode, started: Instant) -> Result<(), String> {
    let state = app.state::<AppState>();
    let cursor = app.cursor_position().ok().map(|p| (p.x, p.y));
    let monitor = capture::pick_monitor(cursor)?;
    let frozen = capture::freeze_monitor(&monitor)?;

    let seq = state.seq.fetch_add(1, Ordering::SeqCst) + 1;
    {
        let mut p = state.pending.lock();
        p.started = Some(started);
        p.selection_done = None;
        p.timings = RunTimings {
            capture_ms: capture::ms(started),
            windows_ms: frozen.windows_ms,
            image: (frozen.frame.width, frozen.frame.height),
            windows_found: frozen.windows.len(),
            ..Default::default()
        };
    }

    if mode == Mode::Fullscreen {
        let (w, h) = (frozen.frame.width as i32, frozen.frame.height as i32);
        *state.frozen.lock() = Some(frozen);
        return finish_selection_inner(app, 0, 0, w, h);
    }

    let overlay = app.get_webview_window("overlay").ok_or("janela overlay em falta")?;
    place_over_monitor(&overlay, &frozen)?;
    let payload = OverlayPayload {
        seq,
        mode,
        width: frozen.frame.width,
        height: frozen.frame.height,
        windows: frozen.windows.clone(),
        selftest: state.selftest.load(Ordering::SeqCst),
    };
    *state.frozen.lock() = Some(frozen);
    // A camada de seleção só fica visível depois de desenhar a imagem (comando `overlay_ready`).
    app.emit_to("overlay", "overlay:frame", payload).map_err(|e| e.to_string())
}

/// Posiciona a camada de seleção exatamente por cima do monitor capturado.
fn place_over_monitor(win: &tauri::WebviewWindow, f: &Frozen) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        // No macOS o xcap usa pontos (unidades lógicas).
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

fn finish_selection_inner(app: &AppHandle, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let state = app.state::<AppState>();
    let t = Instant::now();
    let (cropped, scale) = {
        let guard = state.frozen.lock();
        let f = guard.as_ref().ok_or("não há captura congelada")?;
        (capture::crop(&f.frame, x, y, w, h)?, f.scale)
    };
    let crop_ms = capture::ms(t);

    if let Some(ov) = app.get_webview_window("overlay") {
        #[cfg(target_os = "macos")]
        let _ = ov.set_simple_fullscreen(false);
        let _ = ov.hide();
    }

    // Autosave na biblioteca (PNG + metadados), fora do caminho crítico de latência.
    let library_file = save_to_library(&cropped, scale);
    *state.last_library_file.lock() = library_file.clone();
    if state.selftest.load(Ordering::SeqCst) {
        if let Some(f) = &library_file {
            state.selftest_files.lock().push(f.clone());
        }
    }

    let seq = state.seq.load(Ordering::SeqCst);
    let timings = {
        let mut p = state.pending.lock();
        p.selection_done = Some(Instant::now());
        p.timings.crop_ms = crop_ms;
        p.timings.clone()
    };
    *state.current.lock() = Some(cropped.clone());
    *state.frozen.lock() = None; // liberta a memória da captura completa

    let payload = EditorPayload {
        seq,
        width: cropped.width,
        height: cropped.height,
        pixel_scale: scale,
        library_file,
        timings,
        selftest: state.selftest.load(Ordering::SeqCst),
    };
    app.emit_to("editor", "editor:capture", payload).map_err(|e| e.to_string())
}

/// Grava a captura na biblioteca numa thread de fundo e devolve o caminho previsto.
fn save_to_library(frame: &Frame, scale: f64) -> Option<String> {
    let dir = library_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = chrono::Local::now();
    let base = stamp.format("%Y-%m-%d_%H-%M-%S").to_string();
    let mut path = dir.join(format!("{base}.png"));
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{base}-{n}.png"));
        n += 1;
    }
    let meta_path = path.with_extension("json");
    let frame = frame.clone();
    let shown = path.to_string_lossy().to_string();
    let captured_at = stamp.to_rfc3339();
    std::thread::spawn(move || {
        let img = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba.to_vec());
        if let Some(img) = img {
            if let Err(e) = img.save(&path) {
                eprintln!("[recorte] falha ao gravar {}: {e}", path.display());
            }
        }
        let meta = serde_json::json!({
            "format": "recorte-prototipo-meta",
            "version": 1,
            "capturedAt": captured_at,
            "size": [frame.width, frame.height],
            "pixelScale": scale,
            "platform": std::env::consts::OS,
        });
        let _ = std::fs::write(&meta_path, serde_json::to_vec_pretty(&meta).unwrap_or_default());
    });
    Some(shown)
}

// ---------------------------------------------------------------------------------------------
// Comandos chamados pelas páginas
// ---------------------------------------------------------------------------------------------

#[tauri::command]
fn start_capture(app: AppHandle, mode: Mode) {
    begin_capture(&app, mode);
}

/// A camada de seleção já desenhou a imagem: mostrar e dar foco.
#[tauri::command]
fn overlay_ready(app: AppHandle, state: State<'_, AppState>, fetch_ms: f64, draw_ms: f64) {
    {
        let mut p = state.pending.lock();
        p.timings.overlay_fetch_ms = (fetch_ms * 10.0).round() / 10.0;
        p.timings.overlay_draw_ms = (draw_ms * 10.0).round() / 10.0;
    }
    if let Some(ov) = app.get_webview_window("overlay") {
        let _ = ov.show();
        #[cfg(target_os = "macos")]
        let _ = ov.set_simple_fullscreen(true); // cobre a barra de menus sem criar um novo «Space»
        let _ = ov.set_focus();
    }
    let mut p = state.pending.lock();
    if let Some(t) = p.started {
        p.timings.overlay_visible_ms = capture::ms(t);
    }
}

#[tauri::command]
async fn finish_selection(app: AppHandle, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
    let r = finish_selection_inner(&app, x, y, w, h);
    if r.is_err() {
        app.state::<AppState>().busy.store(false, Ordering::SeqCst);
    }
    r
}

#[tauri::command]
fn cancel_selection(app: AppHandle, state: State<'_, AppState>) {
    if let Some(ov) = app.get_webview_window("overlay") {
        #[cfg(target_os = "macos")]
        let _ = ov.set_simple_fullscreen(false);
        let _ = ov.hide();
    }
    *state.frozen.lock() = None;
    state.busy.store(false, Ordering::SeqCst);
}

/// O editor já desenhou a captura: mostrar e registar a latência final.
#[tauri::command]
fn editor_ready(app: AppHandle, state: State<'_, AppState>) -> RunTimings {
    let selftest = state.selftest.load(Ordering::SeqCst);
    if let Some(ed) = app.get_webview_window("editor") {
        let _ = ed.show();
        let _ = ed.unminimize();
        if !selftest {
            let _ = ed.set_focus();
        }
    }
    let timings = {
        let mut p = state.pending.lock();
        if let Some(t) = p.selection_done {
            p.timings.editor_visible_ms = capture::ms(t);
        }
        p.timings.clone()
    };
    state.busy.store(false, Ordering::SeqCst);
    let _ = app.emit_to("hud", "hud:timings", timings.clone());
    timings
}

#[derive(Serialize)]
struct AppInfo {
    platform: &'static str,
    selftest: bool,
    library_dir: String,
    shortcuts: Vec<(String, bool)>,
    screen_permission: bool,
}

#[tauri::command]
fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        platform: std::env::consts::OS,
        selftest: state.selftest.load(Ordering::SeqCst),
        library_dir: library_dir().to_string_lossy().to_string(),
        shortcuts: state.shortcuts.lock().clone(),
        screen_permission: screen_permission(false),
    }
}

/// Exporta o PNG renderizado pelo editor (corpo binário do pedido IPC) para um ficheiro escolhido.
#[tauri::command]
async fn export_png(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<Option<String>, String> {
    let bytes = match request.body() {
        InvokeBody::Raw(b) => b.clone(),
        _ => return Err("corpo binário esperado".into()),
    };
    let name = format!("recorte_{}.png", chrono::Local::now().format("%Y-%m-%d_%H-%M-%S"));
    let picked = app
        .dialog()
        .file()
        .add_filter("Imagem PNG", &["png"])
        .set_file_name(&name)
        .blocking_save_file();
    let Some(picked) = picked else { return Ok(None) };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(Some(path.to_string_lossy().to_string()))
}

/// Autoteste: o editor pede a próxima iteração ou o fecho com relatório.
#[tauri::command]
fn selftest_next(app: AppHandle, state: State<'_, AppState>) {
    let timings = state.pending.lock().timings.clone();
    let runs = {
        let mut r = state.selftest_runs.lock();
        r.push(timings);
        r.len()
    };
    if runs < SELFTEST_RUNS {
        let app2 = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            begin_capture(&app2, Mode::Region);
        });
    } else {
        finish_selftest(&app);
    }
}

// ---------------------------------------------------------------------------------------------
// Protocolo `frame://` — entrega a imagem RGBA bruta às páginas sem codificação PNG/base64.
// ---------------------------------------------------------------------------------------------

fn frame_protocol(app: &AppHandle, request: &http::Request<Vec<u8>>) -> http::Response<Vec<u8>> {
    let state = app.state::<AppState>();
    let path = request.uri().path().trim_start_matches('/');
    let frame = if path.starts_with("frozen") {
        state.frozen.lock().as_ref().map(|f| f.frame.clone())
    } else {
        state.current.lock().clone()
    };
    let builder = http::Response::builder()
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Expose-Headers", "x-width, x-height")
        .header("Cache-Control", "no-store");
    // Variante comprimida (`frozen.png`): PNG rápido, descodificado pelo browser fora da thread principal.
    if path.ends_with(".png") {
        if let Some(f) = frame {
            let mut out = Vec::with_capacity(f.rgba.len() / 6);
            let enc = image::codecs::png::PngEncoder::new_with_quality(
                &mut out,
                image::codecs::png::CompressionType::Fast,
                image::codecs::png::FilterType::Sub,
            );
            use image::ImageEncoder;
            if enc.write_image(&f.rgba, f.width, f.height, image::ExtendedColorType::Rgba8).is_ok() {
                return builder
                    .status(200)
                    .header("Content-Type", "image/png")
                    .header("x-width", f.width.to_string())
                    .header("x-height", f.height.to_string())
                    .body(out)
                    .unwrap();
            }
        }
        return http::Response::builder().status(404).body(Vec::new()).unwrap();
    }
    match frame {
        Some(f) => builder
            .status(200)
            .header("Content-Type", "application/octet-stream")
            .header("x-width", f.width.to_string())
            .header("x-height", f.height.to_string())
            .body(f.rgba.to_vec())
            .unwrap(),
        None => builder.status(404).body(Vec::new()).unwrap(),
    }
}

// ---------------------------------------------------------------------------------------------
// Permissões (macOS: Gravação do ecrã)
// ---------------------------------------------------------------------------------------------

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// Devolve se a app pode capturar o ecrã. No macOS pode pedir a permissão ao sistema.
fn screen_permission(request: bool) -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        if CGPreflightScreenCaptureAccess() {
            return true;
        }
        if request {
            return CGRequestScreenCaptureAccess();
        }
        false
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = request;
        true
    }
}

// ---------------------------------------------------------------------------------------------
// Autoteste (`--selftest`): exclusão do HUD + 3 ciclos completos de captura com medição.
// ---------------------------------------------------------------------------------------------

fn start_selftest(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        let state = app.state::<AppState>();
        let mut report = serde_json::json!({
            "platform": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "screen_permission": screen_permission(false),
            "shortcuts": state.shortcuts.lock().clone(),
        });

        // Janela de controlo SEM proteção, para provar que o teste deteta magenta quando ele é capturável.
        let hud = app.get_webview_window("hud");
        let control = WebviewWindowBuilder::new(&app, "control", WebviewUrl::App("hud.html?control=1".into()))
            .title("controlo")
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .inner_size(240.0, 64.0)
            .build();
        std::thread::sleep(Duration::from_millis(1500));

        let exclusion = (|| -> Result<serde_json::Value, String> {
            let hud = hud.ok_or("hud em falta")?;
            let control = control.map_err(|e| e.to_string())?;
            let hp = hud.outer_position().map_err(|e| e.to_string())?;
            let cp = control.outer_position().map_err(|e| e.to_string())?;
            control.set_position(tauri::PhysicalPosition::new(hp.x, hp.y + 140)).map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_millis(600));
            let cp2 = control.outer_position().unwrap_or(cp);
            let hs = hud.outer_size().map_err(|e| e.to_string())?;
            let cs = control.outer_size().map_err(|e| e.to_string())?;
            let monitor = capture::pick_monitor(Some((hp.x as f64 + 5.0, hp.y as f64 + 5.0)))?;
            let f = capture::freeze_monitor(&monitor)?;
            // Converter posições físicas do Tauri para píxeis da imagem do monitor.
            let phys_per_unit = if cfg!(target_os = "macos") { f.scale } else { 1.0 };
            let to_img = |px: i32, py: i32| {
                let ox = px as f64 - f.mon_x as f64 * phys_per_unit;
                let oy = py as f64 - f.mon_y as f64 * phys_per_unit;
                ((ox * f.scale / phys_per_unit) as i32, (oy * f.scale / phys_per_unit) as i32)
            };
            let k = f.scale / phys_per_unit;
            let (hx, hy) = to_img(hp.x, hp.y);
            let (cx, cy) = to_img(cp2.x, cp2.y);
            let inset = 6;
            let hud_frac = capture::magenta_fraction(&f.frame, hx + inset, hy + inset, (hs.width as f64 * k) as i32 - 2 * inset, (hs.height as f64 * k) as i32 - 2 * inset);
            let ctl_frac = capture::magenta_fraction(&f.frame, cx + inset, cy + inset, (cs.width as f64 * k) as i32 - 2 * inset, (cs.height as f64 * k) as i32 - 2 * inset);
            let _ = control.close();
            Ok(serde_json::json!({
                "hud_magenta_fraction": hud_frac,
                "control_magenta_fraction": ctl_frac,
                "pass": hud_frac < 0.05 && ctl_frac > 0.5,
                "monitor_capture_ms": f.capture_ms,
                "monitor_image": [f.frame.width, f.frame.height],
                "pixel_scale": f.scale,
            }))
        })();
        report["hud_exclusion"] = exclusion.unwrap_or_else(|e| serde_json::json!({ "error": e, "pass": false }));
        *state.selftest_report.lock() = report;

        begin_capture(&app, Mode::Region);
    });
}

fn finish_selftest(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut report = state.selftest_report.lock().clone();
    let runs = state.selftest_runs.lock().clone();
    let avg = |f: fn(&RunTimings) -> f64| {
        let v: Vec<f64> = runs.iter().skip(1).map(f).collect(); // ignora o 1.º ciclo (arranque a frio)
        if v.is_empty() { 0.0 } else { (v.iter().sum::<f64>() / v.len() as f64 * 10.0).round() / 10.0 }
    };
    report["runs"] = serde_json::to_value(&runs).unwrap_or_default();
    report["warm_avg"] = serde_json::json!({
        "capture_ms": avg(|r| r.capture_ms),
        "overlay_visible_ms": avg(|r| r.overlay_visible_ms),
        "editor_visible_ms": avg(|r| r.editor_visible_ms),
    });
    let lib = state.last_library_file.lock().clone();
    std::thread::sleep(Duration::from_millis(800)); // dar tempo à gravação em fundo
    report["library_file_written"] = serde_json::json!(lib.as_ref().map(|p| std::path::Path::new(p).exists()).unwrap_or(false));
    let pass = report["hud_exclusion"]["pass"].as_bool().unwrap_or(false)
        && runs.len() == SELFTEST_RUNS
        && runs.iter().all(|r| r.editor_visible_ms > 0.0 && r.overlay_visible_ms > 0.0)
        && report["library_file_written"].as_bool().unwrap_or(false);
    report["pass"] = serde_json::json!(pass);

    let out = std::env::temp_dir().join("recorte-selftest.json");
    let text = serde_json::to_string_pretty(&report).unwrap_or_default();
    let _ = std::fs::write(&out, &text);
    println!("{text}");
    println!("[recorte] relatório: {}", out.display());
    // Limpar TODOS os ficheiros de teste da biblioteca (e a pasta, se ficar vazia).
    for f in state.selftest_files.lock().drain(..) {
        let p = PathBuf::from(f);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(p.with_extension("json"));
    }
    let _ = lib;
    let _ = std::fs::remove_dir(library_dir()); // só remove se estiver vazia
    app.exit(if pass { 0 } else { 1 });
}

// ---------------------------------------------------------------------------------------------
// Arranque
// ---------------------------------------------------------------------------------------------

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let selftest = std::env::args().any(|a| a == "--selftest");

    let shortcuts = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            if *shortcut == shortcut_region() {
                begin_capture(app, Mode::Region);
            } else if *shortcut == shortcut_window() {
                begin_capture(app, Mode::Window);
            }
        })
        .build();

    tauri::Builder::default()
        .plugin(shortcuts)
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .register_uri_scheme_protocol("frame", |ctx, request| frame_protocol(ctx.app_handle(), &request))
        .invoke_handler(tauri::generate_handler![
            start_capture,
            overlay_ready,
            finish_selection,
            cancel_selection,
            editor_ready,
            app_info,
            export_png,
            selftest_next
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory); // app de barra de menus, sem ícone na Dock

            let state = app.state::<AppState>();
            state.selftest.store(selftest, Ordering::SeqCst);

            // Atalhos globais (o registo pode falhar se outra app já os usar — fica registado no relatório).
            let mut registered = Vec::new();
            for (label, sc) in [("região", shortcut_region()), ("janela", shortcut_window())] {
                let ok = app.global_shortcut().register(sc).is_ok();
                registered.push((format!("{label}: {}", sc.into_string()), ok));
            }
            *state.shortcuts.lock() = registered;

            // Menu da bandeja (Windows) / barra de menus (macOS).
            let mi_region = MenuItem::with_id(app, "region", "Capturar região", true, Some("CmdOrCtrl+Shift+2"))?;
            let mi_window = MenuItem::with_id(app, "window", "Capturar janela", true, Some("CmdOrCtrl+Shift+1"))?;
            let mi_full = MenuItem::with_id(app, "fullscreen", "Capturar ecrã inteiro", true, None::<&str>)?;
            let mi_hud = MenuItem::with_id(app, "hud", "Mostrar barra de captura", true, None::<&str>)?;
            let mi_quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&mi_region, &mi_window, &mi_full, &sep, &mi_hud, &mi_quit])?;
            let mut tray = TrayIconBuilder::with_id("main")
                .tooltip("Recorte (protótipo)")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "region" => begin_capture(app, Mode::Region),
                    "window" => begin_capture(app, Mode::Window),
                    "fullscreen" => begin_capture(app, Mode::Fullscreen),
                    "hud" => {
                        if let Some(h) = app.get_webview_window("hud") {
                            let _ = h.show();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            // HUD no topo do monitor principal.
            if let (Some(hud), Ok(Some(m))) = (app.get_webview_window("hud"), app.primary_monitor()) {
                let size = hud.outer_size().unwrap_or(tauri::PhysicalSize::new(600, 64));
                let x = m.position().x + (m.size().width as i32 - size.width as i32) / 2;
                let y = m.position().y + (m.size().height as f64 * 0.04) as i32;
                let _ = hud.set_position(tauri::PhysicalPosition::new(x, y));
            }

            if !screen_permission(true) {
                eprintln!("[recorte] sem permissão de Gravação do ecrã (macOS) — as capturas mostrarão só o fundo");
            }
            if selftest {
                start_selftest(app.handle().clone());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Fechar o editor ou o HUD esconde-os; a app continua na bandeja.
            if let WindowEvent::CloseRequested { api, .. } = event {
                if matches!(window.label(), "editor" | "hud") {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o protótipo");
}
