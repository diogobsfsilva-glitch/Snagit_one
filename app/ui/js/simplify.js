// Simplificar (SIM-01/02): converte uma captura de interface num esquema editável. Puro (sem DOM),
// testado em `simplify.test.mjs`.
//
// 1. Paleta: as 4 cores dominantes (k-médias sobre uma amostra, semeado pelas cores mais frequentes);
//    a mais frequente é o fundo.
// 2. Máscara do primeiro plano: píxeis afastados da cor de fundo.
// 3. Blocos: dilatação horizontal (junta as letras de uma linha em palavras e as palavras numa linha)
//    e componentes ligados; o raio depende do nível de detalhe.
// 4. Cada bloco classifica-se pela densidade e pela largura de traço: linha de texto → barra arredondada
//    com a altura da linha; bloco cheio → retângulo cheio; caixa com contorno → retângulo só com
//    contorno, e o interior é simplificado outra vez (até 3 níveis).
// Saída: objetos «rect» do editor, com o índice da cor na paleta (`pi`) para se poder trocar de paleta.

const dist2 = (a, b) => (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2;
export const toHex = (c, alpha = 'FF') => '#' + c.slice(0, 3).map((v) => Math.round(v).toString(16).padStart(2, '0')).join('').toUpperCase() + alpha;
export const fromHex = (h) => { const n = parseInt(String(h).slice(1, 7), 16); return [(n >> 16) & 255, (n >> 8) & 255, n & 255]; };

/** As `k` cores dominantes, da mais para a menos frequente. */
export function palette(img, k = 4) {
  const { data: d, width: w, height: h } = img;
  const step = Math.max(1, Math.floor(Math.sqrt((w * h) / 40000)));
  const counts = new Map();
  const sample = [];
  for (let y = 0; y < h; y += step) for (let x = 0; x < w; x += step) {
    const i = (y * w + x) * 4;
    if (d[i + 3] < 128) continue;
    const c = [d[i], d[i + 1], d[i + 2]];
    sample.push(c);
    const key = (c[0] >> 4) << 8 | (c[1] >> 4) << 4 | (c[2] >> 4);
    const e = counts.get(key) || { n: 0, s: [0, 0, 0] };
    e.n++; e.s[0] += c[0]; e.s[1] += c[1]; e.s[2] += c[2];
    counts.set(key, e);
  }
  // Sementes: baldes mais frequentes, afastados entre si.
  const seeds = [];
  for (const e of [...counts.values()].sort((a, b) => b.n - a.n)) {
    const c = e.s.map((v) => v / e.n);
    if (seeds.every((s) => dist2(s, c) > 45 * 45)) seeds.push(c);
    if (seeds.length === k) break;
  }
  let centers = seeds.length ? seeds : [[255, 255, 255]];
  let sizes = centers.map(() => 0);
  for (let it = 0; it < 6; it++) {
    const acc = centers.map(() => [0, 0, 0, 0]);
    for (const c of sample) {
      let bi = 0, bd = Infinity;
      centers.forEach((m, j) => { const dd = dist2(c, m); if (dd < bd) { bd = dd; bi = j; } });
      const a = acc[bi]; a[0] += c[0]; a[1] += c[1]; a[2] += c[2]; a[3]++;
    }
    centers = acc.map((a, j) => (a[3] ? [a[0] / a[3], a[1] / a[3], a[2] / a[3]] : centers[j]));
    sizes = acc.map((a) => a[3]);
  }
  return centers.map((c, j) => ({ c, n: sizes[j] })).sort((a, b) => b.n - a.n).map((e) => e.c.map(Math.round));
}

const nearest = (pal, c) => { let bi = 0, bd = Infinity; pal.forEach((p, j) => { const dd = dist2(p, c); if (dd < bd) { bd = dd; bi = j; } }); return bi; };

/** Componentes ligados (vizinhança de 4) de uma máscara; devolve caixas {x,y,w,h,n}. */
function components(mask, w, h, x0, y0, x1, y1) {
  const seen = new Uint8Array(w * h), out = [], stack = [];
  for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) {
    const p = y * w + x;
    if (!mask[p] || seen[p]) continue;
    let minx = x, maxx = x, miny = y, maxy = y, n = 0;
    seen[p] = 1; stack.push(p);
    while (stack.length) {
      const q = stack.pop(), qx = q % w, qy = (q / w) | 0;
      n++;
      if (qx < minx) minx = qx; if (qx > maxx) maxx = qx; if (qy < miny) miny = qy; if (qy > maxy) maxy = qy;
      for (const r of [qx > x0 ? q - 1 : -1, qx < x1 - 1 ? q + 1 : -1, qy > y0 ? q - w : -1, qy < y1 - 1 ? q + w : -1]) {
        if (r >= 0 && mask[r] && !seen[r]) { seen[r] = 1; stack.push(r); }
      }
    }
    out.push({ x: minx, y: miny, w: maxx - minx + 1, h: maxy - miny + 1, n });
  }
  return out;
}

/** Dilatação separável: `rx` na horizontal e `ry` na vertical, dentro de uma caixa. */
function dilate(mask, w, h, rx, ry, x0, y0, x1, y1) {
  const tmp = new Uint8Array(w * h), out = new Uint8Array(w * h);
  for (let y = y0; y < y1; y++) {
    let last = -1e9;
    for (let x = x0; x < x1; x++) if (mask[y * w + x]) last = x; else if (x - last <= rx) tmp[y * w + x] = 1;
    last = 1e9;
    for (let x = x1 - 1; x >= x0; x--) if (mask[y * w + x]) { last = x; tmp[y * w + x] = 1; } else if (last - x <= rx) tmp[y * w + x] = 1;
  }
  for (let x = x0; x < x1; x++) {
    let last = -1e9;
    for (let y = y0; y < y1; y++) if (tmp[y * w + x]) { last = y; out[y * w + x] = 1; } else if (y - last <= ry) out[y * w + x] = 1;
    last = 1e9;
    for (let y = y1 - 1; y >= y0; y--) if (tmp[y * w + x]) last = y; else if (last - y <= ry) out[y * w + x] = 1;
  }
  return out;
}

/**
 * Esquema a partir de `img` ({width, height, data RGBA}). `detail` 1 (poucos blocos) a 5 (muitos).
 * Devolve { palette: [4 × [r,g,b]], objects: [rect…] } em píxeis da imagem.
 */
export function simplify(img, { detail = 3 } = {}) {
  const { data: d, width: w, height: h } = img;
  const pal = palette(img, 4);
  const bg = pal[0];
  const fg = new Uint8Array(w * h);
  for (let p = 0, i = 0; p < w * h; p++, i += 4) fg[p] = d[i + 3] > 128 && dist2([d[i], d[i + 1], d[i + 2]], bg) > 38 * 38 ? 1 : 0;
  const rx = [14, 10, 7, 5, 3][Math.min(5, Math.max(1, detail)) - 1];
  const ry = Math.max(1, Math.round(rx / 4));
  const minArea = [60, 40, 24, 12, 6][Math.min(5, Math.max(1, detail)) - 1];
  const objects = [];

  const meanColor = (b) => {
    const s = [0, 0, 0]; let n = 0;
    for (let y = b.y; y < b.y + b.h; y++) for (let x = b.x; x < b.x + b.w; x++) {
      const p = y * w + x;
      if (!fg[p]) continue;
      s[0] += d[p * 4]; s[1] += d[p * 4 + 1]; s[2] += d[p * 4 + 2]; n++;
    }
    return n ? s.map((v) => v / n) : bg;
  };
  const density = (b) => { let n = 0; for (let y = b.y; y < b.y + b.h; y++) for (let x = b.x; x < b.x + b.w; x++) n += fg[y * w + x]; return n / (b.w * b.h); };
  // Fração do contorno da caixa (as 2 linhas/colunas de cada lado) que é primeiro plano.
  const border = (b) => {
    let n = 0, t = 0;
    const at = (x, y) => { t++; n += fg[y * w + x]; };
    for (let x = b.x; x < b.x + b.w; x++) for (const y of [b.y, b.y + 1, b.y + b.h - 2, b.y + b.h - 1]) at(x, y);
    for (let y = b.y; y < b.y + b.h; y++) for (const x of [b.x, b.x + 1, b.x + b.w - 2, b.x + b.w - 1]) at(x, y);
    return n / t;
  };
  // Linhas de texto dentro de uma caixa: perfil horizontal (linhas com primeiro plano).
  const textRows = (b) => {
    const rows = [];
    let start = -1;
    for (let y = b.y; y <= b.y + b.h; y++) {
      let any = 0;
      if (y < b.y + b.h) for (let x = b.x; x < b.x + b.w && !any; x++) any = fg[y * w + x];
      if (any && start < 0) start = y;
      if (!any && start >= 0) { rows.push([start, y]); start = -1; }
    }
    return rows;
  };

  // Caixa justa: só os píxeis reais do primeiro plano dentro do componente dilatado.
  const tight = (b) => {
    let minx = Infinity, miny = Infinity, maxx = -1, maxy = -1;
    for (let y = b.y; y < b.y + b.h; y++) for (let x = b.x; x < b.x + b.w; x++) {
      if (!fg[y * w + x]) continue;
      if (x < minx) minx = x; if (x > maxx) maxx = x; if (y < miny) miny = y; if (y > maxy) maxy = y;
    }
    return maxx < 0 ? null : { x: minx, y: miny, w: maxx - minx + 1, h: maxy - miny + 1 };
  };
  // Cor média do contorno (para as caixas: o interior tem outras coisas).
  const borderColor = (b) => {
    const s2 = [0, 0, 0]; let n = 0;
    const at = (x, y) => { const p = y * w + x; if (fg[p]) { s2[0] += d[p * 4]; s2[1] += d[p * 4 + 1]; s2[2] += d[p * 4 + 2]; n++; } };
    for (let x = b.x; x < b.x + b.w; x++) { at(x, b.y); at(x, b.y + b.h - 1); }
    for (let y = b.y; y < b.y + b.h; y++) { at(b.x, y); at(b.x + b.w - 1, y); }
    return n ? s2.map((v) => v / n) : bg;
  };

  function visit(x0, y0, x1, y1, depth) {
    const dil = dilate(fg, w, h, rx, ry, x0, y0, x1, y1);
    // Maiores primeiro: o que fica dentro de uma caixa é tratado ao simplificar o interior dela.
    const boxes = [];
    const list = components(dil, w, h, x0, y0, x1, y1).map(tight).filter(Boolean).sort((p, q) => q.w * q.h - p.w * p.h);
    for (const b of list) {
      if (b.w * b.h < minArea || b.w < 2 || b.h < 2) continue;
      if (boxes.some((c) => b.x >= c.x && b.y >= c.y && b.x + b.w <= c.x + c.w && b.y + b.h <= c.y + c.h)) continue;
      const dens = density(b);
      if (dens < 0.02) continue;
      const pi = nearest(pal, meanColor(b));
      const big = b.w > 40 && b.h > 30;
      if (dens > 0.8) {
        objects.push({ type: 'rect', x: b.x, y: b.y, w: b.w, h: b.h, pi, role: 'block' });
      } else if (big && border(b) > 0.7 && depth < 3) {
        // Caixa com contorno: o contorno vira retângulo e o interior simplifica-se à parte.
        objects.push({ type: 'rect', x: b.x, y: b.y, w: b.w, h: b.h, pi: nearest(pal, borderColor(b)), role: 'box' });
        boxes.push(b);
        visit(b.x + 3, b.y + 3, b.x + b.w - 3, b.y + b.h - 3, depth + 1);
      } else if (b.h <= 60) {
        // Texto: uma barra por linha, com ~60 % da altura da linha.
        for (const [ya, yb] of textRows(b)) {
          const lh = yb - ya;
          if (lh < 2) continue;
          const bh = Math.max(2, Math.round(lh * 0.6));
          objects.push({ type: 'rect', x: b.x, y: Math.round(ya + (lh - bh) / 2), w: b.w, h: bh, pi, role: 'text' });
        }
      } else {
        // Imagem ou gráfico: bloco translúcido da cor dominante.
        objects.push({ type: 'rect', x: b.x, y: b.y, w: b.w, h: b.h, pi, role: 'image' });
      }
    }
  }
  visit(0, 0, w, h, 0);
  return { palette: pal, objects };
}

/** Objetos do editor a partir do esquema, com uma paleta (pode ser outra) e a opacidade. */
export function toEditorObjects(scheme, { palette: pal = scheme.palette, opacity = 1, showOriginal = false, size } = {}) {
  const hex = (pi, a) => toHex(pal[pi] || pal[pal.length - 1], a);
  const objs = [];
  if (!showOriginal && size) objs.push({ type: 'rect', x: 0, y: 0, w: size[0], h: size[1], stroke: { color: hex(0, '00'), width: 1, dash: 'solid' }, fill: hex(0), radius: 0, shadow: false, opacity: 1, simplify: 'cover' });
  for (const o of scheme.objects) {
    const base = { type: 'rect', x: o.x, y: o.y, w: o.w, h: o.h, shadow: false, opacity, simplify: o.role, pi: o.pi };
    if (o.role === 'box') objs.push({ ...base, stroke: { color: hex(o.pi), width: 2, dash: 'solid' }, fill: null, radius: 6 });
    else if (o.role === 'text') objs.push({ ...base, stroke: { color: hex(o.pi, '00'), width: 1, dash: 'solid' }, fill: hex(o.pi), radius: Math.round(o.h / 2) });
    else if (o.role === 'image') objs.push({ ...base, stroke: { color: hex(o.pi), width: 2, dash: 'solid' }, fill: hex(o.pi, '55'), radius: 4 });
    else objs.push({ ...base, stroke: { color: hex(o.pi, '00'), width: 1, dash: 'solid' }, fill: hex(o.pi), radius: 4 });
  }
  return objs;
}
