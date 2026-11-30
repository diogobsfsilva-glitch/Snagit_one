//! Presets de captura (PRE-01/02) e definições da app, guardados em JSON na pasta de configuração.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Region,
    Window,
    Fullscreen,
    /// Todos os monitores numa só imagem.
    AllScreens,
    /// Região com rolagem automática (SCR-01).
    Scrolling,
    /// Gravação de vídeo da região (VID-01).
    Video,
    /// Modo passos: cada clique gera um passo (STP-01).
    Steps,
    /// Menu aberto e submenus, com transparência à volta (CAP-06).
    Menu,
    /// Várias áreas numa só captura (CAP-12).
    Multi,
    /// Panorâmica manual: o utilizador desloca o conteúdo (SCR-03).
    Panorama,
    /// Tudo-em-um: seleciona-se a área e só depois se escolhe imagem, vídeo ou rolagem.
    AllInOne,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    /// Segundos de atraso antes de congelar o ecrã (0 = imediato).
    #[serde(default)]
    pub delay_sec: u32,
    #[serde(default = "yes")]
    pub capture_cursor: bool,
    #[serde(default)]
    pub copy_to_clipboard: bool,
    #[serde(default = "yes")]
    pub open_in_studio: bool,
    /// Atalho global no formato do Tauri (ex.: "CommandOrControl+Shift+2"); `None` = sem atalho.
    #[serde(default)]
    pub hotkey: Option<String>,
    /// Efeitos aplicados ao documento criado (mesmo esquema que `page.effects`).
    #[serde(default)]
    pub effects: Vec<serde_json::Value>,
    /// Tamanho fixo da seleção, em píxeis (CAP-13), nos modos região e vídeo; `None` = livre.
    #[serde(default)]
    pub fixed_size: Option<[u32; 2]>,
    /// Captura periódica (CAP-05): repetir a cada `repeat_sec` segundos (0 = desligado), até
    /// `repeat_count` capturas, nos modos região, janela e ecrã.
    #[serde(default)]
    pub repeat_sec: u32,
    #[serde(default)]
    pub repeat_count: u32,
    /// Destino automático (P11): pasta onde gravar logo uma cópia (vazia = não grava), padrão do nome
    /// ({data}, {hora}, {app}) e formato das imagens ("png" ou "jpg"; os vídeos vão sempre em MP4).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub save_dir: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub save_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub save_format: String,
    /// Destino FTP/SFTP (id em `Settings::destinations`) para onde enviar logo a captura.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_to: Option<String>,
}

/// Nome do ficheiro do destino automático, sem extensão: `{data}` → 2026-11-28, `{hora}` → 14-05-09,
/// `{app}` → app de origem (ou «captura»). Padrão vazio: «Recorte {data} {hora}».
pub fn output_name(pattern: &str, app: &str, when: chrono::DateTime<chrono::Local>) -> String {
    let pattern = if pattern.trim().is_empty() { "Recorte {data} {hora}" } else { pattern.trim() };
    let app = if app.trim().is_empty() { "captura" } else { app.trim() };
    let s = pattern
        .replace("{data}", &when.format("%Y-%m-%d").to_string())
        .replace("{hora}", &when.format("%H-%M-%S").to_string())
        .replace("{app}", app);
    crate::share::safe_name(&s)
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CaptureMetadata {
    pub app: bool,
    pub window_title: bool,
    pub url: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub library_dir: PathBuf,
    /// Pedidos ao Claude (API da Anthropic) permitidos; desligado por omissão. A chave fica no cofre.
    #[serde(default)]
    pub ai_enabled: bool,
    /// Privacidade por omissão (NF-03): só o nome da app; título e URL desligados.
    pub capture_metadata: CaptureMetadata,
    pub tray_max_items: u32,
    #[serde(default = "yes")]
    pub show_capture_bar: bool,
    /// Reconhecer texto das capturas em segundo plano, para a pesquisa (OCR-03).
    #[serde(default = "yes")]
    pub auto_ocr: bool,
    /// Programas para «Abrir com» (OUT-03).
    #[serde(default)]
    pub programs: Vec<Program>,
    /// Fontes de áudio da última gravação de vídeo (VID-02).
    #[serde(default = "yes")]
    pub video_mic: bool,
    #[serde(default)]
    pub video_system: bool,
    /// Efeitos da última gravação (VID-05, VID-07).
    #[serde(default)]
    pub video_highlight: bool,
    #[serde(default = "yes")]
    pub video_clicks: bool,
    #[serde(default)]
    pub video_denoise: bool,
    /// Gravação multipista (VID-11).
    #[serde(default)]
    pub video_multitrack: bool,
    /// Idioma da interface (NF-06): "auto" (o do sistema), "pt-PT" ou "en-US".
    #[serde(default = "auto_lang")]
    pub lang: String,
    /// Destinos de envio (OUT-06); as palavras-passe ficam no cofre do sistema.
    #[serde(default)]
    pub destinations: Vec<crate::upload::Destination>,
}

fn auto_lang() -> String {
    "auto".into()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Program {
    pub name: String,
    pub path: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            library_dir: dirs::document_dir().unwrap_or_else(std::env::temp_dir).join("Recorte"),
            ai_enabled: false,
            capture_metadata: CaptureMetadata { app: true, window_title: false, url: false },
            tray_max_items: 25,
            show_capture_bar: true,
            auto_ocr: true,
            programs: Vec::new(),
            video_mic: true,
            video_system: false,
            video_highlight: false,
            video_clicks: true,
            video_denoise: false,
            video_multitrack: false,
            lang: auto_lang(),
            destinations: Vec::new(),
        }
    }
}

/// Nomes em inglês das predefinições de origem (por id). Os nomes gravados ficam sempre em pt-PT; só
/// se mostram traduzidos quando o utilizador não os mudou.
const DEFAULT_NAMES_EN: &[(&str, &str)] = &[
    ("tudo", "All-in-one"),
    ("regiao", "Region"),
    ("janela", "Window"),
    ("ecra", "Full screen"),
    ("rapida", "Region → clipboard"),
    ("rolagem", "Scrolling (long page)"),
    ("video", "Video (region)"),
    ("passos", "Steps (guide)"),
    ("menu", "Cascading menu (3 s)"),
    ("areas", "Multiple areas"),
    ("panoramica", "Manual panorama"),
    ("todos", "All screens"),
];

/// Nomes para mostrar na língua da interface: uma predefinição de origem com o nome intacto aparece
/// traduzida; os nomes escolhidos pelo utilizador ficam como estão.
pub fn localized(list: &[Preset], lang: &str) -> Vec<Preset> {
    let mut out = list.to_vec();
    if lang != "en-US" {
        return out;
    }
    let defaults = default_presets();
    for p in &mut out {
        let pt = defaults.iter().find(|d| d.id == p.id).map(|d| d.name.as_str());
        let en = DEFAULT_NAMES_EN.iter().find(|(id, _)| *id == p.id).map(|(_, n)| *n);
        if let (Some(pt), Some(en)) = (pt, en) {
            if p.name == pt {
                p.name = en.into();
            }
        }
    }
    out
}

/// O inverso de `localized`, antes de gravar: um nome de origem traduzido volta ao nome canónico
/// (assim mudar de língua continua a traduzi-lo).
pub fn delocalized(list: &[Preset], lang: &str) -> Vec<Preset> {
    let mut out = list.to_vec();
    if lang != "en-US" {
        return out;
    }
    let defaults = default_presets();
    for p in &mut out {
        let pt = defaults.iter().find(|d| d.id == p.id).map(|d| d.name.clone());
        let en = DEFAULT_NAMES_EN.iter().find(|(id, _)| *id == p.id).map(|(_, n)| *n);
        if let (Some(pt), Some(en)) = (pt, en) {
            if p.name == en {
                p.name = pt;
            }
        }
    }
    out
}

/// Modos acrescentados na v2: entram nas listas de predefinições gravadas antes deles.
const NEWER_MODES: [Mode; 5] = [Mode::Steps, Mode::Menu, Mode::Multi, Mode::Panorama, Mode::AllInOne];

pub fn default_presets() -> Vec<Preset> {
    let p = |id: &str, name: &str, mode, hotkey: Option<&str>, copy, open| Preset {
        id: id.into(),
        name: name.into(),
        mode,
        delay_sec: 0,
        fixed_size: None,
        repeat_sec: 0,
        repeat_count: 0,
        save_dir: String::new(),
        save_name: String::new(),
        save_format: String::new(),
        send_to: None,
        capture_cursor: true,
        copy_to_clipboard: copy,
        open_in_studio: open,
        hotkey: hotkey.map(String::from),
        effects: vec![],
    };
    vec![
        p("regiao", "Região", Mode::Region, Some("CommandOrControl+Shift+2"), false, true),
        p("janela", "Janela", Mode::Window, Some("CommandOrControl+Shift+1"), false, true),
        p("ecra", "Ecrã inteiro", Mode::Fullscreen, Some("CommandOrControl+Shift+9"), false, true),
        p("rapida", "Região → área de transferência", Mode::Region, Some("CommandOrControl+Shift+8"), true, false),
        p("rolagem", "Rolagem (página longa)", Mode::Scrolling, Some("CommandOrControl+Shift+7"), false, true),
        p("video", "Vídeo (região)", Mode::Video, Some("CommandOrControl+Shift+6"), false, true),
        p("passos", "Passos (guia)", Mode::Steps, None, false, true),
        Preset { delay_sec: 3, ..p("menu", "Menu em cascata (3 s)", Mode::Menu, None, false, true) },
        p("areas", "Várias áreas", Mode::Multi, None, false, true),
        p("panoramica", "Panorâmica manual", Mode::Panorama, None, false, true),
        p("todos", "Todos os ecrãs", Mode::AllScreens, None, false, true),
        // Atalho global do tudo-em-um (P13), como é hábito em cada sistema.
        p("tudo", "Tudo-em-um", Mode::AllInOne, Some(if cfg!(target_os = "macos") { "Control+Shift+C" } else { "PrintScreen" }), false, true),
    ]
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Store { dir }
    }

    fn read<T: for<'de> Deserialize<'de>>(&self, name: &str) -> Option<T> {
        let bytes = std::fs::read(self.dir.join(name)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn write<T: Serialize>(&self, name: &str, v: &T) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let tmp = self.dir.join(format!(".{name}.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, self.dir.join(name)).map_err(|e| e.to_string())
    }

    pub fn settings(&self) -> Settings {
        self.read("settings.json").unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> Result<(), String> {
        if s.library_dir.as_os_str().is_empty() {
            return Err("pasta da biblioteca vazia".into());
        }
        self.write("settings.json", s)
    }

    pub fn presets(&self) -> Vec<Preset> {
        let Some(mut list) = self.read::<Vec<Preset>>("presets.json").filter(|v| !v.is_empty()) else { return default_presets() };
        // Modos que chegaram depois de a lista ter sido gravada aparecem uma vez, no fim.
        for p in default_presets() {
            if NEWER_MODES.contains(&p.mode) && !list.iter().any(|q| q.mode == p.mode || q.id == p.id) {
                // Sem atalho se já houver outro preset com o mesmo (seria um atalho repetido).
                let taken = |k: &String| list.iter().any(|q| q.hotkey.as_ref().is_some_and(|h| h.eq_ignore_ascii_case(k)));
                let p = Preset { hotkey: p.hotkey.clone().filter(|k| !taken(k)), ..p };
                list.push(p);
            }
        }
        list
    }

    pub fn save_presets(&self, presets: &[Preset]) -> Result<(), String> {
        validate(presets)?;
        self.write("presets.json", &presets)
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }
}

pub fn validate(presets: &[Preset]) -> Result<(), String> {
    if presets.is_empty() {
        return Err("tem de existir pelo menos um preset".into());
    }
    let mut ids = std::collections::HashSet::new();
    let mut keys = std::collections::HashSet::new();
    for p in presets {
        if p.name.trim().is_empty() {
            return Err("preset sem nome".into());
        }
        if !ids.insert(p.id.clone()) {
            return Err(format!("id repetido: {}", p.id));
        }
        if p.delay_sec > 60 {
            return Err(format!("{}: atraso máximo de 60 s", p.name));
        }
        if let Some([w, h]) = p.fixed_size {
            if !(8..=10_000).contains(&w) || !(8..=10_000).contains(&h) {
                return Err(format!("{}: tamanho fixo entre 8 e 10 000 px", p.name));
            }
        }
        if !["", "png", "jpg"].contains(&p.save_format.as_str()) || p.save_name.chars().count() > 80 {
            return Err(format!("{}: destino automático em PNG ou JPG, nome até 80 caracteres", p.name));
        }
        if p.repeat_sec > 3600 || (p.repeat_sec > 0 && !(1..=100).contains(&p.repeat_count)) {
            return Err(format!("{}: repetição até 3600 s, com 1 a 100 capturas", p.name));
        }
        if let Some(k) = &p.hotkey {
            k.parse::<tauri_plugin_global_shortcut::Shortcut>()
                .map_err(|_| format!("{}: atalho inválido «{k}»", p.name))?;
            if !keys.insert(k.to_lowercase()) {
                return Err(format!("atalho repetido: {k}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_de_origem_traduzidos_so_se_intactos() {
        let mut list = default_presets();
        list[1].name = "A minha janela".into();
        let en = localized(&list, "en-US");
        assert_eq!(en[0].name, "Region");
        assert_eq!(en[1].name, "A minha janela", "nome do utilizador fica");
        assert_eq!(localized(&list, "pt-PT")[0].name, "Região");
        // Gravar em inglês guarda o nome canónico.
        assert_eq!(delocalized(&en, "en-US"), list);
        assert_eq!(DEFAULT_NAMES_EN.len(), default_presets().len(), "todas as predefinições têm nome em inglês");
    }

    #[test]
    fn defaults_are_valid_and_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        assert_eq!(store.presets(), default_presets());
        validate(&default_presets()).unwrap();
        let mut p = default_presets();
        p[0].delay_sec = 3;
        store.save_presets(&p).unwrap();
        assert_eq!(store.presets()[0].delay_sec, 3);
        let s = Settings::default();
        assert!(!s.capture_metadata.window_title && !s.capture_metadata.url);
        store.save_settings(&s).unwrap();
        assert_eq!(store.settings(), s);
    }

    #[test]
    fn tamanho_fixo_e_repeticao() {
        let mut p = default_presets();
        p[0].fixed_size = Some([1280, 720]);
        p[0].repeat_sec = 5;
        p[0].repeat_count = 10;
        validate(&p).unwrap();
        p[0].fixed_size = Some([4, 720]);
        assert!(validate(&p).unwrap_err().contains("tamanho fixo"));
        p[0].fixed_size = None;
        p[0].repeat_count = 0;
        assert!(validate(&p).unwrap_err().contains("repetição"));
        // Predefinições antigas (sem os campos novos) continuam a ler-se.
        let old: Preset = serde_json::from_str(r#"{"id":"a","name":"A","mode":"region"}"#).unwrap();
        assert_eq!((old.fixed_size, old.repeat_sec, old.repeat_count), (None, 0, 0));
    }

    #[test]
    fn validation_catches_errors() {
        let mut p = default_presets();
        p[1].hotkey = p[0].hotkey.clone();
        assert!(validate(&p).unwrap_err().contains("repetido"));
        let mut p = default_presets();
        p[0].hotkey = Some("Banana+Q".into());
        assert!(validate(&p).is_err());
        assert!(validate(&[]).is_err());
    }

    #[test]
    fn modes_serialize_in_lowercase() {
        assert_eq!(serde_json::to_string(&Mode::AllScreens).unwrap(), "\"allscreens\"");
        let p: Preset = serde_json::from_str(r#"{"id":"x","name":"X","mode":"allscreens"}"#).unwrap();
        assert!(p.capture_cursor && p.open_in_studio && p.hotkey.is_none());
    }

    #[test]
    fn nome_do_destino_automatico() {
        use chrono::TimeZone;
        let when = chrono::Local.with_ymd_and_hms(2026, 11, 28, 14, 5, 9).unwrap();
        assert_eq!(output_name("", "", when), "Recorte 2026-11-28 14-05-09");
        assert_eq!(output_name("{app} {data}", "Navegador", when), "Navegador 2026-11-28");
        assert_eq!(output_name("a/b:{app}", "", when), "a_b_captura", "sem caracteres proibidos nos nomes");
        assert!("PrintScreen".parse::<tauri_plugin_global_shortcut::Shortcut>().is_ok());
        assert!("Control+Shift+C".parse::<tauri_plugin_global_shortcut::Shortcut>().is_ok());
        let mut p = default_presets();
        p[0].save_format = "gif".into();
        assert!(validate(&p).is_err());
    }
}
