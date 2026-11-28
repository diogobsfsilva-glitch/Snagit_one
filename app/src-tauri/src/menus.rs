//! Menus em cascata (CAP-06): encontra os menus abertos no ecrã (o menu e os submenus) para os
//! capturar juntos, com transparência à volta.
//!
//! Windows: os menus clássicos são janelas da classe `#32768`; os menus de apps modernas (navegadores,
//! Electron, WPF) são janelas *popup* sem moldura da aplicação em primeiro plano, acima dela na ordem
//! de empilhamento. Só se leem posições e classes de janelas — nada é clicado nem fechado.
//! macOS: os menus abertos são janelas na camada dos menus (101), lidas pelo ScreenCaptureKit; também só
//! se leem posições.

/// Retângulo em píxeis físicos do ecrã.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Menus visíveis, de baixo para cima na ordem de empilhamento. `allow_own` só no autoteste.
pub fn find(allow_own: bool) -> Vec<Rect> {
    imp::find(allow_own)
}

/// Autoteste: abre um menu de contexto clássico com um submenu numa janela própria e devolve uma
/// função que o fecha. Não toca em nenhuma outra aplicação.
pub fn open_test_menu() -> Result<Box<dyn FnOnce() + Send>, String> {
    imp::open_test_menu()
}

#[cfg(windows)]
mod imp {
    use super::Rect;
    use windows::core::{w, BOOL};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn rect_of(h: HWND) -> Option<Rect> {
        unsafe {
            let mut r = RECT::default();
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
                GetWindowRect(h, &mut r).ok()?;
            }
            (r.right - r.left > 8 && r.bottom - r.top > 8).then_some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
        }
    }

    fn class_of(h: HWND) -> String {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut buf) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    struct Ctx {
        allow_own: bool,
        fg: HWND,
        fg_pid: u32,
        seen_fg: bool,
        out: Vec<Rect>,
    }

    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let c = &mut *(l.0 as *mut Ctx);
            if h == c.fg {
                c.seen_fg = true; // daqui para baixo estão por baixo da app em primeiro plano
            }
            if !IsWindowVisible(h).as_bool() {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == std::process::id() && !c.allow_own {
                return BOOL(1);
            }
            let class = class_of(h);
            let style = GetWindowLongW(h, GWL_STYLE) as u32;
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let classic = class == "#32768";
            // Popup moderno: da app em primeiro plano, acima dela, sem moldura nem título, não é dica.
            let modern = !c.seen_fg
                && pid == c.fg_pid
                && h != c.fg
                && style & WS_POPUP.0 != 0
                && style & WS_CAPTION.0 != WS_CAPTION.0
                && ex & WS_EX_APPWINDOW.0 == 0
                && !class.to_ascii_lowercase().contains("tooltip");
            if classic || modern {
                if let Some(r) = rect_of(h) {
                    c.out.push(r);
                }
            }
            BOOL(1)
        }
    }

    pub fn find(allow_own: bool) -> Vec<Rect> {
        unsafe {
            let fg = GetForegroundWindow();
            let mut fg_pid = 0u32;
            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            let mut c = Ctx { allow_own, fg, fg_pid, seen_fg: false, out: Vec::new() };
            let _ = EnumWindows(Some(each), LPARAM(&mut c as *mut _ as isize));
            // Áreas grandes demais não são menus (ex.: uma janela sem moldura do tamanho do ecrã).
            c.out.retain(|r| r.w < 2000 && r.h < 1600);
            c.out.reverse();
            c.out
        }
    }

    pub fn open_test_menu() -> Result<Box<dyn FnOnce() + Send>, String> {
        let (tx, rx) = std::sync::mpsc::channel::<Result<(isize, u32), String>>();
        std::thread::spawn(move || unsafe {
            let owner = match CreateWindowExW(WS_EX_TOPMOST, w!("STATIC"), w!("Recorte — ensaio de menu"), WS_POPUP | WS_VISIBLE, 120, 120, 40, 40, None, None, None, None) {
                Ok(h) => h,
                Err(e) => {
                    let _ = tx.send(Err(e.message().to_string()));
                    return;
                }
            };
            let sub = CreatePopupMenu().unwrap();
            let _ = AppendMenuW(sub, MF_STRING, 11, w!("Subitem um"));
            let _ = AppendMenuW(sub, MF_STRING, 12, w!("Subitem dois"));
            let menu = CreatePopupMenu().unwrap();
            let _ = AppendMenuW(menu, MF_STRING, 1, w!("Primeiro"));
            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, w!("Mais"));
            let _ = AppendMenuW(menu, MF_STRING, 2, w!("Último"));
            let _ = SetForegroundWindow(owner);
            let _ = tx.send(Ok((owner.0 as isize, GetCurrentThreadId())));
            // Modal: devolve quando o menu fecha (WM_CANCELMODE enviado pelo autoteste).
            let _ = TrackPopupMenuEx(menu, (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD).0, 160, 160, owner, None);
            let _ = DestroyMenu(menu);
            let _ = DestroyWindow(owner);
        });
        let (owner, _tid) = rx.recv_timeout(std::time::Duration::from_secs(3)).map_err(|_| "o menu de ensaio não abriu".to_string())??;
        Ok(Box::new(move || unsafe {
            let _ = PostMessageW(Some(HWND(owner as *mut _)), WM_CANCELMODE, WPARAM(0), LPARAM(0));
        }))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Rect;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSMenu, NSMenuItem};
    use objc2_foundation::{NSPoint, NSString};

    pub fn find(allow_own: bool) -> Vec<Rect> {
        let own = std::process::id();
        crate::sck::menu_windows()
            .unwrap_or_default()
            .into_iter()
            .filter(|w| allow_own || w.pid != own)
            .filter_map(|w| {
                // Pontos globais → píxeis físicos, como no Windows.
                let k = xcap::Monitor::from_point(w.x as i32, w.y as i32).and_then(|m| m.scale_factor()).unwrap_or(1.0) as f64;
                let px = |v: f64| (v * k).round() as i32;
                (w.w > 8.0 && w.h > 8.0).then(|| Rect { x: px(w.x), y: px(w.y), w: px(w.w), h: px(w.h) })
            })
            .collect()
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRunLoopGetMain() -> *const c_void;
        fn CFRunLoopPerformBlock(rl: *const c_void, mode: *const c_void, block: &block2::DynBlock<dyn Fn()>);
        fn CFRunLoopWakeUp(rl: *const c_void);
        static kCFRunLoopCommonModes: *const c_void;
    }

    /// Corre `f` na thread principal pelo `CFRunLoop` (e não pela fila do GCD): o menu aberto prende a
    /// thread num ciclo próprio, que continua a correr estes blocos (modos comuns) — é assim que se fecha.
    fn on_main_loop(f: impl Fn() + 'static) {
        let block = RcBlock::new(f);
        unsafe {
            let rl = CFRunLoopGetMain();
            CFRunLoopPerformBlock(rl, kCFRunLoopCommonModes, &block);
            CFRunLoopWakeUp(rl);
        }
    }

    /// Autoteste: um menu de contexto próprio (com um submenu) aberto no ecrã; devolve como o fechar.
    pub fn open_test_menu() -> Result<Box<dyn FnOnce() + Send>, String> {
        let slot = Arc::new(AtomicUsize::new(0));
        let s2 = slot.clone();
        on_main_loop(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Recorte — ensaio de menu"));
            unsafe {
                for t in ["Primeira opção", "Segunda opção", "Mais"] {
                    menu.addItemWithTitle_action_keyEquivalent(&NSString::from_str(t), None, &NSString::from_str(""));
                }
                let sub = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Mais"));
                sub.addItemWithTitle_action_keyEquivalent(&NSString::from_str("Opção do submenu"), None, &NSString::from_str(""));
                if let Some(more) = menu.itemArray().iter().last() {
                    menu.setSubmenu_forItem(Some(&sub), &more);
                }
            }
            s2.store(Retained::as_ptr(&menu) as usize, Ordering::SeqCst);
            // Fica aqui (ciclo do menu) até `cancelTracking`.
            let _ = menu.popUpMenuPositioningItem_atLocation_inView(None::<&NSMenuItem>, NSPoint::new(320.0, 420.0), None);
            s2.store(0, Ordering::SeqCst);
        });
        let t = std::time::Instant::now();
        while slot.load(Ordering::SeqCst) == 0 {
            if t.elapsed() > std::time::Duration::from_secs(3) {
                return Err("o menu de ensaio não abriu".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(Box::new(move || {
            let s3 = slot.clone();
            on_main_loop(move || {
                let p = s3.load(Ordering::SeqCst);
                if p != 0 {
                    unsafe { &*(p as *const NSMenu) }.cancelTracking();
                }
            });
            std::thread::sleep(std::time::Duration::from_millis(200));
        }))
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
mod imp {
    use super::Rect;
    pub fn find(_allow_own: bool) -> Vec<Rect> {
        Vec::new()
    }
    pub fn open_test_menu() -> Result<Box<dyn FnOnce() + Send>, String> {
        Err("ensaio de menus só no Windows".into())
    }
}
