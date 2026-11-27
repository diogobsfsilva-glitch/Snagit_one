//! Junção de fotogramas da captura com rolagem (SCR-02, SCR-04, SCR-05).
//!
//! O deslocamento entre dois fotogramas é só vertical e, num ecrã, uma linha de píxeis que rolou fica
//! **idêntica** no fotograma seguinte. Por isso, em vez da correlação de fase 2D prevista na
//! especificação, usamos uma correlação 1D por linhas, exata e muito mais barata:
//!
//! 1. cada linha recebe uma impressão digital (hash dos píxeis); linhas lisas (uma só cor) não votam;
//! 2. zonas fixas (cabeçalho e rodapé que não rolam) são as linhas iguais na mesma posição nos dois
//!    fotogramas, medidas no primeiro par;
//! 3. cada linha do fotograma novo vota nos deslocamentos `d` em que aparece no anterior; o mais votado
//!    é confirmado comparando toda a sobreposição (≥ 70 % das linhas iguais);
//! 4. sobreposição abaixo do mínimo → o fotograma é **rejeitado logo** («demasiado depressa», SCR-05).
//!
//! As faixas novas vão para ficheiros temporários (SCR-04): em memória ficam só o fotograma anterior
//! e o resultado final.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::PathBuf;

/// Sobreposição mínima (fração da zona que rola) para aceitar um fotograma.
pub const MIN_OVERLAP: f64 = 0.12;
/// Fração mínima de linhas iguais na sobreposição.
// 70 %: tolera realces de «hover» e o cursor de texto, que mudam algumas linhas entre fotogramas.
const MATCH_RATIO: f64 = 0.7;
/// Altura máxima do resultado (píxeis).
pub const MAX_HEIGHT: u32 = 30_000;

#[derive(Clone)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Shot {
    fn row(&self, y: u32) -> &[u8] {
        let s = (y * self.width * 4) as usize;
        &self.rgba[s..s + (self.width * 4) as usize]
    }
    /// Linha sem as últimas `skip` colunas.
    fn core(&self, y: u32, skip: u32) -> &[u8] {
        let s = (y * self.width * 4) as usize;
        &self.rgba[s..s + ((self.width - skip) * 4) as usize]
    }
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// Fotograma aceite: o conteúdo subiu `dy` píxeis; `height` é a altura acumulada.
    Added { dy: u32, height: u32 },
    /// Nada mudou: chegou ao fim da página.
    NoChange,
    /// Sobreposição insuficiente ou incoerente: fotograma descartado (SCR-05).
    TooFast,
    /// Atingiu a altura máxima.
    Full,
}

pub struct Stitcher {
    width: u32,
    height: u32,
    first: Shot,
    prev: Shot,
    prev_hashes: Vec<Option<u64>>,
    /// Linhas fixas em cima e em baixo (definidas no primeiro par com movimento).
    fixed: Option<(u32, u32)>,
    strips: Vec<(PathBuf, u32)>,
    skip: u32,
    /// A faixa direita mudou entre fotogramas (barra de deslocamento): é recortada no fim.
    right_varies: bool,
    total: u32,
    dir: PathBuf,
}

/// Registo de diagnóstico (variável de ambiente `RECORTE_DEBUG_SCROLL`).
fn debug(msg: impl FnOnce() -> String) {
    if std::env::var_os("RECORTE_DEBUG_SCROLL").is_some() {
        eprintln!("[rolagem] {}", msg());
    }
}

fn row_hash(row: &[u8]) -> Option<u64> {
    let first = &row[..4];
    if row.chunks_exact(4).all(|p| p == first) {
        return None; // linha lisa: ambígua, não vota
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    row.hash(&mut h);
    Some(h.finish())
}

fn hashes(s: &Shot, skip: u32) -> Vec<Option<u64>> {
    (0..s.height).map(|y| row_hash(s.core(y, skip))).collect()
}

/// Colunas ignoradas à direita: a barra de deslocamento muda de fotograma para fotograma.
/// No macOS a barra é sobreposta, aparece e desvanece-se ao rolar, e a 2× ocupa ~32 px.
/// ponytail: largura fixa, não segue a escala do ecrã; passar a escala se aparecerem ecrãs a 3×.
fn right_skip(width: u32) -> u32 {
    if width < 200 {
        0
    } else if cfg!(target_os = "macos") {
        48
    } else {
        24
    }
}

impl Stitcher {
    pub fn new(first: Shot, dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Stitcher {
            width: first.width,
            height: first.height,
            prev_hashes: hashes(&first, right_skip(first.width)),
            skip: right_skip(first.width),
            right_varies: false,
            prev: first.clone(),
            first,
            fixed: None,
            strips: Vec::new(),
            total: 0,
            dir,
        })
    }

    /// Zona que rola, em linhas `[top, bottom)`.
    fn band(&self) -> (u32, u32) {
        let (t, b) = self.fixed.unwrap_or((0, 0));
        (t, self.height - b)
    }

    /// Altura da zona que rola (sem cabeçalho nem rodapé fixos).
    pub fn band_height(&self) -> u32 {
        let (t, b) = self.band();
        b - t
    }

    /// Altura atual do resultado.
    pub fn height(&self) -> u32 {
        self.height + self.total
    }

    pub fn push(&mut self, next: Shot) -> Step {
        if next.width != self.width || next.height != self.height {
            return Step::TooFast;
        }
        let nh = hashes(&next, self.skip);
        let k = self.skip;
        let same = |a: &Shot, b: &Shot, ha: &[Option<u64>], hb: &[Option<u64>], y: usize| ha[y] == hb[y] && a.core(y as u32, k) == b.core(y as u32, k);
        if (0..self.height as usize).all(|y| same(&self.prev, &next, &self.prev_hashes, &nh, y)) {
            return Step::NoChange;
        }
        // Zonas fixas: linhas iguais na mesma posição (≤ 40 % de cada lado). Só ficam definidas quando
        // o deslocamento é confirmado; se a estimativa falhar com elas, tenta-se sem zonas fixas.
        let fixed = self.fixed.unwrap_or_else(|| {
            let lim = (self.height as f64 * 0.4) as usize;
            let top = (0..lim).take_while(|&y| same(&self.prev, &next, &self.prev_hashes, &nh, y)).count() as u32;
            let bot = (0..lim).take_while(|&i| same(&self.prev, &next, &self.prev_hashes, &nh, self.height as usize - 1 - i)).count() as u32;
            (top, bot)
        });
        let mut tries = vec![fixed];
        if self.fixed.is_none() && fixed != (0, 0) {
            tries.push((0, 0));
        }
        let Some(((ft, fb), dy)) = tries.into_iter().find_map(|f| self.estimate(&next, &nh, f.0, self.height - f.1).map(|d| (f, d))) else {
            debug(|| "estimativa sem candidato confirmado".into());
            if let Some(dir) = std::env::var_os("RECORTE_DEBUG_SCROLL_DIR") {
                let dir = PathBuf::from(dir);
                for (n, s) in [("anterior", &self.prev), ("seguinte", &next)] {
                    let _ = std::fs::write(dir.join(format!("{n}-{}x{}.rgba", s.width, s.height)), &s.rgba);
                }
            }
            return Step::TooFast;
        };
        let (t, b) = (ft, self.height - fb);
        let band = b - t;
        if dy == 0 {
            return Step::NoChange;
        }
        if band - dy < ((band as f64 * MIN_OVERLAP).ceil() as u32).max(8) {
            debug(|| format!("sobreposição curta: dy={dy} zona={band}"));
            return Step::TooFast;
        }
        if self.height() + dy > MAX_HEIGHT {
            return Step::Full;
        }
        // Faixa nova: as últimas `dy` linhas da zona que rola.
        let s = ((b - dy) * self.width * 4) as usize;
        let e = (b * self.width * 4) as usize;
        let path = self.dir.join(format!("faixa-{:04}.rgba", self.strips.len()));
        if let Err(e2) = std::fs::File::create(&path).and_then(|mut f| f.write_all(&next.rgba[s..e])) {
            eprintln!("[recorte] rolagem: {e2}");
            return Step::TooFast;
        }
        if self.skip > 0 && !self.right_varies {
            let full = (t..b - dy).filter(|&y| next.row(y) == self.prev.row(y + dy)).count();
            let core = (t..b - dy).filter(|&y| next.core(y, self.skip) == self.prev.core(y + dy, self.skip)).count();
            self.right_varies = (full as f64) < core as f64 * 0.8;
        }
        self.fixed = Some((ft, fb));
        debug(|| format!("aceite: dy={dy} zona=[{t},{b})"));
        self.strips.push((path, dy));
        self.total += dy;
        self.prev = next;
        self.prev_hashes = nh;
        Step::Added { dy, height: self.height() }
    }

    /// Deslocamento vertical (conteúdo a subir) entre o anterior e `next`, dentro da zona `[t, b)`.
    fn estimate(&self, next: &Shot, nh: &[Option<u64>], t: u32, b: u32) -> Option<u32> {
        let mut index: HashMap<u64, Vec<u32>> = HashMap::new();
        for y in t..b {
            if let Some(h) = self.prev_hashes[y as usize] {
                index.entry(h).or_default().push(y);
            }
        }
        let mut votes: HashMap<u32, u32> = HashMap::new();
        for y in t..b {
            let Some(h) = nh[y as usize] else { continue };
            if let Some(list) = index.get(&h) {
                if list.len() > 8 {
                    continue; // linha muito repetida (ex.: tabela vazia): pouco informativa
                }
                for &py in list {
                    if py >= y {
                        *votes.entry(py - y).or_default() += 1;
                    }
                }
            }
        }
        let mut cands: Vec<(u32, u32)> = votes.into_iter().collect();
        cands.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        // Confirmar os melhores candidatos com a sobreposição inteira.
        for &(d, _) in cands.iter().take(5) {
            let overlap = (b - t).saturating_sub(d);
            if overlap == 0 {
                continue;
            }
            let equal = (t..t + overlap).filter(|&y| next.core(y, self.skip) == self.prev.core(y + d, self.skip)).count() as f64;
            if equal / overlap as f64 >= MATCH_RATIO {
                return Some(d);
            }
        }
        None
    }

    /// Imagem final: cabeçalho e conteúdo do primeiro fotograma, faixas e rodapé do último.
    pub fn finish(self) -> Result<Shot, String> {
        let (_, b) = self.band();
        let w4 = (self.width * 4) as usize;
        let mut out = Vec::with_capacity(self.height() as usize * w4);
        out.extend_from_slice(&self.first.rgba[..b as usize * w4]);
        for (path, dy) in &self.strips {
            let mut buf = Vec::with_capacity(*dy as usize * w4);
            std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut buf)).map_err(|e| e.to_string())?;
            out.extend_from_slice(&buf);
        }
        out.extend_from_slice(&self.prev.rgba[b as usize * w4..]);
        let _ = std::fs::remove_dir_all(&self.dir);
        let height = (out.len() / w4) as u32;
        if !self.right_varies {
            return Ok(Shot { width: self.width, height, rgba: out });
        }
        // Recortar a barra de deslocamento (ficaria com o cursor repetido ao longo da imagem).
        let w = self.width - self.skip;
        let mut cut = Vec::with_capacity((w * height * 4) as usize);
        for row in out.chunks_exact(w4) {
            cut.extend_from_slice(&row[..(w * 4) as usize]);
        }
        Ok(Shot { width: w, height, rgba: cut })
    }

    /// Cancela e apaga os ficheiros temporários.
    pub fn discard(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Página sintética: linhas com padrões distintos, algumas linhas lisas pelo meio.
    fn page(w: u32, h: u32) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        let mut seed = 0x9e3779b9u32;
        for y in 0..h {
            for x in 0..w {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let c = if y % 37 < 4 { 255 } else { (seed % 200) as u8 };
                v.extend_from_slice(&[c, c.wrapping_add(x as u8), (y % 251) as u8, 255]);
            }
        }
        v
    }

    /// Janela de `vh` linhas da página a partir de `off`, com cabeçalho `hd` e rodapé `ft` fixos.
    fn view(p: &[u8], w: u32, vh: u32, off: u32, hd: u32, ft: u32) -> Shot {
        let w4 = (w * 4) as usize;
        let mut v = Vec::new();
        for y in 0..hd {
            v.extend(std::iter::repeat([10u8, 20, (y * 3) as u8, 255]).take(w as usize).flatten());
        }
        let body = vh - hd - ft;
        v.extend_from_slice(&p[off as usize * w4..(off + body) as usize * w4]);
        for y in 0..ft {
            v.extend(std::iter::repeat([200u8, (y * 5) as u8, 30, 255]).take(w as usize).flatten());
        }
        Shot { width: w, height: vh, rgba: v }
    }

    fn tmp() -> PathBuf {
        std::env::temp_dir().join(format!("recorte-stitch-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn junta_com_cabecalho_e_rodape_fixos() {
        let (w, ph, vh, hd, ft) = (64, 1200, 300, 30, 20);
        let p = page(w, ph);
        let body = vh - hd - ft;
        let mut s = Stitcher::new(view(&p, w, vh, 0, hd, ft), tmp()).unwrap();
        let mut off = 0;
        loop {
            let next = (off + 110).min(ph - body);
            let r = s.push(view(&p, w, vh, next, hd, ft));
            if next == off {
                assert_eq!(r, Step::NoChange);
                break;
            }
            assert_eq!(r, Step::Added { dy: next - off, height: vh + next });
            off = next;
        }
        let out = s.finish().unwrap();
        assert_eq!(out.height, hd + ph + ft);
        let w4 = (w * 4) as usize;
        // Conteúdo completo, sem repetições nem buracos.
        assert_eq!(&out.rgba[hd as usize * w4..(hd + ph) as usize * w4], &p[..]);
    }

    #[test]
    fn rejeita_rolagem_demasiado_rapida() {
        let (w, ph, vh) = (64, 1200, 300);
        let p = page(w, ph);
        let mut s = Stitcher::new(view(&p, w, vh, 0, 0, 0), tmp()).unwrap();
        assert_eq!(s.push(view(&p, w, vh, 290, 0, 0)), Step::TooFast); // só 10 linhas em comum
        assert_eq!(s.push(view(&p, w, vh, 700, 0, 0)), Step::TooFast); // nenhuma
        assert_eq!(s.push(view(&p, w, vh, 150, 0, 0)), Step::Added { dy: 150, height: 450 });
        s.discard();
    }

    /// Desenha uma «barra de deslocamento» de 16 px à direita, com o cursor numa posição que muda.
    fn with_scrollbar(mut s: Shot, pos: u32) -> Shot {
        for y in 0..s.height {
            for x in s.width - 16..s.width {
                let i = ((y * s.width + x) * 4) as usize;
                let on = y >= pos && y < pos + 40;
                s.rgba[i..i + 4].copy_from_slice(if on { &[90, 90, 90, 255] } else { &[230, 230, 230, 255] });
            }
        }
        s
    }

    #[test]
    fn ignora_e_recorta_barra_de_deslocamento() {
        let (w, ph, vh) = (240, 1000, 300);
        let p = page(w, ph);
        let mut s = Stitcher::new(with_scrollbar(view(&p, w, vh, 0, 0, 0), 0), tmp()).unwrap();
        assert_eq!(s.push(with_scrollbar(view(&p, w, vh, 120, 0, 0), 30)), Step::Added { dy: 120, height: 420 });
        assert_eq!(s.push(with_scrollbar(view(&p, w, vh, 240, 0, 0), 60)), Step::Added { dy: 120, height: 540 });
        let out = s.finish().unwrap();
        let k = right_skip(w);
        assert_eq!((out.width, out.height), (w - k, 540));
        // O conteúdo (sem a faixa direita) corresponde à página.
        let row = |img: &[u8], wi: u32, y: u32| img[(y * wi * 4) as usize..((y * wi + w - k) * 4) as usize].to_vec();
        for y in [0, 299, 300, 539] {
            assert_eq!(row(&out.rgba, w - k, y), row(&p, w, y));
        }
    }

    #[test]
    fn deteta_fim_da_pagina() {
        let p = page(32, 400);
        let mut s = Stitcher::new(view(&p, 32, 200, 0, 0, 0), tmp()).unwrap();
        assert_eq!(s.push(view(&p, 32, 200, 0, 0, 0)), Step::NoChange);
        s.discard();
    }
}
