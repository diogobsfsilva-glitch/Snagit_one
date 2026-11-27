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
    /// HEIF/HEIC (OUT-12): pelo codificador do sistema (Windows: extensões HEIF e HEVC; macOS: M6-B).
    Heif,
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
            Format::Heif => "heic",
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
            Format::Heif => "HEIF image".into(),
            f => format!("{} image", f.extension().to_uppercase()),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Format::Png => "Imagem PNG",
            Format::Jpg => "Imagem JPEG",
            Format::Webp => "Imagem WebP",
            Format::Heif => "Imagem HEIF",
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
    if format == Format::Heif {
        return heif(&img, quality);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    match format {
        Format::Png | Format::Svg | Format::Heif => unreachable!(),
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
/// Texto para PDF em WinAnsi (cp1252): letras portuguesas e «€» mantêm-se; o resto vira «?».
fn pdf_text(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for c in s.chars() {
        let b = match c {
            '€' => 0x80,
            '‘' => 0x91, '’' => 0x92, '“' => 0x93, '”' => 0x94, '–' => 0x96, '—' => 0x97,
            c if (c as u32) < 0x80 || ((c as u32) >= 0xA0 && (c as u32) <= 0xFF) => c as u32 as u8,
            _ => b'?',
        };
        if matches!(b, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out
}

/// PDF pesquisável (OCR-04): a imagem e, por cima de cada palavra reconhecida, o texto invisível
/// (modo de desenho 3), à mesma posição e largura, para se poder pesquisar, selecionar e copiar.
/// `words`: (texto, [x, y, largura, altura] em píxeis da imagem).
pub fn pdf_searchable(png: &[u8], quality: u8, words: &[(String, [f64; 4])]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory_with_format(png, ImageFormat::Png).map_err(|e| e.to_string())?.to_rgba8();
    let layer = text_layer(img.height(), words);
    pdf_pages(&[(img, layer)], quality)
}

/// Mensagem quando o sistema não tem codificador de HEIF.
pub const HEIF_MISSING: &str = "Este Windows não tem codificador de HEIF: instale as extensões «HEIF Image Extensions» e «HEVC Video Extensions» da Microsoft Store.";

/// HEIF/HEIC pelo Windows Imaging Component (OUT-12). Só existe se as extensões HEIF e HEVC estiverem
/// instaladas; sem elas devolve `HEIF_MISSING`.
#[cfg(windows)]
pub fn heif(img: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    use windows::core::Interface;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream, PROPBAG2};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, STATSTG, STATFLAG_NONAME};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::System::Variant::VARIANT;
    let err = |e: windows::core::Error| format!("HEIF: {}", e.message());
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(err)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatHeif, std::ptr::null()).map_err(|_| HEIF_MISSING.to_string())?;
        let stream = CreateStreamOnHGlobal(Default::default(), true).map_err(err)?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache).map_err(err)?;
        let mut frame = None;
        let mut props = None;
        encoder.CreateNewFrame(&mut frame, &mut props).map_err(err)?;
        let frame = frame.ok_or("HEIF: sem fotograma")?;
        // Qualidade 0–1 (propriedade padrão dos codificadores com perdas).
        if let Some(bag) = props.as_ref() {
            let name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let opt = PROPBAG2 { pstrName: windows::core::PWSTR(name.as_ptr() as *mut _), ..Default::default() };
            let v = VARIANT::from(quality.clamp(1, 100) as f32 / 100.0);
            let _ = bag.Write(1, &opt, &v);
        }
        frame.Initialize(props.as_ref()).map_err(err)?;
        frame.SetSize(img.width(), img.height()).map_err(err)?;
        let mut bgra = img.as_raw().clone();
        for p in bgra.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        let bmp = factory.CreateBitmapFromMemory(img.width(), img.height(), &GUID_WICPixelFormat32bppBGRA, img.width() * 4, &bgra).map_err(err)?;
        frame.WriteSource(&bmp.cast::<IWICBitmapSource>().map_err(err)?, std::ptr::null()).map_err(err)?;
        frame.Commit().map_err(err)?;
        encoder.Commit().map_err(err)?;
        let mut st = STATSTG::default();
        stream.Stat(&mut st, STATFLAG_NONAME).map_err(err)?;
        let hg = GetHGlobalFromStream(&stream).map_err(err)?;
        let p = GlobalLock(hg) as *const u8;
        if p.is_null() {
            return Err("HEIF: memória".into());
        }
        let out = std::slice::from_raw_parts(p, st.cbSize as usize).to_vec();
        let _ = GlobalUnlock(hg);
        Ok(out)
    }
}

#[cfg(not(windows))]
pub fn heif(_img: &RgbaImage, _quality: u8) -> Result<Vec<u8>, String> {
    Err("A exportação em HEIF ainda não está disponível neste sistema.".into())
}

fn pdf_with_jpeg(img: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    pdf_pages(&[(img.clone(), Vec::new())], quality)
}

/// Camada de texto invisível para uma página (OCR-04): cada palavra à sua posição e largura.
pub fn text_layer(height: u32, words: &[(String, [f64; 4])]) -> Vec<u8> {
    let ph = height as f64 * 0.75;
    let mut text = b"\nBT 3 Tr\n".to_vec();
    for (t, r) in words {
        if t.trim().is_empty() || r[2] <= 0.0 || r[3] <= 0.0 {
            continue;
        }
        let fs = r[3] * 0.75 * 0.9;
        // Largura aproximada da Helvetica (≈ 0,5 em por carácter) ajustada à palavra com Tz.
        let approx = fs * 0.5 * t.chars().count().max(1) as f64;
        let tz = (100.0 * r[2] * 0.75 / approx).clamp(20.0, 400.0);
        let (x, y) = (r[0] * 0.75, ph - (r[1] + r[3] * 0.82) * 0.75);
        text.extend_from_slice(format!("/F1 {fs:.2} Tf {tz:.1} Tz 1 0 0 1 {x:.2} {y:.2} Tm (").as_bytes());
        text.extend_from_slice(&pdf_text(t));
        text.extend_from_slice(b") Tj\n");
    }
    text.extend_from_slice(b"ET");
    text
}

/// PDF com uma ou várias páginas (STP-02): cada imagem numa página do seu tamanho, com camada de
/// texto opcional. Objetos: 1 catálogo, 2 páginas, 3 informação, 4 fonte; depois, por página, a
/// página, a imagem e o conteúdo.
pub fn pdf_pages(pages: &[(RgbaImage, Vec<u8>)], quality: u8) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("sem páginas".into());
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let mut obj = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 5 + i * 3)).collect();
    obj(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).as_bytes());
    obj(&mut out, format!("<< /Producer (Recorte {}) >>", env!("CARGO_PKG_VERSION")).as_bytes());
    obj(&mut out, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    for (i, (img, layer)) in pages.iter().enumerate() {
        let rgb = flatten(img);
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, quality).encode_image(&rgb).map_err(|e| e.to_string())?;
        let (w, h) = (img.width(), img.height());
        let (pw, ph) = (w as f64 * 0.75, h as f64 * 0.75);
        let (image_id, content_id) = (6 + i * 3, 7 + i * 3);
        obj(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 {image_id} 0 R >> /Font << /F1 4 0 R >> >> /Contents {content_id} 0 R >>").as_bytes());
        let mut image_obj = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", jpg.len()).into_bytes();
        image_obj.extend_from_slice(&jpg);
        image_obj.extend_from_slice(b"\nendstream");
        obj(&mut out, &image_obj);
        let mut content = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im0 Do Q").into_bytes();
        content.extend_from_slice(layer);
        let mut content_obj = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        content_obj.extend_from_slice(&content);
        content_obj.extend_from_slice(b"\nendstream");
        obj(&mut out, &content_obj);
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HEIF: com o codec do sistema, sai um contentor ISO-BMFF («ftyp» + marca heic/mif1); sem ele,
    /// a mensagem que explica o que instalar.
    #[test]
    fn heif_ou_mensagem_clara() {
        let img = RgbaImage::from_fn(64, 48, |x, y| image::Rgba([(x * 4) as u8, (y * 5) as u8, 128, 255]));
        match heif(&img, 80) {
            Ok(b) => {
                assert!(b.len() > 32 && &b[4..8] == b"ftyp", "não é ISO-BMFF");
                let brand = String::from_utf8_lossy(&b[8..12]).to_string();
                assert!(["heic", "mif1", "heix", "msf1"].contains(&brand.as_str()), "marca {brand}");
                eprintln!("HEIF: codec presente, {} bytes", b.len());
            }
            Err(e) => {
                assert!(e == HEIF_MISSING || e.starts_with("A exportação em HEIF"), "{e}");
                eprintln!("HEIF: codec ausente neste sistema");
            }
        }
    }

    #[test]
    fn pdf_pesquisavel() {
        let words = vec![("Fatura".to_string(), [10.0, 5.0, 60.0, 16.0]), ("n.º (7)".to_string(), [80.0, 5.0, 50.0, 16.0]), ("1.250,00 €".to_string(), [10.0, 30.0, 90.0, 16.0])];
        let pdf = pdf_searchable(&sample_png(), 85, &words).unwrap();
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.starts_with("%PDF-1.4"));
        assert!(s.contains("BT 3 Tr") && s.contains("(Fatura) Tj"));
        // «º» em cp1252 (0xBA) e parênteses escapados: (n.º \(7\)) Tj
        let expected: &[u8] = &[b'(', b'n', b'.', 0xBA, b' ', b'\\', b'(', b'7', b'\\', b')', b')', b' ', b'T', b'j'];
        assert!(pdf.windows(expected.len()).any(|w| w == expected), "texto com «º» e parênteses");
        assert!(pdf.windows(2).any(|w| w == [b' ', 0x80]), "€ em cp1252");
        assert!(s.contains("/BaseFont /Helvetica") && s.contains("/Font << /F1 4 0 R >>"));
        // O PDF sem texto continua válido e com a mesma estrutura.
        let plain = convert(&sample_png(), Format::Pdf, 85).unwrap();
        assert!(String::from_utf8_lossy(&plain).contains("/Info 3 0 R"));
        // Várias páginas: uma /Page por imagem e a contagem certa.
        let img = image::load_from_memory(&sample_png()).unwrap().to_rgba8();
        let multi = pdf_pages(&[(img.clone(), Vec::new()), (img.clone(), Vec::new()), (img, Vec::new())], 80).unwrap();
        let m = String::from_utf8_lossy(&multi);
        assert!(m.contains("/Count 3") && m.matches("/Type /Page ").count() == 3, "páginas");
    }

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
