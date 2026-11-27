//! Reconhecimento de texto (OCR-01) com posições (OCR-02/04/05, RED-01) e deteção de rostos (RED-01).
//!
//! Windows: motores do próprio sistema, `Windows.Media.Ocr` (línguas do perfil) e
//! `Windows.Media.FaceAnalysis` — sem modelos descarregados e sem envio de dados para fora.
//! macOS: previsto com o Vision no M6-B; por agora devolve «indisponível».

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

#[cfg(not(windows))]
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

    #[test]
    fn uniao_de_retangulos() {
        assert_eq!(union([[0.0, 0.0, 10.0, 5.0], [20.0, 2.0, 5.0, 10.0]]), Some([0.0, 0.0, 25.0, 12.0]));
        assert_eq!(union(Vec::<Rect>::new()), None);
    }
}
