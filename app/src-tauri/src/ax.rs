//! Acessibilidade do macOS (AX, HIServices): o pouco que a rolagem (`scroll.rs`) e os elementos da
//! seleção (`uia.rs`) usam. Funções C declaradas aqui; cada elemento é um `CFType` libertado ao sair de
//! âmbito. Precisa da permissão de Acessibilidade (`trusted`).

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::{CFNumber, CFRetained, CFString, CFType, CGPoint, CGSize};

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateSystemWide() -> *const c_void;
    fn AXUIElementCreateApplication(pid: i32) -> *const c_void;
    fn AXUIElementCopyElementAtPosition(app: *const c_void, x: f32, y: f32, element: *mut *const c_void) -> i32;
    fn AXUIElementCopyAttributeValue(element: *const c_void, attribute: &CFString, value: *mut *const c_void) -> i32;
    fn AXUIElementSetAttributeValue(element: *const c_void, attribute: &CFString, value: &CFType) -> i32;
    fn AXUIElementIsAttributeSettable(element: *const c_void, attribute: &CFString, settable: *mut u8) -> i32;
    fn AXUIElementSetMessagingTimeout(element: *const c_void, seconds: f32) -> i32;
    fn AXValueGetValue(value: *const c_void, kind: u32, out: *mut c_void) -> bool;
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFURLGetString(url: *const c_void) -> *const c_void;
}

const AX_CGPOINT: u32 = 1; // kAXValueCGPointType
const AX_CGSIZE: u32 = 2; // kAXValueCGSizeType

/// A app tem a permissão de Acessibilidade?
pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub struct El(CFRetained<CFType>);

impl El {
    fn take(p: *const c_void) -> Option<El> {
        NonNull::new(p as *mut CFType).map(|p| El(unsafe { CFRetained::from_raw(p) }))
    }

    pub fn raw(&self) -> *const c_void {
        CFRetained::as_ptr(&self.0).as_ptr() as *const c_void
    }

    /// Todo o sistema (para o elemento num ponto), com o mesmo limite de espera curto.
    pub fn system() -> Option<El> {
        let el = El::take(unsafe { AXUIElementCreateSystemWide() })?;
        unsafe { AXUIElementSetMessagingTimeout(el.raw(), 0.25) };
        Some(el)
    }

    /// Aplicação do processo `pid`, com um limite de espera curto (uma app presa não prende a captura).
    pub fn application(pid: u32) -> Option<El> {
        let app = El::take(unsafe { AXUIElementCreateApplication(pid as i32) })?;
        unsafe { AXUIElementSetMessagingTimeout(app.raw(), 0.25) };
        Some(app)
    }

    /// Elemento no ponto (pontos globais, origem no canto superior esquerdo do ecrã principal).
    pub fn at(&self, x: f64, y: f64) -> Option<El> {
        let mut p = std::ptr::null();
        if unsafe { AXUIElementCopyElementAtPosition(self.raw(), x as f32, y as f32, &mut p) } != 0 {
            return None;
        }
        El::take(p)
    }

    pub fn attr(&self, name: &str) -> Option<CFRetained<CFType>> {
        let mut v = std::ptr::null();
        let ok = unsafe { AXUIElementCopyAttributeValue(self.raw(), &CFString::from_str(name), &mut v) } == 0;
        if ok { El::take(v).map(|e| e.0) } else { None }
    }

    pub fn child(&self, name: &str) -> Option<El> {
        self.attr(name).map(El)
    }

    /// Lista de elementos de um atributo (ex.: `AXChildren`, `AXWindows`).
    pub fn list(&self, name: &str) -> Vec<El> {
        let Some(arr) = self.attr(name) else { return Vec::new() };
        let a = CFRetained::as_ptr(&arr).as_ptr() as *const c_void;
        let n = unsafe { CFArrayGetCount(a) };
        (0..n).filter_map(|i| El::take(unsafe { CFRetain(CFArrayGetValueAtIndex(a, i)) })).collect()
    }

    pub fn string(&self, name: &str) -> Option<String> {
        self.attr(name).and_then(|v| v.downcast_ref::<CFString>().map(|s| s.to_string()))
    }

    pub fn role(&self) -> String {
        self.string("AXRole").unwrap_or_default()
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        self.attr(name).and_then(|v| v.downcast_ref::<CFNumber>().and_then(|n| n.as_f64()))
    }

    pub fn settable(&self, name: &str) -> bool {
        let mut b = 0u8;
        unsafe { AXUIElementIsAttributeSettable(self.raw(), &CFString::from_str(name), &mut b) == 0 && b != 0 }
    }

    pub fn set(&self, name: &str, value: &CFType) -> i32 {
        unsafe { AXUIElementSetAttributeValue(self.raw(), &CFString::from_str(name), value) }
    }

    /// Retângulo (pontos globais): `AXPosition` + `AXSize`.
    pub fn frame(&self) -> Option<(f64, f64, f64, f64)> {
        let (pos, size) = (self.attr("AXPosition")?, self.attr("AXSize")?);
        let (mut p, mut s) = (CGPoint::new(0.0, 0.0), CGSize::new(0.0, 0.0));
        unsafe {
            let ok = AXValueGetValue(CFRetained::as_ptr(&pos).as_ptr() as *const c_void, AX_CGPOINT, &mut p as *mut _ as *mut c_void)
                && AXValueGetValue(CFRetained::as_ptr(&size).as_ptr() as *const c_void, AX_CGSIZE, &mut s as *mut _ as *mut c_void);
            ok.then_some((p.x, p.y, s.width, s.height))
        }
    }

    /// `AXURL` (um `CFURL`) como texto, p. ex. da área web de um navegador.
    pub fn url(&self) -> Option<String> {
        let u = self.attr("AXURL")?;
        let s = unsafe { CFURLGetString(CFRetained::as_ptr(&u).as_ptr() as *const c_void) };
        if s.is_null() {
            return None;
        }
        Some(unsafe { &*(s as *const CFString) }.to_string())
    }
}
