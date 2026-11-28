//! Captura no macOS com o ScreenCaptureKit (M6-B; macOS 14 ou posterior).
//!
//! Substitui o `CGWindowListCreateImage` (obsoleto) que o `xcap` usa: a imagem sai em **sRGB** (e não no
//! espaço de cor do ecrã, p. ex. Display P3), sem cursor e sem as janelas protegidas desta app. Devolve
//! também os identificadores das janelas de aplicação (camadas 0–19), para a lista de janelas não incluir a barra
//! de menus, o Dock nem a Central de notificações.

use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSWindowSharingType};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{kCGColorSpaceExtendedLinearSRGB, kCGColorSpaceSRGB, CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{SCCaptureDynamicRange, SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration, SCWindow};

const TIMEOUT: Duration = Duration::from_secs(5);

/// Os objetos do ScreenCaptureKit chegam noutra fila; só passam de uma thread para outra uma vez.
struct Sendable<T>(T);
unsafe impl<T> Send for Sendable<T> {}

fn error_text(e: *mut NSError) -> String {
    match unsafe { e.as_ref() } {
        Some(e) => e.localizedDescription().to_string(),
        None => "erro desconhecido".into(),
    }
}

pub(crate) fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| {
        let r = unsafe { Retained::retain(c) }.ok_or_else(|| error_text(e));
        let _ = tx.send(Sendable(r));
    });
    unsafe { SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true, true, &block) };
    rx.recv_timeout(TIMEOUT).map_err(|_| "ScreenCaptureKit: sem resposta (permissão de Gravação do ecrã?)".to_string())?.0
}

/// Corre `f` na thread principal (o AppKit só se consulta aí) e devolve o resultado.
pub(crate) fn on_main<T: Send>(f: impl FnOnce(MainThreadMarker) -> T + Send) -> T {
    if let Some(mtm) = MainThreadMarker::new() {
        return f(mtm);
    }
    let mut out = None;
    let slot = &mut out;
    dispatch2::DispatchQueue::main().exec_sync(move || *slot = Some(f(MainThreadMarker::new().expect("fila principal"))));
    out.expect("exec_sync corre sempre o bloco")
}

/// Números das janelas desta app marcadas como protegidas (`content_protected`) e visíveis.
fn protected_window_numbers() -> Vec<u32> {
    on_main(|mtm| {
        NSApplication::sharedApplication(mtm)
            .windows()
            .iter()
            .filter(|w| w.isVisible() && w.sharingType() == NSWindowSharingType::None)
            .map(|w| w.windowNumber() as u32)
            .collect()
    })
}

/// Desenha a imagem em `w`×`h` píxeis num contexto RGBA sRGB (alfa **pré-multiplicado**): o CoreGraphics
/// converte a cor se a origem vier noutro espaço e redimensiona se o tamanho for outro.
pub(crate) fn draw_srgb(img: &CGImage, w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; w * h * 4];
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).ok_or("espaço de cor sRGB")?;
    {
        let ctx = unsafe { CGBitmapContextCreate(buf.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), CGImageAlphaInfo::PremultipliedLast.0) }
            .ok_or("CGBitmapContextCreate")?;
        CGContext::draw_image(Some(&ctx), CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)), Some(img));
    }
    Ok(buf)
}

/// RGBA (8 bits, alfa ignorado) → `CGImage` sRGB, para o Vision.
pub(crate) fn cg_image(w: u32, h: u32, rgba: &[u8]) -> Result<CFRetained<CGImage>, String> {
    let (w, h) = (w as usize, h as usize);
    let mut buf = rgba.to_vec();
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })).ok_or("espaço de cor sRGB")?;
    let ctx = unsafe { CGBitmapContextCreate(buf.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), CGImageAlphaInfo::NoneSkipLast.0) }
        .ok_or("CGBitmapContextCreate")?;
    // Copia os píxeis: a imagem não depende de `buf` depois de o contexto ser libertado.
    objc2_core_graphics::CGBitmapContextCreateImage(Some(&ctx)).ok_or_else(|| "CGBitmapContextCreateImage".into())
}

/// A captura do ecrã é opaca: o alfa pré-multiplicado não altera as cores.
fn to_srgb_rgba(img: &CGImage) -> Result<image::RgbaImage, String> {
    let (w, h) = (CGImage::width(Some(img)), CGImage::height(Some(img)));
    image::RgbaImage::from_raw(w as u32, h as u32, draw_srgb(img, w, h)?).ok_or_else(|| "imagem inválida".into())
}

/// Captura o ecrã `display_id` (o `CGDirectDisplayID`, igual a `xcap::Monitor::id()`) em píxeis físicos.
/// Devolve a imagem em sRGB e os números das janelas de aplicação no ecrã (camadas 0–19).
pub fn capture_display(display_id: u32) -> Result<(image::RgbaImage, Vec<u32>), String> {
    capture(display_id, None)
}

/// Captura só um retângulo do ecrã (em pontos, relativo ao canto do ecrã): rolagem e gravação.
/// Reutiliza o filtro durante `FILTER_TTL` (pedir a lista de janelas em cada fotograma limitava a gravação
/// a ~23 fps; assim chega aos 30).
/// ponytail: uma janela protegida aberta há menos de 1 s pode aparecer; usar um `SCStream` se isso incomodar.
pub fn capture_rect(display_id: u32, x: f64, y: f64, w: f64, h: f64) -> Result<image::RgbaImage, String> {
    let rect = CGRect::new(CGPoint::new(x, y), CGSize::new(w, h));
    let mut cache = FILTER.lock().unwrap_or_else(|p| p.into_inner());
    let fresh = cache.as_ref().is_some_and(|c| c.0 .0 == display_id && c.0 .1.elapsed() < FILTER_TTL);
    if !fresh {
        *cache = Some(Sendable((display_id, Instant::now(), make_filter(display_id)?.0)));
    }
    let filter = cache.as_ref().map(|c| c.0 .2.clone()).expect("filtro");
    drop(cache);
    shoot(&filter, Some(rect), false)
}

const FILTER_TTL: Duration = Duration::from_secs(1);
static FILTER: std::sync::Mutex<Option<Sendable<(u32, Instant, Retained<SCContentFilter>)>>> = std::sync::Mutex::new(None);

/// Números das janelas «de aplicação» no ecrã: camadas 0–19 (normais, flutuantes, painéis e utilitários).
/// Ficam de fora o Dock (20), a barra de menus (24), os menus (101) e o que está acima.
pub fn normal_window_ids() -> Result<Vec<u32>, String> {
    let content = shareable_content()?;
    Ok(unsafe { content.windows() }.iter().filter(|w| unsafe { w.windowLayer() } < 20).map(|w| unsafe { w.windowID() }).collect())
}

/// Janela vista pelo `xcap` e pelo ScreenCaptureKit: retângulo em pontos globais e processo dono.
pub struct TopWindow {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub pid: u32,
}

/// A janela de aplicação (camadas 0–19) de cima no ponto `x`, `y` (pontos globais), pela ordem do `xcap`.
pub fn top_window_at(x: f64, y: f64) -> Option<TopWindow> {
    let normal = normal_window_ids().ok()?;
    for w in xcap::Window::all().ok()? {
        if !normal.contains(&w.id().unwrap_or(0)) || w.is_minimized().unwrap_or(false) {
            continue;
        }
        let (Ok(wx), Ok(wy), Ok(ww), Ok(wh)) = (w.x(), w.y(), w.width(), w.height()) else { continue };
        let (wx, wy, ww, wh) = (wx as f64, wy as f64, ww as f64, wh as f64);
        if x >= wx && y >= wy && x < wx + ww && y < wy + wh {
            return Some(TopWindow { x: wx, y: wy, w: ww, h: wh, pid: w.pid().unwrap_or(0) });
        }
    }
    None
}

/// Menus abertos (CAP-06): janelas na camada dos menus (`kCGPopUpMenuWindowLevel` = 101) e no ecrã, com o
/// retângulo em pontos globais e o processo dono.
pub fn menu_windows() -> Result<Vec<TopWindow>, String> {
    let content = shareable_content()?;
    let windows = unsafe { content.windows() };
    Ok(windows
        .iter()
        .filter(|w| unsafe { w.windowLayer() } == 101 && unsafe { w.isOnScreen() })
        .map(|w| {
            let f = unsafe { w.frame() };
            let pid = unsafe { w.owningApplication() }.map(|a| unsafe { a.processID() } as u32).unwrap_or(0);
            TopWindow { x: f.origin.x, y: f.origin.y, w: f.size.width, h: f.size.height, pid }
        })
        .collect())
}

fn capture(display_id: u32, source: Option<CGRect>) -> Result<(image::RgbaImage, Vec<u32>), String> {
    let (filter, normal) = make_filter(display_id)?;
    // CAP-07: num ecrã com EDR ativo, a captura SDR corta as cores acima do branco canal a canal (um
    // realce laranja saía branco). Aí captura-se em HDR e reduz-se como no Windows (`hdr::tonemap`).
    // ponytail: só nas capturas de imagem; a rolagem e a gravação (`capture_rect`) ficam em SDR, pela
    // velocidade.
    let hdr = edr_active(display_id);
    Ok((shoot(&filter, source, hdr)?, normal))
}

/// O ecrã tem EDR ativo (margem acima do branco SDR) neste momento?
fn edr_active(display_id: u32) -> bool {
    use objc2_app_kit::NSScreen;
    on_main(move |mtm| {
        NSScreen::screens(mtm).iter().any(|s| {
            let id = s.deviceDescription().objectForKey(&objc2_foundation::NSString::from_str("NSScreenNumber"))
                .and_then(|n| n.downcast::<objc2_foundation::NSNumber>().ok())
                .map(|n| n.unsignedIntValue());
            id == Some(display_id) && s.maximumExtendedDynamicRangeColorComponentValue() > 1.0
        })
    })
}

/// Filtro do ecrã sem as janelas protegidas desta app, e os números das janelas normais.
fn make_filter(display_id: u32) -> Result<(Retained<SCContentFilter>, Vec<u32>), String> {
    let content = shareable_content()?;
    let display = unsafe { content.displays() }
        .iter()
        .find(|d| unsafe { d.displayID() } == display_id)
        .ok_or("ecrã não encontrado no ScreenCaptureKit")?;
    let windows = unsafe { content.windows() };
    let normal: Vec<u32> = windows.iter().filter(|w| unsafe { w.windowLayer() } < 20).map(|w| unsafe { w.windowID() }).collect();

    let hidden = protected_window_numbers();
    let excluded: Vec<Retained<SCWindow>> = windows.iter().filter(|w| hidden.contains(&unsafe { w.windowID() })).collect();
    let excluded = NSArray::from_retained_slice(&excluded);
    let filter = unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &excluded) };
    Ok((filter, normal))
}

fn shoot(filter: &SCContentFilter, source: Option<CGRect>, hdr: bool) -> Result<image::RgbaImage, String> {
    let scale = unsafe { filter.pointPixelScale() } as f64;
    let rect = source.unwrap_or(unsafe { filter.contentRect() });
    let config = unsafe { SCStreamConfiguration::new() };
    unsafe {
        if source.is_some() {
            config.setSourceRect(rect);
        }
        config.setWidth((rect.size.width * scale).round() as usize);
        config.setHeight((rect.size.height * scale).round() as usize);
        config.setShowsCursor(false); // o cursor é capturado à parte (CAP-04)
        config.setColorSpaceName(kCGColorSpaceSRGB);
    }
    // O HDR no SCScreenshotManager existe a partir do macOS 15.
    let hdr = hdr && unsafe { objc2_foundation::NSObjectProtocol::respondsToSelector(&*config, objc2::sel!(setCaptureDynamicRange:)) };
    if hdr {
        unsafe {
            config.setCaptureDynamicRange(SCCaptureDynamicRange::HDRLocalDisplay);
            config.setColorSpaceName(kCGColorSpaceExtendedLinearSRGB);
        }
    }

    let (tx, rx) = mpsc::channel();
    let block = RcBlock::new(move |img: *mut CGImage, e: *mut NSError| {
        let r = NonNull::new(img).map(|p| unsafe { CFRetained::retain(p) }).ok_or_else(|| error_text(e));
        let _ = tx.send(Sendable(r));
    });
    unsafe { SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(filter, &config, Some(&block)) };
    let img = rx.recv_timeout(TIMEOUT).map_err(|_| "ScreenCaptureKit: a captura não respondeu".to_string())?.0?;
    if hdr { to_tonemapped_rgba(&img) } else { to_srgb_rgba(&img) }
}

/// Imagem HDR → FP16 sRGB linear estendido (1,0 = branco SDR, como o scRGB do Windows a 80 nits) →
/// `hdr::tonemap`: o SDR fica intacto e os realces descem mantendo o tom.
fn to_tonemapped_rgba(img: &CGImage) -> Result<image::RgbaImage, String> {
    let (w, h) = (CGImage::width(Some(img)), CGImage::height(Some(img)));
    let mut buf = vec![0u8; w * h * 8];
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceExtendedLinearSRGB })).ok_or("espaço de cor linear estendido")?;
    // alfa pré-multiplicado no fim | componentes float | 16 bits little-endian
    let info = CGImageAlphaInfo::PremultipliedLast.0 | (1 << 8) | (1 << 12);
    {
        let ctx = unsafe { CGBitmapContextCreate(buf.as_mut_ptr().cast(), w, h, 16, w * 8, Some(&space), info) }.ok_or("CGBitmapContextCreate (FP16)")?;
        CGContext::draw_image(Some(&ctx), CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)), Some(img));
    }
    let rgba = crate::hdr::tonemap(&buf, w, h, w * 8, 80.0);
    image::RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or_else(|| "imagem inválida".into())
}
