//! Reconhecimento de texto (OCR-01).
//!
//! Windows: motor do sistema `Windows.Media.Ocr` (sem dependências externas, usa as línguas do perfil).
//! macOS: previsto com o Vision (`VNRecognizeTextRequest`) no marco M6; por agora devolve «indisponível».

/// Imagem RGBA → texto, linha a linha.
pub fn recognize(width: u32, height: u32, rgba: &[u8]) -> Result<String, String> {
    if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
        return Err("imagem inválida".into());
    }
    imp::recognize(width, height, rgba)
}

/// Aumenta imagens pequenas: o motor do Windows lê muito melhor texto de ecrã a 2×.
fn upscale_factor(width: u32, height: u32, max_dim: u32) -> u32 {
    let side = width.max(height);
    if side * 2 <= max_dim.min(4000) { 2 } else { 1 }
}

#[cfg(windows)]
mod imp {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    pub fn recognize(width: u32, height: u32, rgba: &[u8]) -> Result<String, String> {
        let e = |err: windows::core::Error| format!("OCR: {}", err.message());
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|_| "Nenhuma língua de reconhecimento de texto instalada no Windows (Definições → Hora e idioma → Idioma).".to_string())?;
        let max_dim = OcrEngine::MaxImageDimension().map_err(e)?;
        let k = super::upscale_factor(width, height, max_dim);
        let (w, h, bgra) = if k == 1 {
            if width > max_dim || height > max_dim {
                return Err(format!("imagem demasiado grande para OCR (máx. {max_dim} px)"));
            }
            (width, height, to_bgra(rgba))
        } else {
            let img = image::RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or("imagem inválida")?;
            let big = image::imageops::resize(&img, width * k, height * k, image::imageops::FilterType::CatmullRom);
            (width * k, height * k, to_bgra(big.as_raw()))
        };
        let writer = DataWriter::new().map_err(e)?;
        writer.WriteBytes(&bgra).map_err(e)?;
        let buffer = writer.DetachBuffer().map_err(e)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, w as i32, h as i32).map_err(e)?;
        let result = engine.RecognizeAsync(&bitmap).map_err(e)?.join().map_err(e)?;
        let mut lines = Vec::new();
        for line in result.Lines().map_err(e)? {
            lines.push(line.Text().map_err(e)?.to_string_lossy());
        }
        Ok(lines.join("\n"))
    }

    fn to_bgra(rgba: &[u8]) -> Vec<u8> {
        let mut v = rgba.to_vec();
        for px in v.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        v
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn recognize(_w: u32, _h: u32, _rgba: &[u8]) -> Result<String, String> {
        Err("O reconhecimento de texto ainda não está disponível neste sistema.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejeita_imagem_invalida() {
        assert!(recognize(2, 2, &[0; 3]).is_err());
        assert!(recognize(0, 0, &[]).is_err());
    }

    /// Ensaio com o motor real: `RECORTE_OCR_PNG=<imagem> cargo test -- --ignored --nocapture ocr_real`.
    #[test]
    #[ignore]
    fn ocr_real() {
        let path = std::env::var("RECORTE_OCR_PNG").expect("defina RECORTE_OCR_PNG");
        let img = image::open(path).unwrap().to_rgba8();
        let t = std::time::Instant::now();
        let text = recognize(img.width(), img.height(), img.as_raw()).unwrap();
        println!("OCR em {:?}:\n{text}", t.elapsed());
        assert!(!text.trim().is_empty());
    }

    #[test]
    fn aumenta_so_imagens_pequenas() {
        assert_eq!(upscale_factor(800, 600, 10000), 2);
        assert_eq!(upscale_factor(3000, 1200, 10000), 1);
    }
}
