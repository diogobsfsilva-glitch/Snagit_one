//! Envio para servidores (OUT-06) e histórico de partilhas (OUT-08), sem dependências novas.
//!
//! * FTP: cliente próprio (RFC 959 + EPSV da RFC 2428), modo passivo, binário. Sem TLS: a palavra-passe
//!   viaja em claro — a interface avisa e recomenda SFTP.
//! * SFTP: o cliente `sftp` do OpenSSH que já vem no Windows 10+ e no macOS, em modo não interativo
//!   (`BatchMode`), com as chaves SSH do utilizador; não usa palavras-passe.
//! * Palavras-passe de FTP: no Gestor de Credenciais (Windows) ou na Keychain (macOS), nunca nas definições.
//! * Histórico: uma linha JSON por partilha em `partilhas.jsonl`, na pasta de dados da app.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Ftp,
    Sftp,
}

/// Destino configurado pelo utilizador (nas definições; a palavra-passe fica no cofre do sistema).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub host: String,
    #[serde(default)]
    pub port: u16,
    pub user: String,
    /// Pasta remota (vazia = a pasta inicial).
    #[serde(default)]
    pub dir: String,
    /// Endereço público da pasta (ex.: https://exemplo.pt/capturas/) para o link no histórico.
    #[serde(default)]
    pub url_base: String,
}

impl Destination {
    pub fn port(&self) -> u16 {
        if self.port != 0 { self.port } else if self.kind == Kind::Ftp { 21 } else { 22 }
    }
    /// Link público do ficheiro enviado, se o destino tiver um endereço base.
    pub fn link(&self, name: &str) -> Option<String> {
        let base = self.url_base.trim();
        if base.is_empty() {
            return None;
        }
        let enc: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        Some(format!("{}/{}", base.trim_end_matches('/'), enc))
    }
    /// Nome no cofre do sistema para a palavra-passe deste destino.
    pub fn secret_key(&self) -> String {
        format!("Recorte/ftp/{}", self.id)
    }
}

/// Validação dos campos (sem caracteres que permitam injetar comandos FTP ou opções do sftp).
pub fn validate(d: &Destination) -> Result<(), String> {
    let bad = |s: &str| s.chars().any(|c| c.is_control()) ;
    if d.host.trim().is_empty() || d.host.starts_with('-') || d.host.contains(char::is_whitespace) || bad(&d.host) {
        return Err("servidor inválido".into());
    }
    if d.user.trim().is_empty() || d.user.starts_with('-') || d.user.contains(char::is_whitespace) || d.user.contains('@') || bad(&d.user) {
        return Err("utilizador inválido".into());
    }
    if bad(&d.dir) || bad(&d.name) || d.dir.contains('"') {
        return Err("pasta inválida".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// FTP
// ---------------------------------------------------------------------------------------------

struct Ftp {
    ctl: BufReader<TcpStream>,
    host: String,
}

impl Ftp {
    fn reply(&mut self) -> Result<(u16, String), String> {
        let mut first = String::new();
        self.ctl.read_line(&mut first).map_err(|e| format!("FTP: {e}"))?;
        if first.len() < 4 {
            return Err("FTP: resposta inválida do servidor".into());
        }
        let code: u16 = first[..3].parse().map_err(|_| "FTP: resposta inválida do servidor".to_string())?;
        let mut text = first.clone();
        // Resposta de várias linhas: «123-…» até «123 …».
        if first.as_bytes()[3] == b'-' {
            loop {
                let mut l = String::new();
                if self.ctl.read_line(&mut l).map_err(|e| format!("FTP: {e}"))? == 0 {
                    break;
                }
                text.push_str(&l);
                if l.len() >= 4 && l.starts_with(&first[..3]) && l.as_bytes()[3] == b' ' {
                    break;
                }
            }
        }
        Ok((code, text.trim().to_string()))
    }

    fn cmd(&mut self, c: &str) -> Result<(u16, String), String> {
        let s = self.ctl.get_mut();
        s.write_all(format!("{c}\r\n").as_bytes()).map_err(|e| format!("FTP: {e}"))?;
        self.reply()
    }

    fn expect(&mut self, c: &str, ok: &[u16]) -> Result<String, String> {
        let (code, text) = self.cmd(c)?;
        if ok.contains(&code) {
            Ok(text)
        } else {
            let shown = if c.starts_with("PASS ") { "PASS ****" } else { c };
            Err(format!("FTP: o servidor recusou «{shown}»: {text}"))
        }
    }

    fn connect(host: &str, port: u16, user: &str, pass: &str) -> Result<Ftp, String> {
        let addr = (host, port).to_socket_addrs().map_err(|e| format!("FTP: {e}"))?.next().ok_or("FTP: servidor não encontrado")?;
        let s = TcpStream::connect_timeout(&addr, Duration::from_secs(15)).map_err(|e| format!("FTP: não foi possível ligar ao servidor: {e}"))?;
        s.set_read_timeout(Some(Duration::from_secs(30))).ok();
        s.set_write_timeout(Some(Duration::from_secs(30))).ok();
        let mut f = Ftp { ctl: BufReader::new(s), host: host.to_string() };
        let (code, text) = f.reply()?;
        if code != 220 {
            return Err(format!("FTP: {text}"));
        }
        let (code, text) = f.cmd(&format!("USER {user}"))?;
        match code {
            230 => {}
            331 | 332 => {
                f.expect(&format!("PASS {pass}"), &[230, 202])?;
            }
            _ => return Err(format!("FTP: {text}")),
        }
        f.expect("TYPE I", &[200])?;
        Ok(f)
    }

    /// Ligação de dados em modo passivo (EPSV e, se o servidor não souber, PASV).
    fn data(&mut self) -> Result<TcpStream, String> {
        let port = match self.cmd("EPSV")? {
            (229, t) => {
                let inner = t.split('(').nth(1).and_then(|r| r.split(')').next()).ok_or("FTP: resposta EPSV inválida")?;
                inner.trim_matches('|').parse::<u16>().map_err(|_| "FTP: resposta EPSV inválida".to_string())?
            }
            _ => {
                let t = self.expect("PASV", &[227])?;
                let nums: Vec<u16> = t.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
                // «227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)»: usa-se sempre o anfitrião da ligação de
                // controlo (o IP anunciado pode ser interno, atrás de NAT).
                let n = nums.len();
                if n < 7 {
                    return Err("FTP: resposta PASV inválida".into());
                }
                nums[n - 2] * 256 + nums[n - 1]
            }
        };
        let addr = (self.host.as_str(), port).to_socket_addrs().map_err(|e| format!("FTP: {e}"))?.next().ok_or("FTP: endereço de dados")?;
        TcpStream::connect_timeout(&addr, Duration::from_secs(15)).map_err(|e| format!("FTP: ligação de dados: {e}"))
    }
}

/// Envia `bytes` como `name` para a pasta `dir`.
pub fn ftp_put(d: &Destination, pass: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
    let mut f = Ftp::connect(&d.host, d.port(), &d.user, pass)?;
    if !d.dir.trim().is_empty() {
        f.expect(&format!("CWD {}", d.dir.trim()), &[250, 200])?;
    }
    let mut data = f.data()?;
    f.expect(&format!("STOR {name}"), &[125, 150])?;
    data.write_all(bytes).map_err(|e| format!("FTP: envio: {e}"))?;
    drop(data);
    let (code, text) = f.reply()?;
    if code != 226 && code != 250 {
        return Err(format!("FTP: o envio não terminou bem: {text}"));
    }
    let _ = f.cmd("QUIT");
    Ok(())
}

/// Experimenta ligar, entrar e mudar para a pasta (sem enviar nada).
pub fn ftp_test(d: &Destination, pass: &str) -> Result<(), String> {
    let mut f = Ftp::connect(&d.host, d.port(), &d.user, pass)?;
    if !d.dir.trim().is_empty() {
        f.expect(&format!("CWD {}", d.dir.trim()), &[250, 200])?;
    }
    let _ = f.cmd("QUIT");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// SFTP (cliente do sistema)
// ---------------------------------------------------------------------------------------------

/// Argumentos do `sftp` em modo não interativo (o *batch* vem pela entrada padrão).
pub fn sftp_args(d: &Destination) -> Vec<String> {
    vec![
        "-b".into(), "-".into(),
        "-o".into(), "BatchMode=yes".into(),
        "-o".into(), "StrictHostKeyChecking=accept-new".into(),
        "-o".into(), "ConnectTimeout=15".into(),
        "-P".into(), d.port().to_string(),
        "--".into(),
        format!("{}@{}", d.user, d.host),
    ]
}

/// Comandos do *batch*: ir para a pasta e enviar. Os nomes vão entre aspas.
pub fn sftp_batch(d: &Destination, local: &Path, name: Option<&str>) -> String {
    let mut b = String::new();
    if !d.dir.trim().is_empty() {
        b.push_str(&format!("cd \"{}\"\n", d.dir.trim()));
    }
    match name {
        Some(n) => b.push_str(&format!("put \"{}\" \"{}\"\n", local.to_string_lossy().replace('\\', "/"), n.replace('"', ""))),
        None => b.push_str("pwd\n"),
    }
    b
}

fn sftp_run(d: &Destination, batch: &str) -> Result<(), String> {
    let mut cmd = std::process::Command::new("sftp");
    cmd.args(sftp_args(d)).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|_| "SFTP: o cliente «sftp» não foi encontrado (no Windows: Definições → Funcionalidades opcionais → Cliente OpenSSH)".to_string())?;
    child.stdin.take().ok_or("SFTP")?.write_all(batch.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("erro desconhecido");
    if err.contains("Permission denied") {
        return Err("SFTP: acesso recusado. O SFTP usa as chaves SSH do utilizador (ex.: ~/.ssh/id_ed25519); confirme que a chave pública está no servidor.".into());
    }
    Err(format!("SFTP: {line}"))
}

pub fn sftp_put(d: &Destination, local: &Path, name: &str) -> Result<(), String> {
    sftp_run(d, &sftp_batch(d, local, Some(name)))
}

pub fn sftp_test(d: &Destination) -> Result<(), String> {
    sftp_run(d, &sftp_batch(d, Path::new(""), None))
}

// ---------------------------------------------------------------------------------------------
// Cofre do sistema (palavras-passe de FTP)
// ---------------------------------------------------------------------------------------------

pub mod secret {
    #[cfg(windows)]
    pub fn set(key: &str, value: &str) -> Result<(), String> {
        use windows::core::{HSTRING, PWSTR};
        use windows::Win32::Security::Credentials::*;
        let target = HSTRING::from(key);
        let mut blob = value.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_ptr() as *mut _),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        unsafe { CredWriteW(&cred, 0) }.map_err(|e| format!("cofre do Windows: {}", e.message()))
    }
    #[cfg(windows)]
    pub fn get(key: &str) -> Option<String> {
        use windows::core::HSTRING;
        use windows::Win32::Security::Credentials::*;
        unsafe {
            let mut p: *mut CREDENTIALW = std::ptr::null_mut();
            CredReadW(&HSTRING::from(key), CRED_TYPE_GENERIC, None, &mut p).ok()?;
            let c = &*p;
            let v = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
            CredFree(p as *const _);
            String::from_utf8(v).ok()
        }
    }
    #[cfg(windows)]
    pub fn delete(key: &str) {
        use windows::core::HSTRING;
        use windows::Win32::Security::Credentials::*;
        let _ = unsafe { CredDeleteW(&HSTRING::from(key), CRED_TYPE_GENERIC, None) };
    }

    #[cfg(target_os = "macos")]
    pub fn set(key: &str, value: &str) -> Result<(), String> {
        let st = std::process::Command::new("security").args(["add-generic-password", "-U", "-s", "Recorte", "-a", key, "-w", value]).status().map_err(|e| e.to_string())?;
        if st.success() { Ok(()) } else { Err("Keychain: não foi possível guardar".into()) }
    }
    #[cfg(target_os = "macos")]
    pub fn get(key: &str) -> Option<String> {
        let o = std::process::Command::new("security").args(["find-generic-password", "-s", "Recorte", "-a", key, "-w"]).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim_end_matches('\n').to_string())
    }
    #[cfg(target_os = "macos")]
    pub fn delete(key: &str) {
        let _ = std::process::Command::new("security").args(["delete-generic-password", "-s", "Recorte", "-a", key]).status();
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn set(_key: &str, _value: &str) -> Result<(), String> {
        Err("cofre de palavras-passe indisponível neste sistema".into())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn get(_key: &str) -> Option<String> {
        None
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn delete(_key: &str) {}
}

// ---------------------------------------------------------------------------------------------
// Histórico de partilhas (OUT-08)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Data e hora (RFC 3339, hora local).
    pub when: String,
    /// O que foi partilhado (nome do documento/ficheiro).
    pub what: String,
    /// Como: export, ftp, sftp, email, open, gif, pdf…
    pub kind: String,
    /// Para onde: caminho, servidor/pasta ou programa.
    pub target: String,
    #[serde(default)]
    pub link: Option<String>,
}

const HISTORY: &str = "partilhas.jsonl";
const MAX_ENTRIES: usize = 2000;

pub fn record(dir: &Path, kind: &str, what: &str, target: &str, link: Option<String>) {
    let e = Entry { when: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false), what: what.into(), kind: kind.into(), target: target.into(), link };
    let path = dir.join(HISTORY);
    let _ = std::fs::create_dir_all(dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{}", serde_json::to_string(&e).unwrap_or_default());
    }
    // Manter o ficheiro limitado: reescrever só quando passa muito do máximo.
    if std::fs::metadata(&path).map(|m| m.len() > 800_000).unwrap_or(false) {
        let mut all = list(dir, usize::MAX);
        all.truncate(MAX_ENTRIES);
        all.reverse();
        let body: String = all.iter().map(|e| serde_json::to_string(e).unwrap_or_default() + "\n").collect();
        let _ = std::fs::write(&path, body);
    }
}

/// Entradas mais recentes primeiro.
pub fn list(dir: &Path, limit: usize) -> Vec<Entry> {
    let mut s = String::new();
    if std::fs::File::open(dir.join(HISTORY)).and_then(|mut f| f.read_to_string(&mut s)).is_err() {
        return Vec::new();
    }
    s.lines().rev().filter_map(|l| serde_json::from_str(l).ok()).take(limit).collect()
}

pub fn clear(dir: &Path) -> Result<(), String> {
    match std::fs::remove_file(dir.join(HISTORY)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Ficheiro temporário para o envio por SFTP (o cliente do sistema lê-o do disco).
pub fn temp_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let d = dir.join("envios").join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let p = d.join(name);
    std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn dest(port: u16) -> Destination {
        Destination { id: "t".into(), name: "Ensaio".into(), kind: Kind::Ftp, host: "127.0.0.1".into(), port, user: "ana".into(), dir: "capturas".into(), url_base: "https://exemplo.pt/c/".into() }
    }

    /// Servidor FTP mínimo de ensaio: guarda o que recebe por STOR.
    fn server(epsv: bool) -> (u16, Arc<Mutex<Vec<(String, String, Vec<u8>)>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let got = Arc::new(Mutex::new(Vec::new()));
        let g2 = got.clone();
        std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut send = |t: &str| w.write_all(format!("{t}\r\n").as_bytes()).unwrap();
            send("220-Bem-vindo\r\n220 Pronto");
            let (mut user, mut cwd, mut pasv): (String, String, Option<TcpListener>) = (String::new(), String::from("/"), None);
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let line = line.trim_end().to_string();
                let (c, arg) = line.split_once(' ').unwrap_or((&line, ""));
                match c {
                    "USER" => { user = arg.into(); send("331 Palavra-passe?") }
                    "PASS" => send(if arg == "segredo" { "230 Entrou" } else { "530 Errada" }),
                    "TYPE" => send("200 Binário"),
                    "CWD" => { cwd = arg.into(); send("250 OK") }
                    "EPSV" if epsv => {
                        let d = TcpListener::bind("127.0.0.1:0").unwrap();
                        send(&format!("229 Extended Passive Mode (|||{}|)", d.local_addr().unwrap().port()));
                        pasv = Some(d);
                    }
                    "EPSV" => send("500 Desconhecido"),
                    "PASV" => {
                        let d = TcpListener::bind("127.0.0.1:0").unwrap();
                        let p = d.local_addr().unwrap().port();
                        send(&format!("227 Entering Passive Mode (10,0,0,9,{},{})", p / 256, p % 256));
                        pasv = Some(d);
                    }
                    "STOR" => {
                        send("150 A receber");
                        let (mut ds, _) = pasv.take().unwrap().accept().unwrap();
                        let mut buf = Vec::new();
                        ds.read_to_end(&mut buf).unwrap();
                        g2.lock().unwrap().push((format!("{user}:{cwd}"), arg.to_string(), buf));
                        send("226 Recebido");
                    }
                    "QUIT" => { send("221 Adeus"); break }
                    _ => send("502 Não implementado"),
                }
            }
        });
        (port, got)
    }

    #[test]
    fn ftp_envia_com_epsv_e_pasv() {
        for epsv in [true, false] {
            let (port, got) = server(epsv);
            let data: Vec<u8> = (0..70_000u32).map(|i| (i % 251) as u8).collect();
            ftp_put(&dest(port), "segredo", "captura 1.png", &data).unwrap();
            let g = got.lock().unwrap();
            assert_eq!(g.len(), 1);
            assert_eq!(g[0].0, "ana:capturas");
            assert_eq!(g[0].1, "captura 1.png");
            assert_eq!(g[0].2, data, "bytes iguais (epsv={epsv})");
        }
        // Palavra-passe errada: erro legível, sem mostrar a palavra-passe.
        let (port, _) = server(true);
        let e = ftp_put(&dest(port), "outra", "x.png", b"x").unwrap_err();
        assert!(e.contains("PASS ****") && !e.contains("outra"), "{e}");
    }

    #[test]
    fn destinos_links_e_sftp() {
        let mut d = dest(0);
        assert_eq!(d.port(), 21);
        assert_eq!(d.link("captura 1.png").as_deref(), Some("https://exemplo.pt/c/captura%201.png"));
        d.kind = Kind::Sftp;
        assert_eq!(d.port(), 22);
        let a = sftp_args(&d);
        assert_eq!(a.last().unwrap(), "ana@127.0.0.1");
        assert!(a.contains(&"BatchMode=yes".to_string()) && a.contains(&"--".to_string()));
        assert_eq!(sftp_batch(&d, Path::new("C:\\t\\a.png"), Some("a\".png")), "cd \"capturas\"\nput \"C:/t/a.png\" \"a.png\"\n");
        // Campos que injetariam opções ou comandos são recusados.
        for bad in [Destination { host: "-oProxyCommand=x".into(), ..dest(0) }, Destination { user: "a b".into(), ..dest(0) }, Destination { dir: "x\r\nDELE y".into(), ..dest(0) }] {
            assert!(validate(&bad).is_err());
        }
        assert!(validate(&dest(0)).is_ok());
    }

    /// Cofre do sistema: guardar, ler e apagar (Windows; usa um nome aleatório e limpa no fim).
    #[cfg(windows)]
    #[test]
    fn cofre_ida_e_volta() {
        let key = format!("Recorte/ensaio/{}", uuid::Uuid::new_v4());
        secret::set(&key, "pá-ssé 123").unwrap();
        assert_eq!(secret::get(&key).as_deref(), Some("pá-ssé 123"));
        secret::delete(&key);
        assert_eq!(secret::get(&key), None);
    }

    #[test]
    fn historico() {
        let dir = std::env::temp_dir().join(format!("recorte-hist-{}", uuid::Uuid::new_v4()));
        record(&dir, "export", "a", "C:/x/a.png", None);
        record(&dir, "ftp", "b", "ftp://h/c", Some("https://h/c/b.png".into()));
        let l = list(&dir, 10);
        assert_eq!(l.iter().map(|e| e.what.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
        assert_eq!(l[0].link.as_deref(), Some("https://h/c/b.png"));
        assert_eq!(list(&dir, 1).len(), 1);
        clear(&dir).unwrap();
        assert!(list(&dir, 10).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
