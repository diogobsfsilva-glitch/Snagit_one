//! Impressora virtual (OUT-09), sem controlador próprio nem assinatura: uma impressora «Recorte» do
//! Windows que usa o controlador «Microsoft Print To PDF» que já vem com o sistema, ligada a uma porta
//! de ficheiro numa pasta da app. Cada impressão escreve um PDF nessa porta; a app vigia-a e converte
//! as páginas (leitor de PDF do Windows, `Windows.Data.Pdf`) num documento de várias páginas.
//!
//! Instalar e remover precisam de administrador (o sistema pede autorização uma vez).
//!
//! macOS: uma entrada «Enviar para o Recorte» no menu PDF do diálogo de impressão — um pequeno script em
//! `~/Library/PDF Services` (sem administrador) que copia o PDF para a mesma pasta vigiada. As páginas
//! são desenhadas pelo CoreGraphics (`CGPDFDocument`).

use std::path::{Path, PathBuf};

pub const PRINTER_NAME: &str = "Recorte";

/// Pasta vigiada e ficheiro onde o Windows escreve cada trabalho de impressão.
pub fn port_file(data_dir: &Path) -> PathBuf {
    data_dir.join("impressora").join("trabalho.pdf")
}

/// Script de instalação (corre elevado). O caminho vai entre plicas, com as plicas duplicadas.
pub fn install_script(port: &Path) -> String {
    let p = port.to_string_lossy().replace('\'', "''");
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         $port = '{p}'\n\
         if (-not (Get-PrinterPort -Name $port -ErrorAction SilentlyContinue)) {{ Add-PrinterPort -Name $port }}\n\
         if (-not (Get-Printer -Name '{PRINTER_NAME}' -ErrorAction SilentlyContinue)) {{ Add-Printer -Name '{PRINTER_NAME}' -DriverName 'Microsoft Print To PDF' -PortName $port }}\n"
    )
}

pub fn uninstall_script(port: &Path) -> String {
    let p = port.to_string_lossy().replace('\'', "''");
    format!(
        "$ErrorActionPreference = 'Continue'\n\
         Remove-Printer -Name '{PRINTER_NAME}' -ErrorAction SilentlyContinue\n\
         Start-Sleep -Seconds 1\n\
         Remove-PrinterPort -Name '{p}' -ErrorAction SilentlyContinue\n"
    )
}

/// Instala ou remove a impressora: no Windows com o script do PowerShell elevado, no macOS escrevendo ou
/// apagando o serviço de PDF.
pub fn setup(install: bool, port: &Path, scratch: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = scratch;
        let file = service_file().ok_or("pasta pessoal não encontrada")?;
        if !install {
            return match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(file.parent().ok_or("caminho inválido")?).map_err(|e| e.to_string())?;
        std::fs::write(&file, service_script(port)).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let script = if install { install_script(port) } else { uninstall_script(port) };
        run_elevated(&script, scratch)
    }
}

/// Nome da entrada no menu PDF do diálogo de impressão (macOS).
/// ponytail: só em pt-PT; traduzir com a língua da app se aparecerem utilizadores noutras línguas.
pub const SERVICE_NAME: &str = "Enviar para o Recorte";

/// `~/Library/PDF Services/Enviar para o Recorte` (macOS).
pub fn service_file() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Library").join("PDF Services").join(SERVICE_NAME))
}

/// Script do serviço de PDF. O macOS chama-o com o título, as opções e o caminho do PDF (`$3`); o PDF vai
/// para um nome temporário e só depois para o da porta, para a app nunca ler um ficheiro a meio.
pub fn service_script(port: &Path) -> String {
    let q = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"));
    let dir = port.parent().unwrap_or(Path::new("."));
    format!(
        "#!/bin/sh\n\
         # Recorte: cada PDF impresso vai para a pasta que a app vigia.\n\
         set -e\n\
         d={}\n\
         mkdir -p \"$d\"\n\
         t=\"$d/.recebido-$$.pdf\"\n\
         cp \"$3\" \"$t\"\n\
         mv -f \"$t\" {}\n",
        q(dir),
        q(port)
    )
}

/// Corre um script do PowerShell com elevação (pedido de autorização do Windows) e espera.
#[cfg(windows)]
pub fn run_elevated(script: &str, scratch: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let file = scratch.join(format!("impressora-{}.ps1", uuid::Uuid::new_v4()));
    std::fs::write(&file, format!("\u{feff}{script}")).map_err(|e| e.to_string())?;
    let f = file.to_string_lossy().replace('\'', "''");
    let outer = format!(
        "$p = Start-Process powershell -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','\"{f}\"'; exit $p.ExitCode"
    );
    let st = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &outer])
        .creation_flags(0x0800_0000)
        .status();
    let _ = std::fs::remove_file(&file);
    match st {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err("a operação foi cancelada ou o Windows recusou-a".into()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn run_elevated(_script: &str, _scratch: &Path) -> Result<(), String> {
    Err("A impressora virtual ainda não está disponível neste sistema.".into())
}

/// A impressora está instalada? (registo do spooler; não precisa de administrador para ler).
#[cfg(windows)]
pub fn installed() -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::*;
    let key = HSTRING::from(format!("SYSTEM\\CurrentControlSet\\Control\\Print\\Printers\\{PRINTER_NAME}"));
    unsafe {
        let mut h = HKEY::default();
        let ok = RegOpenKeyExW(HKEY_LOCAL_MACHINE, &key, None, KEY_READ, &mut h).is_ok();
        if ok {
            let _ = RegCloseKey(h);
        }
        ok
    }
}
#[cfg(target_os = "macos")]
pub fn installed() -> bool {
    service_file().is_some_and(|f| f.is_file())
}
#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn installed() -> bool {
    false
}

/// Páginas de um PDF como imagens (lado maior até `max_side`), pelo leitor de PDF do Windows.
#[cfg(windows)]
pub fn pdf_to_images(path: &Path, max_side: u32) -> Result<Vec<image::RgbaImage>, String> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
    let e = |err: windows::core::Error| format!("PDF: {}", err.message());
    // Lido da memória (sem StorageFile): evita o serviço intermediário de ficheiros do Windows, que
    // deixava a saída do processo presa.
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let src = InMemoryRandomAccessStream::new().map_err(e)?;
    let w = DataWriter::CreateDataWriter(&src).map_err(e)?;
    w.WriteBytes(&bytes).map_err(e)?;
    w.StoreAsync().map_err(e)?.join().map_err(e)?;
    w.FlushAsync().map_err(e)?.join().map_err(e)?;
    w.DetachStream().map_err(e)?;
    src.Seek(0).map_err(e)?;
    let doc = PdfDocument::LoadFromStreamAsync(&src).map_err(e)?.join().map_err(e)?;
    let n = doc.PageCount().map_err(e)?.min(200);
    let mut out = Vec::new();
    for i in 0..n {
        let page = doc.GetPage(i).map_err(e)?;
        let size = page.Size().map_err(e)?; // em DIP (1/96 pol.)
        // 2× (≈ 192 ppp) para o texto ficar nítido, limitado ao lado máximo.
        let k = (2.0f32).min(max_side as f32 / size.Width.max(size.Height).max(1.0));
        let opts = PdfPageRenderOptions::new().map_err(e)?;
        opts.SetDestinationWidth((size.Width * k).round().max(1.0) as u32).map_err(e)?;
        opts.SetDestinationHeight((size.Height * k).round().max(1.0) as u32).map_err(e)?;
        let stream = InMemoryRandomAccessStream::new().map_err(e)?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts).map_err(e)?.join().map_err(e)?;
        let len = stream.Size().map_err(e)? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).map_err(e)?).map_err(e)?;
        reader.LoadAsync(len).map_err(e)?.join().map_err(e)?;
        let mut buf = vec![0u8; len as usize];
        reader.ReadBytes(&mut buf).map_err(e)?;
        out.push(image::load_from_memory(&buf).map_err(|x| format!("PDF: {x}"))?.to_rgba8());
    }
    if out.is_empty() {
        return Err("o PDF não tem páginas".into());
    }
    Ok(out)
}

/// Páginas de um PDF como imagens (lado maior até `max_side`), pelo CoreGraphics. A escala é a mesma do
/// Windows (2 × 96 ppp ≈ 192 ppp, ou seja 8/3 píxeis por ponto PDF), em fundo branco.
/// ponytail: ignora a rotação da página (`/Rotate`); rodar a imagem se aparecerem PDFs deitados.
#[cfg(target_os = "macos")]
pub fn pdf_to_images(path: &Path, max_side: u32) -> Result<Vec<image::RgbaImage>, String> {
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_core_graphics::{kCGColorSpaceSRGB, CGBitmapContextCreate, CGColorSpace, CGImageAlphaInfo};
    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;
    #[link(name = "CoreGraphics", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(alloc: *const c_void, buf: *const u8, len: isize, dir: bool) -> *const c_void;
        fn CFRelease(cf: *const c_void);
        fn CGPDFDocumentCreateWithURL(url: *const c_void) -> *const c_void;
        fn CGPDFDocumentRelease(doc: *const c_void);
        fn CGPDFDocumentGetNumberOfPages(doc: *const c_void) -> usize;
        fn CGPDFDocumentGetPage(doc: *const c_void, n: usize) -> *const c_void;
        fn CGPDFPageGetBoxRect(page: *const c_void, kind: i32) -> CGRect;
        fn CGContextSetRGBFillColor(c: *const c_void, r: f64, g: f64, b: f64, a: f64);
        fn CGContextFillRect(c: *const c_void, rect: CGRect);
        fn CGContextScaleCTM(c: *const c_void, sx: f64, sy: f64);
        fn CGContextTranslateCTM(c: *const c_void, tx: f64, ty: f64);
        fn CGContextDrawPDFPage(c: *const c_void, page: *const c_void);
    }
    let bytes = path.as_os_str().as_bytes();
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, false);
        if url.is_null() {
            return Err("PDF: caminho inválido".into());
        }
        let doc = CGPDFDocumentCreateWithURL(url);
        CFRelease(url);
        if doc.is_null() {
            return Err("PDF: não foi possível abrir o ficheiro".into());
        }
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB));
        let mut out = Vec::new();
        let n = CGPDFDocumentGetNumberOfPages(doc).min(200);
        for i in 1..=n {
            let page = CGPDFDocumentGetPage(doc, i);
            if page.is_null() {
                continue;
            }
            let b = CGPDFPageGetBoxRect(page, 1); // kCGPDFCropBox: a área visível
            let k = (8.0 / 3.0f64).min(max_side as f64 / b.size.width.max(b.size.height).max(1.0));
            let (w, h) = ((b.size.width * k).round().max(1.0) as usize, (b.size.height * k).round().max(1.0) as usize);
            let mut buf = vec![0u8; w * h * 4];
            let Some(ctx) = CGBitmapContextCreate(buf.as_mut_ptr().cast(), w, h, 8, w * 4, space.as_deref(), CGImageAlphaInfo::PremultipliedLast.0) else {
                continue;
            };
            let c = objc2_core_foundation::CFRetained::as_ptr(&ctx).as_ptr() as *const c_void;
            CGContextSetRGBFillColor(c, 1.0, 1.0, 1.0, 1.0);
            CGContextFillRect(c, CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)));
            CGContextScaleCTM(c, k, k);
            CGContextTranslateCTM(c, -b.origin.x, -b.origin.y);
            CGContextDrawPDFPage(c, page);
            drop(ctx);
            if let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
                out.push(img);
            }
        }
        CGPDFDocumentRelease(doc);
        if out.is_empty() {
            return Err("o PDF não tem páginas".into());
        }
        Ok(out)
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn pdf_to_images(_path: &Path, _max_side: u32) -> Result<Vec<image::RgbaImage>, String> {
    Err("Ler PDF ainda não está disponível neste sistema.".into())
}

/// Argumento interno: o próprio executável converte um PDF em PNGs e sai.
pub const PDF_ARG: &str = "--recorte-pdf-pages";

/// Modo de conversão (processo filho): `exe --recorte-pdf-pages <pdf> <pasta> <lado>`. Devolve o código de
/// saída, ou `None` se não for este o modo.
pub fn pdf_child(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(PDF_ARG) {
        return None;
    }
    let (Some(pdf), Some(dir)) = (args.get(2), args.get(3)) else { return Some(2) };
    let max: u32 = args.get(4).and_then(|v| v.parse().ok()).unwrap_or(3000);
    let r = pdf_to_images(Path::new(pdf), max).and_then(|pages| {
        for (i, p) in pages.iter().enumerate() {
            p.save(Path::new(dir).join(format!("pagina-{i:03}.png"))).map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    match r {
        Ok(()) => Some(0),
        Err(e) => {
            let _ = std::fs::write(Path::new(dir).join("erro.txt"), e);
            Some(1)
        }
    }
}

/// Páginas de um PDF convertidas **noutro processo** (o próprio executável em modo `PDF_ARG`).
/// O leitor de PDF do Windows e a Media Foundation no mesmo processo deixam a saída do processo presa;
/// além disso, o PDF vem de fora (qualquer impressão), e assim um ficheiro malformado nunca afeta a app.
pub fn pdf_to_images_isolated(path: &Path, max_side: u32, scratch: &Path) -> Result<Vec<image::RgbaImage>, String> {
    let dir = scratch.join(format!("pdf-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(PDF_ARG).arg(path).arg(&dir).arg(max_side.to_string());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // sem janela
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let t = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(s);
        }
        if t.elapsed() > std::time::Duration::from_secs(90) {
            let _ = child.kill();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let result = match status {
        Some(s) if s.success() => {
            let mut files: Vec<_> = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().map(|x| x == "png").unwrap_or(false)).collect();
            files.sort();
            files.iter().map(|f| image::open(f).map(|i| i.to_rgba8()).map_err(|e| e.to_string())).collect::<Result<Vec<_>, _>>()
        }
        Some(_) => Err(std::fs::read_to_string(dir.join("erro.txt")).unwrap_or_else(|_| "não foi possível ler o PDF".into())),
        None => Err("o PDF demorou demasiado a converter".into()),
    };
    let _ = std::fs::remove_dir_all(&dir);
    match result {
        Ok(v) if v.is_empty() => Err("o PDF não tem páginas".into()),
        r => r,
    }
}

/// Vigia a porta: quando aparece um trabalho e o tamanho deixa de mudar, chama `on_job` com o caminho
/// de uma cópia (o original é apagado para a impressão seguinte). Corre numa thread própria.
pub fn watch(data_dir: PathBuf, on_job: impl Fn(PathBuf) + Send + 'static) {
    std::thread::spawn(move || {
        let port = port_file(&data_dir);
        let mut last: Option<u64> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let size = std::fs::metadata(&port).map(|m| m.len()).ok();
            match (size, last) {
                (Some(s), Some(l)) if s == l && s > 0 => {
                    let job = port.with_file_name(format!("trabalho-{}.pdf", uuid::Uuid::new_v4()));
                    // Só quando o Windows já fechou o ficheiro é que o nome pode mudar.
                    if std::fs::rename(&port, &job).is_ok() {
                        on_job(job);
                    }
                    last = None;
                }
                _ => last = size,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_com_caminhos_seguros() {
        let s = install_script(Path::new("C:\\Users\\o'neil\\Recorte\\impressora\\trabalho.pdf"));
        assert!(s.contains("$port = 'C:\\Users\\o''neil\\Recorte\\impressora\\trabalho.pdf'"));
        assert!(s.contains("-DriverName 'Microsoft Print To PDF'") && s.contains("Add-PrinterPort"));
        assert!(uninstall_script(Path::new("C:\\x.pdf")).contains("Remove-Printer -Name 'Recorte'"));
    }

    #[test]
    fn script_do_servico_de_pdf() {
        let s = service_script(Path::new("/Users/o'neil/Library/Application Support/Recorte/impressora/trabalho.pdf"));
        assert!(s.starts_with("#!/bin/sh\n"));
        assert!(s.contains("d='/Users/o'\\''neil/Library/Application Support/Recorte/impressora'\n"));
        assert!(s.contains("cp \"$3\" \"$t\"") && s.ends_with("mv -f \"$t\" '/Users/o'\\''neil/Library/Application Support/Recorte/impressora/trabalho.pdf'\n"));
    }

    /// O script corre como o diálogo de impressão o chama (título, opções, PDF) e deixa o PDF na porta;
    /// numa pasta temporária com espaço e plica no nome, sem instalar nada.
    #[cfg(unix)]
    #[test]
    fn script_entrega_o_pdf_na_porta() {
        let root = std::env::temp_dir().join(format!("recorte servico o'neil {}", uuid::Uuid::new_v4()));
        let port = root.join("impressora").join("trabalho.pdf");
        std::fs::create_dir_all(&root).unwrap();
        let (script, pdf) = (root.join("servico"), root.join("impresso.pdf"));
        std::fs::write(&script, service_script(&port)).unwrap();
        std::fs::write(&pdf, b"%PDF-1.4 ensaio").unwrap();
        let ok = std::process::Command::new("sh").arg(&script).args(["Título", "opções"]).arg(&pdf).status().unwrap().success();
        let got = std::fs::read(&port).ok();
        let _ = std::fs::remove_dir_all(&root);
        assert!(ok);
        assert_eq!(got.as_deref(), Some(&b"%PDF-1.4 ensaio"[..]));
    }

    /// PDF de duas páginas gerado pela própria app → duas imagens com as proporções e cores certas.
    /// No Windows fica fora da bateria normal: o leitor de PDF do Windows e a Media Foundation no mesmo
    /// processo deixam a saída presa (por isso a app converte noutro processo). Correr à parte:
    /// `cargo test --lib printer -- --ignored`; o autoteste cobre o caminho real (processo filho).
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    #[cfg_attr(windows, ignore)]
    fn pdf_para_imagens() {
        let a = image::RgbaImage::from_pixel(400, 300, image::Rgba([220, 40, 40, 255]));
        let b = image::RgbaImage::from_pixel(200, 400, image::Rgba([40, 80, 220, 255]));
        let pdf = crate::export::pdf_pages(&[(a, Vec::new()), (b, Vec::new())], 90).unwrap();
        let path = std::env::temp_dir().join(format!("recorte-pdf-{}.pdf", uuid::Uuid::new_v4()));
        std::fs::write(&path, pdf).unwrap();
        let pages = pdf_to_images(&path, 3000).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(pages.len(), 2);
        let ratio = |i: &image::RgbaImage| i.width() as f64 / i.height() as f64;
        assert!((ratio(&pages[0]) - 4.0 / 3.0).abs() < 0.02 && (ratio(&pages[1]) - 0.5).abs() < 0.02);
        let mid = |i: &image::RgbaImage| i.get_pixel(i.width() / 2, i.height() / 2).0;
        let close = |p: [u8; 4], c: [u8; 3]| (0..3).all(|k| (p[k] as i32 - c[k] as i32).abs() < 25);
        assert!(close(mid(&pages[0]), [220, 40, 40]) && close(mid(&pages[1]), [40, 80, 220]));
    }
}
