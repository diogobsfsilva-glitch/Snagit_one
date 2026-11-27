// Processamento de píxeis do fundo (FX-04/05/06). Puro: recebe e devolve RGBA (Uint8ClampedArray),
// sem DOM, para se poder testar em Node (`pixels.test.mjs`).
//
// Parâmetros (`page.background.adjust`), todos opcionais; os neutros não alteram nada:
//   brightness, contrast, saturation  0–200 (100 = neutro)
//   grayscale, invert                 booleanos
//   sepia, blur, sharpen              0–100 (intensidade)
//   replace                           [{ from: '#RRGGBB', to: '#RRGGBBAA', tol: 0–100 }]  (FX-05)
// Ordem: substituição (sobre as cores originais) → tom/cor → sépia → desfoque → nitidez.

export const NEUTRAL = { brightness: 100, contrast: 100, saturation: 100, grayscale: false, invert: false, sepia: 0, blur: 0, sharpen: 0, replace: [] };

export function isNeutral(a) {
  if (!a) return true;
  return Object.keys(NEUTRAL).every((k) => (k === 'replace' ? !(a.replace && a.replace.length) : (a[k] ?? NEUTRAL[k]) === NEUTRAL[k]));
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

/** Aplica os ajustes a `d` (RGBA de `w`×`h`), no próprio array. */
export function processPixels(d, w, h, adj) {
  const a = { ...NEUTRAL, ...adj };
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
