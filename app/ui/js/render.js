// Renderização da página: o mesmo código serve o ecrã, a exportação e as miniaturas (WYSIWYG).
//
// Espaços de coordenadas:
//   conteúdo  — onde vivem os objetos (antes da rotação); o fundo está em background.at
//   página    — conteúdo rodado (page.rotation ∈ {0,90,180,270}); tamanho = page.size
//   composto  — página + efeitos não destrutivos (borda, sombra), deslocada por `pad`
import { processPixels, isNeutral, inpaintRect } from './pixels.js';
import { arrowGeom, contentSize } from './model.js';
import { loadAsset } from './api.js';

const pool = [];
const tmp = (i, w, h) => {
  const c = (pool[i] ??= document.createElement('canvas'));
  if (c.width !== w || c.height !== h) { c.width = w; c.height = h; } else c.getContext('2d').clearRect(0, 0, w, h);
  return c;
};

/** Carrega todos os recursos de que a página precisa. */
export async function ensureAssets(page) {
  const names = new Set([page.background.asset]);
  for (const o of page.objects) { if (o.asset) names.add(o.asset); if (o.mask) names.add(o.mask); }
  const images = new Map();
  await Promise.all([...names].map(async (n) => images.set(n, await loadAsset(n))));
  await ensureDerived(page, images);
  return images;
}

// Espelhar (RS-01) e ajuste de cor (FX-04) são parâmetros do fundo: o original nunca muda; a versão
// derivada é gerada em memória a partir dele e guardada em cache pela combinação de parâmetros.
// Os ajustes (cor, substituição de cor, filtros) estão em pixels.js, testável fora do browser.
const derivedKey = (page) => {
  const f = page.background.flip || {}, a = page.background.adjust;
  if (!f.h && !f.v && isNeutral(a)) return page.background.asset;
  return `${page.background.asset}#${f.h ? 'h' : ''}${f.v ? 'v' : ''}#${isNeutral(a) ? '' : JSON.stringify(a)}`;
};
export const backgroundOf = (page, images) => images.get(derivedKey(page)) || images.get(page.background.asset);
export async function ensureDerived(page, images) {
  const key = derivedKey(page);
  if (images.has(key)) return;
  const src = images.get(page.background.asset);
  if (!src) return;
  const f = page.background.flip || {}, c = document.createElement('canvas');
  c.width = src.width; c.height = src.height;
  const x = c.getContext('2d', { willReadFrequently: true });
  x.translate(f.h ? c.width : 0, f.v ? c.height : 0);
  x.scale(f.h ? -1 : 1, f.v ? -1 : 1);
  x.drawImage(src, 0, 0);
  const a = page.background.adjust;
  if (!isNeutral(a)) adjustPixels(x, c.width, c.height, a);
  images.set(key, await createImageBitmap(c));
}
export const ensureFlipped = ensureDerived; // compatibilidade

/** Ajustes do fundo (FX-04/05/06) aplicados a um contexto 2D: ver pixels.js. */
export function adjustPixels(ctx, w, h, a) {
  const img = ctx.getImageData(0, 0, w, h);
  processPixels(img.data, w, h, a);
  ctx.putImageData(img, 0, 0);
}

/** Retângulo do conteúdo útil (sem margens uniformes) de um bitmap, em coordenadas do bitmap (RS-06). */
export function trimBounds(bitmap, tolerance = 10) {
  const c = document.createElement('canvas'); c.width = bitmap.width; c.height = bitmap.height;
  const x = c.getContext('2d', { willReadFrequently: true }); x.drawImage(bitmap, 0, 0);
  const { data: d, width: w, height: h } = x.getImageData(0, 0, c.width, c.height);
  const ref = [d[0], d[1], d[2], d[3]];
  const differs = (i) => Math.abs(d[i] - ref[0]) > tolerance || Math.abs(d[i + 1] - ref[1]) > tolerance
    || Math.abs(d[i + 2] - ref[2]) > tolerance || Math.abs(d[i + 3] - ref[3]) > tolerance;
  let top = h, left = w, right = -1, bottom = -1;
  for (let y = 0; y < h; y++) for (let xx = 0; xx < w; xx++) {
    if (differs((y * w + xx) * 4)) { if (y < top) top = y; if (y > bottom) bottom = y; if (xx < left) left = xx; if (xx > right) right = xx; }
  }
  return right < 0 ? null : { x: left, y: top, w: right - left + 1, h: bottom - top + 1 };
}

export function rotatePoint(page, [x, y]) {
  const [cw, ch] = contentSize(page);
  switch (page.rotation) {
    case 90: return [ch - y, x];
    case 180: return [cw - x, ch - y];
    case 270: return [y, cw - x];
    default: return [x, y];
  }
}
export function unrotatePoint(page, [X, Y]) {
  const [cw, ch] = contentSize(page);
  switch (page.rotation) {
    case 90: return [Y, ch - X];
    case 180: return [cw - X, ch - Y];
    case 270: return [cw - Y, X];
    default: return [X, Y];
  }
}
function applyRotation(ctx, page) {
  const [W, H] = page.size;
  if (page.rotation === 90) { ctx.translate(W, 0); ctx.rotate(Math.PI / 2); }
  else if (page.rotation === 180) { ctx.translate(W, H); ctx.rotate(Math.PI); }
  else if (page.rotation === 270) { ctx.translate(0, H); ctx.rotate(-Math.PI / 2); }
}

// Ordem fixa dos efeitos de página (independente da ordem em que foram ligados).
const EFFECT_ORDER = ['watermark', 'caption', 'edge', 'border', 'curl', 'perspective', 'reflection', 'shadow'];
export const GEOMETRIC = new Set(['curl', 'perspective']);

/**
 * Compõe a página completa num canvas. `skip` permite esconder um objeto (ex.: texto em edição).
 * Devolve { canvas, ox, oy } — deslocamento da página dentro do resultado (para mapear o ponteiro).
 */
export function compose(page, images, { skip = null, effects = true, geometric = true } = {}) {
  const [W, H] = page.size;
  const pageCanvas = tmp(0, W, H);
  const ctx = pageCanvas.getContext('2d');
  ctx.save();
  applyRotation(ctx, page);
  const bg = backgroundOf(page, images);
  const [ax, ay] = page.background.at;
  // Cor da tela (P16): por baixo da imagem, à volta dela quando a tela é maior.
  const fill = page.canvas?.fill;
  if (fill && !/00$/i.test(fill)) { const [cw, ch] = contentSize(page); ctx.fillStyle = fill; ctx.fillRect(0, 0, cw, ch); }
  if (bg) ctx.drawImage(bg, ax, ay);
  const k = page.pixelScale || 1;
  for (const o of page.objects) if (o !== skip && o.id !== skip?.id) drawObject(ctx, o, images, page, k);
  ctx.restore();
  if (!effects || !page.effects.length) return { canvas: pageCanvas, ox: 0, oy: 0, pad: 0 };

  let cur = pageCanvas, ox = 0, oy = 0, slot = 1;
  // `geometric: false` (editor): sem perspetiva nem dobra, para o ponteiro mapear exatamente.
  const list = [...page.effects].filter((e) => geometric || !GEOMETRIC.has(e.type)).sort((a, b) => EFFECT_ORDER.indexOf(a.type) - EFFECT_ORDER.indexOf(b.type));
  for (const e of list) {
    if (e.type === 'watermark' && e.text) {
      drawWatermark(cur.getContext('2d'), cur.width, cur.height, e);
    } else if (e.type === 'caption' && e.text) {
      const size = e.size || Math.round(Math.max(14 * k, cur.width / 70)), band = Math.round(size * 2.2);
      const c = tmp(slot++, cur.width, cur.height + band), x = c.getContext('2d');
      const top = e.position === 'top';
      x.fillStyle = e.background || '#FFFFFFFF'; x.fillRect(0, top ? 0 : cur.height, c.width, band);
      x.drawImage(cur, 0, top ? band : 0);
      x.fillStyle = e.color || '#1C2024FF'; x.font = `${size}px system-ui, -apple-system, "Segoe UI", sans-serif`;
      x.textBaseline = 'middle'; x.textAlign = e.align === 'center' ? 'center' : 'left';
      x.fillText(e.text, e.align === 'center' ? c.width / 2 : size * 0.8, (top ? 0 : cur.height) + band / 2, c.width - size * 1.6);
      if (top) oy += band;
      cur = c;
    } else if (e.type === 'edge') {
      const c = tmp(slot++, cur.width, cur.height);
      applyEdge(c.getContext('2d'), cur, e, k);
      cur = c;
    } else if (e.type === 'border' && e.width > 0) {
      const c = tmp(slot++, cur.width + e.width * 2, cur.height + e.width * 2), x = c.getContext('2d');
      // A borda segue a silhueta (ex.: arestas rasgadas): pinta-se a silhueta alargada e o conteúdo por cima.
      x.fillStyle = e.color; x.fillRect(0, 0, c.width, c.height);
      x.globalCompositeOperation = 'destination-in';
      const s = e.width;
      for (const [dx, dy] of [[0, 0], [2, 0], [0, 2], [2, 2], [1, 0], [0, 1], [2, 1], [1, 2]]) x.drawImage(cur, dx * s, dy * s);
      x.globalCompositeOperation = 'source-over';
      x.drawImage(cur, s, s);
      cur = c; ox += s; oy += s;
    } else if (e.type === 'curl') {
      const c = tmp(slot++, cur.width, cur.height);
      drawCurl(c.getContext('2d'), cur, e);
      cur = c;
    } else if (e.type === 'perspective' && e.amount) {
      const r = drawPerspective(cur, e, tmp(slot++, 1, 1));
      ox = ox * r.sx + r.dx; oy = oy * r.sy + r.dy; // o ponteiro deixa de mapear exatamente: aproximação
      cur = r.canvas;
    } else if (e.type === 'reflection') {
      // Reflexo (P16): a imagem invertida por baixo, a desvanecer (altura e opacidade em %).
      const rh = Math.max(1, Math.round(cur.height * (e.height ?? 35) / 100)), gap = Math.round(e.gap ?? 0);
      const c = tmp(slot++, cur.width, cur.height + gap + rh), x = c.getContext('2d');
      x.drawImage(cur, 0, 0);
      const r = tmp(slot++, cur.width, rh), rx = r.getContext('2d');
      rx.save(); rx.translate(0, rh); rx.scale(1, -1); rx.drawImage(cur, 0, cur.height - rh, cur.width, rh, 0, 0, cur.width, rh); rx.restore();
      const g = rx.createLinearGradient(0, 0, 0, rh);
      g.addColorStop(0, `rgba(0,0,0,${(e.opacity ?? 35) / 100})`); g.addColorStop(1, 'rgba(0,0,0,0)');
      rx.globalCompositeOperation = 'destination-in'; rx.fillStyle = g; rx.fillRect(0, 0, cur.width, rh); rx.globalCompositeOperation = 'source-over';
      x.drawImage(r, 0, cur.height + gap);
      cur = c;
    } else if (e.type === 'shadow') {
      const m = Math.ceil(e.blur + Math.max(Math.abs(e.dx), Math.abs(e.dy)));
      const c = tmp(slot++, cur.width + m * 2, cur.height + m * 2), x = c.getContext('2d');
      x.shadowColor = e.color; x.shadowBlur = e.blur; x.shadowOffsetX = e.dx; x.shadowOffsetY = e.dy;
      x.drawImage(cur, m, m);
      cur = c; ox += m; oy += m;
    }
  }
  return { canvas: cur, ox, oy, pad: ox };
}

function drawWatermark(ctx, w, h, e) {
  const size = e.size || Math.round(Math.max(18, Math.min(w, h) / 14));
  ctx.save();
  ctx.globalAlpha = e.opacity ?? 0.25;
  ctx.fillStyle = e.color || '#FFFFFFFF';
  ctx.strokeStyle = 'rgba(0,0,0,.5)'; ctx.lineWidth = Math.max(1, size / 16);
  ctx.font = `700 ${size}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  ctx.textBaseline = 'middle';
  if (e.position === 'tile') {
    ctx.rotate(-Math.PI / 8);
    const step = ctx.measureText(e.text).width + size * 3;
    for (let y = -h; y < h * 2; y += size * 4) for (let x = -w; x < w * 2; x += step) { ctx.strokeText(e.text, x, y); ctx.fillText(e.text, x, y); }
  } else {
    const tw = ctx.measureText(e.text).width, m = size * 0.8;
    const [x, y] = e.position === 'center' ? [(w - tw) / 2, h / 2] : [w - tw - m, h - size * 0.9];
    ctx.strokeText(e.text, x, y); ctx.fillText(e.text, x, y);
  }
  ctx.restore();
}

/**
 * Perspetiva / inclinação (FX-07). `style`: 'perspective' (trapézio, como se a imagem rodasse em torno
 * de um eixo) ou 'skew' (paralelogramo). `axis`: 'y' (roda na vertical: um lado mais baixo) ou 'x'.
 * `amount`: −60…60 (graus aproximados). Desenha por faixas de 1 px; o resto fica transparente.
 */
function drawPerspective(src, e, out) {
  const w = src.width, h = src.height, a = Math.max(-60, Math.min(60, e.amount)) * Math.PI / 180;
  const vertical = (e.axis || 'y') === 'y';
  if (e.style === 'skew') {
    const k = Math.tan(a) * 0.5, extra = Math.ceil(Math.abs(k) * (vertical ? w : h));
    out.width = w + (vertical ? 0 : extra); out.height = h + (vertical ? extra : 0);
    const x = out.getContext('2d');
    x.clearRect(0, 0, out.width, out.height);
    if (vertical) x.setTransform(1, k, 0, 1, 0, k < 0 ? extra : 0);
    else x.setTransform(1, 0, k, 1, k < 0 ? extra : 0, 0);
    x.drawImage(src, 0, 0);
    x.setTransform(1, 0, 0, 1, 0, 0);
    return { canvas: out, sx: 1, sy: 1, dx: 0, dy: 0 };
  }
  // Trapézio: o lado que «se afasta» encolhe até (1 − 0,45·|sin a|) e a largura total por cos a.
  const far = 1 - 0.45 * Math.abs(Math.sin(a)), span = Math.max(0.35, Math.cos(a));
  const L = vertical ? w : h, S = vertical ? h : w, outL = Math.max(1, Math.round(L * span));
  out.width = vertical ? outL : w; out.height = vertical ? h : outL;
  const x = out.getContext('2d');
  x.clearRect(0, 0, out.width, out.height);
  x.imageSmoothingQuality = 'high';
  for (let i = 0; i < outL; i++) {
    // Mapeamento projetivo: na saída, t ∈ [0,1] a partir do lado perto; na origem, u = t·f / (1 − t·(1 − f)),
    // e a altura nesse ponto é 1/z(u), com z a ir de 1 (perto) a 1/f (longe).
    const t = i / Math.max(1, outL - 1), tn = a >= 0 ? t : 1 - t;
    const u = tn * far / (1 - tn * (1 - far)), scale = 1 / (1 + (1 / far - 1) * u);
    const srcPos = Math.min(L - 1, Math.max(0, Math.round((a >= 0 ? u : 1 - u) * (L - 1))));
    const len = S * scale, off = (S - len) / 2;
    if (vertical) x.drawImage(src, srcPos, 0, 1, h, i, off, 1, len);
    else x.drawImage(src, 0, srcPos, w, 1, off, i, len, 1);
  }
  return { canvas: out, sx: vertical ? span : 1, sy: vertical ? 1 : span, dx: 0, dy: 0 };
}

/** Dobra de página (FX-08): o canto escolhido dobra-se para dentro, com sombreado. */
function drawCurl(ctx, src, e) {
  const w = src.width, h = src.height, s = Math.max(12, Math.min(w, h) * Math.max(5, Math.min(45, e.size || 18)) / 100);
  const corner = e.corner || 'br';
  const sx = corner.includes('r') ? -1 : 1, sy = corner.includes('b') ? -1 : 1;
  const cx = corner.includes('r') ? w : 0, cy = corner.includes('b') ? h : 0;
  const p1 = [cx + sx * s, cy], p2 = [cx, cy + sy * s];
  ctx.clearRect(0, 0, w, h);
  // Página sem o triângulo do canto.
  ctx.save();
  ctx.beginPath(); ctx.moveTo(0, 0); ctx.lineTo(w, 0); ctx.lineTo(w, h); ctx.lineTo(0, h); ctx.closePath();
  ctx.moveTo(cx, cy); ctx.lineTo(p1[0], p1[1]); ctx.lineTo(p2[0], p2[1]); ctx.closePath();
  ctx.clip('evenodd');
  ctx.drawImage(src, 0, 0);
  ctx.restore();
  // Aba dobrada: o reflexo do canto sobre a diagonal p1–p2 (o verso da folha, claro e sombreado).
  const fx = cx + sx * s, fy = cy + sy * s;
  ctx.save();
  ctx.shadowColor = 'rgba(0,0,0,.35)'; ctx.shadowBlur = s * 0.25; ctx.shadowOffsetX = -sx * s * 0.06; ctx.shadowOffsetY = -sy * s * 0.06;
  ctx.beginPath(); ctx.moveTo(p1[0], p1[1]); ctx.lineTo(fx, fy); ctx.lineTo(p2[0], p2[1]); ctx.closePath();
  const g = ctx.createLinearGradient((p1[0] + p2[0]) / 2, (p1[1] + p2[1]) / 2, fx, fy);
  g.addColorStop(0, '#d9dddc'); g.addColorStop(0.55, '#f4f6f5'); g.addColorStop(1, '#ffffff');
  ctx.fillStyle = g; ctx.fill();
  ctx.restore();
  ctx.save();
  ctx.strokeStyle = 'rgba(0,0,0,.18)'; ctx.lineWidth = 1;
  ctx.beginPath(); ctx.moveTo(p1[0], p1[1]); ctx.lineTo(p2[0], p2[1]); ctx.stroke();
  ctx.restore();
}

/** Arestas (FX-03): rasgada, ondulada ou esbatida, nos lados escolhidos. */
function applyEdge(ctx, src, e, k) {
  const w = src.width, h = src.height, size = Math.max(6, (e.size || 14) * k);
  const sides = new Set(e.sides && e.sides.length ? e.sides : ['top', 'right', 'bottom', 'left']);
  ctx.clearRect(0, 0, w, h);
  if (e.style === 'fade') {
    ctx.drawImage(src, 0, 0);
    ctx.globalCompositeOperation = 'destination-out';
    const f = size * 3;
    const fade = (x0, y0, x1, y1, rx, ry, rw, rh) => {
      const g = ctx.createLinearGradient(x0, y0, x1, y1);
      g.addColorStop(0, 'rgba(0,0,0,1)'); g.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = g; ctx.fillRect(rx, ry, rw, rh);
    };
    if (sides.has('top')) fade(0, 0, 0, f, 0, 0, w, f);
    if (sides.has('bottom')) fade(0, h, 0, h - f, 0, h - f, w, f);
    if (sides.has('left')) fade(0, 0, f, 0, 0, 0, f, h);
    if (sides.has('right')) fade(w, 0, w - f, 0, w - f, 0, f, h);
    ctx.globalCompositeOperation = 'source-over';
    return;
  }
  // Contorno pelos 4 lados; nos lados escolhidos, dentes (rasgado, pseudoaleatório estável) ou ondas.
  let seed = 7;
  const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  const wave = e.style === 'wave';
  const pts = [];
  const side = (name, x0, y0, x1, y1, nx, ny) => {
    const len = Math.hypot(x1 - x0, y1 - y0), n = Math.max(1, Math.round(len / (wave ? size / 2 : size * 0.9)));
    for (let i = 0; i <= n; i++) {
      const t = i / n;
      const d = !sides.has(name) ? 0 : wave ? (Math.sin((t * len) / (size * 2) * Math.PI * 2) + 1) / 2 * size : rnd() * size;
      pts.push([x0 + (x1 - x0) * t + nx * d, y0 + (y1 - y0) * t + ny * d]);
    }
  };
  side('top', 0, 0, w, 0, 0, 1); side('right', w, 0, w, h, -1, 0);
  side('bottom', w, h, 0, h, 0, -1); side('left', 0, h, 0, 0, 1, 0);
  ctx.save(); ctx.beginPath();
  pts.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
  ctx.closePath(); ctx.clip(); ctx.drawImage(src, 0, 0); ctx.restore();
}

/** Exporta a página composta à escala de saída, como Blob PNG. */
export async function renderPng(page, images, scale = page.outputScale || 1) {
  const { canvas } = compose(page, images);
  const out = document.createElement('canvas');
  out.width = Math.max(1, Math.round(canvas.width * scale));
  out.height = Math.max(1, Math.round(canvas.height * scale));
  const x = out.getContext('2d');
  x.imageSmoothingQuality = 'high';
  x.drawImage(canvas, 0, 0, out.width, out.height);
  return new Promise((ok) => out.toBlob(ok, 'image/png'));
}

/** Miniatura PNG (lado maior ≤ max) para a biblioteca. */
export async function renderThumbnail(page, images, max = 320) {
  const { canvas } = compose(page, images);
  const s = Math.min(1, max / Math.max(canvas.width, canvas.height));
  const out = document.createElement('canvas');
  out.width = Math.max(1, Math.round(canvas.width * s));
  out.height = Math.max(1, Math.round(canvas.height * s));
  const x = out.getContext('2d');
  x.imageSmoothingQuality = 'high';
  x.drawImage(canvas, 0, 0, out.width, out.height);
  return new Promise((ok) => out.toBlob(ok, 'image/png'));
}

// --- objetos -------------------------------------------------------------------------------------
function withShadow(ctx, on, k) {
  if (!on) return;
  ctx.shadowColor = 'rgba(0,0,0,.35)'; ctx.shadowBlur = 6 * k; ctx.shadowOffsetX = 1.5 * k; ctx.shadowOffsetY = 2 * k;
}

function dash(ctx, s) { ctx.setLineDash(s.dash === 'dash' ? [s.width * 2.2, s.width * 1.6] : s.dash === 'dot' ? [s.width * .1, s.width * 2] : []); }

export function drawObject(ctx, o, images, page, k = 1) {
  ctx.save();
  ctx.globalAlpha = o.opacity ?? 1;
  ctx.lineCap = 'round'; ctx.lineJoin = 'round';
  switch (o.type) {
    case 'arrow': case 'line': {
      const s = o.stroke, g = arrowGeom(o, k), [sx, sy, ex, ey] = g.line;
      withShadow(ctx, o.shadow, k);
      ctx.strokeStyle = ctx.fillStyle = s.color; ctx.lineWidth = s.width; dash(ctx, s);
      ctx.beginPath(); ctx.moveTo(sx, sy); ctx.lineTo(ex, ey); ctx.stroke();
      ctx.setLineDash([]);
      for (const hd of g.heads) {
        ctx.beginPath();
        if (hd.kind === 'dot') { ctx.arc(hd.x, hd.y, hd.r, 0, Math.PI * 2); ctx.fill(); continue; }
        hd.pts.forEach(([px, py], i) => ctx[i ? 'lineTo' : 'moveTo'](px, py));
        if (hd.kind === 'open') ctx.stroke(); else { ctx.closePath(); ctx.fill(); }
      }
      break;
    }
    case 'rect': case 'ellipse': {
      const { x, y, w, h } = o, s = o.stroke;
      ctx.beginPath();
      if (o.type === 'ellipse') ctx.ellipse(x + w / 2, y + h / 2, Math.abs(w / 2), Math.abs(h / 2), 0, 0, Math.PI * 2);
      else if (o.pts) { o.pts.forEach(([u, v], i) => ctx[i ? 'lineTo' : 'moveTo'](x + u * w, y + v * h)); ctx.closePath(); }
      else if (o.radius > 0 && ctx.roundRect) ctx.roundRect(x, y, w, h, Math.min(o.radius, Math.abs(w) / 2, Math.abs(h) / 2));
      else ctx.rect(x, y, w, h);
      withShadow(ctx, o.shadow, k);
      if (o.fill) { ctx.fillStyle = o.fill; ctx.fill(); ctx.shadowColor = 'transparent'; }
      if (s.width > 0) { ctx.strokeStyle = s.color; ctx.lineWidth = s.width; dash(ctx, s); ctx.stroke(); }
      break;
    }
    case 'highlight':
      ctx.globalCompositeOperation = 'multiply'; ctx.globalAlpha = o.opacity ?? .5;
      ctx.fillStyle = o.color; ctx.fillRect(o.x, o.y, o.w, o.h);
      break;
    case 'blur': drawBlur(ctx, o, images, page); break;
    case 'patch': drawPatch(ctx, o, images, page); break;
    case 'fill': {
      // Balde de tinta (P15): a máscara da zona pintada com a cor.
      const m = images.get(o.mask); if (!m) break;
      const t = tmp(13, Math.max(1, Math.round(o.w)), Math.max(1, Math.round(o.h))), tc = t.getContext('2d');
      tc.drawImage(m, 0, 0, t.width, t.height);
      tc.globalCompositeOperation = 'source-in'; tc.fillStyle = o.color; tc.fillRect(0, 0, t.width, t.height); tc.globalCompositeOperation = 'source-over';
      ctx.drawImage(t, o.x, o.y);
      break;
    }
    case 'clear': {
      // Zona transparente (P14): retira o que já está desenhado; fica no início dos objetos, só tira o fundo.
      ctx.globalCompositeOperation = 'destination-out';
      if (o.points) {
        // Borracha (P15): o traço, com pontas redondas (um clique só apaga um círculo).
        if (o.cap === 'square') { ctx.lineCap = 'square'; ctx.lineJoin = 'miter'; } else ctx.lineCap = ctx.lineJoin = 'round'; // ponta quadrada (P24)
        ctx.lineWidth = o.width; ctx.strokeStyle = '#000';
        ctx.beginPath(); o.points.forEach(([x, y], i) => ctx[i ? 'lineTo' : 'moveTo'](x, y));
        if (o.points.length === 1) ctx.lineTo(o.points[0][0] + 0.01, o.points[0][1]);
        ctx.stroke(); break;
      }
      if (o.mask) { const m = images.get(o.mask); if (m) ctx.drawImage(m, o.x, o.y, o.w, o.h); break; }
      ctx.beginPath();
      if (o.pts) { o.pts.forEach(([u, v], i) => ctx[i ? 'lineTo' : 'moveTo'](o.x + u * o.w, o.y + v * o.h)); ctx.closePath(); }
      else if (o.shape === 'ellipse') ctx.ellipse(o.x + o.w / 2, o.y + o.h / 2, o.w / 2, o.h / 2, 0, 0, Math.PI * 2);
      else ctx.rect(o.x, o.y, o.w, o.h);
      ctx.fill();
      break;
    }
    case 'step': {
      withShadow(ctx, o.shadow, k);
      ctx.fillStyle = o.color; ctx.beginPath();
      if (o.shape === 'square') ctx.roundRect(o.x - o.r, o.y - o.r, o.r * 2, o.r * 2, o.r * .25); else ctx.arc(o.x, o.y, o.r, 0, Math.PI * 2);
      ctx.fill();
      ctx.shadowColor = 'transparent';
      ctx.fillStyle = o.textColor; ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
      ctx.font = `700 ${o.r * (o.label.length > 2 ? .8 : 1.05)}px system-ui, -apple-system, "Segoe UI", sans-serif`;
      ctx.fillText(o.label, o.x, o.y + o.r * .05);
      break;
    }
    case 'pen': {
      const p = o.points;
      if (p.length < 2) break;
      if (o.marker) ctx.globalCompositeOperation = 'multiply'; // realce à mão livre (P24)
      ctx.strokeStyle = o.stroke.color; ctx.lineWidth = o.stroke.width; dash(ctx, o.stroke);
      ctx.beginPath(); ctx.moveTo(p[0][0], p[0][1]);
      for (let i = 1; i < p.length - 1; i++) {
        const mx = (p[i][0] + p[i + 1][0]) / 2, my = (p[i][1] + p[i + 1][1]) / 2;
        ctx.quadraticCurveTo(p[i][0], p[i][1], mx, my);
      }
      ctx.lineTo(p[p.length - 1][0], p[p.length - 1][1]);
      ctx.stroke();
      break;
    }
    case 'callout': drawCallout(ctx, o, k); break;
    case 'magnify': {
      const bg = backgroundOf(page, images);
      if (!bg) break;
      const [ax, ay] = page.background.at, s = Math.max(1.1, o.scale);
      const cx = o.x + o.w / 2, cy = o.y + o.h / 2, sw = o.w / s, sh = o.h / s;
      ctx.save();
      shapePath(ctx, o.shape, o.x, o.y, o.w, o.h);
      withShadow(ctx, o.shadow, k);
      ctx.fillStyle = '#000'; ctx.fill(); ctx.shadowColor = 'transparent';
      ctx.clip();
      ctx.drawImage(bg, cx - sw / 2 - ax, cy - sh / 2 - ay, sw, sh, o.x, o.y, o.w, o.h);
      ctx.restore();
      if (o.stroke.width > 0) { shapePath(ctx, o.shape, o.x, o.y, o.w, o.h); ctx.strokeStyle = o.stroke.color; ctx.lineWidth = o.stroke.width; ctx.stroke(); }
      break;
    }
    case 'spotlight': {
      const [cw, ch] = contentSize(page);
      const outside = () => {
        ctx.beginPath(); ctx.rect(-cw, -ch, cw * 3, ch * 3);
        if (o.pts) { o.pts.forEach(([u, v], i) => ctx[i ? 'lineTo' : 'moveTo'](o.x + u * o.w, o.y + v * o.h)); ctx.closePath(); } // polígono
        else shapePath(ctx, o.shape, o.x, o.y, o.w, o.h, true);
      };
      if (o.blur > 0) {
        // Desfoca o que já está desenhado (fundo e objetos de baixo) fora da forma: cópia reduzida da
        // tela, ampliada outra vez por baixo da máscara (como o «ocultar», sem `ctx.filter`).
        const c = ctx.canvas, m = ctx.getTransform(), f = Math.max(2, o.blur * Math.hypot(m.a, m.b)); // força em píxeis da captura, com qualquer zoom
        const sw = Math.max(1, Math.round(c.width / f)), sh = Math.max(1, Math.round(c.height / f));
        const small = tmp(10, sw, sh), sx = small.getContext('2d');
        sx.imageSmoothingEnabled = true; sx.drawImage(c, 0, 0, sw, sh);
        const s2 = tmp(11, Math.max(1, sw >> 1), Math.max(1, sh >> 1));
        s2.getContext('2d').drawImage(small, 0, 0, s2.width, s2.height);
        sx.clearRect(0, 0, sw, sh); sx.drawImage(s2, 0, 0, sw, sh);
        ctx.save(); outside(); ctx.clip('evenodd');
        ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.imageSmoothingEnabled = true; ctx.drawImage(small, 0, 0, c.width, c.height);
        ctx.restore();
      }
      if ((o.dim ?? 0.55) > 0) { ctx.fillStyle = (o.dimColor || '#000000').slice(0, 7); ctx.globalAlpha = o.dim ?? 0.55; outside(); ctx.fill('evenodd'); }
      break;
    }
    case 'text': drawText(ctx, o, k); break;
    case 'image': case 'cursor': {
      const img = images.get(o.asset);
      if (img) ctx.drawImage(img, o.x, o.y, o.w, o.h);
      break;
    }
  }
  ctx.restore();
}

/**
 * Preenchimento (RS-04/05, OCR-05): a área é reconstruída a partir das orlas do fundo (pixels.js).
 * Não destrutivo: guarda-se só o retângulo; o resultado fica em cache por fundo e posição.
 */
const patchCache = new Map();
function drawPatch(ctx, o, images, page) {
  const bg = backgroundOf(page, images); if (!bg) return;
  const [ax, ay] = page.background.at, m = 3;
  const x = Math.round(Math.min(o.x, o.x + o.w)), y = Math.round(Math.min(o.y, o.y + o.h));
  const w = Math.round(Math.abs(o.w)), h = Math.round(Math.abs(o.h));
  if (w < 1 || h < 1) return;
  const bx = x - ax, by = y - ay;
  const ex0 = Math.max(0, bx - m), ey0 = Math.max(0, by - m), ex1 = Math.min(bg.width, bx + w + m), ey1 = Math.min(bg.height, by + h + m);
  if (ex1 <= ex0 || ey1 <= ey0) return;
  const key = `${derivedKey(page)}|${x},${y},${w},${h}`;
  let c = patchCache.get(key);
  if (!c) {
    c = document.createElement('canvas'); c.width = ex1 - ex0; c.height = ey1 - ey0;
    const cx = c.getContext('2d', { willReadFrequently: true });
    cx.drawImage(bg, -ex0, -ey0);
    const img = cx.getImageData(0, 0, c.width, c.height);
    inpaintRect(img.data, c.width, c.height, { x: bx - ex0, y: by - ey0, w, h });
    cx.putImageData(img, 0, 0);
    if (patchCache.size > 64) patchCache.clear();
    patchCache.set(key, c);
  }
  // Máscara (varinha mágica, P14): só os píxeis marcados dentro da caixa.
  if (o.mask) {
    const m = images.get(o.mask); if (!m) return;
    const t = tmp(12, w, h), tc = t.getContext('2d');
    tc.drawImage(c, bx - ex0, by - ey0, w, h, 0, 0, w, h);
    tc.globalCompositeOperation = 'destination-in'; tc.drawImage(m, 0, 0, w, h); tc.globalCompositeOperation = 'source-over';
    ctx.drawImage(t, x, y);
    return;
  }
  // Forma da zona apagada: retângulo, elipse ou pontos (polígono ou mão livre) dentro da caixa.
  ctx.save(); ctx.beginPath();
  if (o.pts) { o.pts.forEach(([u, v], i) => ctx[i ? 'lineTo' : 'moveTo'](o.x + u * o.w, o.y + v * o.h)); ctx.closePath(); }
  else if (o.shape === 'ellipse') ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
  else ctx.rect(x, y, w, h);
  ctx.clip();
  ctx.drawImage(c, bx - ex0, by - ey0, w, h, x, y, w, h);
  ctx.restore();
}

function drawBlur(ctx, o, images, page) {
  const x = Math.round(Math.min(o.x, o.x + o.w)), y = Math.round(Math.min(o.y, o.y + o.h));
  const w = Math.round(Math.abs(o.w)), h = Math.round(Math.abs(o.h));
  if (w < 2 || h < 2) return;
  const area = () => { ctx.beginPath(); if (o.shape === 'ellipse') ctx.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2); else ctx.rect(x, y, w, h); }; // oval (P24)
  if (o.mode === 'solid') { ctx.fillStyle = o.color; area(); ctx.fill(); return; }
  const bg = backgroundOf(page, images);
  if (!bg) return;
  const [ax, ay] = page.background.at;
  const f = Math.max(2, o.strength);
  const sw = Math.max(1, Math.round(w / f)), sh = Math.max(1, Math.round(h / f));
  const small = tmp(8, sw, sh), sx = small.getContext('2d');
  sx.imageSmoothingEnabled = o.mode === 'blur';
  sx.drawImage(bg, x - ax, y - ay, w, h, 0, 0, sw, sh);
  ctx.save();
  area(); ctx.clip();
  ctx.imageSmoothingEnabled = o.mode === 'blur';
  if (o.mode === 'blur') {
    // Duas passagens de redução/ampliação dão um desfoque suave e funcionam em todos os WebViews.
    const s2 = tmp(9, Math.max(1, sw >> 1), Math.max(1, sh >> 1)), x2 = s2.getContext('2d');
    x2.drawImage(small, 0, 0, s2.width, s2.height);
    sx.clearRect(0, 0, sw, sh); sx.drawImage(s2, 0, 0, sw, sh);
  }
  ctx.drawImage(small, x, y, w, h);
  ctx.restore();
}

/** Quebra o texto em linhas (por \n e, se w > 0, por largura) e guarda as medidas no objeto. */
export function layoutText(ctx, o) {
  const f = o.font;
  ctx.font = `${f.italic ? 'italic ' : ''}${f.bold ? 700 : 400} ${f.size}px ${f.family}, -apple-system, "Segoe UI", sans-serif`;
  const lines = [];
  for (const para of (o.text || ' ').split('\n')) {
    if (!o.w) { lines.push(para); continue; }
    let line = '';
    for (const word of para.split(/(\s+)/)) {
      const test = line + word;
      if (line && ctx.measureText(test).width > o.w - f.size * .6) { lines.push(line.trimEnd()); line = word.trimStart(); }
      else line = test;
    }
    lines.push(line);
  }
  const lh = f.size * 1.25, padX = o.background ? f.size * .35 : 0;
  o._mw = Math.ceil(o.w || Math.max(...lines.map((l) => ctx.measureText(l).width), f.size) + padX * 2);
  o._mh = Math.ceil(lines.length * lh + (o.background ? f.size * .3 : 0));
  return { lines, lh, padX };
}

/** Sublinhado e rasurado (P21): um traço por baixo ou a meio de cada linha, da largura do texto. */
function decorate(ctx, o, line, ax, y) {
  const f = o.font; if (!f.underline && !f.strike) return;
  const w = ctx.measureText(line).width, align = ctx.textAlign;
  const x0 = align === 'center' ? ax - w / 2 : align === 'right' ? ax - w : ax;
  ctx.save(); ctx.strokeStyle = o.color; ctx.lineWidth = Math.max(1, f.size / 14); ctx.setLineDash([]);
  for (const at of [f.underline && 0.95, f.strike && 0.55].filter(Boolean)) { ctx.beginPath(); ctx.moveTo(x0, y + f.size * at); ctx.lineTo(x0 + w, y + f.size * at); ctx.stroke(); }
  ctx.restore();
}

function drawText(ctx, o, k) {
  const { lines, lh, padX } = layoutText(ctx, o);
  if (o.background) {
    ctx.fillStyle = o.background;
    if (ctx.roundRect) { ctx.beginPath(); ctx.roundRect(o.x, o.y, o._mw, o._mh, o.font.size * .25); ctx.fill(); }
    else ctx.fillRect(o.x, o.y, o._mw, o._mh);
  }
  ctx.textBaseline = 'top';
  ctx.textAlign = o.align || 'left';
  const ax = o.align === 'center' ? o.x + o._mw / 2 : o.align === 'right' ? o.x + o._mw - padX : o.x + padX;
  const top = o.y + (o.background ? o.font.size * .15 : 0);
  lines.forEach((l, i) => {
    const y = top + i * lh + (lh - o.font.size) / 2;
    if (o.outline) { ctx.lineWidth = o.outlineWidth || Math.max(2 * k, o.font.size / 7); ctx.strokeStyle = o.outlineColor || 'rgba(0,0,0,.8)'; ctx.strokeText(l, ax, y); }
    ctx.fillStyle = o.color; ctx.fillText(l, ax, y);
    decorate(ctx, o, l, ax, y);
  });
}

function shapePath(ctx, shape, x, y, w, h, keep = false) {
  if (!keep) ctx.beginPath();
  if (shape === 'ellipse') { ctx.moveTo(x + w, y + h / 2); ctx.ellipse(x + w / 2, y + h / 2, Math.abs(w / 2), Math.abs(h / 2), 0, 0, Math.PI * 2); }
  else if (shape === 'rounded' && ctx.roundRect) ctx.roundRect(x, y, w, h, Math.min(Math.abs(w), Math.abs(h)) * 0.18);
  else ctx.rect(x, y, w, h);
}

/** Balão (TL-05): corpo + cauda até ao ponto `tail` + texto centrado com quebra de linha. */
function drawCallout(ctx, o, k) {
  const { x, y, w, h } = o, [tx, ty] = o.tail, cx = x + w / 2, cy = y + h / 2;
  const ang = Math.atan2(ty - cy, tx - cx), base = Math.max(10 * k, Math.min(w, h) * 0.22) * (o.tailWidth ?? 1);
  const bx = Math.cos(ang + Math.PI / 2) * base / 2, by = Math.sin(ang + Math.PI / 2) * base / 2;
  ctx.save();
  withShadow(ctx, o.shadow, k);
  ctx.fillStyle = o.fill;
  shapePath(ctx, o.shape, x, y, w, h); ctx.fill();
  ctx.beginPath(); ctx.moveTo(cx + bx, cy + by); ctx.lineTo(tx, ty); ctx.lineTo(cx - bx, cy - by); ctx.closePath(); ctx.fill();
  ctx.restore();
  if (o.stroke?.width > 0) {
    ctx.save(); ctx.strokeStyle = o.stroke.color; ctx.lineWidth = o.stroke.width;
    shapePath(ctx, o.shape, x, y, w, h); ctx.stroke(); ctx.restore();
  }
  if (!o.text) return;
  const pad = o.font.size * 0.6;
  const inner = { ...o, x: x + pad, w: Math.max(o.font.size, w - pad * 2), background: null, outline: false };
  const { lines, lh } = layoutText(ctx, inner);
  // Alinhamento vertical (P21): em cima, ao meio (omissão) ou em baixo do balão.
  const total = lines.length * lh, top = o.valign === 'top' ? y + pad : o.valign === 'bottom' ? y + h - pad - total : cy - total / 2;
  ctx.save();
  ctx.fillStyle = o.color; ctx.textBaseline = 'top';
  ctx.textAlign = o.align || 'center';
  const axx = o.align === 'left' ? x + pad : o.align === 'right' ? x + w - pad : cx;
  lines.forEach((l, i) => { const ly = top + i * lh + (lh - o.font.size) / 2; ctx.fillText(l, axx, ly); decorate(ctx, o, l, axx, ly); });
  ctx.restore();
}
