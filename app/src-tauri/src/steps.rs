//! Modo «passos» (STP-01): enquanto a sessão está ativa, cada clique esquerdo gera um passo — a
//! captura da janela onde se clicou, com um marcador numerado no ponto do clique.
//!
//! Windows: gancho de rato de baixo nível (`WH_MOUSE_LL`) numa thread com ciclo de mensagens; o gancho
//! só existe durante a sessão (o HUD indica-o) e só regista a posição dos cliques esquerdos.
//! macOS: *event tap* só de leitura (`CGEventTapCreate`, pede a permissão de Acessibilidade) numa thread
//! com ciclo próprio (`CFRunLoop`); a janela sob o clique vem do `xcap` filtrado pelo ScreenCaptureKit.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Clique em píxeis físicos do ecrã.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub x: i32,
    pub y: i32,
}

/// Retângulo de uma janela (píxeis físicos do ecrã).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WinBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// O gancho de baixo nível não recebe contexto: o canal é global (há no máximo uma sessão).
static SINK: Mutex<Option<Sender<Click>>> = Mutex::new(None);

pub struct Hook {
    stop: Arc<AtomicBool>,
    thread_id: u32,
    handle: Option<std::thread::JoinHandle<()>>,
    pub clicks: Receiver<Click>,
}

impl Drop for Hook {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        imp::wake(self.thread_id);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        *SINK.lock().unwrap() = None;
    }
}

/// Começa a ouvir os cliques. Falha se já houver uma sessão.
pub fn start() -> Result<Hook, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let mut g = SINK.lock().unwrap();
        if g.is_some() {
            return Err("já há uma sessão de passos".into());
        }
        *g = Some(tx);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let s2 = stop.clone();
    let handle = std::thread::spawn(move || imp::run(&s2, ready_tx));
    match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(Ok(thread_id)) => Ok(Hook { stop, thread_id, handle: Some(handle), clicks: rx }),
        Ok(Err(e)) => {
            *SINK.lock().unwrap() = None;
            Err(e)
        }
        Err(_) => {
            *SINK.lock().unwrap() = None;
            Err("o gancho de rato não arrancou".into())
        }
    }
}

fn deliver(c: Click) {
    if let Some(tx) = SINK.lock().unwrap().as_ref() {
        let _ = tx.send(c);
    }
}

/// Clique sintético (autoteste): move o ponteiro, clica e repõe a posição anterior.
pub fn inject_click(c: Click) {
    imp::inject_click(c)
}

/// Janela de topo visível no ponto e o seu retângulo; `None` se for desta app (ex.: o HUD).
pub fn window_at(c: Click, allow_own: bool) -> Option<WinBox> {
    imp::window_at(c, allow_own)
}

#[cfg(windows)]
mod imp {
    use super::{deliver, Click, WinBox};
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::*;

    unsafe extern "system" fn proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if code >= 0 && w.0 as u32 == WM_LBUTTONDOWN {
                let info = &*(l.0 as *const MSLLHOOKSTRUCT);
                deliver(Click { x: info.pt.x, y: info.pt.y });
            }
            CallNextHookEx(None, code, w, l)
        }
    }

    pub fn run(stop: &AtomicBool, ready: std::sync::mpsc::Sender<Result<u32, String>>) {
        unsafe {
            let module = GetModuleHandleW(None).ok();
            let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(proc), module.map(Into::into), 0) {
                Ok(h) => h,
                Err(e) => {
                    let _ = ready.send(Err(format!("gancho de rato: {}", e.message())));
                    return;
                }
            };
            let _ = ready.send(Ok(GetCurrentThreadId()));
            let mut msg = MSG::default();
            // O gancho só é chamado enquanto esta thread processa mensagens.
            while !stop.load(Ordering::SeqCst) && GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = UnhookWindowsHookEx(hook);
        }
    }

    pub fn inject_click(c: Click) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT};
        unsafe {
            let mut old = POINT::default();
            let _ = GetCursorPos(&mut old);
            let _ = SetCursorPos(c.x, c.y);
            let ev = |f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: f, time: 0, dwExtraInfo: 0 } } };
            SendInput(&[ev(MOUSEEVENTF_LEFTDOWN), ev(MOUSEEVENTF_LEFTUP)], std::mem::size_of::<INPUT>() as i32);
            std::thread::sleep(std::time::Duration::from_millis(60));
            let _ = SetCursorPos(old.x, old.y);
        }
    }

    pub fn wake(thread_id: u32) {
        unsafe {
            let _ = PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }

    pub fn window_at(c: Click, allow_own: bool) -> Option<WinBox> {
        unsafe {
            let w = GetAncestor(WindowFromPoint(POINT { x: c.x, y: c.y }), GA_ROOT);
            if w.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(w, Some(&mut pid));
            if pid == std::process::id() && !allow_own {
                return None;
            }
            // Limites reais da janela (sem a sombra invisível do Windows 10/11).
            let mut r = RECT::default();
            if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
                GetWindowRect(w, &mut r).ok()?;
            }
            let _ = HWND::default();
            Some(WinBox { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{deliver, Click, WinBox};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{CGEvent, CGEventTapLocation, CGEventType, CGMouseButton, CGWarpMouseCursorPosition};

    type TapCallback = extern "C" fn(*const c_void, u32, *const c_void, *mut c_void) -> *const c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, callback: TapCallback, info: *mut c_void) -> *const c_void;
        fn CGEventTapEnable(tap: *const c_void, enable: bool);
        fn CGEventGetLocation(event: *const c_void) -> CGPoint;
        fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: *const c_void, order: isize) -> *const c_void;
        fn CFMachPortInvalidate(port: *const c_void);
        fn CFRunLoopGetCurrent() -> *const c_void;
        fn CFRunLoopAddSource(rl: *const c_void, source: *const c_void, mode: *const c_void);
        fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_source: bool) -> i32;
        fn CFRelease(cf: *const c_void);
        static kCFRunLoopDefaultMode: *const c_void;
    }

    const SESSION_TAP: u32 = 1; // kCGSessionEventTap
    const HEAD_INSERT: u32 = 0; // kCGHeadInsertEventTap
    const LISTEN_ONLY: u32 = 1; // kCGEventTapOptionListenOnly
    const LEFT_DOWN: u32 = 1; // kCGEventLeftMouseDown
    const DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE; // kCGEventTapDisabledByTimeout

    /// O *tap* desta sessão (para o voltar a ligar se o sistema o desligar por demora).
    static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    extern "C" fn on_event(_proxy: *const c_void, kind: u32, event: *const c_void, _info: *mut c_void) -> *const c_void {
        if kind == LEFT_DOWN {
            let p = unsafe { CGEventGetLocation(event) };
            // Pontos globais → píxeis físicos (os cliques e as janelas falam em físicos, como no Windows).
            let k = xcap::Monitor::from_point(p.x as i32, p.y as i32).and_then(|m| m.scale_factor()).unwrap_or(1.0) as f64;
            deliver(Click { x: (p.x * k).round() as i32, y: (p.y * k).round() as i32 });
        } else if kind == DISABLED_BY_TIMEOUT {
            let tap = TAP.load(Ordering::SeqCst);
            if !tap.is_null() {
                unsafe { CGEventTapEnable(tap, true) };
            }
        }
        event
    }

    pub fn run(stop: &AtomicBool, ready: std::sync::mpsc::Sender<Result<u32, String>>) {
        if !crate::ax::trusted() {
            let _ = std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
                .spawn();
            let _ = ready.send(Err("O modo passos precisa da permissão de Acessibilidade: ative o Recorte em Definições do Sistema → Privacidade e segurança → Acessibilidade e tente outra vez.".into()));
            return;
        }
        unsafe {
            let tap = CGEventTapCreate(SESSION_TAP, HEAD_INSERT, LISTEN_ONLY, 1 << LEFT_DOWN, on_event, std::ptr::null_mut());
            if tap.is_null() {
                let _ = ready.send(Err("não foi possível ouvir os cliques (permissão de Acessibilidade?)".into()));
                return;
            }
            TAP.store(tap as *mut c_void, Ordering::SeqCst);
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopDefaultMode);
            CGEventTapEnable(tap, true);
            let _ = ready.send(Ok(0));
            // O ciclo acorda a cada 100 ms para ver se a sessão acabou (não há mensagem para o acordar).
            while !stop.load(Ordering::SeqCst) {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.1, false);
            }
            TAP.store(std::ptr::null_mut(), Ordering::SeqCst);
            CGEventTapEnable(tap, false);
            CFMachPortInvalidate(tap);
            CFRelease(source);
            CFRelease(tap);
        }
    }

    /// O ciclo vê o fim da sessão sozinho (no máximo 100 ms depois).
    pub fn wake(_thread_id: u32) {}

    /// Clique sintético (autoteste): leva o ponteiro ao ponto, clica e repõe a posição anterior.
    pub fn inject_click(c: Click) {
        let (x, y) = crate::scroll::to_points(c.x, c.y);
        let at = CGPoint::new(x, y);
        let old = CGEvent::location(CGEvent::new(None).as_deref());
        let _ = CGWarpMouseCursorPosition(at);
        for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
            if let Some(ev) = CGEvent::new_mouse_event(None, kind, at, CGMouseButton::Left) {
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&ev));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        let _ = CGWarpMouseCursorPosition(old);
    }

    pub fn window_at(c: Click, allow_own: bool) -> Option<WinBox> {
        let (x, y) = crate::scroll::to_points(c.x, c.y);
        let w = crate::sck::top_window_at(x, y)?;
        if w.pid == std::process::id() && !allow_own {
            return None;
        }
        let k = crate::capture::monitor_at_phys(c.x, c.y).map(|(_, k)| k).unwrap_or(1.0);
        let px = |v: f64| (v * k).round() as i32;
        Some(WinBox { x: px(w.x), y: px(w.y), w: px(w.w), h: px(w.h) })
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
mod imp {
    use super::{Click, WinBox};
    use std::sync::atomic::AtomicBool;
    pub fn run(_stop: &AtomicBool, ready: std::sync::mpsc::Sender<Result<u32, String>>) {
        let _ = ready.send(Err("O modo passos ainda não está disponível neste sistema.".into()));
    }
    pub fn wake(_thread_id: u32) {}
    pub fn inject_click(_c: Click) {}
    pub fn window_at(_c: Click, _allow_own: bool) -> Option<WinBox> {
        None
    }
}
