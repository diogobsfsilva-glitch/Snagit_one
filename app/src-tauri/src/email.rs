//! E-mail com anexo no cliente predefinido (OUT-04).
//!
//! Windows: Simple MAPI (`MAPISendMailW` da `mapi32.dll`, carregada em tempo de execução), com a
//! janela de nova mensagem do cliente (Outlook, Thunderbird, etc.). Não envia nada sozinho: o
//! utilizador revê e envia.
//! macOS: `open -a Mail <ficheiro>` (cria uma mensagem nova no Mail com o anexo). Linux: `xdg-email`.

use std::path::Path;

/// Resultado de abrir o cliente de e-mail.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// A janela de nova mensagem foi aberta (ou ainda está aberta).
    Opened,
    /// O utilizador fechou a mensagem sem enviar.
    Cancelled,
}

#[cfg(windows)]
pub fn compose(file: &Path, subject: &str) -> Result<Outcome, String> {
    // O MAPI pode bloquear até a mensagem ser fechada: corre numa thread própria e só se espera
    // pelos erros imediatos (ex.: sem cliente de e-mail configurado).
    let (file, subject) = (file.to_path_buf(), subject.to_string());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(imp::send(&file, &subject));
    });
    match rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(r) => r,
        Err(_) => Ok(Outcome::Opened),
    }
}

#[cfg(target_os = "macos")]
pub fn compose(file: &Path, _subject: &str) -> Result<Outcome, String> {
    std::process::Command::new("open").arg("-a").arg("Mail").arg(file).spawn().map(|_| Outcome::Opened).map_err(|e| e.to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn compose(file: &Path, subject: &str) -> Result<Outcome, String> {
    std::process::Command::new("xdg-email")
        .arg("--subject")
        .arg(subject)
        .arg("--attach")
        .arg(file)
        .spawn()
        .map(|_| Outcome::Opened)
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
mod imp {
    use super::Outcome;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::core::{s, w, PWSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Mapi::{MapiFileDescW, MapiMessageW, LPMAPISENDMAILW, MAPI_DIALOG, MAPI_LOGON_UI};

    const SUCCESS: u32 = 0;
    const USER_ABORT: u32 = 1;

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn send(file: &Path, subject: &str) -> Result<Outcome, String> {
        let none = "Não há um programa de e-mail configurado no Windows (é preciso um cliente com MAPI, como o Outlook ou o Thunderbird).";
        unsafe {
            let lib = LoadLibraryW(w!("mapi32.dll")).map_err(|_| none.to_string())?;
            let f: LPMAPISENDMAILW = std::mem::transmute(GetProcAddress(lib, s!("MAPISendMailW")));
            let Some(f) = f else { return Err(none.into()) };
            let mut path = wide(file.as_os_str());
            let mut name = wide(file.file_name().unwrap_or_default());
            let mut subj = wide(std::ffi::OsStr::new(subject));
            let mut fd = MapiFileDescW {
                nPosition: u32::MAX, // anexo, não embutido no texto
                lpszPathName: PWSTR(path.as_mut_ptr()),
                lpszFileName: PWSTR(name.as_mut_ptr()),
                ..Default::default()
            };
            let msg = MapiMessageW { lpszSubject: PWSTR(subj.as_mut_ptr()), nFileCount: 1, lpFiles: &mut fd, ..Default::default() };
            match f(0, 0, &msg, MAPI_DIALOG | MAPI_LOGON_UI, 0) {
                SUCCESS => Ok(Outcome::Opened),
                USER_ABORT => Ok(Outcome::Cancelled),
                code => Err(format!("{none} (código MAPI {code})")),
            }
        }
    }
}
