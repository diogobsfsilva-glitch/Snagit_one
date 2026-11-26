//! Exportação (OUT-01). O editor renderiza a página em PNG; aqui converte-se para o formato pedido.
//! A codificação fica no Rust porque o WKWebView (macOS) não codifica WebP no canvas.

use image::{DynamicImage, ImageFormat, RgbaImage};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Png,
    Jpg,
    Webp,
    Bmp,
    Tiff,
    Gif,
    Pdf,
    /// SVG (OUT-01): o documento vetorial é gerado pelo Estúdio; aqui só se valida e grava.
    Svg,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
            Format::Webp => "webp",
            Format::Bmp => "bmp",
            Format::Tiff => "tiff",
            Format::Gif => "gif",
            Format::Pdf => "pdf",
            Format::Svg => "svg",
        }
    }
    /// Nome do formato no idioma da interface (filtro do diálogo de gravação).
    pub fn label_for(self, lang: &str) -> String {
        if lang != "en-US" {
            return self.label().to_string();
        }
        match self {
            Format::Pdf => "PDF document".into(),
            Format::Svg => "SVG image".into(),
            f => format!("{} image", f.extension().to_uppercase()),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Format::Png => "Imagem PNG",
            Format::Jpg => "Imagem JPEG",
            Format::Webp => "Imagem WebP",
            Format::Bmp => "Imagem BMP",
            Format::Tiff => "Imagem TIFF",
            Format::Gif => "Imagem GIF",
            Format::Pdf => "Documento PDF",
            Format::Svg => "Imagem SVG",
        }
    }
}

/// Converte um PNG (RGBA) para o formato pedido. `quality` 1–100 (JPEG e PDF).
pub fn convert(png: &[u8], format: Format, quality: u8) -> Result<Vec<u8>, String> {
    if format == Format::Png {
        return Ok(png.to_vec());
    }
    if format == Format::Svg {
        // O corpo já é SVG (texto); verificar que é mesmo SVG antes de gravar.
        let head = String::from_utf8_lossy(&png[..png.len().min(512)]);
        return if head.contains("<svg") { Ok(png.to_vec()) } else { Err("conteúdo SVG inválido".into()) };
    }
    let img = image::load_from_memory_with_format(png, ImageFormat::Png).map_err(|e| e.to_string())?.to_rgba8();
    let mut out = std::io::Cursor::new(Vec::new());
    match format {
        Format::Png | Format::Svg => unreachable!(),
        Format::Jpg => {
            let rgb = flatten(&img);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100))
                .encode_image(&rgb)
                .map_err(|e| e.to_string())?;
        }
        Format::Webp => DynamicImage::ImageRgba8(img).write_to(&mut out, ImageFormat::WebP).map_err(|e| e.to_string())?,
        Format::Bmp => DynamicImage::ImageRgba8(img).write_to(&mut out, ImageFormat::Bmp).map_err(|e| e.to_string())?,
        Format::Tiff => DynamicImage::ImageRgba8(img).write_to(&mut out, ImageFormat::Tiff).map_err(|e| e.to_string())?,
        Format::Gif => DynamicImage::ImageRgba8(img).write_to(&mut out, ImageFormat::Gif).map_err(|e| e.to_string())?,
        Format::Pdf => return pdf_with_jpeg(&img, quality.clamp(1, 100)),
    }
    Ok(out.into_inner())
}

/// Remove a transparência sobre fundo branco (JPEG/PDF não têm alfa).
fn flatten(img: &RgbaImage) -> image::RgbImage {
    let mut rgb = image::RgbImage::new(img.width(), img.height());
    for (d, s) in rgb.pixels_mut().zip(img.pixels()) {
        let a = s[3] as u32;
        let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        *d = image::Rgb([mix(s[0]), mix(s[1]), mix(s[2])]);
    }
    rgb
}

/// PDF de uma página com a imagem em JPEG (DCTDecode). Tamanho da página: 1 px = 0,75 pt (96 ppp).
fn pdf_with_jpeg(img: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = flatten(img);
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, quality).encode_image(&rgb).map_err(|e| e.to_string())?;
    let (w, h) = (img.width(), img.height());
    let (pw, ph) = (w as f64 * 0.75, h as f64 * 0.75);
    let content = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im0 Do Q");
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    obj(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>").as_bytes());
    let mut image_obj = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", jpg.len()).into_bytes();
    image_obj.extend_from_slice(&jpg);
    image_obj.extend_from_slice(b"\nendstream");
    obj(&mut out, &image_obj);
    let mut content_obj = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    content_obj.extend_from_slice(content.as_bytes());
    content_obj.extend_from_slice(b"\nendstream");
    obj(&mut out, &content_obj);
    obj(&mut out, format!("<< /Producer (Recorte {}) >>", env!("CARGO_PKG_VERSION")).as_bytes());
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info {} 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1, offsets.len()).as_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_png() -> Vec<u8> {
        let mut img = RgbaImage::new(20, 10);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba([x as u8 * 10, 50, 200, if x < 5 { 0 } else { 255 }]);
        }
        let mut v = std::io::Cursor::new(Vec::new());
        img.write_to(&mut v, ImageFormat::Png).unwrap();
        v.into_inner()
    }

    #[test]
    fn every_format_decodes_back() {
        let png = sample_png();
        for f in [Format::Png, Format::Jpg, Format::Webp, Format::Bmp, Format::Tiff, Format::Gif] {
            let bytes = convert(&png, f, 85).unwrap();
            let img = image::load_from_memory(&bytes).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert_eq!((img.width(), img.height()), (20, 10), "{f:?}");
        }
    }

    #[test]
    fn jpeg_flattens_transparency_on_white() {
        let jpg = convert(&sample_png(), Format::Jpg, 100).unwrap();
        let img = image::load_from_memory(&jpg).unwrap().to_rgb8();
        assert!(img.get_pixel(1, 5)[0] > 240 && img.get_pixel(1, 5)[1] > 240);
    }

    #[test]
    fn pdf_is_well_formed() {
        let pdf = convert(&sample_png(), Format::Pdf, 80).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/MediaBox [0 0 15.00 7.50]"));
        assert!(text.trim_end().ends_with("%%EOF"));
        // A tabela xref (offsets em bytes) aponta para «1 0 obj» e para o objeto da imagem.
        let find = |needle: &[u8]| pdf.windows(needle.len()).rposition(|w| w == needle).unwrap();
        let tail = String::from_utf8(pdf[find(b"startxref\n") + 10..].to_vec()).unwrap();
        let xref_pos: usize = tail.lines().next().unwrap().parse().unwrap();
        assert!(pdf[xref_pos..].starts_with(b"xref"));
        let table = String::from_utf8(pdf[xref_pos..].to_vec()).unwrap();
        let offset = |i: usize| table.lines().nth(2 + i).unwrap()[..10].parse::<usize>().unwrap();
        assert!(pdf[offset(1)..].starts_with(b"1 0 obj"));
        assert!(pdf[offset(4)..].starts_with(b"4 0 obj"));
    }
}
