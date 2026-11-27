//! Panorâmica manual (SCR-03) e composição de várias áreas (CAP-12, CAP-06).
//!
//! Panorâmica: o utilizador desloca o conteúdo à mão (roda, barras, arrastar) e a app captura a região
//! várias vezes por segundo. Entre dois fotogramas o conteúdo move-se num eixo de cada vez; tal como na
//! rolagem automática, uma linha (ou coluna) de píxeis que se deslocou fica **idêntica** no fotograma
//! seguinte, por isso o deslocamento mede-se com impressões digitais por linha/coluna e votação, nos dois
//! sentidos. As zonas fixas (cabeçalhos, barras laterais) são as linhas/colunas iguais na mesma posição e
//! não são coladas de novo, para não se repetirem a meio do resultado.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Sobreposição mínima entre fotogramas (fração do lado que se desloca).
const MIN_OVERLAP: f64 = 0.15;
/// Fração mínima de linhas iguais na sobreposição.
const MATCH_RATIO: f64 = 0.7;
/// Lado máximo e área máxima do resultado.
pub const MAX_SIDE: u32 = 30_000;
pub const MAX_PIXELS: u64 = 200_000_000;

#[derive(Clone)]
pub struct Img {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Img {
    fn px(&self, x: u32, y: u32) -> &[u8] {
        let i = ((y * self.width + x) * 4) as usize;
        &self.rgba[i..i + 4]
    }
}

fn hash_of(it: impl Iterator<Item = u8>) -> Option<u64> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let (mut first, mut flat, mut n) = ([0u8; 4], true, 0usize);
    let mut buf = [0u8; 4];
    for (i, b) in it.enumerate() {
        buf[i % 4] = b;
        if i % 4 == 3 {
            if n == 0 {
                first = buf;
            } else if buf != first {
                flat = false;
            }
            n += 1;
        }
        b.hash(&mut h);
    }
    if flat { None } else { Some(h.finish()) } // linha lisa: ambígua, não vota
}

fn row_hashes(s: &Img) -> Vec<Option<u64>> {
    (0..s.height).map(|y| hash_of(s.rgba[(y * s.width * 4) as usize..((y + 1) * s.width * 4) as usize].iter().copied())).collect()
}

fn col_hashes(s: &Img) -> Vec<Option<u64>> {
    (0..s.width).map(|x| hash_of((0..s.height).flat_map(|y| s.px(x, y).iter().copied().collect::<Vec<_>>()))).collect()
}

/// Deslocamento `d` (o conteúdo de `b` na posição `i` estava em `a` na posição `i + d`), com a
/// fração de concordância. Ignora d = 0 (zonas fixas) e sobreposições abaixo do mínimo.
fn best_shift(a: &[Option<u64>], b: &[Option<u64>]) -> Option<(i64, f64)> {
    let n = a.len() as i64;
    let min_ov = ((n as f64) * MIN_OVERLAP).ceil() as i64;
    let mut index: HashMap<u64, Vec<i64>> = HashMap::new();
    for (i, h) in a.iter().enumerate() {
        if let Some(h) = h {
            index.entry(*h).or_default().push(i as i64);
        }
    }
    let mut votes: HashMap<i64, u32> = HashMap::new();
    for (j, h) in b.iter().enumerate() {
        let Some(h) = h else { continue };
        if let Some(pos) = index.get(h) {
            if pos.len() > 8 {
                continue; // linha muito repetida (ex.: tabela uniforme): pouco informativa
            }
            for &i in pos {
                let d = i - j as i64;
                if d != 0 && n - d.abs() >= min_ov {
                    *votes.entry(d).or_default() += 1;
                }
            }
        }
    }
    let mut cands: Vec<(i64, u32)> = votes.into_iter().collect();
    cands.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.abs().cmp(&y.0.abs())));
    for &(d, _) in cands.iter().take(4) {
        // Confirmar: na sobreposição, as linhas não lisas e não fixas têm de coincidir.
        let (mut ok, mut total) = (0u32, 0u32);
        for j in 0..n {
            let i = j + d;
            if i < 0 || i >= n {
                continue;
            }
            let (ha, hb) = (a[i as usize], b[j as usize]);
            if hb.is_none() || a[j as usize] == hb {
                continue; // lisa ou fixa (igual na mesma posição)
            }
            total += 1;
            if ha == hb {
                ok += 1;
            }
        }
        if total >= 3 && ok as f64 / total as f64 >= MATCH_RATIO {
            return Some((d, ok as f64 / total as f64));
        }
    }
    None
}

/// Zonas fixas no início e no fim (linhas iguais na mesma posição nos dois fotogramas).
fn fixed_bands(a: &[Option<u64>], b: &[Option<u64>]) -> (u32, u32) {
    let same = |i: usize| a[i] == b[i];
    let head = (0..a.len()).take_while(|&i| same(i)).count() as u32;
    let tail = (0..a.len()).rev().take_while(|&i| same(i)).count() as u32;
    let n = a.len() as u32;
    if head + tail >= n { (0, 0) } else { (head, tail) }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Move {
    /// O conteúdo andou: a vista desceu `dy` / foi para a direita `dx` (podem ser negativos).
    By { dx: i64, dy: i64 },
    Same,
    /// Sem correspondência (rápido demais ou na diagonal): fotograma ignorado.
    Lost,
}

/// Deslocamento da vista entre dois fotogramas do mesmo tamanho.
pub fn offset(a: &Img, b: &Img) -> Move {
    if a.width != b.width || a.height != b.height {
        return Move::Lost;
    }
    if a.rgba == b.rgba {
        return Move::Same;
    }
    let (ra, rb) = (row_hashes(a), row_hashes(b));
    let v = best_shift(&ra, &rb);
    // A coluna só se mede se a linha não deu (é mais cara).
    if let Some((d, _)) = v {
        return Move::By { dx: 0, dy: d };
    }
    let (ca, cb) = (col_hashes(a), col_hashes(b));
    match best_shift(&ca, &cb) {
        Some((d, _)) => Move::By { dx: d, dy: 0 },
        None => Move::Lost,
    }
}

/// Resultado em crescimento, em coordenadas do «mundo» (a posição do primeiro fotograma é 0,0).
pub struct Canvas {
    img: Img,
    /// Posição do mundo no canto superior esquerdo de `img`.
    ox: i64,
    oy: i64,
    /// Posição atual da vista (canto superior esquerdo do fotograma) no mundo.
    pub vx: i64,
    pub vy: i64,
    prev: Img,
    pub frames: u32,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    Added,
    Same,
    Lost,
    Full,
}

impl Canvas {
    pub fn new(first: Img) -> Canvas {
        Canvas { img: first.clone(), ox: 0, oy: 0, vx: 0, vy: 0, prev: first, frames: 1 }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.img.width, self.img.height)
    }

    pub fn push(&mut self, next: Img) -> Step {
        let m = offset(&self.prev, &next);
        let (dx, dy) = match m {
            Move::Same => return Step::Same,
            Move::Lost => return Step::Lost,
            Move::By { dx, dy } => (dx, dy),
        };
        let (vx, vy) = (self.vx + dx, self.vy + dy);
        if std::env::var_os("RECORTE_DEBUG_PAN").is_some() {
            eprintln!("[pan] dx={dx} dy={dy} vista=({vx},{vy})");
        }
        // Zonas fixas no eixo do movimento: não se colam outra vez.
        let (cut_a, cut_b) = if dy != 0 { fixed_bands(&row_hashes(&self.prev), &row_hashes(&next)) } else { fixed_bands(&col_hashes(&self.prev), &col_hashes(&next)) };
        if std::env::var_os("RECORTE_DEBUG_PAN").is_some() {
            eprintln!("[pan] fixas: {cut_a} {cut_b}");
        }
        let (x0, y0, x1, y1) = if dy != 0 { (vx, vy + cut_a as i64, vx + next.width as i64, vy + next.height as i64 - cut_b as i64) } else { (vx + cut_a as i64, vy, vx + next.width as i64 - cut_b as i64, vy + next.height as i64) };
        if !self.grow_to(x0.min(self.ox), y0.min(self.oy), x1.max(self.ox + self.img.width as i64), y1.max(self.oy + self.img.height as i64)) {
            return Step::Full;
        }
        // Colar a parte que se move.
        for wy in y0..y1 {
            let sy = (wy - vy) as u32;
            let (sx0, sx1) = ((x0 - vx) as u32, (x1 - vx) as u32);
            let src = &next.rgba[((sy * next.width + sx0) * 4) as usize..((sy * next.width + sx1) * 4) as usize];
            let (cx, cy) = ((x0 - self.ox) as u32, (wy - self.oy) as u32);
            let di = ((cy * self.img.width + cx) * 4) as usize;
            self.img.rgba[di..di + src.len()].copy_from_slice(src);
        }
        self.vx = vx;
        self.vy = vy;
        self.prev = next;
        self.frames += 1;
        Step::Added
    }

    /// Alarga a tela para conter [x0,x1)×[y0,y1); falso se passar dos limites.
    fn grow_to(&mut self, x0: i64, y0: i64, x1: i64, y1: i64) -> bool {
        let (w, h) = ((x1 - x0) as u64, (y1 - y0) as u64);
        if w > MAX_SIDE as u64 || h > MAX_SIDE as u64 || w * h > MAX_PIXELS {
            return false;
        }
        if (x0, y0) == (self.ox, self.oy) && w == self.img.width as u64 && h == self.img.height as u64 {
            return true;
        }
        let mut out = vec![0u8; (w * h * 4) as usize];
        let (dx, dy) = ((self.ox - x0) as usize, (self.oy - y0) as usize);
        let rowlen = self.img.width as usize * 4;
        for y in 0..self.img.height as usize {
            let d = ((y + dy) * w as usize + dx) * 4;
            out[d..d + rowlen].copy_from_slice(&self.img.rgba[y * rowlen..(y + 1) * rowlen]);
        }
        self.img = Img { width: w as u32, height: h as u32, rgba: out };
        self.ox = x0;
        self.oy = y0;
        true
    }

    /// Termina: a última vista preenche o que ainda está vazio (as zonas fixas do fim, que nunca
    /// foram coladas), sem tapar o que já lá estava.
    pub fn finish(mut self) -> Img {
        let (vx, vy, p) = (self.vx, self.vy, self.prev.clone());
        let (x1, y1) = (vx + p.width as i64, vy + p.height as i64);
        if self.grow_to(vx.min(self.ox), vy.min(self.oy), x1.max(self.ox + self.img.width as i64), y1.max(self.oy + self.img.height as i64)) {
            for sy in 0..p.height {
                for sx in 0..p.width {
                    let (cx, cy) = ((vx + sx as i64 - self.ox) as u32, (vy + sy as i64 - self.oy) as u32);
                    let di = ((cy * self.img.width + cx) * 4) as usize;
                    if self.img.rgba[di + 3] == 0 {
                        let si = ((sy * p.width + sx) * 4) as usize;
                        self.img.rgba[di..di + 4].copy_from_slice(&p.rgba[si..si + 4]);
                    }
                }
            }
        }
        self.img
    }

    /// Cópia reduzida (para a pré-visualização do HUD).
    pub fn preview(&self, max_w: u32, max_h: u32) -> image::RgbaImage {
        let im = image::RgbaImage::from_raw(self.img.width, self.img.height, self.img.rgba.clone()).expect("tamanho");
        let k = (max_w as f64 / im.width() as f64).min(max_h as f64 / im.height() as f64).min(1.0);
        image::imageops::thumbnail(&im, ((im.width() as f64 * k) as u32).max(1), ((im.height() as f64 * k) as u32).max(1))
    }
}

/// Várias áreas numa só imagem (CAP-12, CAP-06): o retângulo que as contém todas, com as áreas nas
/// suas posições e transparência fora delas. `rects` em píxeis da imagem `src` (x, y, w, h).
pub fn compose_areas(src: &Img, rects: &[(i32, i32, i32, i32)]) -> Result<Img, String> {
    let clip = |&(x, y, w, h): &(i32, i32, i32, i32)| {
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x + w).min(src.width as i32), (y + h).min(src.height as i32));
        (x1 > x0 && y1 > y0).then_some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
    };
    let rs: Vec<_> = rects.iter().filter_map(clip).collect();
    if rs.is_empty() {
        return Err("Seleção vazia".into());
    }
    let (bx0, by0) = (rs.iter().map(|r| r.0).min().unwrap(), rs.iter().map(|r| r.1).min().unwrap());
    let (bx1, by1) = (rs.iter().map(|r| r.2).max().unwrap(), rs.iter().map(|r| r.3).max().unwrap());
    let (w, h) = (bx1 - bx0, by1 - by0);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for &(x0, y0, x1, y1) in &rs {
        for y in y0..y1 {
            let s = ((y * src.width + x0) * 4) as usize;
            let d = (((y - by0) * w + (x0 - bx0)) * 4) as usize;
            let n = ((x1 - x0) * 4) as usize;
            out[d..d + n].copy_from_slice(&src.rgba[s..s + n]);
        }
    }
    Ok(Img { width: w, height: h, rgba: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// «Página» sintética grande com texto falso: cada linha e coluna é diferente.
    fn world(w: u32, h: u32) -> Img {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let v = ((x * 7 + y * 13) ^ (x * y / 5)) % 251;
                let band = if (x / 40 + y / 30) % 2 == 0 { 20 } else { 0 };
                rgba[i..i + 4].copy_from_slice(&[v as u8, (v as u8).wrapping_add(band), (255 - v) as u8, 255]);
            }
        }
        Img { width: w, height: h, rgba }
    }

    fn view(src: &Img, x: u32, y: u32, w: u32, h: u32) -> Img {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for yy in y..y + h {
            let s = ((yy * src.width + x) * 4) as usize;
            rgba.extend_from_slice(&src.rgba[s..s + (w * 4) as usize]);
        }
        Img { width: w, height: h, rgba }
    }

    #[test]
    fn deslocamento_nos_dois_eixos() {
        let wd = world(900, 900);
        let a = view(&wd, 200, 200, 300, 240);
        assert_eq!(offset(&a, &view(&wd, 200, 290, 300, 240)), Move::By { dx: 0, dy: 90 });
        assert_eq!(offset(&a, &view(&wd, 200, 130, 300, 240)), Move::By { dx: 0, dy: -70 });
        assert_eq!(offset(&a, &view(&wd, 310, 200, 300, 240)), Move::By { dx: 110, dy: 0 });
        assert_eq!(offset(&a, &view(&wd, 150, 200, 300, 240)), Move::By { dx: -50, dy: 0 });
        assert_eq!(offset(&a, &a.clone()), Move::Same);
        // Sem sobreposição suficiente, ou na diagonal: perdido.
        assert_eq!(offset(&a, &view(&wd, 200, 440, 300, 240)), Move::Lost);
        assert_eq!(offset(&a, &view(&wd, 260, 260, 300, 240)), Move::Lost);
    }

    #[test]
    fn panoramica_em_l_reconstroi_a_pagina() {
        let wd = world(900, 900);
        // Descer e depois ir para a direita e voltar um pouco para cima.
        let path = [(100, 100), (100, 180), (100, 260), (100, 330), (190, 330), (280, 330), (280, 290)];
        let mut c = Canvas::new(view(&wd, 100, 100, 300, 240));
        for &(x, y) in &path[1..] {
            assert_eq!(c.push(view(&wd, x, y, 300, 240)), Step::Added, "em {x},{y}");
        }
        assert_eq!(c.push(view(&wd, 280, 290, 300, 240)), Step::Same);
        assert_eq!((c.vx, c.vy), (180, 190));
        let out = c.finish();
        // Contém de (100,100) a (580,570).
        assert_eq!((out.width, out.height), (480, 470));
        for &(x, y) in &[(0u32, 0u32), (299, 239), (10, 400), (470, 230), (450, 450)] {
            assert_eq!(out.px(x, y), wd.px(100 + x, 100 + y), "píxel {x},{y}");
        }
        // Zona nunca vista fica transparente.
        assert_eq!(out.px(470, 10)[3], 0);
    }

    #[test]
    fn cabecalho_fixo_nao_se_repete() {
        let wd = world(600, 1200);
        // Vista com cabeçalho fixo de 30 linhas (sempre o mesmo, cor lisa com riscas).
        let header = |v: Img| {
            let mut v = v;
            for y in 0..30u32 {
                for x in 0..v.width {
                    let i = ((y * v.width + x) * 4) as usize;
                    v.rgba[i..i + 4].copy_from_slice(&[if x % 9 == 0 { 0 } else { 240 }, 240, 240, 255]);
                }
            }
            v
        };
        let mut c = Canvas::new(header(view(&wd, 0, 0, 400, 300)));
        assert_eq!(c.push(header(view(&wd, 0, 120, 400, 300))), Step::Added);
        assert_eq!(c.push(header(view(&wd, 0, 240, 400, 300))), Step::Added);
        let out = c.finish();
        assert_eq!(out.height, 540);
        // As últimas linhas da última vista também estão lá (não ficam transparentes).
        assert_eq!(out.px(5, 539), wd.px(5, 539));
        // A linha 160 do resultado é conteúdo da página, não o cabeçalho.
        assert_eq!(out.px(5, 160), wd.px(5, 160));
        assert_eq!(out.px(5, 300), wd.px(5, 300));
    }

    #[test]
    fn varias_areas_com_transparencia() {
        let wd = world(400, 300);
        let out = compose_areas(&wd, &[(10, 20, 50, 40), (200, 100, 30, 30), (-5, -5, 2, 2)]).unwrap();
        assert_eq!((out.width, out.height), (220, 110));
        assert_eq!(out.px(0, 0), wd.px(10, 20));
        assert_eq!(out.px(190, 80), wd.px(200, 100));
        assert_eq!(out.px(100, 50)[3], 0, "entre áreas é transparente");
        assert!(compose_areas(&wd, &[(500, 500, 10, 10)]).is_err());
    }
}
