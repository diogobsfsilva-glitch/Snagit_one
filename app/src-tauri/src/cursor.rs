//! Captura do cursor como imagem separada (CAP-04 / CAP-04b).
//!
//! Windows: `GetCursorInfo` + `DrawIconEx` desenhado sobre preto e sobre branco; o alfa sai da diferença
//! (funciona também com cursores monocromáticos e invertidos). macOS: imagem do `NSCursor` do sistema.

pub struct CursorImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub hotspot: (i32, i32),
    /// Posição do *hotspot* no ecrã virtual, em píxeis físicos.
    pub screen_x: i32,
    pub screen_y: i32,
}

#[cfg(windows)]
pub fn grab() -> Option<CursorImage> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    unsafe {
        let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        GetCursorInfo(&mut ci).ok()?;
        if ci.flags.0 & CURSOR_SHOWING.0 == 0 || ci.hCursor.is_invalid() {
            return None;
        }
        let mut ii = ICONINFO::default();
        GetIconInfo(HICON(ci.hCursor.0), &mut ii).ok()?;
        // Tamanho real do bitmap do cursor (respeita a escala e o tamanho definidos pelo utilizador).
        let (w, h) = {
            let mut bm = BITMAP::default();
            let src = if !ii.hbmColor.is_invalid() { ii.hbmColor } else { ii.hbmMask };
            GetObjectW(HGDIOBJ(src.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
            let h = if ii.hbmColor.is_invalid() { bm.bmHeight / 2 } else { bm.bmHeight };
            (bm.bmWidth.max(1), h.max(1))
        };
        let render = |background: u8| -> Option<Vec<u8>> {
            let dc = CreateCompatibleDC(None);
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // de cima para baixo
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            let len = (w * h * 4) as usize;
            std::ptr::write_bytes(bits as *mut u8, background, len);
            let ok = DrawIconEx(dc, 0, 0, HICON(ci.hCursor.0), w, h, 0, None, DI_NORMAL).is_ok();
            let out = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(dc);
            ok.then_some(out)
        };
        let black = render(0);
        let white = render(255);
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        }
        let (black, white) = (black?, white?);
        let mut rgba = Vec::with_capacity(black.len());
        for (b, wpx) in black.chunks_exact(4).zip(white.chunks_exact(4)) {
            // alfa = 255 − (branco − preto); cor = preto ÷ alfa (desfazer a pré-multiplicação).
            let a = 255 - (wpx[1] as i32 - b[1] as i32).clamp(0, 255);
            let un = |c: u8| if a == 0 { 0 } else { ((c as i32 * 255) / a).min(255) as u8 };
            rgba.extend_from_slice(&[un(b[2]), un(b[1]), un(b[0]), a as u8]);
        }
        let POINT { x, y } = ci.ptScreenPos;
        Some(CursorImage {
            width: w as u32,
            height: h as u32,
            rgba,
            hotspot: (ii.xHotspot as i32, ii.yHotspot as i32),
            screen_x: x,
            screen_y: y,
        })
    }
}

/// macOS: imagem do cursor do sistema (`NSCursor`) à escala do ecrã onde está o ponteiro.
/// ponytail: `currentSystemCursor` está obsoleto e a Apple avisa que passará a devolver `nil`; nesse caso
/// usa-se a seta normal (a forma real perde-se, a posição não). Alternativa futura: duas capturas SCK,
/// com e sem `showsCursor`, e a diferença.
#[cfg(target_os = "macos")]
pub fn grab() -> Option<CursorImage> {
    use objc2_app_kit::NSCursor;
    use objc2_core_graphics::CGEvent;
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    // Posição global em pontos, com a origem no canto superior esquerdo do ecrã principal (como o xcap).
    let p = CGEvent::location(CGEvent::new(None).as_deref());
    let scale = xcap::Monitor::from_point(p.x as i32, p.y as i32).ok()?.scale_factor().ok()? as f64;
    let (w, h, rgba, hotspot) = crate::sck::on_main(move |_| {
        #[allow(deprecated)]
        let cursor = NSCursor::currentSystemCursor().unwrap_or_else(NSCursor::arrowCursor);
        let (image, hs) = (cursor.image(), cursor.hotSpot());
        let size = image.size();
        let (w, h) = ((size.width * scale).round().max(1.0) as usize, (size.height * scale).round().max(1.0) as usize);
        let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w as f64, h as f64));
        let cg = unsafe { image.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
        let rgba = crate::sck::draw_srgb(&cg, w, h).ok()?;
        Some((w, h, rgba, ((hs.x * scale).round() as i32, (hs.y * scale).round() as i32)))
    })?;
    Some(CursorImage {
        width: w as u32,
        height: h as u32,
        rgba: unpremultiply(rgba),
        hotspot,
        screen_x: (p.x * scale).round() as i32,
        screen_y: (p.y * scale).round() as i32,
    })
}

/// RGBA com alfa pré-multiplicado → alfa direto (o formato de `CursorImage`).
#[cfg(target_os = "macos")]
fn unpremultiply(mut px: Vec<u8>) -> Vec<u8> {
    for c in px.chunks_exact_mut(4) {
        let a = c[3] as u32;
        if a > 0 && a < 255 {
            for v in &mut c[..3] {
                *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    px
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn grab() -> Option<CursorImage> {
    None
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn desfaz_a_pre_multiplicacao() {
        // Meio transparente: (100, 50, 0) pré-multiplicado por 128/255 → volta à cor original.
        let out = super::unpremultiply(vec![50, 25, 0, 128, 7, 7, 7, 0, 9, 8, 7, 255]);
        assert_eq!(&out[..4], &[100, 50, 0, 128]);
        assert_eq!(&out[4..8], &[7, 7, 7, 0]); // alfa 0: fica como está
        assert_eq!(&out[8..], &[9, 8, 7, 255]);
    }
}
