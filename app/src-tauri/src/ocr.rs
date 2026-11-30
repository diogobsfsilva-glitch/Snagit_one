//! Reconhecimento de texto (OCR-01) com posições (OCR-02/04/05, RED-01) e deteção de rostos (RED-01).
//!
//! Windows: motores do próprio sistema, `Windows.Media.Ocr` (línguas do perfil) e
//! `Windows.Media.FaceAnalysis` — sem modelos descarregados e sem envio de dados para fora.
//! macOS: o Vision (`VNRecognizeTextRequest`, com deteção da língua, e `VNDetectFaceRectanglesRequest`),
//! também local.

use serde::Serialize;

/// Retângulo em píxeis da imagem original: [x, y, largura, altura].
pub type Rect = [f64; 4];

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: Rect,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Line {
    pub text: String,
    pub rect: Rect,
    pub words: Vec<Word>,
}

/// Imagem RGBA → texto, linha a linha.
pub fn recognize(width: u32, height: u32, rgba: &[u8]) -> Result<String, String> {
    Ok(layout(width, height, rgba)?.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n"))
}

/// Altura das faixas para imagens altas (capturas com rolagem) e sobreposição entre faixas.
const BAND: u32 = 1600;
const OVERLAP: u32 = 120;

/// Imagem RGBA → linhas e palavras com posição.
///
/// Imagens altas (ex.: capturas com rolagem) são lidas em faixas sobrepostas: assim cada faixa pode
/// ser ampliada 2× (o motor lê muito melhor texto de ecrã ampliado) sem passar do tamanho máximo.
/// As linhas da zona sobreposta contam só na faixa onde ficam mais ao centro.
pub fn layout(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Line>, String> {
    if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
        return Err("imagem inválida".into());
    }
    if height <= BAND + OVERLAP || width > 2000 {
        return imp::layout(width, height, rgba);
    }
    let row = (width * 4) as usize;
    let mut out = Vec::new();
    let mut top = 0u32;
    while top < height {
        let h = (BAND + OVERLAP).min(height - top);
        let band = &rgba[top as usize * row..(top + h) as usize * row];
        // Zona desta faixa que «manda»: metade da sobreposição para cada lado.
        let keep_from = if top == 0 { 0.0 } else { (OVERLAP / 2) as f64 };
        let keep_to = if top + h >= height { h as f64 } else { (h - OVERLAP / 2) as f64 };
        for mut l in imp::layout(width, h, band)? {
            let cy = l.rect[1] + l.rect[3] / 2.0;
            if cy < keep_from || cy >= keep_to {
                continue;
            }
            l.rect[1] += top as f64;
            for w in &mut l.words {
                w.rect[1] += top as f64;
            }
            out.push(l);
        }
        if top + h >= height {
            break;
        }
        top += BAND;
    }
    Ok(out)
}

/// Rostos (RED-01): retângulos em píxeis da imagem.
/// Remover o fundo de uma fotografia: só fica o motivo principal (pessoas, objetos, animais), o resto passa a
/// transparente. macOS 14+ pelo Vision, no dispositivo; `None` se não houver motivo. No Windows não há
/// equivalente no sistema (fica para um serviço externo).
pub fn subject_cutout(img: &image::RgbaImage) -> Result<Option<image::RgbaImage>, String> {
    #[cfg(target_os = "macos")]
    {
        let Some(alpha) = imp::subject_alpha(img.width(), img.height(), img.as_raw())? else { return Ok(None) };
        let mut out = img.clone();
        for (p, a) in out.pixels_mut().zip(alpha) {
            p[3] = p[3].min(a);
        }
        Ok(Some(out))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = img;
        Err("Remover o fundo de fotografias só existe no macOS.".into())
    }
}

pub fn faces(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Rect>, String> {
    if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
        return Err("imagem inválida".into());
    }
    imp::faces(width, height, rgba)
}

/// Aumenta imagens pequenas: o motor do Windows lê muito melhor texto de ecrã a 2×.
fn upscale_factor(width: u32, height: u32, max_dim: u32) -> u32 {
    let side = width.max(height);
    if side * 2 <= max_dim.min(4000) { 2 } else { 1 }
}

/// União de retângulos.
pub fn union(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    let mut it = rects.into_iter();
    let f = it.next()?;
    let (mut x0, mut y0, mut x1, mut y1) = (f[0], f[1], f[0] + f[2], f[1] + f[3]);
    for r in it {
        x0 = x0.min(r[0]);
        y0 = y0.min(r[1]);
        x1 = x1.max(r[0] + r[2]);
        y1 = y1.max(r[1] + r[3]);
    }
    Some([x0, y0, x1 - x0, y1 - y0])
}

#[cfg(windows)]
mod imp {
    use super::{union, Line, Rect, Word};
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::FaceAnalysis::FaceDetector;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    fn e(err: windows::core::Error) -> String {
        format!("OCR: {}", err.message())
    }

    fn bitmap(w: u32, h: u32, rgba: &[u8]) -> Result<SoftwareBitmap, String> {
        let mut bgra = rgba.to_vec();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let writer = DataWriter::new().map_err(e)?;
        writer.WriteBytes(&bgra).map_err(e)?;
        let buffer = writer.DetachBuffer().map_err(e)?;
        SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, w as i32, h as i32).map_err(e)
    }

    pub fn layout(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Line>, String> {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|_| "Nenhuma língua de reconhecimento de texto instalada no Windows (Definições → Hora e idioma → Idioma).".to_string())?;
        let max_dim = OcrEngine::MaxImageDimension().map_err(e)?;
        let k = super::upscale_factor(width, height, max_dim);
        let bmp = if k == 1 {
            if width > max_dim || height > max_dim {
                return Err(format!("imagem demasiado grande para OCR (máx. {max_dim} px)"));
            }
            bitmap(width, height, rgba)?
        } else {
            let img = image::RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or("imagem inválida")?;
            let big = image::imageops::resize(&img, width * k, height * k, image::imageops::FilterType::CatmullRom);
            bitmap(width * k, height * k, big.as_raw())?
        };
        let result = engine.RecognizeAsync(&bmp).map_err(e)?.join().map_err(e)?;
        let kf = k as f64;
        let mut lines = Vec::new();
        for line in result.Lines().map_err(e)? {
            let mut words = Vec::new();
            for w in line.Words().map_err(e)? {
                let r = w.BoundingRect().map_err(e)?;
                words.push(Word {
                    text: w.Text().map_err(e)?.to_string_lossy(),
                    rect: [r.X as f64 / kf, r.Y as f64 / kf, r.Width as f64 / kf, r.Height as f64 / kf],
                });
            }
            let rect: Rect = union(words.iter().map(|w| w.rect)).unwrap_or([0.0; 4]);
            lines.push(Line { text: line.Text().map_err(e)?.to_string_lossy(), rect, words });
        }
        Ok(lines)
    }

    pub fn faces(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Rect>, String> {
        if !FaceDetector::IsSupported().unwrap_or(false) {
            return Err("deteção de rostos não suportada neste sistema".into());
        }
        let det = FaceDetector::CreateAsync().map_err(e)?.join().map_err(e)?;
        let gray = SoftwareBitmap::Convert(&bitmap(width, height, rgba)?, BitmapPixelFormat::Gray8).map_err(e)?;
        let found = det.DetectFacesAsync(&gray).map_err(e)?.join().map_err(e)?;
        let mut out = Vec::new();
        for f in found {
            let b = f.FaceBox().map_err(e)?;
            out.push([b.X as f64, b.Y as f64, b.Width as f64, b.Height as f64]);
        }
        Ok(out)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{union, Line, Rect, Word};
    use objc2::rc::Retained;
    use objc2::{msg_send, AnyThread};
    use objc2_core_foundation::CGRect;
    use objc2_foundation::{NSArray, NSDictionary, NSError, NSRange};
    use objc2_vision::{
        VNDetectFaceRectanglesRequest, VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizedText, VNRectangleObservation,
        VNRequest, VNRequestTextRecognitionLevel,
    };

    fn e(err: Retained<NSError>) -> String {
        format!("OCR: {}", err.localizedDescription())
    }

    fn run(width: u32, height: u32, rgba: &[u8], request: &VNRequest) -> Result<(), String> {
        let img = crate::sck::cg_image(width, height, rgba)?;
        let handler = unsafe { VNImageRequestHandler::initWithCGImage_options(VNImageRequestHandler::alloc(), &img, &NSDictionary::new()) };
        handler.performRequests_error(&NSArray::from_slice(&[request])).map_err(e)
    }

    /// Caixa normalizada do Vision (origem em baixo, à esquerda) → píxeis da imagem (origem em cima).
    pub(super) fn to_px(b: CGRect, w: f64, h: f64) -> Rect {
        [b.origin.x * w, (1.0 - b.origin.y - b.size.height) * h, b.size.width * w, b.size.height * h]
    }

    /// Palavras (separadas por espaços) com o intervalo em UTF-16, como o `NSString` conta.
    pub(super) fn word_ranges(text: &str) -> Vec<(&str, NSRange)> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        for (i, part) in text.split(' ').enumerate() {
            if i > 0 {
                pos += 1;
            }
            let len = part.encode_utf16().count();
            if len > 0 {
                out.push((part, NSRange::new(pos, len)));
            }
            pos += len;
        }
        out
    }

    fn word_box(t: &VNRecognizedText, r: NSRange) -> Option<CGRect> {
        // `boundingBoxForRange:error:` não vem nos bindings gerados.
        let err: *mut *mut NSError = std::ptr::null_mut();
        let obs: Option<Retained<VNRectangleObservation>> = unsafe { msg_send![t, boundingBoxForRange: r, error: err] };
        obs.map(|o| unsafe { o.boundingBox() })
    }

    pub fn layout(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Line>, String> {
        let req = VNRecognizeTextRequest::new();
        req.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        req.setUsesLanguageCorrection(true);
        req.setAutomaticallyDetectsLanguage(true);
        run(width, height, rgba, &req)?;
        let (w, h) = (width as f64, height as f64);
        let mut lines = Vec::new();
        for obs in req.results().map(|r| r.to_vec()).unwrap_or_default() {
            let Some(best) = obs.topCandidates(1).firstObject() else { continue };
            let text = best.string().to_string();
            let words: Vec<Word> = word_ranges(&text)
                .into_iter()
                .filter_map(|(t, r)| Some(Word { text: t.to_string(), rect: to_px(word_box(&best, r)?, w, h) }))
                .collect();
            let rect = union(words.iter().map(|w| w.rect)).unwrap_or_else(|| to_px(unsafe { obs.boundingBox() }, w, h));
            lines.push(Line { text, rect, words });
        }
        // O Vision não garante a ordem de leitura: de cima para baixo, depois da esquerda para a direita.
        lines.sort_by(|a, b| (a.rect[1] + a.rect[3] / 2.0).total_cmp(&(b.rect[1] + b.rect[3] / 2.0)).then(a.rect[0].total_cmp(&b.rect[0])));
        Ok(lines)
    }

    /// Opacidade (0–255) do motivo principal em cada píxel, pelo Vision (o mesmo do «levantar o motivo»,
    /// macOS 14+). `None` se não encontrar nenhum motivo.
    pub fn subject_alpha(width: u32, height: u32, rgba: &[u8]) -> Result<Option<Vec<u8>>, String> {
        use objc2_core_video::{
            CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
            CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
        };
        use objc2_vision::VNGenerateForegroundInstanceMaskRequest;
        let fail = |err: Retained<NSError>| format!("Remover fundo: {}", err.localizedDescription());
        let img = crate::sck::cg_image(width, height, rgba)?;
        let handler = unsafe { VNImageRequestHandler::initWithCGImage_options(VNImageRequestHandler::alloc(), &img, &NSDictionary::new()) };
        let req = unsafe { VNGenerateForegroundInstanceMaskRequest::new() };
        let r: &VNRequest = &req;
        handler.performRequests_error(&NSArray::from_slice(&[r])).map_err(fail)?;
        let Some(obs) = unsafe { req.results() }.and_then(|r| r.firstObject()) else { return Ok(None) };
        let all = unsafe { obs.allInstances() };
        if all.count() == 0 {
            return Ok(None);
        }
        let pb = unsafe { obs.generateScaledMaskForImageForInstances_fromRequestHandler_error(&all, &handler) }.map_err(fail)?;
        unsafe { CVPixelBufferLockBaseAddress(&pb, CVPixelBufferLockFlags::ReadOnly) };
        let (mw, mh, row) = (CVPixelBufferGetWidth(&pb), CVPixelBufferGetHeight(&pb), CVPixelBufferGetBytesPerRow(&pb));
        let format = CVPixelBufferGetPixelFormatType(&pb);
        let base = CVPixelBufferGetBaseAddress(&pb) as *const u8;
        let (w, h) = (width as usize, height as usize);
        let mut out = vec![0u8; w * h];
        if !base.is_null() && mw > 0 && mh > 0 {
            for y in 0..h {
                let sy = (y * mh / h).min(mh - 1);
                let line = unsafe { std::slice::from_raw_parts(base.add(sy * row), row) };
                for x in 0..w {
                    let sx = (x * mw / w).min(mw - 1);
                    out[y * w + x] = match format {
                        0x4C30_3066 => (f32::from_ne_bytes(line[sx * 4..sx * 4 + 4].try_into().unwrap()).clamp(0.0, 1.0) * 255.0).round() as u8, // 'L00f'
                        _ => line[sx], // 'L008' e outros de 8 bits
                    };
                }
            }
        }
        unsafe { CVPixelBufferUnlockBaseAddress(&pb, CVPixelBufferLockFlags::ReadOnly) };
        Ok(Some(out))
    }

    pub fn faces(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Rect>, String> {
        let req = unsafe { VNDetectFaceRectanglesRequest::new() };
        run(width, height, rgba, &req)?;
        let found = unsafe { req.results() }.map(|r| r.to_vec()).unwrap_or_default();
        Ok(found.iter().map(|f| to_px(unsafe { f.boundingBox() }, width as f64, height as f64)).collect())
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
mod imp {
    use super::{Line, Rect};
    pub fn layout(_w: u32, _h: u32, _rgba: &[u8]) -> Result<Vec<Line>, String> {
        Err("O reconhecimento de texto ainda não está disponível neste sistema.".into())
    }
    pub fn faces(_w: u32, _h: u32, _rgba: &[u8]) -> Result<Vec<Rect>, String> {
        Err("A deteção de rostos ainda não está disponível neste sistema.".into())
    }
}

#[cfg(test)]
mod tests {
    /// Vision real (correr à parte, `-- --ignored`): um disco escuro sobre fundo claro liso deve sair
    /// com o fundo transparente e o disco opaco; num fundo só liso, sem motivo, `None` ou quase tudo transparente.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn remover_fundo_real() {
        let img = image::RgbaImage::from_fn(400, 300, |x, y| {
            let (dx, dy) = (x as f32 - 200.0, y as f32 - 150.0);
            if dx * dx + dy * dy < 80.0 * 80.0 { image::Rgba([200, 40, 40, 255]) } else { image::Rgba([235, 235, 225, 255]) }
        });
        match subject_cutout(&img).unwrap() {
            Some(out) => {
                eprintln!("canto {:?} centro {:?}", out.get_pixel(5, 5), out.get_pixel(200, 150));
                assert!(out.get_pixel(5, 5)[3] < 64, "fundo transparente");
                assert!(out.get_pixel(200, 150)[3] > 192, "motivo opaco");
            }
            None => eprintln!("o Vision não viu motivo nesta imagem sintética"),
        }
    }

    use super::*;

    #[test]
    fn rejeita_imagem_invalida() {
        assert!(recognize(2, 2, &[0; 3]).is_err());
        assert!(recognize(0, 0, &[]).is_err());
        assert!(faces(1, 1, &[0; 3]).is_err());
    }

    /// Ensaio com o motor real: `RECORTE_OCR_PNG=<imagem> cargo test -- --ignored --nocapture ocr_real`.
    #[test]
    #[ignore]
    fn ocr_real() {
        let path = std::env::var("RECORTE_OCR_PNG").expect("defina RECORTE_OCR_PNG");
        let img = image::open(path).unwrap().to_rgba8();
        let t = std::time::Instant::now();
        let lines = layout(img.width(), img.height(), img.as_raw()).unwrap();
        println!("OCR em {:?}:", t.elapsed());
        for l in &lines {
            println!("{:?} {}", l.rect.map(|v| v.round()), l.text);
        }
        assert!(!lines.is_empty());
    }

    #[test]
    fn aumenta_so_imagens_pequenas() {
        assert_eq!(upscale_factor(800, 600, 10000), 2);
        assert_eq!(upscale_factor(3000, 1200, 10000), 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn vision_caixas_e_palavras() {
        use objc2_core_foundation::{CGPoint, CGRect, CGSize};
        // Caixa no topo à esquerda (origem do Vision em baixo) numa imagem 200×100.
        let r = imp::to_px(CGRect::new(CGPoint::new(0.1, 0.8), CGSize::new(0.5, 0.2)), 200.0, 100.0);
        assert_eq!(r.map(|v| v.round()), [20.0, 0.0, 100.0, 20.0]);
        // Intervalos em UTF-16: «€» conta 1, espaços duplos não criam palavras vazias.
        let w: Vec<_> = imp::word_ranges("IBAN  12€ ok").into_iter().map(|(t, r)| (t, r.location, r.length)).collect();
        assert_eq!(w, [("IBAN", 0, 4), ("12€", 6, 3), ("ok", 10, 2)]);
    }

    #[test]
    fn uniao_de_retangulos() {
        assert_eq!(union([[0.0, 0.0, 10.0, 5.0], [20.0, 2.0, 5.0, 10.0]]), Some([0.0, 0.0, 25.0, 12.0]));
        assert_eq!(union(Vec::<Rect>::new()), None);
    }
}
