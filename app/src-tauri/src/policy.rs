//! Definições geridas pela organização (P7): um `policy.json` posto pelo administrador numa pasta do
//! sistema, só de leitura para o utilizador, lido no arranque. Cada campo é opcional; o que ficar
//! definido sobrepõe-se às definições do utilizador e é imposto no núcleo (não só na interface).
//! ponytail: só o ficheiro JSON; preferências geridas por MDM (macOS) ou GPO (registo do Windows)
//! acrescentam-se aqui, como outra fonte para o mesmo `Policy`, se uma organização as exigir.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::presets::Settings;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Policy {
    /// Sem gravação de vídeo (os presets de vídeo desaparecem; editar vídeos existentes continua).
    #[serde(default)]
    pub disable_video: bool,
    /// Sem envio para fora: e-mail e destinos FTP/SFTP. Guardar, copiar e «Abrir com» continuam.
    #[serde(default)]
    pub disable_sharing: bool,
    /// OCR automático fixado ligado ou desligado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_ocr: Option<bool>,
    /// Pasta da biblioteca fixada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_dir: Option<PathBuf>,
    /// Sem pedidos ao Claude (API da Anthropic): os botões desaparecem e o núcleo recusa-os.
    #[serde(default)]
    pub disable_ai: bool,
}

/// Onde o administrador põe o ficheiro.
pub fn path() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    #[cfg(target_os = "macos")]
    let base = PathBuf::from("/Library/Application Support");
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = PathBuf::from("/etc");
    base.join("Recorte").join("policy.json")
}

/// Lê a política. Sem ficheiro: nenhuma regra. Ficheiro inválido (JSON errado ou campo desconhecido,
/// p. ex. um erro de escrita): erro, para o registo; a app arranca sem regras em vez de não arrancar.
pub fn load(path: &Path) -> Result<Policy, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Policy::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

impl Policy {
    /// Sobrepõe às definições os valores fixados. Os destinos de envio ficam guardados (só deixam de
    /// funcionar), para voltarem se a organização retirar a regra.
    pub fn apply(&self, s: &mut Settings) {
        if let Some(v) = self.auto_ocr {
            s.auto_ocr = v;
        }
        if let Some(d) = &self.library_dir {
            s.library_dir = d.clone();
        }
    }

    pub fn video(&self) -> Result<(), String> {
        if self.disable_video { Err("A gravação de vídeo foi desligada pela sua organização.".into()) } else { Ok(()) }
    }

    pub fn ai(&self) -> Result<(), String> {
        if self.disable_ai { Err("O Claude foi desligado pela sua organização.".into()) } else { Ok(()) }
    }

    pub fn sharing(&self) -> Result<(), String> {
        if self.disable_sharing { Err("O envio foi desligado pela sua organização.".into()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ler_e_aplicar() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("policy.json");
        assert_eq!(load(&p).unwrap(), Policy::default(), "sem ficheiro, sem regras");

        std::fs::write(&p, br#"{ "disableVideo": true, "disableSharing": true, "autoOcr": false, "libraryDir": "/srv/capturas" }"#).unwrap();
        let pol = load(&p).unwrap();
        let mut s = Settings { auto_ocr: true, ..Default::default() };
        s.destinations.push(serde_json::from_value(serde_json::json!({ "id": "d1", "name": "Servidor", "kind": "sftp", "host": "exemplo.test", "user": "utilizador" })).unwrap());
        pol.apply(&mut s);
        assert_eq!((s.auto_ocr, s.library_dir.as_path(), s.destinations.len()), (false, Path::new("/srv/capturas"), 1));
        assert!(pol.video().is_err() && pol.sharing().is_err() && pol.ai().is_ok());
        std::fs::write(&p, br#"{ "disableAi": true }"#).unwrap();
        assert!(load(&p).unwrap().ai().is_err());

        std::fs::write(&p, br#"{ "autoOcr": true }"#).unwrap();
        let pol = load(&p).unwrap();
        let mut s = Settings { auto_ocr: false, ..Default::default() };
        let before = s.library_dir.clone();
        pol.apply(&mut s);
        assert_eq!((s.auto_ocr, s.library_dir), (true, before), "só o que está definido muda");
        assert!(pol.video().is_ok() && pol.sharing().is_ok());

        std::fs::write(&p, br#"{ "disableVidoe": true }"#).unwrap();
        assert!(load(&p).is_err(), "campo mal escrito não passa em silêncio");
        std::fs::write(&p, b"{ disableVideo: true").unwrap();
        assert!(load(&p).is_err());
    }
}
