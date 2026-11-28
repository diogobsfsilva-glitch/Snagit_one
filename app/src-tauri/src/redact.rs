//! Deteção de dados pessoais no texto reconhecido (RED-01), adaptada a Portugal/UE.
//!
//! Trabalha sobre as palavras do OCR (com posição): junta janelas de 1 a 7 palavras seguidas da mesma
//! linha, para apanhar números escritos em grupos («912 345 678», «PT50 0002 …»), e testa cada
//! categoria por ordem de especificidade. Os números com dígito de controlo (NIF, NISS, IBAN, cartões)
//! só contam se o controlo bater certo, o que evita falsos positivos em números quaisquer.

use crate::ocr::{union, Line, Rect};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Detection {
    pub category: &'static str,
    pub text: String,
    pub rect: Rect,
}


fn digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// NIF português: 9 dígitos, primeiro dígito válido e controlo módulo 11.
pub fn is_nif(s: &str) -> bool {
    let d = s.as_bytes();
    if d.len() != 9 || !d.iter().all(u8::is_ascii_digit) || !b"1235689".contains(&d[0]) {
        return false;
    }
    let sum: u32 = (0..8).map(|i| (d[i] - b'0') as u32 * (9 - i as u32)).sum();
    let check = match 11 - sum % 11 { 10 | 11 => 0, c => c };
    check == (d[8] - b'0') as u32
}

/// NISS: 11 dígitos começados por 1 ou 2, controlo pelos pesos primos.
pub fn is_niss(s: &str) -> bool {
    let d = s.as_bytes();
    if d.len() != 11 || !d.iter().all(u8::is_ascii_digit) || !(d[0] == b'1' || d[0] == b'2') {
        return false;
    }
    const W: [u32; 10] = [29, 23, 19, 17, 13, 11, 7, 5, 3, 2];
    let sum: u32 = (0..10).map(|i| (d[i] - b'0') as u32 * W[i]).sum();
    9 - sum % 10 == (d[10] - b'0') as u32
}

/// IBAN (qualquer país): 15–34 caracteres alfanuméricos e controlo módulo 97 = 1.
pub fn is_iban(s: &str) -> bool {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_uppercase();
    let b = s.as_bytes();
    if !(15..=34).contains(&b.len()) || !b[..2].iter().all(u8::is_ascii_uppercase) || !b[2..4].iter().all(u8::is_ascii_digit) || !b.iter().all(u8::is_ascii_alphanumeric) {
        return false;
    }
    let mut rem: u32 = 0;
    for c in s[4..].chars().chain(s[..4].chars()) {
        let v = if c.is_ascii_digit() { c as u32 - '0' as u32 } else { c as u32 - 'A' as u32 + 10 };
        rem = if v >= 10 { (rem * 100 + v) % 97 } else { (rem * 10 + v) % 97 };
    }
    rem == 1
}

/// Cartão de pagamento: 13–19 dígitos e algoritmo de Luhn.
pub fn is_card(s: &str) -> bool {
    let d = s.as_bytes();
    if !(13..=19).contains(&d.len()) || !d.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let sum: u32 = d.iter().rev().enumerate().map(|(i, &c)| {
        let v = (c - b'0') as u32;
        if i % 2 == 1 { if v * 2 > 9 { v * 2 - 9 } else { v * 2 } } else { v }
    }).sum();
    sum % 10 == 0
}

/// Telefone: português (9 dígitos começados por 2 ou 9, com ou sem +351/00351) ou internacional (+ e 8–15 dígitos).
pub fn is_phone(raw: &str) -> bool {
    let t = raw.trim();
    if t.chars().any(|c| !(c.is_ascii_digit() || " +-().".contains(c))) {
        return false;
    }
    let d = digits(t);
    let national = d.strip_prefix("00351").or_else(|| d.strip_prefix("351").filter(|_| t.starts_with('+'))).unwrap_or(&d);
    (national.len() == 9 && (national.starts_with('9') || national.starts_with('2')))
        || (t.starts_with('+') && (8..=15).contains(&d.len()))
}

/// E-mail. O OCR perde muitas vezes o ponto do domínio («ana@exemplopt») ou troca-o por vírgula: na
/// ocultação vale mais esconder a mais do que deixar um endereço à vista, por isso o ponto não é exigido
/// (basta texto dos dois lados do @, com pelo menos duas letras no domínio).
pub fn is_email(s: &str) -> bool {
    let s = s.trim_matches(|c: char| "<>()[],;:\"'".contains(c));
    let Some((user, domain)) = s.split_once('@') else { return false };
    !user.is_empty() && !domain.starts_with(['.', ',']) && !domain.ends_with(['.', ','])
        && domain.chars().filter(|c| c.is_alphabetic()).count() >= 2
        && user.chars().all(|c| c.is_alphanumeric() || "._%+-".contains(c))
        && domain.chars().all(|c| c.is_alphanumeric() || ".-,".contains(c))
}

pub fn is_ip(s: &str) -> bool {
    let s = s.trim_matches(|c: char| ",;()[]".contains(c));
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.parse::<u8>().is_ok()) {
        return true;
    }
    // IPv6: pelo menos dois «:» e só hexadecimais.
    s.matches(':').count() >= 2 && s.len() >= 6 && s.chars().all(|c| c.is_ascii_hexdigit() || c == ':') && s.chars().any(|c| c.is_ascii_hexdigit())
}

pub fn is_url(s: &str) -> bool {
    let l = s.to_lowercase();
    l.starts_with("http://") || l.starts_with("https://") || (l.starts_with("www.") && l.len() > 6)
}

const MONTHS: &[&str] = &[
    "janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro",
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
    "jan", "fev", "feb", "mar", "abr", "apr", "mai", "jun", "jul", "ago", "aug", "set", "sep", "out", "oct", "nov", "dez", "dec",
];

/// Datas: dd/mm/aaaa (também - e .), aaaa-mm-dd, e «12 de março de 2026» / «12 March 2026».
pub fn is_date(s: &str) -> bool {
    let t = s.trim_matches(|c: char| ",;()".contains(c)).to_lowercase();
    let nums: Vec<&str> = t.split(['/', '-', '.']).collect();
    if nums.len() == 3 && nums.iter().all(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
        let v: Vec<u32> = nums.iter().map(|n| n.parse().unwrap_or(0)).collect();
        let (d, m, y) = if nums[0].len() == 4 { (v[2], v[1], v[0]) } else { (v[0], v[1], v[2]) };
        let y_ok = (nums[0].len() == 4 || nums[2].len() == 4 || nums[2].len() == 2) && (y >= 1900 || nums[2].len() == 2);
        return (1..=31).contains(&d) && (1..=12).contains(&m) && y_ok;
    }
    // Por extenso: dia + (de) + mês + (de) + ano.
    let w: Vec<&str> = t.split_whitespace().filter(|w| *w != "de" && *w != "of").collect();
    w.len() == 3 && w[0].parse::<u32>().map(|d| (1..=31).contains(&d)).unwrap_or(false)
        && MONTHS.contains(&w[1].trim_end_matches('.')) && w[2].len() == 4 && w[2].parse::<u32>().is_ok()
}

/// Categoria de um texto (já sem os espaços entre grupos, para números).
fn classify(spaced: &str) -> Option<&'static str> {
    let compact: String = spaced.chars().filter(|c| !c.is_whitespace()).collect();
    let plain_digits = compact.chars().all(|c| c.is_ascii_digit() || "-.".contains(c));
    let d = digits(&compact);
    if is_iban(&compact) {
        return Some("iban");
    }
    if plain_digits && is_card(&d) {
        return Some("card");
    }
    if is_email(&compact) {
        return Some("email");
    }
    if is_url(&compact) {
        return Some("url");
    }
    if is_date(spaced) {
        return Some("date");
    }
    if is_ip(&compact) {
        return Some("ip");
    }
    if plain_digits && is_nif(&d) {
        return Some("nif");
    }
    if plain_digits && is_niss(&d) {
        return Some("niss");
    }
    if is_phone(spaced) {
        return Some("phone");
    }
    None
}

/// Primeiras palavras de uma morada portuguesa (sem acentos nem ponto final, em minúsculas).
const STREETS: &[&str] = &[
    "rua", "r", "avenida", "av", "travessa", "tv", "trav", "largo", "lg", "praca", "pc", "praceta", "estrada", "estr", "alameda",
    "calcada", "beco", "bairro", "urbanizacao", "urb", "quinta", "lugar", "rotunda", "caminho", "azinhaga", "vila",
];

fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Código postal português: «1000-001» (aceita o travessão «–»).
fn is_postal(t: &str) -> bool {
    let t = t.trim_matches(|c: char| c == ',' || c == '.');
    let mut parts = t.split(|c| c == '-' || c == '–');
    matches!((parts.next(), parts.next(), parts.next()), (Some(a), Some(b), None)
        if a.len() == 4 && b.len() == 3 && a.chars().chain(b.chars()).all(|c| c.is_ascii_digit()))
}

/// Morada numa linha (RED-01, `docs/11` P4): o código postal e o que vem a seguir (a localidade), ou uma
/// linha que começa por «Rua», «Av.», «Travessa»… e tem um número de porta ou uma vírgula.
fn address(line: &Line) -> Option<Detection> {
    let w = &line.words;
    let first = w.first()?;
    let key = fold(&first.text);
    let abbreviated = first.text.ends_with('.');
    let street = w.len() >= 2
        && STREETS.contains(&key.as_str())
        && (key.len() > 2 || abbreviated)
        && (line.text.chars().any(|c| c.is_ascii_digit()) || line.text.contains(','));
    if street {
        return Some(Detection { category: "address", text: line.text.clone(), rect: line.rect });
    }
    let i = w.iter().position(|x| is_postal(&x.text))?;
    let rect = union(w[i..].iter().map(|x| x.rect))?;
    Some(Detection { category: "address", text: w[i..].iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join(" "), rect })
}

/// Deteções numa lista de linhas do OCR.
pub fn detect(lines: &[Line]) -> Vec<Detection> {
    let mut out = Vec::new();
    for line in lines {
        if let Some(a) = address(line) {
            out.push(a);
        }
        let w = &line.words;
        let mut i = 0;
        while i < w.len() {
            // A janela mais longa primeiro (até 7 palavras), para «PT50 0002 0123 …» ganhar a «0002».
            let mut found = None;
            for n in (1..=7.min(w.len() - i)).rev() {
                let spaced = w[i..i + n].iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join(" ");
                // Janelas de várias palavras só fazem sentido para números, IBAN e datas por extenso.
                if n > 1 && !(spaced.chars().filter(|c| c.is_ascii_digit()).count() >= 6 || spaced.to_lowercase().split_whitespace().any(|t| MONTHS.contains(&t.trim_end_matches('.')))) {
                    continue;
                }
                if let Some(cat) = classify(&spaced) {
                    found = Some((n, cat, spaced));
                    break;
                }
            }
            match found {
                Some((n, cat, text)) => {
                    let rect = union(w[i..i + n].iter().map(|x| x.rect)).unwrap_or(line.rect);
                    out.push(Detection { category: cat, text, rect });
                    i += n;
                }
                None => i += 1,
            }
        }
    }
    out
}

/// Tabela (OCR-02): agrupa as palavras em linhas (pela posição vertical) e em colunas (pelos inícios
/// das células alinhados entre linhas). Devolve as linhas da tabela, ou `None` se não houver pelo
/// menos 2 linhas com 2 colunas.
pub fn table(lines: &[Line]) -> Option<Vec<Vec<String>>> {
    let mut words: Vec<&crate::ocr::Word> = lines.iter().flat_map(|l| &l.words).collect();
    if words.len() < 4 {
        return None;
    }
    let mut hs: Vec<f64> = words.iter().map(|w| w.rect[3]).collect();
    hs.sort_by(|a, b| a.total_cmp(b));
    let mh = hs[hs.len() / 2].max(1.0);
    // Linhas: por centro vertical.
    words.sort_by(|a, b| (a.rect[1] + a.rect[3] / 2.0).total_cmp(&(b.rect[1] + b.rect[3] / 2.0)));
    let mut rows: Vec<Vec<&crate::ocr::Word>> = Vec::new();
    for w in words {
        let cy = w.rect[1] + w.rect[3] / 2.0;
        match rows.last_mut() {
            Some(r) if (cy - (r[0].rect[1] + r[0].rect[3] / 2.0)).abs() < mh * 0.6 => r.push(w),
            _ => rows.push(vec![w]),
        }
    }
    // Células: palavras da mesma linha separadas por um intervalo grande.
    let cells: Vec<Vec<(f64, String)>> = rows
        .iter_mut()
        .map(|r| {
            r.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
            let mut out: Vec<(f64, f64, String)> = Vec::new();
            for w in r.iter() {
                match out.last_mut() {
                    Some(c) if w.rect[0] - c.1 < mh * 1.2 => {
                        c.2.push(' ');
                        c.2.push_str(&w.text);
                        c.1 = w.rect[0] + w.rect[2];
                    }
                    _ => out.push((w.rect[0], w.rect[0] + w.rect[2], w.text.clone())),
                }
            }
            out.into_iter().map(|(x, _, t)| (x, t)).collect()
        })
        .collect();
    // A tabela é o maior bloco de linhas seguidas com pelo menos 2 células (o texto livre à volta,
    // como um cabeçalho de fatura, fica de fora).
    let (mut best, mut cur) = ((0usize, 0usize), (0usize, 0usize));
    for (i, row) in cells.iter().enumerate() {
        if row.len() >= 2 {
            if cur.1 == 0 || cur.0 + cur.1 != i { cur = (i, 0); }
            cur.1 += 1;
            if cur.1 > best.1 { best = cur; }
        } else {
            cur = (0, 0);
        }
    }
    if best.1 < 2 {
        return None;
    }
    let cells: Vec<Vec<(f64, String)>> = cells.into_iter().skip(best.0).take(best.1).collect();
    // Colunas: inícios de célula agrupados.
    let mut starts: Vec<f64> = cells.iter().flatten().map(|c| c.0).collect();
    starts.sort_by(|a, b| a.total_cmp(b));
    let mut cols: Vec<f64> = Vec::new();
    for s in starts {
        if cols.last().map(|c| s - c > mh * 1.5).unwrap_or(true) {
            cols.push(s);
        }
    }
    if cols.len() < 2 {
        return None;
    }
    let table: Vec<Vec<String>> = cells
        .into_iter()
        .map(|row| {
            let mut r = vec![String::new(); cols.len()];
            for (x, t) in row {
                let k = cols.iter().rposition(|c| *c <= x + mh * 0.75).unwrap_or(0);
                if !r[k].is_empty() {
                    r[k].push(' ');
                }
                r[k].push_str(&t);
            }
            r
        })
        .collect();
    (table.iter().filter(|r| r.iter().filter(|c| !c.is_empty()).count() >= 2).count() >= 2).then_some(table)
}

/// CSV (RFC 4180) com o separador dado (',' ou '\t').
pub fn to_csv(rows: &[Vec<String>], sep: char) -> String {
    rows.iter()
        .map(|r| {
            r.iter()
                .map(|c| if c.contains(sep) || c.contains('"') || c.contains('\n') { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() })
                .collect::<Vec<_>>()
                .join(&sep.to_string())
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::Word;

    /// Linha sintética: palavras com 10 px por carácter e 6 px de espaço.
    fn line(y: f64, x0: f64, text: &str) -> Line {
        let mut x = x0;
        let words: Vec<Word> = text.split(' ').map(|t| {
            let w = Word { text: t.to_string(), rect: [x, y, t.chars().count() as f64 * 10.0, 16.0] };
            x += t.chars().count() as f64 * 10.0 + 6.0;
            w
        }).collect();
        Line { text: text.into(), rect: union(words.iter().map(|w| w.rect)).unwrap(), words }
    }

    /// Ensaio com o OCR real: `RECORTE_OCR_PNG=<imagem> cargo test -- --ignored --nocapture deteta_real`.
    #[test]
    #[ignore]
    fn deteta_real() {
        let img = image::open(std::env::var("RECORTE_OCR_PNG").unwrap()).unwrap().to_rgba8();
        let lines = crate::ocr::layout(img.width(), img.height(), img.as_raw()).unwrap();
        for l in lines.iter().filter(|l| l.text.contains("IBAN")) {
            println!("palavras: {:?}", l.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>());
        }
        for d in detect(&lines) {
            println!("{:6} {:?} {}", d.category, d.rect.map(|v| v.round()), d.text);
        }
        println!("tabela: {:?}", table(&lines).map(|t| to_csv(&t, ',')));
        println!("rostos: {:?}", crate::ocr::faces(img.width(), img.height(), img.as_raw()));
    }

    #[test]
    fn validacoes() {
        assert!(is_nif("123456789"));
        assert!(!is_nif("123456788"));
        assert!(is_iban("PT50 0002 0123 1234 5678 9015 4"));
        assert!(!is_iban("PT50 0002 0123 1234 5678 9015 5"));
        assert!(is_iban("DE89370400440532013000"));
        assert!(is_card("4111111111111111"));
        assert!(!is_card("4111111111111112"));
        assert!(is_niss("12345678901") == (9 - (1*29+2*23+3*19+4*17+5*13+6*11+7*7+8*5+9*3+0*2) % 10 == 1));
        assert!(is_phone("+351 912 345 678") && is_phone("912345678") && is_phone("21 123 4567") && !is_phone("12345"));
        assert!(is_email("ana.silva@exemplo.pt") && !is_email("ana@") && !is_email("@x.pt"));
        // Leituras do OCR sem o ponto (ou com vírgula) continuam a ser e-mails.
        assert!(is_email("fatura@exemplopt") && is_email("ana@exemplo,pt") && !is_email("a@1") && !is_email("@utilizador"));
        assert!(is_ip("192.168.1.20") && !is_ip("192.168.1.300") && is_ip("fe80::1ff:fe23:4567:890a"));
        assert!(is_url("https://exemplo.pt/a") && is_url("www.exemplo.pt") && !is_url("exemplo"));
        assert!(is_date("27/11/2026") && is_date("2026-11-27") && is_date("12 de março de 2026") && is_date("12 March 2026"));
        assert!(!is_date("31/13/2026") && !is_date("versão 1.2.3"));
    }

    #[test]
    fn deteta_numa_fatura() {
        let lines = vec![
            line(0.0, 0.0, "Cliente: Ana Silva ana.silva@exemplo.pt"),
            line(30.0, 0.0, "NIF 123 456 789 · Telefone +351 912 345 678"),
            line(60.0, 0.0, "IBAN PT50 0002 0123 1234 5678 9015 4"),
            line(90.0, 0.0, "Data 27/11/2026 · Total 1.250,00 € · ref 2026-0042"),
            line(120.0, 0.0, "Servidor 192.168.1.20 https://exemplo.pt/conta"),
        ];
        let d = detect(&lines);
        let cats: Vec<&str> = d.iter().map(|x| x.category).collect();
        assert_eq!(cats, vec!["email", "nif", "phone", "iban", "date", "ip", "url"], "{d:#?}");
        // O retângulo do IBAN cobre as 7 palavras.
        let iban = d.iter().find(|x| x.category == "iban").unwrap();
        assert!(iban.rect[2] > 250.0, "{:?}", iban.rect);
        // Valores e referências não são confundidos com dados pessoais.
        assert!(!d.iter().any(|x| x.text.contains("1.250")));
    }

    #[test]
    fn deteta_moradas() {
        let lines = vec![
            line(0.0, 0.0, "Rua das Flores, 12 3.º Esq."),
            line(30.0, 0.0, "1000-001 Lisboa"),
            line(60.0, 0.0, "Av. da Liberdade 245"),
            line(90.0, 0.0, "Entregar em 4050–123 Porto"),
            // Não são moradas: «Rua» sem número nem vírgula, referência com 4 algarismos, abreviatura sem ponto.
            line(120.0, 0.0, "Rua principal"),
            line(150.0, 0.0, "ref 2026-0042"),
            line(180.0, 0.0, "R 2 contas"),
        ];
        let a: Vec<String> = detect(&lines).into_iter().filter(|d| d.category == "address").map(|d| d.text).collect();
        assert_eq!(a, vec!["Rua das Flores, 12 3.º Esq.", "1000-001 Lisboa", "Av. da Liberdade 245", "4050–123 Porto"]);
    }

    #[test]
    fn tabela_para_csv() {
        let lines = vec![line(0.0, 0.0, "Nome"), line(0.0, 200.0, "Cidade"), line(0.0, 400.0, "Total"),
            line(25.0, 0.0, "Ana Silva"), line(25.0, 200.0, "Lisboa"), line(25.0, 400.0, "1.250,00"),
            line(50.0, 0.0, "Rui Costa"), line(50.0, 200.0, "Porto"), line(50.0, 400.0, "980,50")];
        let t = table(&lines).expect("tabela");
        assert_eq!(t, vec![vec!["Nome", "Cidade", "Total"], vec!["Ana Silva", "Lisboa", "1.250,00"], vec!["Rui Costa", "Porto", "980,50"]]);
        assert_eq!(to_csv(&t, ','), "Nome,Cidade,Total\r\nAna Silva,Lisboa,\"1.250,00\"\r\nRui Costa,Porto,\"980,50\"");
        assert!(table(&[line(0.0, 0.0, "só uma linha de texto")]).is_none());
        // Texto livre por cima da tabela fica de fora.
        let mut with_text = vec![line(-60.0, 0.0, "Fatura n.º 42 para Ana Silva"), line(-30.0, 0.0, "Obrigado pela preferência")];
        with_text.extend(lines.clone());
        assert_eq!(table(&with_text).unwrap(), t);
    }
}
