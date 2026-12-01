//! Textos do núcleo em pt-PT e en-US (NF-06): menu da bandeja, filtros dos diálogos e as mensagens de
//! erro que o utilizador vê. Os módulos produzem as mensagens em pt-PT; `localize` traduz as
//! conhecidas na fronteira com a interface. Mensagens técnicas raras (ex.: códigos da Media
//! Foundation) ficam como estão.

/// Idioma efetivo: o das definições ou, em «auto», o do utilizador no sistema.
pub fn resolve(setting: &str) -> String {
    match setting {
        "pt-PT" | "en-US" => setting.to_string(),
        _ => {
            if system_locale().to_lowercase().starts_with("pt") { "pt-PT".into() } else { "en-US".into() }
        }
    }
}

#[cfg(windows)]
fn system_locale() -> String {
    let mut buf = [0u16; 85];
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

/// macOS: a primeira língua preferida do utilizador (Definições → Geral → Idioma e região). Uma app aberta
/// pelo Finder não tem `LANG`; só o terminal o define.
#[cfg(target_os = "macos")]
fn system_locale() -> String {
    use std::ffi::{c_char, c_void, CStr};
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> *const c_void;
        fn CFArrayGetCount(a: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(a: *const c_void, i: isize) -> *const c_void;
        fn CFStringGetCString(s: *const c_void, buf: *mut c_char, size: isize, encoding: u32) -> bool;
        fn CFRelease(cf: *const c_void);
    }
    const UTF8: u32 = 0x0800_0100;
    let first = unsafe {
        let arr = CFLocaleCopyPreferredLanguages();
        if arr.is_null() {
            return String::new();
        }
        let mut buf = [0 as c_char; 64];
        let ok = CFArrayGetCount(arr) > 0 && CFStringGetCString(CFArrayGetValueAtIndex(arr, 0), buf.as_mut_ptr(), 64, UTF8);
        let s = if ok { CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned() } else { String::new() };
        CFRelease(arr);
        s
    };
    if first.is_empty() { std::env::var("LANG").unwrap_or_default() } else { first }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_locale() -> String {
    std::env::var("LANG").or_else(|_| std::env::var("LC_ALL")).unwrap_or_default()
}

/// Escolhe o texto pelo idioma.
pub fn tr(lang: &str, pt: &str, en: &str) -> String {
    if lang == "en-US" { en.into() } else { pt.into() }
}

/// Mensagens conhecidas (início em pt-PT → texto em en-US).
const MESSAGES: &[(&str, &str)] = &[
    ("A imagem nova tem de ter entre 1 e 10 000 px de cada lado.", "The new image must be 1 to 10,000 px on each side."),
    ("Já existe uma captura com esse nome.", "A capture with that name already exists."),
    ("Este tipo de ficheiro não se abre no Recorte.", "Recorte can't open this type of file."),
    ("A gravação de vídeo foi desligada pela sua organização.", "Video recording was turned off by your organization."),
    ("O envio foi desligado pela sua organização.", "Sending was turned off by your organization."),
    ("O Claude foi desligado pela sua organização.", "Claude was turned off by your organization."),
    ("Não encontrei nenhum motivo nesta imagem.", "No subject found in this image."),
    ("Escreva o que quer anotar.", "Write what you want to annotate."),
    ("Escolha a língua da tradução.", "Choose the translation language."),
    ("Não há texto reconhecido nesta imagem.", "No text was recognized in this image."),
    ("Remover o fundo de fotografias só existe no macOS.", "Removing the background from photos is only available on macOS."),
    ("O Claude está desligado nas Definições.", "Claude is turned off in Settings."),
    ("Falta a chave da API do Claude", "The Claude API key is missing (Settings → General → Claude)."),
    ("A chave da API do Claude não é válida.", "The Claude API key is not valid."),
    ("A conta da API do Claude não tem saldo.", "The Claude API account has no credit."),
    ("A chave da API do Claude não tem permissão para este pedido.", "The Claude API key is not allowed to make this request."),
    ("Demasiados pedidos ao Claude; tente daqui a pouco.", "Too many requests to Claude; try again shortly."),
    ("O Claude está ocupado; tente daqui a pouco.", "Claude is busy; try again shortly."),
    ("A API do Claude falhou; tente daqui a pouco.", "The Claude API failed; try again shortly."),
    ("O Claude recusou este pedido.", "Claude declined this request."),
    ("A resposta do Claude ficou incompleta.", "Claude's answer was cut short."),
    ("Sem ligação à API do Claude", "No connection to the Claude API."),
    ("esta gravação não tem pistas", "this recording has no tracks"),
    ("a biblioteca das miniaturas não foi encontrada", "the thumbnail library wasn't found"),
    ("este ficheiro não é um documento .snagx válido", "this file isn't a valid .snagx document"),
    ("o documento não tem páginas", "the document has no pages"),
    ("a operação foi cancelada ou o Windows recusou-a", "the operation was cancelled or Windows refused it"),
    ("Este Windows não tem codificador de HEIF", "This Windows has no HEIF encoder: install “HEIF Image Extensions” and “HEVC Video Extensions” from the Microsoft Store."),
    ("servidor inválido", "invalid server"),
    ("utilizador inválido", "invalid user name"),
    ("pasta inválida", "invalid folder"),
    ("destino desconhecido", "unknown destination"),
    ("SFTP: acesso recusado", "SFTP: access denied. SFTP uses your SSH keys (e.g. ~/.ssh/id_ed25519); make sure the public key is on the server."),
    ("SFTP: o cliente «sftp» não foi encontrado", "SFTP: the “sftp” client wasn't found (Windows: Settings → Optional features → OpenSSH Client)."),
    ("Não foi encontrado nenhum menu aberto", "No open menu was found. Open the menu during the countdown, then wait."),
    ("A panorâmica ficou grande demais", "The panorama got too large: it was saved up to this point."),
    ("A área de transferência não tem nenhuma imagem", "The clipboard doesn't contain an image."),
    ("Nenhuma língua de reconhecimento de texto", "No text recognition language is installed in Windows (Settings → Time & language → Language)."),
    ("O reconhecimento de texto ainda não está disponível", "Text recognition isn't available on this system yet."),
    ("A captura com rolagem automática ainda não está disponível", "Automatic scrolling capture isn't available on this system yet."),
    ("O modo passos precisa da permissão de Acessibilidade", "Steps mode needs the Accessibility permission: turn on Recorte in System Settings → Privacy & Security → Accessibility and try again."),
    ("A captura com rolagem precisa da permissão de Acessibilidade", "Scrolling capture needs the Accessibility permission: turn on Recorte in System Settings → Privacy & Security → Accessibility and try again."),
    ("Esta aplicação só rola com a roda do rato", "This app only scrolls with the mouse wheel and Windows is set to scroll one screen at a time (Settings → Bluetooth & devices → Mouse). With that option, frames don't overlap."),
    ("O conteúdo muda enquanto rola", "The content changes while scrolling (animation or video?): the frames couldn't be stitched."),
    ("a janela de ensaio deixou de estar visível", "The test window is no longer visible; scrolling stopped."),
    ("A gravação e a edição de vídeo ainda não estão disponíveis", "Video recording and editing aren't available on this system yet."),
    ("A captura de áudio ainda não está disponível", "Audio capture isn't available on this system yet."),
    ("A deteção de rostos ainda não está disponível", "Face detection isn't available on this system yet."),
    ("deteção de rostos não suportada", "face detection isn't supported on this system"),
    ("Não há um programa de e-mail configurado", "No email program is set up in Windows (a MAPI client such as Outlook or Thunderbird is required)."),
    ("não há microfone ligado", "no microphone connected"),
    ("não há saída de áudio", "no audio output device"),
    ("escolha entre 2 e 30 capturas para combinar", "choose between 2 and 30 captures to combine"),
    ("escolha pelo menos dois vídeos", "choose at least two videos"),
    ("escolha entre 1 e 200 capturas", "choose between 1 and 200 captures"),
    ("a pasta de destino não existe", "the destination folder doesn't exist"),
    ("arquivo inválido", "invalid archive"),
    ("a seleção está vazia", "the selection is empty"),
    ("o item não é um vídeo", "the item isn't a video"),
    ("item desconhecido", "unknown item"),
    ("nenhum documento aberto", "no document is open"),
    ("o ficheiro ainda não existe no disco", "the file isn't on disk yet"),
    ("ficheiro demasiado grande", "file too large"),
];

/// Traduz uma mensagem conhecida (pelo início); as outras ficam iguais.
pub fn localize(lang: &str, msg: &str) -> String {
    if lang != "en-US" {
        return msg.to_string();
    }
    for (pt, en) in MESSAGES {
        if let Some(rest) = msg.strip_prefix(pt) {
            // Mantém detalhes acrescentados no fim (ex.: «(código MAPI 2)»), sem o resto da frase em pt.
            let tail = rest.find(" (código").map(|i| rest[i..].replace("código", "code")).unwrap_or_default();
            return format!("{en}{tail}");
        }
    }
    msg.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traduz_mensagens_conhecidas() {
        assert_eq!(localize("en-US", "A área de transferência não tem nenhuma imagem."), "The clipboard doesn't contain an image.");
        assert!(localize("en-US", "Não há um programa de e-mail configurado no Windows (…). (código MAPI 2)").ends_with("(code MAPI 2)"));
        assert_eq!(localize("pt-PT", "item desconhecido"), "item desconhecido");
        assert_eq!(localize("en-US", "Media Foundation: erro X"), "Media Foundation: erro X");
        assert_eq!(resolve("pt-PT"), "pt-PT");
        assert_eq!(resolve("en-US"), "en-US");
        #[cfg(target_os = "macos")]
        assert!(!system_locale().is_empty(), "o macOS dá sempre uma língua preferida");
    }
}
