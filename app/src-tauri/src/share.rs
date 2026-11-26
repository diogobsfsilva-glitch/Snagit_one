//! Partilha local (OUT-03, OUT-05): abrir com outro programa e mostrar na pasta.
//! Os comandos são lançados diretamente (sem shell), com o caminho como argumento separado.

use std::path::Path;
use std::process::Command;

/// Abre `file` com `program`; sem programa, pede ao sistema a caixa «Abrir com» (Windows)
/// ou usa a aplicação predefinida (macOS/Linux).
pub fn open_with(file: &Path, program: Option<&str>) -> Result<(), String> {
    let mut cmd = match program.map(str::trim).filter(|p| !p.is_empty()) {
        // macOS: nome ou pacote .app → `open -a`; caminho para um executável → corre-o diretamente.
        Some(p) if cfg!(target_os = "macos") && (p.ends_with(".app") || !p.contains('/')) => {
            let mut c = Command::new("open");
            c.arg("-a").arg(p).arg(file);
            c
        }
        Some(p) => {
            let mut c = Command::new(p);
            c.arg(file);
            c
        }
        None => default_open(file),
    };
    cmd.spawn().map(|_| ()).map_err(|e| format!("não foi possível abrir o programa: {e}"))
}

#[cfg(windows)]
fn default_open(file: &Path) -> Command {
    let mut c = Command::new("rundll32.exe");
    c.arg("shell32.dll,OpenAs_RunDLL").arg(file);
    c
}
#[cfg(target_os = "macos")]
fn default_open(file: &Path) -> Command {
    let mut c = Command::new("open");
    c.arg(file);
    c
}
#[cfg(all(unix, not(target_os = "macos")))]
fn default_open(file: &Path) -> Command {
    let mut c = Command::new("xdg-open");
    c.arg(file);
    c
}

/// Mostra o ficheiro selecionado no explorador de ficheiros.
pub fn reveal(file: &Path) -> Result<(), String> {
    if !file.exists() {
        return Err("o ficheiro ainda não existe no disco".into());
    }
    #[cfg(windows)]
    let r = {
        use std::os::windows::process::CommandExt;
        // `explorer /select,"<caminho>"` precisa da vírgula colada e das aspas no mesmo argumento.
        Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", file.display())).spawn()
    };
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg("-R").arg(file).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = Command::new("xdg-open").arg(file.parent().unwrap_or(file)).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// Nome de ficheiro seguro (sem separadores nem caracteres reservados do Windows).
pub fn safe_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "recorte".into() } else { s.chars().take(80).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_seguros() {
        assert_eq!(safe_name("a/b\\c:d"), "a_b_c_d");
        assert_eq!(safe_name("  ..  "), "recorte");
        assert_eq!(safe_name("captura 2026-11-26"), "captura 2026-11-26");
    }
}
