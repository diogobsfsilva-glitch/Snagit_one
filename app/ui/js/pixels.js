// Processamento de píxeis do fundo (FX-04/05/06). Puro: recebe e devolve RGBA (Uint8ClampedArray),
// sem DOM, para se poder testar em Node (`pixels.test.mjs`).
//
// Parâmetros (`page.background.adjust`), todos opcionais; os neutros não alteram nada:
//   brightness, contrast, saturation  0–200 (100 = neutro)
//   grayscale, invert                 booleanos
//   sepia, blur, sharpen              0–100 (intensidade)
//   replace                           [{ from: '#RRGGBB', to: '#RRGGBBAA', tol: 0–100 }]  (FX-05)
//   removeBg                          { tol: 0–60, feather: 0–6, fill: null | '#RRGGBB' }  (RS-07)
// Ordem: remover fundo → substituição (sobre as cores originais) → tom/cor → sépia → desfoque → nitidez.

export const NEUTRAL = { brightness: 100, contrast: 100, saturation: 100, grayscale: false, invert: false, sepia: 0, blur: 0, sharpen: 0, replace: [], removeBg: null };

export function isNeutral(a) {
  if (!a) return true;
  return Object.keys(NEUTRAL).every((k) => (k === 'replace' ? !(a.replace && a.replace.length) : k === 'removeBg' ? !a.removeBg : (a[k] ?? NEUTRAL[k]) === NEUTRAL[k]));
}

const hex = (h) => {
  const n = parseInt(String(h).slice(1, 7), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255, h.length >= 9 ? parseInt(h.slice(7, 9), 16) : 255];
};

/** Substitui cores próximas de `from` (distância RGB ≤ tol% de 441) por `to`, com transição suave na orla. */
function replaceColors(d, rules) {
  const rs = rules.map((r) => ({ from: hex(r.from), to: hex(r.to), lim: Math.max(1, (r.tol ?? 10) / 100 * 441.7) }));
  for (let i = 0; i < d.length; i += 4) {
    for (const r of rs) {
      const dr = d[i] - r.from[0], dg = d[i + 1] - r.from[1], db = d[i + 2] - r.from[2];
      const dist = Math.sqrt(dr * dr + dg * dg + db * db);
      if (dist > r.lim) continue;
      // 1 no centro, a descer para 0 no último quarto da tolerância (bordas anti-aliased sem degraus).
      const k = Math.min(1, (r.lim - dist) / (r.lim * 0.25));
      // Mantém a variação de luz do original (sombras e anti-aliasing) deslocando-a para a cor nova.
      for (let c = 0; c < 3; c++) d[i + c] = d[i + c] + ((r.to[c] + (d[i + c] - r.from[c]) * 0.5) - d[i + c]) * k;
      d[i + 3] = d[i + 3] + (r.to[3] - 255) * k;
      break;
    }
  }
}

/** Desfoque de caixa separável com raio `rad` (duas passagens ≈ gaussiano). */
function boxBlur(d, w, h, rad) {
  if (rad < 1) return;
  const tmp = new Float32Array(d.length);
  const pass = (src, dst, horiz) => {
    const len = horiz ? w : h, lines = horiz ? h : w;
    for (let l = 0; l < lines; l++) {
      for (let c = 0; c < 4; c++) {
        let acc = 0;
        const idx = (p) => (horiz ? (l * w + p) : (p * w + l)) * 4 + c;
        for (let p = -rad; p <= rad; p++) acc += src[idx(Math.min(len - 1, Math.max(0, p)))];
        for (let p = 0; p < len; p++) {
          dst[idx(p)] = acc / (2 * rad + 1);
          acc += src[idx(Math.min(len - 1, p + rad + 1))] - src[idx(Math.max(0, p - rad))];
        }
      }
    }
  };
  for (let k = 0; k < 2; k++) { pass(d, tmp, true); pass(tmp, d, false); }
}

/** Nitidez (máscara de desfoque): original + quantidade × (original − desfocado). */
function sharpen(d, w, h, amount) {
  const blurred = new Uint8ClampedArray(d);
  boxBlur(blurred, w, h, 1);
  const k = amount / 100 * 1.5;
  for (let i = 0; i < d.length; i += 4) for (let c = 0; c < 3; c++) d[i + c] = d[i + c] + (d[i + c] - blurred[i + c]) * k;
}

/**
 * Remover fundo (RS-07), sem IA: a cor de fundo é a mais comum na orla da imagem; a partir da orla,
 * enche-se (vizinhança de 4) tudo o que estiver perto dessa cor. O que fica fechado dentro do primeiro
 * plano (ex.: o branco dentro de um ícone) não é tocado. A orla do recorte fica suave (`feather` px).
 * Sem `fill` o fundo fica transparente; com `fill` ('#RRGGBB') passa a essa cor. Devolve o nº de píxeis.
 */
export function removeBackground(d, w, h, { tol = 12, feather = 1, fill = null } = {}) {
  const n = w * h;
  if (!n) return 0;
  // Cor de fundo: o balde (5 bits por canal) mais comum na orla, e a média das cores desse balde.
  const buckets = new Map();
  const edge = (x, y) => {
    const i = (y * w + x) * 4;
    if (d[i + 3] < 8) return;
    const key = (d[i] >> 3) << 10 | (d[i + 1] >> 3) << 5 | (d[i + 2] >> 3);
    const b = buckets.get(key) || [0, 0, 0, 0];
    b[0]++; b[1] += d[i]; b[2] += d[i + 1]; b[3] += d[i + 2];
    buckets.set(key, b);
  };
  for (let x = 0; x < w; x++) { edge(x, 0); edge(x, h - 1); }
  for (let y = 0; y < h; y++) { edge(0, y); edge(w - 1, y); }
  let best = null;
  for (const b of buckets.values()) if (!best || b[0] > best[0]) best = b;
  const mask = new Uint8Array(n);
  const lim = Math.max(1, tol / 100 * 441.7), lim2 = lim * lim;
  const near = (p) => {
    const i = p * 4;
    if (d[i + 3] < 8) return true; // já transparente: faz parte do fundo
    if (!best) return false;
    const dr = d[i] - best[1] / best[0], dg = d[i + 1] - best[2] / best[0], db = d[i + 2] - best[3] / best[0];
    return dr * dr + dg * dg + db * db <= lim2;
  };
  const stack = [];
  const seed = (p) => { if (!mask[p] && near(p)) { mask[p] = 1; stack.push(p); } };
  for (let x = 0; x < w; x++) { seed(x); seed((h - 1) * w + x); }
  for (let y = 0; y < h; y++) { seed(y * w); seed(y * w + w - 1); }
  while (stack.length) {
    const p = stack.pop(), x = p % w, y = (p / w) | 0;
    if (x > 0) seed(p - 1);
    if (x < w - 1) seed(p + 1);
    if (y > 0) seed(p - w);
    if (y < h - 1) seed(p + w);
  }
  // Orla suave: fração de vizinhos que ficam (caixa de raio `feather`).
  let keep = null;
  const f = Math.max(0, Math.round(feather));
  if (f > 0) {
    keep = new Float32Array(n);
    for (let p = 0; p < n; p++) keep[p] = mask[p] ? 0 : 1;
    const tmp = new Float32Array(n);
    const pass = (src, dst, horiz) => {
      const len = horiz ? w : h, lines = horiz ? h : w;
      for (let l = 0; l < lines; l++) {
        const idx = (q) => (horiz ? l * w + q : q * w + l);
        let acc = 0;
        for (let q = -f; q <= f; q++) acc += src[idx(Math.min(len - 1, Math.max(0, q)))];
        for (let q = 0; q < len; q++) {
          dst[idx(q)] = acc / (2 * f + 1);
          acc += src[idx(Math.min(len - 1, q + f + 1))] - src[idx(Math.max(0, q - f))];
        }
      }
    };
    pass(keep, tmp, true); pass(tmp, keep, false);
  }
  const fc = fill ? hex(fill) : null;
  let removed = 0;
  for (let p = 0; p < n; p++) {
    const i = p * 4;
    const k = mask[p] ? 0 : keep ? Math.min(1, keep[p] * 1.5) : 1; // 1 = fica como está
    if (mask[p]) removed++;
    if (k >= 1) continue;
    if (fc) { for (let c = 0; c < 3; c++) d[i + c] = d[i + c] * k + fc[c] * (1 - k); d[i + 3] = 255; }
    else d[i + 3] = d[i + 3] * k;
  }
  return removed;
}

/** Aplica os ajustes a `d` (RGBA de `w`×`h`), no próprio array. */
export function processPixels(d, w, h, adj) {
  const a = { ...NEUTRAL, ...adj };
  if (a.removeBg) removeBackground(d, w, h, a.removeBg);
  if (a.replace.length) replaceColors(d, a.replace);
  const tone = a.brightness !== 100 || a.contrast !== 100 || a.saturation !== 100 || a.grayscale || a.invert || a.sepia > 0;
  if (tone) {
    const br = a.brightness / 100, ct = a.contrast / 100, sat = a.grayscale ? 0 : a.saturation / 100, sp = a.sepia / 100;
    for (let i = 0; i < d.length; i += 4) {
      let r = d[i] * br, g = d[i + 1] * br, b = d[i + 2] * br;
      r = (r - 128) * ct + 128; g = (g - 128) * ct + 128; b = (b - 128) * ct + 128;
      const l = 0.299 * r + 0.587 * g + 0.114 * b;
      r = l + (r - l) * sat; g = l + (g - l) * sat; b = l + (b - l) * sat;
      if (a.invert) { r = 255 - r; g = 255 - g; b = 255 - b; }
      if (sp > 0) {
        const sr = 0.393 * r + 0.769 * g + 0.189 * b, sg = 0.349 * r + 0.686 * g + 0.168 * b, sb = 0.272 * r + 0.534 * g + 0.131 * b;
        r += (sr - r) * sp; g += (sg - g) * sp; b += (sb - b) * sp;
      }
      d[i] = r; d[i + 1] = g; d[i + 2] = b; // Uint8ClampedArray limita a 0–255
    }
  }
  if (a.blur > 0) boxBlur(d, w, h, Math.max(1, Math.round(a.blur / 100 * Math.min(24, Math.max(w, h) / 40))));
  if (a.sharpen > 0) sharpen(d, w, h, a.sharpen);
  return d;
}

/**
 * Preenchimento de uma área (RS-04/05, OCR-05), variante para interfaces: cada píxel é interpolado entre
 * as orlas esquerda/direita e cima/baixo da área (amostradas 1–3 px para fora, para ignorar restos de
 * anti-aliasing), pesando mais a orla mais próxima. Reconstrói exatamente fundos lisos e gradientes
 * lineares. `r` = { x, y, w, h } em píxeis; altera `d` (RGBA `w`×`h`) no próprio array.
 */
export function inpaintRect(d, w, h, r) {
  const x0 = Math.max(0, Math.round(r.x)), y0 = Math.max(0, Math.round(r.y));
  const x1 = Math.min(w, Math.round(r.x + r.w)), y1 = Math.min(h, Math.round(r.y + r.h));
  if (x1 <= x0 || y1 <= y0) return d;
  // Amostra de orla: média dos píxeis a 1–3 px fora da área, na direção dada; null fora da imagem.
  const edge = (x, y, dx, dy) => {
    const vals = [[], [], [], []]; let n = 0;
    for (let k = 0; k < 3; k++) {
      const xx = x + dx * k, yy = y + dy * k;
      if (xx < 0 || yy < 0 || xx >= w || yy >= h) break;
      const i = (yy * w + xx) * 4;
      for (let c = 0; c < 4; c++) vals[c].push(d[i + c]);
      n++;
    }
    // Com 3 amostras, a mediana (ignora um píxel de letra isolado); com menos, a média. Em ambos os
    // casos o valor fica centrado a (n−1)/2 px da primeira amostra: guardar essa posição para interpolar.
    const pick = (v) => (v.length === 3 ? v.slice().sort((p, q) => p - q)[1] : v.reduce((a2, b2) => a2 + b2, 0) / v.length);
    return n ? { c: vals.map(pick), at: (dx ? x : y) + (dx || dy) * (n - 1) / 2 } : null;
  };
  const left = [], right = [], top = [], bottom = [];
  for (let y = y0; y < y1; y++) { left[y] = edge(x0 - 1, y, -1, 0); right[y] = edge(x1, y, 1, 0); }
  for (let x = x0; x < x1; x++) { top[x] = edge(x, y0 - 1, 0, -1); bottom[x] = edge(x, y1, 0, 1); }
  // Numa captura real a orla quase sempre toca em letras ou linhas: cada píxel escuro da orla seria
  // esticado para dentro da área (riscas). Mediana local ao longo de cada orla: tira os traços finos
  // (menos de metade da janela) e mantém fundos lisos e gradientes (a mediana de valores monótonos é o
  // próprio valor).
  const clean = (arr, a0, a1, win = 15) => {
    const half = win >> 1, src = arr.slice(), vals = [[], [], [], []];
    for (let k = a0; k < a1; k++) {
      if (!src[k]) continue;
      for (const v of vals) v.length = 0;
      // Janela simétrica (encolhe junto aos cantos): num gradiente a mediana fica no próprio valor.
      const r = Math.min(half, k - a0, a1 - 1 - k);
      for (let j = k - r; j <= k + r; j++) {
        if (src[j]) for (let c = 0; c < 4; c++) vals[c].push(src[j].c[c]);
      }
      arr[k] = { c: vals.map((v) => { v.sort((p, q) => p - q); return v[v.length >> 1]; }), at: src[k].at };
    }
  };
  clean(left, y0, y1); clean(right, y0, y1); clean(top, x0, x1); clean(bottom, x0, x1);
  // Interpolação linear entre as duas amostras, pela posição real de cada uma (ou a única que existir).
  const mix = (a, b, p) => (a && b ? a.c.map((v, c) => v + (b.c[c] - v) * (p - a.at) / (b.at - a.at)) : (a || b)?.c);
  for (let y = y0; y < y1; y++) {
    for (let x = x0; x < x1; x++) {
      const hz = mix(left[y], right[y], x), vt = mix(top[x], bottom[x], y);
      const dh = Math.min(x - x0 + 1, x1 - x), dv = Math.min(y - y0 + 1, y1 - y);
      const wh = hz ? 1 / dh : 0, wv = vt ? 1 / dv : 0;
      if (!wh && !wv) continue;
      const i = (y * w + x) * 4;
      for (let c = 0; c < 4; c++) d[i + c] = ((hz ? hz[c] * wh : 0) + (vt ? vt[c] * wv : 0)) / (wh + wv);
    }
  }
  return d;
}

/** Varinha mágica (P14): os píxeis ligados ao ponto (x, y) (4 vizinhos) cuja cor difere da dele no
 *  máximo `tol` em cada canal RGBA. Devolve a caixa e a máscara (1 = dentro), do tamanho da caixa, ou
 *  `null` com o ponto fora da imagem. */
export function floodMask(d, w, h, x, y, tol = 32) {
  x = Math.floor(x); y = Math.floor(y);
  if (x < 0 || y < 0 || x >= w || y >= h) return null;
  const i0 = (y * w + x) * 4, r = d[i0], g = d[i0 + 1], b = d[i0 + 2], a = d[i0 + 3];
  const near = (p) => { const i = p * 4; return Math.abs(d[i] - r) <= tol && Math.abs(d[i + 1] - g) <= tol && Math.abs(d[i + 2] - b) <= tol && Math.abs(d[i + 3] - a) <= tol; };
  const inside = new Uint8Array(w * h), stack = [y * w + x];
  inside[y * w + x] = 1;
  let x0 = x, x1 = x, y0 = y, y1 = y;
  while (stack.length) {
    const p = stack.pop(), px = p % w, py = (p - px) / w;
    if (px < x0) x0 = px; if (px > x1) x1 = px; if (py < y0) y0 = py; if (py > y1) y1 = py;
    const visit = (q) => { if (!inside[q] && near(q)) { inside[q] = 1; stack.push(q); } };
    if (px > 0) visit(p - 1);
    if (px < w - 1) visit(p + 1);
    if (py > 0) visit(p - w);
    if (py < h - 1) visit(p + w);
  }
  const bw = x1 - x0 + 1, bh = y1 - y0 + 1, mask = new Uint8Array(bw * bh);
  for (let yy = 0; yy < bh; yy++) mask.set(inside.subarray((y0 + yy) * w + x0, (y0 + yy) * w + x0 + bw), yy * bw);
  return { x: x0, y: y0, w: bw, h: bh, mask };
}

/** Mesma cor em toda a imagem (P24): como `floodMask`, mas todos os píxeis parecidos, ligados ou não. */
export function colorMask(d, w, h, x, y, tol = 32) {
  x = Math.floor(x); y = Math.floor(y);
  if (x < 0 || y < 0 || x >= w || y >= h) return null;
  const i0 = (y * w + x) * 4, r = d[i0], g = d[i0 + 1], b = d[i0 + 2], a = d[i0 + 3];
  const inside = new Uint8Array(w * h);
  let x0 = w, x1 = -1, y0 = h, y1 = -1;
  for (let p = 0, i = 0; p < w * h; p++, i += 4) {
    if (Math.abs(d[i] - r) <= tol && Math.abs(d[i + 1] - g) <= tol && Math.abs(d[i + 2] - b) <= tol && Math.abs(d[i + 3] - a) <= tol) {
      inside[p] = 1;
      const px = p % w, py = (p - px) / w;
      if (px < x0) x0 = px; if (px > x1) x1 = px; if (py < y0) y0 = py; if (py > y1) y1 = py;
    }
  }
  const bw = x1 - x0 + 1, bh = y1 - y0 + 1, mask = new Uint8Array(bw * bh);
  for (let yy = 0; yy < bh; yy++) mask.set(inside.subarray((y0 + yy) * w + x0, (y0 + yy) * w + x0 + bw), yy * bw);
  return { x: x0, y: y0, w: bw, h: bh, mask };
}
