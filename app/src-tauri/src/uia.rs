//! Elementos da janela de cima, numa só passagem (Windows: UI Automation; macOS: Acessibilidade):
//! - **controlos** da interface com o seu retângulo, para a seleção realçar botões, painéis e campos
//!   e não só janelas inteiras (CAP-02);
//! - **URL** da barra de endereço quando a janela é de um navegador (CAP-11; só se o utilizador o
//!   permitir nas definições).
//!
//! A árvore é percorrida em largura com limites de elementos e de tempo, para não atrasar a captura
//! em aplicações pesadas (um navegador com uma página grande tem milhares de elementos).
//! No macOS a URL vem do `AXURL` da área web (Safari, Chrome…) ou, em recurso, do campo de texto no topo.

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
    ["chrome", "msedge", "edge", "firefox", "brave", "opera", "vivaldi", "chromium", "arc", "safari"].iter().any(|b| a.contains(b))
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

/// macOS: `hwnd` é o número da janela (`CGWindowID`, o `id` do xcap).
#[cfg(target_os = "macos")]
pub fn scan(hwnd: isize, want_url: bool) -> Scan {
    imp::scan(hwnd as u32, want_url)
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn scan(_hwnd: isize, _want_url: bool) -> Scan {
    Scan::default()
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{normalize_url, Rect, Scan, MAX_ELEMENTS, MAX_TIME_MS};
    use crate::ax::El;
    use std::collections::VecDeque;
    use std::time::Instant;

    pub fn scan(id: u32, want_url: bool) -> Scan {
        let t = Instant::now();
        let mut out = Scan::default();
        if !crate::ax::trusted() {
            return out; // sem a permissão de Acessibilidade, a seleção usa só as janelas
        }
        let Some(w) = xcap::Window::all().ok().and_then(|ws| ws.into_iter().find(|w| w.id().ok() == Some(id))) else { return out };
        let (Ok(pid), Ok(wx), Ok(wy), Ok(ww), Ok(wh)) = (w.pid(), w.x(), w.y(), w.width(), w.height()) else { return out };
        let (wx, wy, ww, wh) = (wx as f64, wy as f64, ww as f64, wh as f64);
        // Os retângulos saem em píxeis físicos (pontos × escala do ecrã), como no Windows.
        let scale = xcap::Monitor::from_point((wx + ww / 2.0) as i32, (wy + wh / 2.0) as i32)
            .and_then(|m| m.scale_factor())
            .unwrap_or(1.0) as f64;
        let Some(app) = El::application(pid) else { return out };
        // O AX não diz o `CGWindowID` de uma janela: escolhe-se a que tem o mesmo retângulo.
        let same = |f: (f64, f64, f64, f64)| (f.0 - wx).abs() < 3.0 && (f.1 - wy).abs() < 3.0 && (f.2 - ww).abs() < 3.0 && (f.3 - wh).abs() < 3.0;
        let Some(root) = app.list("AXWindows").into_iter().find(|e| e.frame().is_some_and(same)) else { return out };

        let (mut web_url, mut field_url) = (None, None);
        let mut queue = VecDeque::from([root]);
        let mut seen = 0usize;
        while let Some(el) = queue.pop_front() {
            if seen >= MAX_ELEMENTS || t.elapsed().as_millis() > MAX_TIME_MS {
                out.truncated = true;
                break;
            }
            for c in el.list("AXChildren") {
                seen += 1;
                if let Some((x, y, cw, ch)) = c.frame() {
                    // Só o que se vê dentro da janela (o WebKit expõe também o que está fora da vista).
                    let (x0, y0) = (x.max(wx), y.max(wy));
                    let (x1, y1) = ((x + cw).min(wx + ww), (y + ch).min(wy + wh));
                    if x1 - x0 >= 8.0 && y1 - y0 >= 8.0 {
                        let px = |v: f64| (v * scale).round() as i32;
                        out.elements.push(Rect { x: px(x0), y: px(y0), w: px(x1) - px(x0), h: px(y1) - px(y0) });
                    }
                    if want_url && web_url.is_none() {
                        match c.role().as_str() {
                            "AXWebArea" => web_url = c.url().and_then(|u| normalize_url(&u)),
                            "AXTextField" if field_url.is_none() && y - wy < 220.0 => {
                                field_url = c.string("AXValue").and_then(|v| normalize_url(&v));
                            }
                            _ => {}
                        }
                    }
                }
                queue.push_back(c);
            }
        }
        out.url = web_url.or(field_url);
        out.ms = t.elapsed().as_secs_f64() * 1000.0;
        out
    }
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
        assert!(is_browser("Safari"));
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
