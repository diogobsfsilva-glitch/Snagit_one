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

/// Papel do elemento onde se clicou (para o texto automático do passo, `docs/11` P3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Button,
    MenuItem,
    Tab,
    CheckBox,
    Radio,
    TextField,
    Link,
    ListItem,
    ComboBox,
    Other,
}

/// Elemento sob o ponto (píxeis físicos do ecrã): papel e nome. Nos campos de texto usa só o rótulo,
/// nunca o que lá está escrito.
pub fn element_at(x: i32, y: i32) -> Option<(Role, String)> {
    imp_element::element_at(x, y)
}

/// Texto do passo a partir do elemento clicado: «Clicar em «Guardar».», «Escolher «Abrir» no menu.»…
pub fn step_text(el: Option<(Role, String)>, lang: &str) -> String {
    let en = lang.starts_with("en");
    let (role, raw) = el.unwrap_or((Role::Other, String::new()));
    // Uma linha, sem espaços repetidos, até 60 caracteres.
    let mut name: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > 60 {
        name = name.chars().take(59).collect::<String>() + "…";
    }
    let q = |n: &str| if en { format!("“{n}”") } else { format!("«{n}»") };
    let text = match (role, name.is_empty(), en) {
        (Role::Button, false, false) => format!("Clicar em {}", q(&name)),
        (Role::Button, false, true) => format!("Click {}", q(&name)),
        (Role::MenuItem, false, false) => format!("Escolher {} no menu", q(&name)),
        (Role::MenuItem, false, true) => format!("Choose {} in the menu", q(&name)),
        (Role::Tab, false, false) => format!("Abrir o separador {}", q(&name)),
        (Role::Tab, false, true) => format!("Open the {} tab", q(&name)),
        (Role::CheckBox, false, false) => format!("Clicar na caixa {}", q(&name)),
        (Role::CheckBox, false, true) => format!("Click the {} checkbox", q(&name)),
        (Role::Radio, false, false) => format!("Escolher a opção {}", q(&name)),
        (Role::Radio, false, true) => format!("Select the {} option", q(&name)),
        (Role::TextField, false, false) => format!("Clicar no campo {}", q(&name)),
        (Role::TextField, false, true) => format!("Click the {} field", q(&name)),
        (Role::Link, false, false) => format!("Clicar na ligação {}", q(&name)),
        (Role::Link, false, true) => format!("Click the {} link", q(&name)),
        (Role::ListItem, false, false) => format!("Escolher {} na lista", q(&name)),
        (Role::ListItem, false, true) => format!("Choose {} in the list", q(&name)),
        (Role::ComboBox, false, false) => format!("Abrir a lista {}", q(&name)),
        (Role::ComboBox, false, true) => format!("Open the {} list", q(&name)),
        (Role::Other, false, false) => format!("Clicar em {}", q(&name)),
        (Role::Other, false, true) => format!("Click {}", q(&name)),
        (Role::TextField, true, false) => "Clicar no campo de texto".into(),
        (Role::TextField, true, true) => "Click the text field".into(),
        (Role::Button, true, false) => "Clicar no botão".into(),
        (Role::Button, true, true) => "Click the button".into(),
        (_, true, false) => "Clicar aqui".into(),
        (_, true, true) => "Click here".into(),
    };
    text + "."
}

#[cfg(windows)]
mod imp_element {
    use super::Role;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::*;

    pub fn element_at(x: i32, y: i32) -> Option<(Role, String)> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let walker = uia.ControlViewWalker().ok()?;
            let mut el = uia.ElementFromPoint(POINT { x, y }).ok()?;
            // O texto de um botão é muitas vezes um filho sem papel: subir até 3 níveis.
            let mut fallback = String::new();
            for _ in 0..3 {
                let ct = el.CurrentControlType().ok()?;
                let name = el.CurrentName().map(|b| b.to_string()).unwrap_or_default();
                let role = if ct == UIA_ButtonControlTypeId || ct == UIA_SplitButtonControlTypeId {
                    Role::Button
                } else if ct == UIA_MenuItemControlTypeId {
                    Role::MenuItem
                } else if ct == UIA_TabItemControlTypeId {
                    Role::Tab
                } else if ct == UIA_CheckBoxControlTypeId {
                    Role::CheckBox
                } else if ct == UIA_RadioButtonControlTypeId {
                    Role::Radio
                } else if ct == UIA_EditControlTypeId {
                    Role::TextField
                } else if ct == UIA_HyperlinkControlTypeId {
                    Role::Link
                } else if ct == UIA_ListItemControlTypeId || ct == UIA_TreeItemControlTypeId || ct == UIA_DataItemControlTypeId {
                    Role::ListItem
                } else if ct == UIA_ComboBoxControlTypeId {
                    Role::ComboBox
                } else {
                    Role::Other
                };
                if role != Role::Other {
                    return Some((role, if name.trim().is_empty() { fallback } else { name }));
                }
                if fallback.is_empty() {
                    fallback = name;
                }
                el = walker.GetParentElement(&el).ok()?;
            }
            Some((Role::Other, fallback))
        }
    }
}

#[cfg(target_os = "macos")]
mod imp_element {
    use super::Role;
    use crate::ax::El;

    fn role_of(el: &El) -> Role {
        match el.role().as_str() {
            "AXButton" | "AXMenuButton" => Role::Button,
            "AXMenuItem" | "AXMenuBarItem" => Role::MenuItem,
            "AXRadioButton" if el.string("AXSubrole").as_deref() == Some("AXTabButton") => Role::Tab,
            "AXRadioButton" => Role::Radio,
            "AXCheckBox" => Role::CheckBox,
            "AXTextField" | "AXTextArea" | "AXSearchField" => Role::TextField,
            "AXLink" => Role::Link,
            "AXRow" | "AXCell" | "AXOutlineRow" => Role::ListItem,
            "AXPopUpButton" | "AXComboBox" => Role::ComboBox,
            _ => Role::Other,
        }
    }

    /// Nome visível: título, descrição ou, num texto estático, o próprio texto. Nunca o valor de um campo.
    fn name_of(el: &El, role: Role) -> String {
        let mut keys = vec!["AXTitle", "AXDescription"];
        match role {
            Role::TextField => keys.push("AXPlaceholderValue"),
            Role::Other if el.role() == "AXStaticText" => keys.push("AXValue"),
            _ => {}
        }
        keys.into_iter().filter_map(|k| el.string(k)).find(|s| !s.trim().is_empty()).unwrap_or_default()
    }

    pub fn element_at(x: i32, y: i32) -> Option<(Role, String)> {
        if !crate::ax::trusted() {
            return None;
        }
        let (px, py) = crate::scroll::to_points(x, y);
        let mut el = El::system()?.at(px, py)?;
        // O texto de um botão é muitas vezes um filho (texto estático, imagem): subir até 3 níveis.
        let mut fallback = String::new();
        for _ in 0..3 {
            let role = role_of(&el);
            let name = name_of(&el, role);
            if role != Role::Other {
                return Some((role, if name.trim().is_empty() { fallback } else { name }));
            }
            if fallback.is_empty() {
                fallback = name;
            }
            let Some(parent) = el.child("AXParent") else { break };
            el = parent;
        }
        Some((Role::Other, fallback))
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
mod imp_element {
    use super::Role;
    pub fn element_at(_x: i32, _y: i32) -> Option<(Role, String)> {
        None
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
    fn texto_dos_passos() {
        let el = |r, n: &str| Some((r, n.to_string()));
        assert_eq!(step_text(el(Role::Button, "Guardar"), "pt-PT"), "Clicar em «Guardar».");
        assert_eq!(step_text(el(Role::Button, "Save"), "en-US"), "Click “Save”.");
        assert_eq!(step_text(el(Role::MenuItem, "  Abrir\n ficheiro  "), "pt-PT"), "Escolher «Abrir ficheiro» no menu.");
        assert_eq!(step_text(el(Role::Tab, "Geral"), "pt-PT"), "Abrir o separador «Geral».");
        assert_eq!(step_text(el(Role::TextField, ""), "pt-PT"), "Clicar no campo de texto.");
        assert_eq!(step_text(None, "pt-PT"), "Clicar aqui.");
        assert_eq!(step_text(None, "en-US"), "Click here.");
        let long = step_text(el(Role::Link, &"a".repeat(80)), "pt-PT");
        assert!(long.contains(&format!("{}…»", "a".repeat(59))), "{long}");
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
