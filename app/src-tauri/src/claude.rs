//! Claude pela API da Anthropic (opcional, desligado por omissão): texto dos passos do guia e título e
//! etiquetas de uma captura. Só há pedidos quando a pessoa carrega no botão; a organização pode desligar
//! tudo (`policy.json`: `disableAi`). A chave fica no cofre do sistema (`upload::secret`), nunca em ficheiros.
//! O Rust não tem SDK oficial: os pedidos vão em HTTP pelo `curl` do sistema (como o `sftp`), com a chave
//! na entrada do processo (configuração `-K -`), nunca na linha de comandos.

use std::io::Write as _;

use serde_json::{json, Value};

use crate::upload::secret;

pub const MODEL: &str = "claude-opus-5-5";
const URL: &str = "https://api.anthropic.com/v1/messages";
const KEY_NAME: &str = "anthropic-api-key";
/// Lado maior das imagens enviadas (o que a API usa sem reduzir).
const MAX_SIDE: u32 = 1568;
/// Passos por pedido; guias maiores vão em vários pedidos seguidos.
pub const STEPS_PER_REQUEST: usize = 20;

/// Chave guardada no cofre; em recurso, `ANTHROPIC_API_KEY` do ambiente.
pub fn key() -> Option<String> {
    secret::get(KEY_NAME)
        .or_else(|| std::env::var("ANTHROPIC_API_KEY").ok())
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

/// Guarda (ou apaga, com `None` ou vazio) a chave no cofre do sistema.
pub fn set_key(k: Option<&str>) -> Result<(), String> {
    match k.map(str::trim).filter(|k| !k.is_empty()) {
        Some(k) => secret::set(KEY_NAME, k),
        None => {
            secret::delete(KEY_NAME);
            Ok(())
        }
    }
}

/// Bloco de imagem: lado maior ≤ 1568 px, em JPEG (mais leve que PNG para capturas grandes).
pub fn image_block(bytes: &[u8]) -> Result<Value, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("imagem inválida: {e}"))?;
    let img = if img.width().max(img.height()) > MAX_SIDE { img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle) } else { img };
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 85).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
    Ok(json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": base64(&jpg) } }))
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            s.push(if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

/// Corpo do pedido: uma mensagem, resposta em JSON validado pelo `schema`, esforço baixo (tarefas curtas)
/// e o recurso do servidor para outro modelo se este recusar.
pub fn body(content: Vec<Value>, schema: Value, max_tokens: u32) -> Value {
    json!({
        "model": MODEL,
        "max_tokens": max_tokens,
        "fallbacks": "default",
        "output_config": { "effort": "low", "format": { "type": "json_schema", "schema": schema } },
        "messages": [{ "role": "user", "content": content }],
    })
}

/// Lê a resposta (estado HTTP e corpo): o JSON pedido, ou um erro legível em pt-PT.
pub fn parse(status: u16, resp: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(resp).map_err(|_| format!("resposta inesperada da API do Claude (HTTP {status})"))?;
    if status != 200 {
        let kind = v["error"]["type"].as_str().unwrap_or("");
        let msg = v["error"]["message"].as_str().unwrap_or("");
        return Err(match (status, kind) {
            (401, _) | (_, "authentication_error") => "A chave da API do Claude não é válida.".into(),
            (402, _) | (_, "billing_error") => "A conta da API do Claude não tem saldo.".into(),
            (403, _) | (_, "permission_error") => "A chave da API do Claude não tem permissão para este pedido.".into(),
            (429, _) | (_, "rate_limit_error") => "Demasiados pedidos ao Claude; tente daqui a pouco.".into(),
            (529, _) | (_, "overloaded_error") => "O Claude está ocupado; tente daqui a pouco.".into(),
            (s, _) if s >= 500 => "A API do Claude falhou; tente daqui a pouco.".into(),
            _ => format!("API do Claude: {msg}"),
        });
    }
    match v["stop_reason"].as_str() {
        Some("refusal") => return Err("O Claude recusou este pedido.".into()),
        Some("max_tokens") => return Err("A resposta do Claude ficou incompleta.".into()),
        _ => {}
    }
    let text: String = v["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    serde_json::from_str(&text).map_err(|_| "o Claude não devolveu o formato pedido".into())
}

/// Envia o pedido e devolve o JSON da resposta. Bloqueia (até 3 min): chamar fora da linha principal.
pub fn call(body: &Value) -> Result<Value, String> {
    let key = key().ok_or("Falta a chave da API do Claude (Definições → Geral → Claude).")?;
    let file = std::env::temp_dir().join(format!("recorte-claude-{}.json", uuid::Uuid::new_v4()));
    std::fs::write(&file, serde_json::to_vec(body).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let out = (|| {
        let mut cmd = std::process::Command::new("curl");
        cmd.args(["-sS", "--max-time", "180", "-K", "-", "--data-binary"])
            .arg(format!("@{}", file.display()))
            .args(["-w", "\n%{http_code}", URL])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|_| "o programa «curl» não foi encontrado".to_string())?;
        child.stdin.take().ok_or("curl")?.write_all(curl_config(&key).as_bytes()).map_err(|e| e.to_string())?;
        child.wait_with_output().map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_file(&file);
    let out = out?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Sem ligação à API do Claude: {}", err.trim().trim_start_matches("curl: ")));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (resp, code) = text.rsplit_once('\n').unwrap_or(("", &text));
    parse(code.trim().parse().unwrap_or(0), resp)
}

/// Configuração do `curl` (lida da entrada): cabeçalhos, com a chave entre aspas e escapada.
fn curl_config(key: &str) -> String {
    let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "header = \"x-api-key: {}\"\nheader = \"anthropic-version: 2026-10-21\"\nheader = \"anthropic-beta: server-side-fallback-2026-07-01\"\nheader = \"content-type: application/json\"\n",
        q(key)
    )
}

fn en(lang: &str) -> bool {
    lang.starts_with("en")
}

/// Pedido do texto dos passos: as imagens pela ordem e o texto automático de cada uma como pista.
pub fn steps_body(images: Vec<Value>, hints: &[String], lang: &str) -> Value {
    let n = images.len();
    let list: String = hints.iter().enumerate().map(|(i, h)| format!("\n{}. {}", i + 1, if h.is_empty() { "—" } else { h })).collect();
    let prompt = if en(lang) {
        format!("Each image is one step of a how-to guide, in order; the clicked spot is marked with the step number. For each step write one short instruction in English (up to 15 words, imperative) saying what to do in that step. Use the automatic text of each step as a hint about the clicked element. Return exactly {n} texts, in the same order.\nAutomatic texts:{list}")
    } else {
        format!("Cada imagem é um passo de um guia de instruções, pela ordem; o ponto clicado está marcado com o número do passo. Para cada passo, escreve uma instrução curta em português europeu (até 15 palavras, no imperativo) que diga o que fazer nesse passo. Usa o texto automático de cada passo como pista sobre o elemento clicado. Devolve exatamente {n} textos, pela mesma ordem.\nTextos automáticos:{list}")
    };
    let mut content = images;
    content.push(json!({ "type": "text", "text": prompt }));
    body(content, json!({ "type": "object", "properties": { "steps": { "type": "array", "items": { "type": "string" } } }, "required": ["steps"], "additionalProperties": false }), 8000)
}

/// Textos dos passos da resposta, exatamente `n` (os que faltarem ficam vazios: mantém-se o texto antigo).
pub fn steps_from(v: &Value, n: usize) -> Vec<String> {
    let mut out: Vec<String> = v["steps"].as_array().into_iter().flatten().map(|s| s.as_str().unwrap_or("").trim().chars().take(300).collect()).collect();
    out.resize(n, String::new());
    out
}

/// Pedido de título e etiquetas para uma captura.
pub fn describe_body(image: Value, app_hint: &str, lang: &str) -> Value {
    let prompt = if en(lang) {
        format!("Suggest a short title in English (up to 6 words, no file extension or date) for this screenshot and up to 5 tags (single lowercase words) that help find it in a library. App it came from: {app_hint}.")
    } else {
        format!("Sugere um título curto em português europeu (até 6 palavras, sem extensão nem data) para esta captura de ecrã e até 5 etiquetas (palavras simples, em minúsculas) que ajudem a encontrá-la numa biblioteca. Aplicação de origem: {app_hint}.")
    };
    body(
        vec![image, json!({ "type": "text", "text": prompt })],
        json!({ "type": "object", "properties": { "title": { "type": "string" }, "tags": { "type": "array", "items": { "type": "string" } } }, "required": ["title", "tags"], "additionalProperties": false }),
        4000,
    )
}

/// Título (até 80 caracteres, sem barras) e etiquetas (até 5, minúsculas, sem repetidas) da resposta.
pub fn describe_from(v: &Value) -> (String, Vec<String>) {
    let title: String = v["title"].as_str().unwrap_or("").replace(['/', '\\', ':'], " ").trim().chars().take(80).collect();
    let mut tags: Vec<String> = Vec::new();
    for t in v["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()) {
        let t: String = t.trim().to_lowercase().replace(',', " ").chars().take(30).collect();
        if !t.is_empty() && !tags.contains(&t) && tags.len() < 5 {
            tags.push(t);
        }
    }
    (title, tags)
}

/// Tipos de anotação que o Claude pode pedir (o editor desenha-os com o estilo atual).
pub const ANNOTATION_KINDS: [&str; 6] = ["arrow", "callout", "step", "highlight", "box", "blur"];
const MAX_LINES: usize = 300;

/// Pedido de anotação por frase: a imagem, a frase e as linhas do OCR numeradas, com a posição em % da
/// imagem. O Claude escolhe os alvos entre as linhas (posição exata); sem texto, uma caixa aproximada.
pub fn annotate_body(image: Value, lines: &[(String, [f64; 4])], instruction: &str, lang: &str) -> Value {
    let list: String = lines
        .iter()
        .take(MAX_LINES)
        .enumerate()
        .map(|(i, (t, r))| format!("\n{i}: «{}» em ({:.0}%, {:.0}%, {:.0}%×{:.0}%)", t.chars().take(80).collect::<String>(), r[0] * 100.0, r[1] * 100.0, r[2] * 100.0, r[3] * 100.0))
        .collect();
    let prompt = if en(lang) {
        format!("Annotate this screenshot as the user asks: «{instruction}».\nReturn the annotations to draw. kind: arrow (point at something), callout (a box with a short explanatory text pointing at something), step (numbered marker, in order), highlight (yellow marker over text), box (outline rectangle), blur (hide sensitive content). Prefer targets from the text lines below: set line to the line number and, to point at a single word, word to that word (otherwise empty). Only for things without text (icons, pictures) set line to -1 and box to the area as fractions 0-1 of the image (x, y, w, h). text: the callout text, short, in English (empty for the other kinds). At most 20 annotations.\nText lines (number: text, position as % x, y, w×h):{list}")
    } else {
        format!("Anota esta captura de ecrã como a pessoa pede: «{instruction}».\nDevolve as anotações a desenhar. kind: arrow (apontar para algo), callout (caixa com um texto curto de explicação a apontar para algo), step (marcador numerado, pela ordem), highlight (marcador amarelo sobre texto), box (retângulo de contorno), blur (ocultar conteúdo sensível). Prefere alvos entre as linhas de texto abaixo: line = número da linha e, para apontar uma só palavra, word = essa palavra (senão vazio). Só para coisas sem texto (ícones, imagens) usa line = -1 e box = a zona em frações 0–1 da imagem (x, y, w, h). text: o texto do balão, curto, em português europeu (vazio nos outros tipos). No máximo 20 anotações.\nLinhas de texto (número: texto, posição em % x, y, l×a):{list}")
    };
    let num = json!({ "type": "number" });
    let schema = json!({
        "type": "object",
        "properties": { "annotations": { "type": "array", "items": {
            "type": "object",
            "properties": {
                "kind": { "type": "string", "enum": ANNOTATION_KINDS },
                "line": { "type": "integer" },
                "word": { "type": "string" },
                "box": { "type": "object", "properties": { "x": num, "y": num, "w": num, "h": num }, "required": ["x", "y", "w", "h"], "additionalProperties": false },
                "text": { "type": "string" }
            },
            "required": ["kind", "line", "word", "box", "text"],
            "additionalProperties": false
        } } },
        "required": ["annotations"],
        "additionalProperties": false
    });
    body(vec![image, json!({ "type": "text", "text": prompt })], schema, 8000)
}

/// Uma anotação já com o alvo em píxeis da imagem.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Annotation {
    pub kind: String,
    pub rect: [f64; 4],
    pub text: String,
}

/// Alvos da resposta → retângulos em píxeis: a linha do OCR (ou a palavra dentro dela) ou a caixa aproximada.
pub fn annotations_from(v: &Value, lines: &[crate::ocr::Line], w: f64, h: f64) -> Vec<Annotation> {
    let norm = |s: &str| s.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let mut out = Vec::new();
    for a in v["annotations"].as_array().into_iter().flatten().take(20) {
        let kind = a["kind"].as_str().unwrap_or("");
        if !ANNOTATION_KINDS.contains(&kind) {
            continue;
        }
        let line = a["line"].as_i64().unwrap_or(-1);
        let rect = if line >= 0 && (line as usize) < lines.len().min(MAX_LINES) {
            let l = &lines[line as usize];
            let word = norm(a["word"].as_str().unwrap_or(""));
            l.words.iter().find(|x| !word.is_empty() && norm(&x.text) == word).or_else(|| l.words.iter().find(|x| !word.is_empty() && norm(&x.text).contains(&word))).map(|x| x.rect).unwrap_or(l.rect)
        } else {
            let b = &a["box"];
            let f = |k: &str| b[k].as_f64().unwrap_or(0.0).clamp(0.0, 1.0);
            let (x, y) = (f("x") * w, f("y") * h);
            [x, y, (f("w") * w).min(w - x).max(4.0), (f("h") * h).min(h - y).max(4.0)]
        };
        let text: String = a["text"].as_str().unwrap_or("").trim().chars().take(200).collect();
        if kind == "callout" && text.is_empty() {
            continue;
        }
        out.push(Annotation { kind: kind.to_string(), rect, text });
    }
    out
}

/// Pedido de tradução da captura: a imagem (contexto) e as linhas do OCR numeradas; o Claude devolve só as
/// linhas que mudam (números, nomes, marcas, URL, e-mails e códigos ficam).
pub fn translate_body(image: Value, lines: &[String], target: &str, lang: &str) -> Value {
    let list: String = lines.iter().take(MAX_LINES).enumerate().map(|(i, t)| format!("\n{i}: {}", t.chars().take(200).collect::<String>())).collect();
    let prompt = if en(lang) {
        format!("Translate the text of this screenshot into {target}. The recognized text lines are numbered below. Return only the lines whose text changes, with the line number and the translation. Keep numbers, proper names, brands, URLs, e-mail addresses and codes as they are; keep capitalization and punctuation; keep it short, as on an interface (the translation replaces the original in the same place).\nLines:{list}")
    } else {
        format!("Traduz o texto desta captura de ecrã para {target}. As linhas de texto reconhecidas estão numeradas abaixo. Devolve só as linhas cujo texto muda, com o número da linha e a tradução. Mantém números, nomes próprios, marcas, URL, e-mails e códigos como estão; respeita maiúsculas e pontuação; sê curto, como numa interface (a tradução substitui o original no mesmo sítio).\nLinhas:{list}")
    };
    let schema = json!({
        "type": "object",
        "properties": { "translations": { "type": "array", "items": {
            "type": "object",
            "properties": { "line": { "type": "integer" }, "text": { "type": "string" } },
            "required": ["line", "text"],
            "additionalProperties": false
        } } },
        "required": ["translations"],
        "additionalProperties": false
    });
    body(vec![image, json!({ "type": "text", "text": prompt })], schema, 16000)
}

/// Uma linha traduzida, com a posição da original em píxeis da imagem.
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Translated {
    pub rect: [f64; 4],
    pub text: String,
}

/// Traduções da resposta: só linhas existentes, com texto novo e diferente do original, sem repetidas.
pub fn translations_from(v: &Value, lines: &[crate::ocr::Line]) -> Vec<Translated> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for t in v["translations"].as_array().into_iter().flatten() {
        let Some(i) = t["line"].as_i64().filter(|&i| i >= 0 && (i as usize) < lines.len().min(MAX_LINES)).map(|i| i as usize) else { continue };
        let text: String = t["text"].as_str().unwrap_or("").trim().chars().take(300).collect();
        if text.is_empty() || text == lines[i].text.trim() || !seen.insert(i) {
            continue;
        }
        out.push(Translated { rect: lines[i].rect, text });
    }
    out
}

/// Pedido mínimo para «Testar ligação».
pub fn test_body() -> Value {
    body(vec![json!({ "type": "text", "text": "Responde com ok = true." })], json!({ "type": "object", "properties": { "ok": { "type": "boolean" } }, "required": ["ok"], "additionalProperties": false }), 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corpo_e_resposta() {
        let png = {
            let img = image::RgbaImage::from_pixel(3200, 100, image::Rgba([10, 20, 30, 255]));
            crate::document::encode_png(&crate::document::Rgba { width: 3200, height: 100, data: img.as_raw() }).unwrap()
        };
        let im = image_block(&png).unwrap();
        assert_eq!(im["source"]["media_type"], "image/jpeg");
        let jpg = {
            let s = im["source"]["data"].as_str().unwrap();
            crate::snagx::base64(s).unwrap()
        };
        let back = image::load_from_memory(&jpg).unwrap();
        assert_eq!((back.width(), back.height()), (1568, 49), "lado maior reduzido a 1568");

        let b = steps_body(vec![im.clone(), im], &["Clicar em «Guardar».".into(), String::new()], "pt-PT");
        assert_eq!(b["model"], MODEL);
        assert_eq!(b["output_config"]["effort"], "low");
        assert_eq!(b["messages"][0]["content"].as_array().unwrap().len(), 3);
        let txt = b["messages"][0]["content"][2]["text"].as_str().unwrap();
        assert!(txt.contains("exatamente 2") && txt.contains("1. Clicar em «Guardar».") && txt.contains("2. —"));
        assert!(b.get("thinking").is_none() && b.get("temperature").is_none(), "o Opus 5.5 recusa estes campos");

        let ok = r#"{"content":[{"type":"text","text":"{\"steps\":[\"Abra o menu Ficheiro.\"]}"}],"stop_reason":"end_turn"}"#;
        assert_eq!(steps_from(&parse(200, ok).unwrap(), 2), vec!["Abra o menu Ficheiro.".to_string(), String::new()]);
        assert!(parse(200, r#"{"content":[],"stop_reason":"refusal"}"#).unwrap_err().contains("recusou"));
        assert!(parse(401, r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#).unwrap_err().contains("chave"));
        assert!(parse(529, r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#).unwrap_err().contains("ocupado"));
        assert!(parse(200, "<html>").is_err());

        let (t, tags) = describe_from(&json!({ "title": " Relatório / vendas: março ", "tags": ["Vendas", "vendas", "relatório", "a,b", "", "x", "y", "z"] }));
        assert_eq!(t, "Relatório   vendas  março");
        assert_eq!(tags, vec!["vendas", "relatório", "a b", "x", "y"]);
        let lines = vec![crate::ocr::Line {
            text: "Guardar ficheiro".into(),
            rect: [10.0, 20.0, 200.0, 30.0],
            words: vec![crate::ocr::Word { text: "Guardar".into(), rect: [10.0, 20.0, 90.0, 30.0] }, crate::ocr::Word { text: "ficheiro,".into(), rect: [110.0, 20.0, 100.0, 30.0] }],
        }];
        let ab = annotate_body(json!({}), &[("Guardar ficheiro".into(), [0.01, 0.02, 0.2, 0.03])], "assinala o Guardar", "pt-PT");
        let t = ab["messages"][0]["content"][1]["text"].as_str().unwrap();
        assert!(t.contains("«assinala o Guardar»") && t.contains("0: «Guardar ficheiro» em (1%, 2%, 20%×3%)"));
        assert_eq!(ab["output_config"]["format"]["schema"]["properties"]["annotations"]["items"]["properties"]["kind"]["enum"][5], "blur");
        let box0 = json!({ "x": 0, "y": 0, "w": 0, "h": 0 });
        let v = json!({ "annotations": [
            { "kind": "arrow", "line": 0, "word": "Ficheiro", "box": box0, "text": "" },
            { "kind": "highlight", "line": 0, "word": "", "box": box0, "text": "" },
            { "kind": "callout", "line": -1, "word": "", "box": { "x": 0.5, "y": 0.9, "w": 0.8, "h": 0.5 }, "text": " Ícone de definições " },
            { "kind": "callout", "line": 0, "word": "", "box": box0, "text": "" },
            { "kind": "script", "line": 0, "word": "", "box": box0, "text": "" },
            { "kind": "step", "line": 7, "word": "", "box": { "x": 0.1, "y": 0.1, "w": 0.1, "h": 0.1 }, "text": "" }
        ] });
        let r = annotations_from(&v, &lines, 1000.0, 500.0);
        assert_eq!(r.len(), 4, "balão sem texto e tipo desconhecido saem");
        assert_eq!(r[0].rect, [110.0, 20.0, 100.0, 30.0], "a palavra, sem pontuação nem maiúsculas");
        assert_eq!(r[1].rect, [10.0, 20.0, 200.0, 30.0], "a linha inteira");
        assert_eq!((r[2].rect, r[2].text.as_str()), ([500.0, 450.0, 500.0, 50.0], "Ícone de definições"), "caixa aproximada, dentro da imagem");
        assert_eq!(r[3].rect, [100.0, 50.0, 100.0, 50.0], "linha inexistente: usa a caixa");
        let tb = translate_body(json!({}), &["Guardar".into(), "NIF 123456789".into()], "English", "pt-PT");
        let tt = tb["messages"][0]["content"][1]["text"].as_str().unwrap();
        assert!(tt.contains("para English") && tt.contains("\n0: Guardar\n1: NIF 123456789"));
        let lines2 = vec![
            crate::ocr::Line { text: "Guardar".into(), rect: [1.0, 2.0, 3.0, 4.0], words: vec![] },
            crate::ocr::Line { text: "Total".into(), rect: [5.0, 6.0, 7.0, 8.0], words: vec![] },
        ];
        let tv = json!({ "translations": [{ "line": 0, "text": " Save " }, { "line": 1, "text": "Total" }, { "line": 0, "text": "Store" }, { "line": 9, "text": "x" }, { "line": -1, "text": "y" }] });
        assert_eq!(translations_from(&tv, &lines2), vec![Translated { rect: [1.0, 2.0, 3.0, 4.0], text: "Save".into() }], "iguais, repetidas e fora da lista saem");
        assert_eq!(curl_config("sk\"x\\"), "header = \"x-api-key: sk\\\"x\\\\\"\nheader = \"anthropic-version: 2026-10-21\"\nheader = \"anthropic-beta: server-side-fallback-2026-07-01\"\nheader = \"content-type: application/json\"\n");
    }
}
