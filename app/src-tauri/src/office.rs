//! Documentos editáveis a partir de um documento de várias páginas (guia de passos): Word (`.docx`),
//! PowerPoint (`.pptx`) e Markdown. O Word e o PowerPoint são ZIP com XML (Office Open XML) — escritos à
//! mão, com o mínimo de partes que as aplicações exigem, sem dependências novas. O Keynote e o Pages
//! abrem os mesmos ficheiros.
//!
//! Cada página entra como imagem PNG (já com as anotações), precedida de um título editável.

use std::io::Write;

/// Uma página: título e imagem PNG.
pub struct Page {
    pub heading: String,
    pub png: Vec<u8>,
}

/// Escapa texto para XML.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            // Caracteres de controlo não são XML válido.
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' => {}
            c => o.push(c),
        }
    }
    o
}

/// Largura e altura de um PNG, pelo cabeçalho IHDR.
fn png_size(png: &[u8]) -> Result<(u64, u64), String> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return Err("imagem PNG inválida".into());
    }
    let be = |i: usize| u32::from_be_bytes([png[i], png[i + 1], png[i + 2], png[i + 3]]) as u64;
    Ok((be(16).max(1), be(20).max(1)))
}

/// Ajusta `w`×`h` a uma caixa (mantém a proporção).
fn fit(w: u64, h: u64, max_w: u64, max_h: u64) -> (u64, u64) {
    let k = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
    (((w as f64) * k).round() as u64, ((h as f64) * k).round() as u64)
}

fn zip_parts(parts: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let deflate = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, data) in parts {
        let opts = if name.ends_with(".png") { stored } else { deflate };
        z.start_file(name.as_str(), opts).map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const REL_DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const NS_PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

fn rels(items: &[(String, &str, String)]) -> Vec<u8> {
    let body: String = items.iter().map(|(id, ty, target)| format!(r#"<Relationship Id="{id}" Type="{ty}" Target="{target}"/>"#)).collect();
    format!(r#"{XML}<Relationships xmlns="{NS_PKG_REL}">{body}</Relationships>"#).into_bytes()
}

/// Word: título, e para cada página o seu título e a imagem (A4, margens de 2 cm).
pub fn docx(title: &str, pages: &[Page]) -> Result<Vec<u8>, String> {
    // Largura útil do A4 com margens de 2 cm: 9 638 twips = 6 120 130 EMU; altura limitada a ~23,5 cm.
    const MAX_W: u64 = 6_120_130;
    const MAX_H: u64 = 8_460_000;
    let heading = |text: &str, half_points: u32| {
        format!(r#"<w:p><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="{half_points}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#, esc(text))
    };
    let mut body = heading(title, 40);
    let mut parts = Vec::new();
    let mut doc_rels = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        let n = i + 1;
        let (w, h) = png_size(&p.png)?;
        let (cx, cy) = fit(w, h, MAX_W, MAX_H);
        body.push_str(&heading(&p.heading, 28));
        body.push_str(&format!(
            r#"<w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{n}" name="Imagem {n}" descr="{alt}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{n}" name="imagem{n}.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rIdImg{n}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
            alt = esc(&p.heading)
        ));
        doc_rels.push((format!("rIdImg{n}"), REL_IMAGE, format!("media/imagem{n}.png")));
        parts.push((format!("word/media/imagem{n}.png"), p.png.clone()));
    }
    let document = format!(
        r#"{XML}<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="{NS_R}" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="567" w:footer="567" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let types = format!(
        r#"{XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="png" ContentType="image/png"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#
    );
    let mut all = vec![
        ("[Content_Types].xml".to_string(), types.into_bytes()),
        ("_rels/.rels".to_string(), rels(&[("rId1".into(), REL_DOC, "word/document.xml".into())])),
        ("word/document.xml".to_string(), document.into_bytes()),
        ("word/_rels/document.xml.rels".to_string(), rels(&doc_rels)),
    ];
    all.extend(parts);
    zip_parts(&all)
}

/// Tema mínimo (cores, letras e estilos de preenchimento) que o PowerPoint exige.
fn theme() -> String {
    let c = |name: &str, hex: &str| format!(r#"<a:{name}><a:srgbClr val="{hex}"/></a:{name}>"#);
    let colors: String = [("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "1F2933"), ("lt2", "E8ECEF"), ("accent1", "107A6E"), ("accent2", "E5484D"), ("accent3", "3E63DD"), ("accent4", "F5A524"), ("accent5", "8E4EC6"), ("accent6", "30A46C"), ("hlink", "3E63DD"), ("folHlink", "8E4EC6")]
        .iter()
        .map(|(n, h)| c(n, h))
        .collect();
    let solid = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let line = r#"<a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#;
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    let font = r#"<a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/>"#;
    format!(
        r#"{XML}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Recorte"><a:themeElements><a:clrScheme name="Recorte">{colors}</a:clrScheme><a:fontScheme name="Recorte"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="Recorte"><a:fillStyleLst>{solid}{solid}{solid}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst><a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst><a:bgFillStyleLst>{solid}{solid}{solid}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#
    )
}

const NS_P: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const EMPTY_TREE: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;

/// Caixa de texto editável.
fn text_box(id: u32, (x, y, w, h): (u64, u64, u64, u64), text: &str, size: u32) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Texto {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/><a:p><a:r><a:rPr lang="pt-PT" sz="{size}" b="1"/><a:t>{}</a:t></a:r></a:p></p:txBody></p:sp>"#,
        esc(text)
    )
}

/// PowerPoint 16:9: um diapositivo de título e um por página (título editável e a imagem ajustada).
pub fn pptx(title: &str, pages: &[Page]) -> Result<Vec<u8>, String> {
    const W: u64 = 12_192_000;
    const H: u64 = 6_858_000;
    const MARGIN: u64 = 457_200;
    const TITLE_H: u64 = 685_800;
    let slide_xml = |tree: &str| format!(r#"{XML}<p:sld {NS_P}><p:cSld><p:spTree>{EMPTY_TREE}{tree}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#);
    let layout_rel = |extra: &[(String, &str, String)]| {
        let mut v = vec![("rId1".to_string(), "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", "../slideLayouts/slideLayout1.xml".to_string())];
        v.extend(extra.iter().cloned());
        rels(&v)
    };
    let mut slides: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    // Diapositivo de título.
    slides.push((slide_xml(&text_box(2, (MARGIN, H / 2 - TITLE_H, W - 2 * MARGIN, TITLE_H * 2), title, 4000)).into_bytes(), layout_rel(&[])));
    let mut media = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        let n = i + 1;
        let (w, h) = png_size(&p.png)?;
        let top = MARGIN / 2 + TITLE_H;
        let (cx, cy) = fit(w, h, W - 2 * MARGIN, H - top - MARGIN / 2);
        let (x, y) = ((W - cx) / 2, top + (H - top - MARGIN / 2 - cy) / 2);
        let pic = format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="3" name="Imagem {n}" descr="{alt}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#,
            alt = esc(&p.heading)
        );
        let tree = text_box(2, (MARGIN, MARGIN / 2, W - 2 * MARGIN, TITLE_H), &p.heading, 2800) + &pic;
        slides.push((slide_xml(&tree).into_bytes(), layout_rel(&[("rId2".into(), REL_IMAGE, format!("../media/imagem{n}.png"))])));
        media.push((format!("ppt/media/imagem{n}.png"), p.png.clone()));
    }

    let mut pres_rels = vec![
        ("rId1".to_string(), "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster", "slideMasters/slideMaster1.xml".to_string()),
        ("rId2".to_string(), "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", "theme/theme1.xml".to_string()),
    ];
    let mut ids = String::new();
    let mut overrides = String::new();
    for k in 1..=slides.len() {
        pres_rels.push((format!("rId{}", k + 2), "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide", format!("slides/slide{k}.xml")));
        ids.push_str(&format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 255 + k, k + 2));
        overrides.push_str(&format!(r#"<Override PartName="/ppt/slides/slide{k}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#));
    }
    let presentation = format!(
        r#"{XML}<p:presentation {NS_P}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{W}" cy="{H}"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#
    );
    let master = format!(
        r#"{XML}<p:sldMaster {NS_P}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{EMPTY_TREE}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>"#
    );
    let layout = format!(r#"{XML}<p:sldLayout {NS_P} type="blank" preserve="1"><p:cSld name="Em branco"><p:spTree>{EMPTY_TREE}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#);
    let types = format!(
        r#"{XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="png" ContentType="image/png"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>{overrides}</Types>"#
    );
    let mut all = vec![
        ("[Content_Types].xml".to_string(), types.into_bytes()),
        ("_rels/.rels".to_string(), rels(&[("rId1".into(), REL_DOC, "ppt/presentation.xml".into())])),
        ("ppt/presentation.xml".to_string(), presentation.into_bytes()),
        ("ppt/_rels/presentation.xml.rels".to_string(), rels(&pres_rels)),
        ("ppt/slideMasters/slideMaster1.xml".to_string(), master.into_bytes()),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels".to_string(),
            rels(&[
                ("rId1".into(), "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout", "../slideLayouts/slideLayout1.xml".into()),
                ("rId2".into(), "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme", "../theme/theme1.xml".into()),
            ]),
        ),
        ("ppt/slideLayouts/slideLayout1.xml".to_string(), layout.into_bytes()),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels".to_string(),
            rels(&[("rId1".into(), "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster", "../slideMasters/slideMaster1.xml".into())]),
        ),
        ("ppt/theme/theme1.xml".to_string(), theme().into_bytes()),
    ];
    for (k, (xml, r)) in slides.into_iter().enumerate() {
        all.push((format!("ppt/slides/slide{}.xml", k + 1), xml));
        all.push((format!("ppt/slides/_rels/slide{}.xml.rels", k + 1), r));
    }
    all.extend(media);
    zip_parts(&all)
}

/// Markdown: o texto e os nomes das imagens (que ficam na pasta `images_dir`, ao lado do `.md`).
pub fn markdown(title: &str, pages: &[Page], images_dir: &str) -> (String, Vec<(String, Vec<u8>)>) {
    // Texto de Markdown: escapar os caracteres que mudariam a formatação.
    let md = |s: &str| s.chars().fold(String::new(), |mut o, c| {
        if "\\`*_{}[]<>()#+!|".contains(c) {
            o.push('\\');
        }
        o.push(c);
        o
    });
    let mut out = format!("# {}\n", md(title));
    let mut files = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        let file = format!("pagina-{:02}.png", i + 1);
        // `<…>` aceita espaços no caminho (CommonMark).
        out.push_str(&format!("\n## {}\n\n![{}](<{images_dir}/{file}>)\n", md(&p.heading), md(&p.heading)));
        files.push((file, p.png.clone()));
    }
    (out, files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([16, 122, 110, 255]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn pages() -> Vec<Page> {
        vec![Page { heading: "Passo 1 — abrir <menu> & «Ficheiro»".into(), png: png(400, 300) }, Page { heading: "Passo 2".into(), png: png(200, 400) }]
    }

    fn entry(zip: &[u8], name: &str) -> String {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
        let mut s = String::new();
        z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn word_com_titulos_escapados_e_imagens() {
        let d = docx("Guia & teste", &pages()).unwrap();
        let doc = entry(&d, "word/document.xml");
        assert!(doc.contains("Guia &amp; teste") && doc.contains("abrir &lt;menu&gt; &amp; «Ficheiro»"));
        assert_eq!(doc.matches("<wp:inline").count(), 2);
        // 400×300 ajusta à largura útil; 200×400 fica limitado pela altura, sem passar da largura.
        assert!(doc.contains(r#"<wp:extent cx="6120130" cy="4590098"/>"#), "{doc}");
        assert!(entry(&d, "word/_rels/document.xml.rels").contains("media/imagem2.png"));
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&d)).unwrap();
        assert!(z.by_name("word/media/imagem1.png").is_ok());
    }

    #[test]
    fn powerpoint_com_um_diapositivo_por_pagina() {
        let p = pptx("Guia", &pages()).unwrap();
        let pres = entry(&p, "ppt/presentation.xml");
        assert_eq!(pres.matches("<p:sldId ").count(), 3); // título + 2 páginas
        assert!(entry(&p, "[Content_Types].xml").contains("/ppt/slides/slide3.xml"));
        let s2 = entry(&p, "ppt/slides/slide2.xml");
        assert!(s2.contains("abrir &lt;menu&gt;") && s2.contains(r#"r:embed="rId2""#));
        assert!(entry(&p, "ppt/slides/_rels/slide3.xml.rels").contains("../media/imagem2.png"));
        assert!(entry(&p, "ppt/theme/theme1.xml").contains("<a:fmtScheme"));
    }

    /// Amostras para abrir à mão (Word, PowerPoint, Keynote, Pages):
    /// `RECORTE_OFFICE_DIR=<pasta> cargo test --lib -- --ignored --nocapture gera_amostras`.
    #[test]
    #[ignore]
    fn gera_amostras() {
        let dir = std::path::PathBuf::from(std::env::var("RECORTE_OFFICE_DIR").expect("defina RECORTE_OFFICE_DIR"));
        std::fs::write(dir.join("guia.docx"), docx("Guia de ensaio", &pages()).unwrap()).unwrap();
        std::fs::write(dir.join("guia.pptx"), pptx("Guia de ensaio", &pages()).unwrap()).unwrap();
    }

    #[test]
    fn markdown_com_imagens_ao_lado() {
        let (text, files) = markdown("Guia [v2]", &pages(), "Guia v2-imagens");
        assert!(text.starts_with("# Guia \\[v2\\]\n"));
        assert!(text.contains("![Passo 2](<Guia v2-imagens/pagina-02.png>)"));
        assert_eq!(files.len(), 2);
        assert!(png_size(&files[0].1).is_ok() && png_size(b"nada").is_err());
    }
}
