//! Miniaturas dos documentos `.rcx` no Explorador do Windows (LIB-08).
//!
//! *Thumbnail handler* COM (IThumbnailProvider + IInitializeWithStream): o Explorador entrega o
//! ficheiro como fluxo; lê-se a entrada `thumbnail.png` do ZIP e devolve-se um bitmap de 32 bits com
//! alfa. Registado por utilizador (HKCU) pela app — não precisa de administrador nem de assinatura.
//! Registado só para o utilizador, o Windows carrega-o no processo que pede a miniatura (o próprio
//! Explorador): por isso nenhuma função exportada pode deixar escapar um pânico — todas passam por
//! `guard`, que o transforma num código de erro COM.

use std::io::{Cursor, Read};

/// Identificador COM do *handler* (próprio desta app).
pub const CLSID_STR: &str = "{73D31E7A-29F0-4B78-8F26-65E2B8D9213C}";
pub const CLSID_U128: u128 = 0x73D31E7A_29F0_4B78_8F26_65E2B8D9213C;

/// Miniatura PNG dentro de um `.rcx` (ZIP), decodificada e reduzida para caber em `cx`×`cx`.
pub fn thumbnail(rcx: &[u8], cx: u32) -> Option<image::RgbaImage> {
    let mut z = zip::ZipArchive::new(Cursor::new(rcx)).ok()?;
    let mut f = z.by_name("thumbnail.png").ok()?;
    if f.size() > 20 * 1024 * 1024 {
        return None;
    }
    let mut png = Vec::new();
    f.read_to_end(&mut png).ok()?;
    let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png).ok()?.to_rgba8();
    let cx = cx.clamp(16, 2048);
    if img.width() <= cx && img.height() <= cx {
        return Some(img);
    }
    let k = cx as f64 / img.width().max(img.height()) as f64;
    let (w, h) = (((img.width() as f64 * k).round() as u32).max(1), ((img.height() as f64 * k).round() as u32).max(1));
    Some(image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle))
}

/// BGRA pré-multiplicado (o formato que o Explorador espera com alfa).
pub fn to_bgra_premultiplied(img: &image::RgbaImage) -> Vec<u8> {
    img.pixels()
        .flat_map(|p| {
            let a = p[3] as u32;
            [(p[2] as u32 * a / 255) as u8, (p[1] as u32 * a / 255) as u8, (p[0] as u32 * a / 255) as u8, p[3]]
        })
        .collect()
}

#[cfg(windows)]
mod com {
    use super::*;
    use std::ffi::c_void;
    use std::sync::Mutex;
    use windows::core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT};
    use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, S_FALSE};
    use windows::Win32::Graphics::Gdi::{CreateDIBSection, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP};
    use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IStream};
    use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithStream, IInitializeWithStream_Impl};
    use windows::Win32::UI::Shell::{IThumbnailProvider, IThumbnailProvider_Impl, WTSAT_ARGB, WTS_ALPHATYPE};

    const MAX_FILE: usize = 512 * 1024 * 1024;

    /// Corre `f` e converte um pânico em E_FAIL (um pânico não pode atravessar a fronteira COM).
    fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(E_FAIL.into()))
    }

    fn clsid() -> GUID {
        GUID::from_u128(CLSID_U128)
    }

    #[implement(IThumbnailProvider, IInitializeWithStream)]
    struct Provider {
        data: Mutex<Vec<u8>>,
    }

    impl IInitializeWithStream_Impl for Provider_Impl {
        fn Initialize(&self, pstream: Ref<'_, IStream>, _grfmode: u32) -> Result<()> {
            guard(|| self.initialize(pstream))
        }
    }

    impl Provider_Impl {
        fn initialize(&self, pstream: Ref<'_, IStream>) -> Result<()> {
            let s = pstream.ok()?;
            let mut out = Vec::new();
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let mut read = 0u32;
                let hr = unsafe { s.Read(buf.as_mut_ptr() as *mut c_void, buf.len() as u32, Some(&mut read)) };
                if hr.is_err() {
                    return Err(hr.into());
                }
                out.extend_from_slice(&buf[..read as usize]);
                if read == 0 || hr == S_FALSE || out.len() > MAX_FILE {
                    break;
                }
            }
            *self.data.lock().map_err(|_| windows::core::Error::from(E_FAIL))? = out;
            Ok(())
        }
    }

    impl IThumbnailProvider_Impl for Provider_Impl {
        fn GetThumbnail(&self, cx: u32, phbmp: *mut HBITMAP, pdwalpha: *mut WTS_ALPHATYPE) -> Result<()> {
            guard(|| self.thumb(cx, phbmp, pdwalpha))
        }
    }

    impl Provider_Impl {
        fn thumb(&self, cx: u32, phbmp: *mut HBITMAP, pdwalpha: *mut WTS_ALPHATYPE) -> Result<()> {
            if phbmp.is_null() || pdwalpha.is_null() {
                return Err(E_POINTER.into());
            }
            let data = self.data.lock().map_err(|_| windows::core::Error::from(E_FAIL))?;
            let img = thumbnail(&data, cx).ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let px = to_bgra_premultiplied(&img);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: img.width() as i32,
                    biHeight: -(img.height() as i32), // de cima para baixo
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            unsafe {
                let mut bits: *mut c_void = std::ptr::null_mut();
                let bmp = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
                if bits.is_null() {
                    return Err(E_FAIL.into());
                }
                std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len());
                *phbmp = bmp;
                *pdwalpha = WTSAT_ARGB;
            }
            Ok(())
        }
    }

    #[implement(IClassFactory)]
    struct Factory;

    impl IClassFactory_Impl for Factory_Impl {
        fn CreateInstance(&self, punkouter: Ref<'_, IUnknown>, riid: *const GUID, ppvobject: *mut *mut c_void) -> Result<()> {
            guard(|| {
                if punkouter.is_some() {
                    return Err(CLASS_E_NOAGGREGATION.into());
                }
                let p: IUnknown = Provider { data: Mutex::new(Vec::new()) }.into();
                unsafe { p.query(riid, ppvobject).ok() }
            })
        }
        fn LockServer(&self, _flock: BOOL) -> Result<()> {
            Ok(())
        }
    }

    #[no_mangle]
    pub unsafe extern "system" fn DllGetClassObject(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
        if rclsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        std::panic::catch_unwind(|| unsafe {
            *ppv = std::ptr::null_mut();
            if *rclsid != clsid() {
                return CLASS_E_CLASSNOTAVAILABLE;
            }
            let f: IClassFactory = Factory.into();
            f.query(riid, ppv)
        })
        .unwrap_or(E_FAIL)
    }

    #[no_mangle]
    pub extern "system" fn DllCanUnloadNow() -> HRESULT {
        S_FALSE // simples e seguro: o processo de miniaturas do Explorador decide quando sair
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn rcx_with_thumb(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(c));
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut buf));
            z.start_file("manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"{}").unwrap();
            z.start_file("thumbnail.png", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(&png).unwrap();
            z.finish().unwrap();
        }
        buf
    }

    #[test]
    fn le_e_reduz_a_miniatura() {
        let t = thumbnail(&rcx_with_thumb(320, 160, [10, 200, 30, 255]), 96).unwrap();
        assert_eq!((t.width(), t.height()), (96, 48));
        assert_eq!(t.get_pixel(40, 20).0, [10, 200, 30, 255]);
        // Mais pequena do que o pedido: fica como está.
        assert_eq!(thumbnail(&rcx_with_thumb(50, 40, [0, 0, 0, 255]), 256).unwrap().dimensions(), (50, 40));
        assert!(thumbnail(b"nada", 96).is_none());
        // BGRA pré-multiplicado.
        let px = to_bgra_premultiplied(&image::RgbaImage::from_pixel(1, 1, image::Rgba([200, 100, 50, 128])));
        assert_eq!(px, vec![25, 50, 100, 128]);
    }
}
