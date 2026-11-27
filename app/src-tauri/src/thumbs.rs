//! Miniaturas dos `.rcx` no Explorador (LIB-08): regista por utilizador (HKCU, sem administrador) a
//! DLL `recorte_thumbs.dll` (projeto `app/thumbs`) como *thumbnail handler* da extensão `.rcx`.

use std::path::{Path, PathBuf};

/// Mesmo identificador que `app/thumbs/src/lib.rs`.
pub const CLSID: &str = "{73D31E7A-29F0-4B78-8F26-65E2B8D9213C}";
const THUMB_IID: &str = "{e357fccd-a995-4576-b01f-234630154e96}"; // IThumbnailProvider
pub const DLL: &str = "recorte_thumbs.dll";

fn clsid_key() -> String {
    format!("Software\\Classes\\CLSID\\{CLSID}")
}
fn ext_key() -> String {
    format!("Software\\Classes\\.rcx\\ShellEx\\{THUMB_IID}")
}

#[cfg(windows)]
mod reg {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Registry::*;

    pub fn set(key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
        unsafe {
            let mut h = HKEY::default();
            RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None).ok().map_err(|e| e.message())?;
            let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
            let n = name.map(HSTRING::from);
            let r = RegSetValueExW(h, n.as_ref().map(|s| PCWSTR(s.as_ptr())).unwrap_or(PCWSTR::null()), None, REG_SZ, Some(bytes));
            let _ = RegCloseKey(h);
            r.ok().map_err(|e| e.message())
        }
    }

    pub fn set_dword(key: &str, name: &str, value: u32) -> Result<(), String> {
        unsafe {
            let mut h = HKEY::default();
            RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None).ok().map_err(|e| e.message())?;
            let r = RegSetValueExW(h, &HSTRING::from(name), None, REG_DWORD, Some(&value.to_le_bytes()));
            let _ = RegCloseKey(h);
            r.ok().map_err(|e| e.message())
        }
    }

    pub fn get(key: &str) -> Option<String> {
        unsafe {
            let mut buf = vec![0u16; 1024];
            let mut len = (buf.len() * 2) as u32;
            RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), PCWSTR::null(), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)).ok().ok()?;
            let n = (len as usize / 2).saturating_sub(1);
            Some(String::from_utf16_lossy(&buf[..n]))
        }
    }

    /// Apaga a chave só se não tiver valores nem subchaves (nunca mexe numa associação existente).
    pub fn delete_if_empty(key: &str) {
        unsafe {
            let mut h = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, KEY_READ, &mut h).is_err() {
                return;
            }
            let (mut subkeys, mut values) = (0u32, 0u32);
            let ok = RegQueryInfoKeyW(h, None, None, None, Some(&mut subkeys), None, None, Some(&mut values), None, None, None, None).is_ok();
            let _ = RegCloseKey(h);
            if ok && subkeys == 0 && values == 0 {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key));
            }
        }
    }

    pub fn delete_tree(key: &str) {
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key));
        }
    }
}

/// Caminho da DLL registada (se houver).
#[cfg(windows)]
pub fn registered() -> Option<PathBuf> {
    let ext = reg::get(&ext_key())?;
    if !ext.eq_ignore_ascii_case(CLSID) {
        return None;
    }
    reg::get(&format!("{}\\InprocServer32", clsid_key())).map(PathBuf::from)
}

/// Cópia da DLL numa pasta por versão (nos dados da app): o Explorador mantém a DLL carregada, por
/// isso a cópia registada nunca é a que o instalador substitui numa atualização.
pub fn installed_copy(dll: &Path, data_dir: &Path, version: &str) -> Result<PathBuf, String> {
    let dst = data_dir.join("miniaturas").join(version).join(DLL);
    let same = std::fs::metadata(&dst).ok().zip(std::fs::metadata(dll).ok()).map(|(a, b)| a.len() == b.len()).unwrap_or(false);
    if !same {
        std::fs::create_dir_all(dst.parent().unwrap_or(data_dir)).map_err(|e| e.to_string())?;
        std::fs::copy(dll, &dst).map_err(|e| format!("miniaturas: {e}"))?;
    }
    Ok(dst)
}

#[cfg(windows)]
pub fn register(dll: &Path) -> Result<(), String> {
    if !dll.is_file() {
        return Err("a biblioteca das miniaturas não foi encontrada".into());
    }
    let ck = clsid_key();
    reg::set(&ck, None, "Recorte — miniaturas")?;
    reg::set(&format!("{ck}\\InprocServer32"), None, &dll.to_string_lossy())?;
    reg::set(&format!("{ck}\\InprocServer32"), Some("ThreadingModel"), "Apartment")?;
    reg::set(&ext_key(), None, CLSID)?;
    // O processo isolado de miniaturas do Windows só aceita classes registadas para a máquina (HKLM,
    // administrador). Registado só para o utilizador, o handler corre no processo que pede a miniatura
    // (o Explorador): a DLL apanha qualquer pânico e nunca o deixa sair (ver app/thumbs).
    reg::set_dword(&ck, "DisableProcessIsolation", 1)?;
    notify();
    Ok(())
}

#[cfg(windows)]
pub fn unregister() {
    if reg::get(&ext_key()).map(|v| v.eq_ignore_ascii_case(CLSID)).unwrap_or(false) {
        reg::delete_tree(&ext_key());
        reg::delete_if_empty(r"Software\Classes\.rcx\ShellEx");
        reg::delete_if_empty(r"Software\Classes\.rcx");
    }
    reg::delete_tree(&clsid_key());
    notify();
}

#[cfg(windows)]
fn notify() {
    use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(not(windows))]
pub fn registered() -> Option<PathBuf> {
    None
}
#[cfg(not(windows))]
pub fn register(_dll: &Path) -> Result<(), String> {
    Err("As miniaturas no gestor de ficheiros ainda não estão disponíveis neste sistema.".into())
}
#[cfg(not(windows))]
pub fn unregister() {}

/// HBITMAP → RGBA (para os autotestes).
#[cfg(windows)]
fn bitmap_rgba(hbmp: windows::Win32::Graphics::Gdi::HBITMAP) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let mut bm = BITMAP::default();
        GetObjectW(hbmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
        let (w, h) = (bm.bmWidth.max(1) as u32, bm.bmHeight.max(1) as u32);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, hbmp, 0, h, Some(px.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(hbmp.into());
        if lines == 0 {
            return Err("GetDIBits".into());
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Ok((w, h, px))
    }
}

/// Miniatura pedida **diretamente** ao handler registado (COM pelo CLSID, como o Explorador o cria), sem
/// passar pela cache de miniaturas da shell — que pode não existir numa sessão sem Explorador (ex.: CI).
#[cfg(windows)]
pub fn direct_thumbnail(file: &Path, size: u32) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::core::{GUID, HSTRING};
    use windows::Win32::Graphics::Gdi::HBITMAP;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ};
    use windows::Win32::UI::Shell::PropertiesSystem::IInitializeWithStream;
    use windows::Win32::UI::Shell::{IThumbnailProvider, SHCreateStreamOnFileEx, WTS_ALPHATYPE};
    let e = |x: windows::core::Error| x.message();
    let clsid = GUID::from_u128(0x73D31E7A_29F0_4B78_8F26_65E2B8D9213C);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let init: IInitializeWithStream = CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER).map_err(e)?;
        let stream = SHCreateStreamOnFileEx(&HSTRING::from(file.as_os_str()), STGM_READ.0, 0, false, None).map_err(e)?;
        init.Initialize(&stream, STGM_READ.0).map_err(e)?;
        let prov: IThumbnailProvider = windows::core::Interface::cast(&init).map_err(e)?;
        let mut hbmp = HBITMAP::default();
        let mut alpha = WTS_ALPHATYPE::default();
        prov.GetThumbnail(size, &mut hbmp, &mut alpha).map_err(e)?;
        bitmap_rgba(hbmp)
    }
}

/// Miniatura que o próprio Windows (Explorador) produz para `file`, como RGBA — usada no autoteste.
#[cfg(windows)]
pub fn shell_thumbnail(file: &Path, size: i32) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY};
    let e = |x: windows::core::Error| x.message();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(file.as_os_str()), None).map_err(e)?;
        let hbmp = f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_THUMBNAILONLY).map_err(e)?;
        let mut bm = BITMAP::default();
        GetObjectW(hbmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
        let (w, h) = (bm.bmWidth.max(1) as u32, bm.bmHeight.max(1) as u32);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, hbmp, 0, h, Some(px.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(hbmp.into());
        if lines == 0 {
            return Err("GetDIBits".into());
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Ok((w, h, px))
    }
}
