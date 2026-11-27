//! Modo «passos» (STP-01): enquanto a sessão está ativa, cada clique esquerdo gera um passo — a
//! captura da janela onde se clicou, com um marcador numerado no ponto do clique.
//!
//! Windows: gancho de rato de baixo nível (`WH_MOUSE_LL`) numa thread com ciclo de mensagens; o gancho
//! só existe durante a sessão (o HUD indica-o) e só regista a posição dos cliques esquerdos.
//! macOS: precisa de um *event tap* com permissão de Acessibilidade (M6-B).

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

#[cfg(not(windows))]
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
