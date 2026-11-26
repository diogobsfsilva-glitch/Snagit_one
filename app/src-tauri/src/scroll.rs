//! Rolagem automática da janela por baixo da seleção (SCR-01).
//!
//! Windows: primeiro a UI Automation (`ScrollPattern` do elemento no centro da seleção ou de um
//! antepassado), que rola sem mexer no rato nem pedir foco. Usa a posição em percentagem
//! (`SetScrollPercent`): é exata e reversível, ao contrário do «incremento pequeno», cujo tamanho
//! varia de aplicação para aplicação (no Chromium chegou a saltar ~30 % da página); se a aplicação não a suportar, usa a roda
//! do rato (`SendInput`) com o ponteiro no centro da seleção, repondo a posição no fim.
//! macOS: a rolagem automática precisa da permissão de Acessibilidade e fica para o M6.

pub enum Method {
    Uia,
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

#[cfg(not(windows))]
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
#[cfg(not(windows))]
pub fn owned_by_us(_x: i32, _y: i32) -> bool {
    false
}
#[cfg(not(windows))]
pub fn wheel_page_mode() -> bool {
    false
}
