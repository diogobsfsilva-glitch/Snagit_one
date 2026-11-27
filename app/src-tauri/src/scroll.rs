//! Rolagem automática da janela por baixo da seleção (SCR-01).
//!
//! Windows: primeiro a UI Automation (`ScrollPattern` do elemento no centro da seleção ou de um
//! antepassado), que rola sem mexer no rato nem pedir foco. Usa a posição em percentagem
//! (`SetScrollPercent`): é exata e reversível, ao contrário do «incremento pequeno», cujo tamanho
//! varia de aplicação para aplicação (no Chromium chegou a saltar ~30 % da página); se a aplicação não a suportar, usa a roda
//! do rato (`SendInput`) com o ponteiro no centro da seleção, repondo a posição no fim.
//! macOS (pede a permissão de Acessibilidade): primeiro a Acessibilidade (AX), mudando o valor da barra
//! de rolagem vertical da área por baixo do centro (0–1, exato e reversível, como a percentagem da UI
//! Automation); se a app não o permitir, a roda em **píxeis** (`CGEvent`), com o ponteiro no centro da
//! seleção e reposto no fim.

pub enum Method {
    Uia,
    Ax,
    Wheel,
}

#[cfg(windows)]
mod imp {
    use super::Method;
    use windows::core::Interface;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationScrollPattern, UIA_ScrollPatternId, UIA_ScrollPatternNoScroll,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetCursorPos, GetWindowThreadProcessId, SetCursorPos, SystemParametersInfoW, WindowFromPoint, GA_ROOT,
        SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    pub struct Scroller {
        pattern: Option<IUIAutomationScrollPattern>,
        at: POINT,
        restore: Option<POINT>,
        /// Delta por unidade de roda (120 = um entalhe; menos em apps com rolagem de precisão).
        delta: i32,
        /// Posição vertical atual (0–100) quando se usa a UI Automation.
        pct: f64,
    }

    impl Scroller {
        /// `x`, `y`: centro da seleção em coordenadas físicas do ecrã.
        pub fn new(x: i32, y: i32) -> Result<Self, String> {
            let at = POINT { x, y };
            // A árvore de acessibilidade de algumas apps (ex.: WebView2/Chromium) só fica pronta depois
            // da primeira consulta: tentar durante ~1,5 s antes de recorrer à roda.
            let mut pattern = None;
            for _ in 0..6 {
                pattern = unsafe { find_pattern(at) }
                    .filter(|p| unsafe { p.CurrentVerticalScrollPercent() }.map(|v| (0.0..=100.0).contains(&v)).unwrap_or(false));
                if pattern.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            let pct = pattern.as_ref().and_then(|p| unsafe { p.CurrentVerticalScrollPercent() }.ok()).unwrap_or(-1.0);
            // Sem percentagem válida não há controlo exato: usar a roda.
            let pattern = pattern.filter(|_| (0.0..=100.0).contains(&pct));
            Ok(Scroller { pattern, at, restore: None, delta: 120, pct: pct.max(0.0) })
        }

        pub fn method(&self) -> Method {
            if self.pattern.is_some() { Method::Uia } else { Method::Wheel }
        }

        /// Rola `units` para baixo: pontos percentuais na UI Automation, entalhes na roda.
        pub fn down(&mut self, units: f64) -> Result<(), String> {
            self.scroll(units)
        }

        /// Rola `units` passos para cima (para repetir um fotograma rejeitado).
        pub fn up(&mut self, units: f64) -> Result<(), String> {
            self.scroll(-units)
        }

        /// Unidade inicial e mínima para este método.
        pub fn start_unit(&self) -> f64 {
            if self.pattern.is_some() { 2.0 } else { 1.0 }
        }
        pub fn min_unit(&self) -> f64 {
            if self.pattern.is_some() { 0.02 } else { 1.0 }
        }
        pub fn max_unit(&self) -> f64 {
            if self.pattern.is_some() { 50.0 } else { 15.0 }
        }

        fn scroll(&mut self, units: f64) -> Result<(), String> {
            if let Some(p) = &self.pattern {
                self.pct = (self.pct + units).clamp(0.0, 100.0);
                unsafe { p.SetScrollPercent(UIA_ScrollPatternNoScroll, self.pct) }.map_err(|e| e.message().to_string())?;
                return Ok(());
            }
            let units = units.round() as i32;
            unsafe {
                if self.restore.is_none() {
                    let mut p = POINT::default();
                    if GetCursorPos(&mut p).is_ok() {
                        self.restore = Some(p);
                    }
                }
                SetCursorPos(self.at.x, self.at.y).map_err(|e| e.message().to_string())?;
                let input = INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: (-self.delta * units) as u32, dwFlags: MOUSEEVENTF_WHEEL, time: 0, dwExtraInfo: 0 },
                    },
                };
                if SendInput(&[input], std::mem::size_of::<INPUT>() as i32) == 0 {
                    return Err("SendInput falhou".into());
                }
            }
            Ok(())
        }

        /// Passo mais fino quando uma unidade já rola demais (só com a roda). Devolve `false` no mínimo.
        pub fn finer(&mut self) -> bool {
            if self.pattern.is_some() || self.delta <= 15 {
                return false;
            }
            self.delta /= 2;
            true
        }

        /// A roda usa um delta parcial (apps clássicas acumulam até 120 antes de rolar).
        pub fn partial(&self) -> bool {
            self.pattern.is_none() && self.delta < 120
        }

        /// Percentagem vertical (0–100) quando se usa a UI Automation.
        pub fn percent(&self) -> Option<f64> {
            self.pattern.as_ref().map(|_| self.pct)
        }
    }

    impl Drop for Scroller {
        fn drop(&mut self) {
            if let Some(p) = self.restore {
                unsafe {
                    let _ = SetCursorPos(p.x, p.y);
                }
            }
        }
    }

    /// O Windows está configurado para a roda rolar um ecrã inteiro de cada vez?
    pub fn wheel_page_mode() -> bool {
        let mut lines: u32 = 3;
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some(&mut lines as *mut u32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        lines == u32::MAX
    }

    /// A janela visível neste ponto pertence a este processo? (o autoteste só rola as suas janelas)
    pub fn owned_by_us(x: i32, y: i32) -> bool {
        unsafe {
            let w = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
            let mut pid = 0u32;
            GetWindowThreadProcessId(w, Some(&mut pid));
            pid == std::process::id()
        }
    }

    /// Procura um `ScrollPattern` com rolagem vertical no elemento do ponto ou num antepassado.
    unsafe fn find_pattern(at: POINT) -> Option<IUIAutomationScrollPattern> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let walker = uia.ControlViewWalker().ok()?;
            let mut el = uia.ElementFromPoint(at).ok()?;
            for _ in 0..12 {
                if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId) {
                    if p.CurrentVerticallyScrollable().map(|b| b.as_bool()).unwrap_or(false) {
                        return Some(p);
                    }
                }
                el = walker.GetParentElement(&el).ok()?;
                if el.as_raw().is_null() {
                    return None;
                }
            }
            None
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Method;
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use objc2_core_foundation::{CFNumber, CFRetained, CFString, CFType, CGPoint};
    use objc2_core_graphics::{CGEvent, CGEventTapLocation, CGScrollEventUnit, CGWarpMouseCursorPosition};

    // HIServices (ApplicationServices): poucas funções, declaradas aqui.
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXUIElementCreateSystemWide() -> *const c_void;
        fn AXUIElementCopyElementAtPosition(app: *const c_void, x: f32, y: f32, element: *mut *const c_void) -> i32;
        fn AXUIElementCopyAttributeValue(element: *const c_void, attribute: &CFString, value: *mut *const c_void) -> i32;
        fn AXUIElementSetAttributeValue(element: *const c_void, attribute: &CFString, value: &CFType) -> i32;
        fn AXUIElementIsAttributeSettable(element: *const c_void, attribute: &CFString, settable: *mut u8) -> i32;
    }

    /// Elemento AX (um `CFType`), libertado ao sair de âmbito.
    struct El(CFRetained<CFType>);

    impl El {
        fn take(p: *const c_void) -> Option<El> {
            NonNull::new(p as *mut CFType).map(|p| El(unsafe { CFRetained::from_raw(p) }))
        }
        fn raw(&self) -> *const c_void {
            CFRetained::as_ptr(&self.0).as_ptr() as *const c_void
        }
        fn attr(&self, name: &str) -> Option<CFRetained<CFType>> {
            let mut v = std::ptr::null();
            let ok = unsafe { AXUIElementCopyAttributeValue(self.raw(), &CFString::from_str(name), &mut v) } == 0;
            if ok { El::take(v).map(|e| e.0) } else { None }
        }
        fn child(&self, name: &str) -> Option<El> {
            self.attr(name).map(El)
        }
        fn role(&self) -> String {
            self.attr("AXRole").and_then(|v| v.downcast_ref::<CFString>().map(|s| s.to_string())).unwrap_or_default()
        }
        fn number(&self, name: &str) -> Option<f64> {
            self.attr(name).and_then(|v| v.downcast_ref::<CFNumber>().and_then(|n| n.as_f64()))
        }
        fn settable(&self, name: &str) -> bool {
            let mut b = 0u8;
            unsafe { AXUIElementIsAttributeSettable(self.raw(), &CFString::from_str(name), &mut b) == 0 && b != 0 }
        }
    }

    /// Píxeis físicos do ecrã (como o Tauri) → pontos globais (como o AX e o `CGEvent`).
    fn to_points(x: i32, y: i32) -> (f64, f64) {
        for m in xcap::Monitor::all().unwrap_or_default() {
            let s = m.scale_factor().unwrap_or(1.0) as f64;
            let (mx, my) = (m.x().unwrap_or(0) as f64, m.y().unwrap_or(0) as f64);
            let (mw, mh) = (m.width().unwrap_or(0) as f64, m.height().unwrap_or(0) as f64);
            let (px, py) = (x as f64 / s, y as f64 / s);
            if px >= mx && py >= my && px < mx + mw && py < my + mh {
                return (px, py);
            }
        }
        (x as f64, y as f64)
    }

    /// Barra vertical com valor alterável na área de rolagem do ponto (ou num antepassado).
    fn find_scroll_bar(x: f64, y: f64) -> Option<El> {
        let system = El::take(unsafe { AXUIElementCreateSystemWide() })?;
        let mut p = std::ptr::null();
        if unsafe { AXUIElementCopyElementAtPosition(system.raw(), x as f32, y as f32, &mut p) } != 0 {
            return None;
        }
        let mut el = El::take(p)?;
        for _ in 0..16 {
            if el.role() == "AXScrollArea" {
                if let Some(bar) = el.child("AXVerticalScrollBar").filter(|b| b.settable("AXValue") && b.number("AXValue").is_some()) {
                    return Some(bar);
                }
            }
            el = el.child("AXParent")?;
        }
        None
    }

    pub struct Scroller {
        bar: Option<El>,
        at: CGPoint,
        restore: Option<CGPoint>,
        /// Posição vertical atual (0–100) quando se usa a Acessibilidade.
        pct: f64,
    }

    impl Scroller {
        /// `x`, `y`: centro da seleção em píxeis físicos do ecrã.
        pub fn new(x: i32, y: i32) -> Result<Self, String> {
            if !unsafe { AXIsProcessTrusted() } {
                let _ = std::process::Command::new("open")
                    .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
                    .spawn();
                return Err("A captura com rolagem precisa da permissão de Acessibilidade: ative o Recorte em Definições do Sistema → Privacidade e segurança → Acessibilidade e tente outra vez.".into());
            }
            let (px, py) = to_points(x, y);
            // Como no Windows, a árvore de algumas apps só fica pronta depois da primeira consulta.
            let mut bar = None;
            for _ in 0..6 {
                bar = find_scroll_bar(px, py);
                if bar.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            let pct = bar.as_ref().and_then(|b| b.number("AXValue")).map(|v| v * 100.0).unwrap_or(0.0);
            Ok(Scroller { bar, at: CGPoint::new(px, py), restore: None, pct: pct.clamp(0.0, 100.0) })
        }

        pub fn method(&self) -> Method {
            if self.bar.is_some() { Method::Ax } else { Method::Wheel }
        }

        /// Rola `units` para baixo: pontos percentuais na Acessibilidade, pontos do ecrã na roda.
        pub fn down(&mut self, units: f64) -> Result<(), String> {
            self.scroll(units)
        }

        pub fn up(&mut self, units: f64) -> Result<(), String> {
            self.scroll(-units)
        }

        pub fn start_unit(&self) -> f64 {
            if self.bar.is_some() { 2.0 } else { 60.0 }
        }
        pub fn min_unit(&self) -> f64 {
            if self.bar.is_some() { 0.02 } else { 4.0 }
        }
        pub fn max_unit(&self) -> f64 {
            if self.bar.is_some() { 50.0 } else { 3000.0 }
        }

        fn scroll(&mut self, units: f64) -> Result<(), String> {
            if let Some(bar) = &self.bar {
                self.pct = (self.pct + units).clamp(0.0, 100.0);
                let v = CFNumber::new_f64(self.pct / 100.0);
                return match unsafe { AXUIElementSetAttributeValue(bar.raw(), &CFString::from_str("AXValue"), &v) } {
                    0 => Ok(()),
                    e => Err(format!("Acessibilidade: erro {e} ao rolar")),
                };
            }
            if self.restore.is_none() {
                self.restore = Some(CGEvent::location(CGEvent::new(None).as_deref()));
            }
            // A roda vai para a janela por baixo do ponteiro: levá-lo ao centro da seleção.
            let _ = CGWarpMouseCursorPosition(self.at);
            // Valores negativos rolam o conteúdo para baixo.
            let ev = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Pixel, 1, -(units.round() as i32), 0, 0)
                .ok_or("CGEventCreateScrollWheelEvent2 falhou")?;
            CGEvent::set_location(Some(&ev), self.at);
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&ev));
            Ok(())
        }

        /// Na roda em píxeis o passo já é fino; não há meio-entalhe a acumular.
        pub fn finer(&mut self) -> bool {
            false
        }
        pub fn partial(&self) -> bool {
            false
        }
        pub fn percent(&self) -> Option<f64> {
            self.bar.as_ref().map(|_| self.pct)
        }
    }

    impl Drop for Scroller {
        fn drop(&mut self) {
            if let Some(p) = self.restore {
                let _ = CGWarpMouseCursorPosition(p);
            }
        }
    }

    /// A janela normal de cima neste ponto (píxeis físicos) pertence a este processo?
    pub fn owned_by_us(x: i32, y: i32) -> bool {
        let (px, py) = to_points(x, y);
        let Ok(normal) = crate::sck::normal_window_ids() else { return false };
        let Ok(all) = xcap::Window::all() else { return false };
        for w in all {
            if !normal.contains(&w.id().unwrap_or(0)) || w.is_minimized().unwrap_or(false) {
                continue;
            }
            let (Ok(wx), Ok(wy), Ok(ww), Ok(wh)) = (w.x(), w.y(), w.width(), w.height()) else { continue };
            if px >= wx as f64 && py >= wy as f64 && px < (wx + ww as i32) as f64 && py < (wy + wh as i32) as f64 {
                return w.pid().map(|p| p == std::process::id()).unwrap_or(false);
            }
        }
        false
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
mod imp {
    use super::Method;

    pub struct Scroller;

    impl Scroller {
        pub fn new(_x: i32, _y: i32) -> Result<Self, String> {
            Err("A captura com rolagem automática ainda não está disponível neste sistema.".into())
        }
        pub fn method(&self) -> Method {
            Method::Wheel
        }
        pub fn down(&mut self, _units: f64) -> Result<(), String> {
            Ok(())
        }
        pub fn up(&mut self, _units: f64) -> Result<(), String> {
            Ok(())
        }
        pub fn start_unit(&self) -> f64 {
            1.0
        }
        pub fn min_unit(&self) -> f64 {
            1.0
        }
        pub fn max_unit(&self) -> f64 {
            15.0
        }
        pub fn finer(&mut self) -> bool {
            false
        }
        pub fn partial(&self) -> bool {
            false
        }
        pub fn percent(&self) -> Option<f64> {
            None
        }
    }
}

pub use imp::Scroller;

#[cfg(windows)]
pub use imp::{owned_by_us, wheel_page_mode};
#[cfg(target_os = "macos")]
pub use imp::owned_by_us;
#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn owned_by_us(_x: i32, _y: i32) -> bool {
    false
}
#[cfg(not(windows))]
pub fn wheel_page_mode() -> bool {
    false
}
