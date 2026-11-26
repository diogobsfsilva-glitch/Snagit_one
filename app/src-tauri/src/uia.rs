//! UI Automation da janela de cima, numa só passagem (Windows):
//! - **controlos** da interface com o seu retângulo, para a seleção realçar botões, painéis e campos
//!   e não só janelas inteiras (CAP-02);
//! - **URL** da barra de endereço quando a janela é de um navegador (CAP-11; só se o utilizador o
//!   permitir nas definições).
//!
//! A árvore é percorrida em largura com limites de elementos e de tempo, para não atrasar a captura
//! em aplicações pesadas (um navegador com uma página grande tem milhares de elementos).

/// Retângulo em píxeis físicos do ecrã.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Default, Debug)]
pub struct Scan {
    pub elements: Vec<Rect>,
    pub url: Option<String>,
    pub truncated: bool,
    pub ms: f64,
}

const MAX_ELEMENTS: usize = 2500;
const MAX_TIME_MS: u128 = 400;

/// Nomes de processo/aplicação de navegadores conhecidos (comparação sem maiúsculas).
pub fn is_browser(app: &str) -> bool {
    let a = app.to_lowercase();
    ["chrome", "msedge", "edge", "firefox", "brave", "opera", "vivaldi", "chromium", "arc"].iter().any(|b| a.contains(b))
}

/// Normaliza o texto da barra de endereço: alguns navegadores omitem o esquema («exemplo.pt/a»).
pub fn normalize_url(v: &str) -> Option<String> {
    let v = v.trim();
    if v.is_empty() || v.contains(char::is_whitespace) {
        return None; // texto de pesquisa, não um endereço
    }
    if v.contains("://") || v.starts_with("about:") {
        Some(v.to_string())
    } else if !v.contains('.') && !v.starts_with("localhost") {
        None
    } else {
        Some(format!("https://{v}"))
    }
}

#[cfg(windows)]
pub fn scan(hwnd: isize, want_url: bool) -> Scan {
    imp::scan(hwnd, want_url).unwrap_or_default()
}

#[cfg(not(windows))]
pub fn scan(_hwnd: isize, _want_url: bool) -> Scan {
    Scan::default()
}

#[cfg(windows)]
mod imp {
    use super::{normalize_url, Rect, Scan, MAX_ELEMENTS, MAX_TIME_MS};
    use std::collections::VecDeque;
    use std::time::Instant;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::*;

    pub fn scan(hwnd: isize, want_url: bool) -> windows::core::Result<Scan> {
        let t = Instant::now();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let cache = uia.CreateCacheRequest()?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId)?;
            cache.AddProperty(UIA_ControlTypePropertyId)?;
            cache.AddProperty(UIA_IsOffscreenPropertyId)?;
            let walker = uia.ControlViewWalker()?;
            let root = uia.ElementFromHandleBuildCache(HWND(hwnd as *mut _), &cache)?;
            let top = root.CachedBoundingRectangle()?;

            let mut out = Scan::default();
            let mut queue = VecDeque::from([root]);
            let mut edits = Vec::new();
            let mut seen = 0usize;
            while let Some(el) = queue.pop_front() {
                if seen >= MAX_ELEMENTS || t.elapsed().as_millis() > MAX_TIME_MS {
                    out.truncated = true;
                    break;
                }
                let mut child = walker.GetFirstChildElementBuildCache(&el, &cache).ok();
                while let Some(c) = child {
                    seen += 1;
                    let offscreen = c.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false);
                    if let Ok(r) = c.CachedBoundingRectangle() {
                        let (w, h) = (r.right - r.left, r.bottom - r.top);
                        if !offscreen && w >= 8 && h >= 8 {
                            out.elements.push(Rect { x: r.left, y: r.top, w, h });
                            // Candidatos a barra de endereço: campos de edição no topo da janela.
                            if want_url
                                && c.CachedControlType().map(|t| t == UIA_EditControlTypeId).unwrap_or(false)
                                && r.top - top.top < 220
                            {
                                edits.push(c.clone());
                            }
                        }
                    }
                    queue.push_back(c.clone());
                    child = walker.GetNextSiblingElementBuildCache(&c, &cache).ok();
                }
            }
            for e in edits {
                if let Ok(v) = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|p| p.CurrentValue()) {
                    if let Some(u) = normalize_url(&v.to_string()) {
                        out.url = Some(u);
                        break;
                    }
                }
            }
            out.ms = t.elapsed().as_secs_f64() * 1000.0;
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconhece_navegadores() {
        assert!(is_browser("Google Chrome"));
        assert!(is_browser("msedge.exe"));
        assert!(is_browser("Firefox"));
        assert!(!is_browser("Bloco de notas"));
    }

    #[test]
    fn normaliza_enderecos() {
        assert_eq!(normalize_url("exemplo.pt/a?b=1").as_deref(), Some("https://exemplo.pt/a?b=1"));
        assert_eq!(normalize_url("http://localhost:3000").as_deref(), Some("http://localhost:3000"));
        assert_eq!(normalize_url("about:blank").as_deref(), Some("about:blank"));
        assert_eq!(normalize_url("como fazer pão"), None);
        assert_eq!(normalize_url(""), None);
    }
}
