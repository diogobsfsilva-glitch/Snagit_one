// Renderização da página: o mesmo código serve o ecrã, a exportação e as miniaturas (WYSIWYG).
//
// Espaços de coordenadas:
//   conteúdo  — onde vivem os objetos (antes da rotação); o fundo está em background.at
//   página    — conteúdo rodado (page.rotation ∈ {0,90,180,270}); tamanho = page.size
//   composto  — página + efeitos não destrutivos (borda, sombra), deslocada por `pad`
import { contentSize } from './model.js';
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
  for (const o of page.objects) if (o.asset) names.add(o.asset);
  const images = new Map();
  await Promise.all([...names].map(async (n) => images.set(n, await loadAsset(n))));
  await ensureFlipped(page, images);
  return images;
}

// Espelhar (RS-01) é um parâmetro do fundo: o original nunca muda; a versão espelhada vive em memória.
const flipKey = (page) => {
  const f = page.background.flip || {};
  return f.h || f.v ? `${page.background.asset}#${f.h ? 'h' : ''}${f.v ? 'v' : ''}` : page.background.asset;
};
export const backgroundOf = (page, images) => images.get(flipKey(page)) || images.get(page.background.asset);
export async function ensureFlipped(page, images) {
  const key = flipKey(page);
  if (images.has(key)) return;
  const src = images.get(page.background.asset);
  if (!src) return;
  const f = page.background.flip, c = document.createElement('canvas');
  c.width = src.width; c.height = src.height;
  const x = c.getContext('2d');
  x.translate(f.h ? c.width : 0, f.v ? c.height : 0);
  x.scale(f.h ? -1 : 1, f.v ? -1 : 1);
  x.drawImage(src, 0, 0);
  images.set(key, await createImageBitmap(c));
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

/** Margem total acrescentada pelos efeitos (para mapear o ponteiro). */
export function effectsPad(page) {
  let pad = 0;
  for (const e of page.effects) {
    if (e.type === 'border') pad += e.width;
    if (e.type === 'shadow') pad += e.blur + Math.max(Math.abs(e.dx), Math.abs(e.dy));
  }
  return pad;
}

/**
 * Compõe a página completa num canvas. `skip` permite esconder um objeto (ex.: texto em edição).
 * Devolve { canvas, pad }.
 */
export function compose(page, images, { skip = null, effects = true } = {}) {
  const [W, H] = page.size;
  const pageCanvas = tmp(0, W, H);
  const ctx = pageCanvas.getContext('2d');
  ctx.save();
  applyRotation(ctx, page);
  const bg = backgroundOf(page, images);
  const [ax, ay] = page.background.at;
  if (bg) ctx.drawImage(bg, ax, ay);
  const k = page.pixelScale || 1;
  for (const o of page.objects) if (o !== skip && o.id !== skip?.id) drawObject(ctx, o, images, page, k);
  ctx.restore();
  if (!effects || !page.effects.length) return { canvas: pageCanvas, pad: 0 };

  let cur = pageCanvas, pad = 0, slot = 1;
  for (const e of page.effects) {
    if (e.type === 'border' && e.width > 0) {
      const c = tmp(slot++, cur.width + e.width * 2, cur.height + e.width * 2), x = c.getContext('2d');
      x.fillStyle = e.color; x.fillRect(0, 0, c.width, c.height);
      x.clearRect(e.width, e.width, cur.width, cur.height);
      x.drawImage(cur, e.width, e.width);
      cur = c; pad += e.width;
    } else if (e.type === 'shadow') {
      const m = Math.ceil(e.blur + Math.max(Math.abs(e.dx), Math.abs(e.dy)));
      const c = tmp(slot++, cur.width + m * 2, cur.height + m * 2), x = c.getContext('2d');
      x.shadowColor = e.color; x.shadowBlur = e.blur; x.shadowOffsetX = e.dx; x.shadowOffsetY = e.dy;
      x.drawImage(cur, m, m);
      cur = c; pad += m;
    }
  }
  return { canvas: cur, pad };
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
      const s = o.stroke, [x1, y1] = o.a, [x2, y2] = o.b;
      const ang = Math.atan2(y2 - y1, x2 - x1), head = Math.max(10 * k, s.width * 3.2);
      withShadow(ctx, o.shadow, k);
      ctx.strokeStyle = ctx.fillStyle = s.color; ctx.lineWidth = s.width; dash(ctx, s);
      const end = o.heads?.end === 'arrow', start = o.heads?.start === 'arrow';
      const ex = end ? x2 - Math.cos(ang) * head * .75 : x2, ey = end ? y2 - Math.sin(ang) * head * .75 : y2;
      const sx = start ? x1 + Math.cos(ang) * head * .75 : x1, sy = start ? y1 + Math.sin(ang) * head * .75 : y1;
      ctx.beginPath(); ctx.moveTo(sx, sy); ctx.lineTo(ex, ey); ctx.stroke();
      ctx.setLineDash([]);
      const headAt = (px, py, a) => {
        ctx.beginPath(); ctx.moveTo(px, py);
        ctx.lineTo(px - head * Math.cos(a - .42), py - head * Math.sin(a - .42));
        ctx.lineTo(px - head * Math.cos(a + .42), py - head * Math.sin(a + .42));
        ctx.closePath(); ctx.fill();
      };
      if (end) headAt(x2, y2, ang);
      if (start) headAt(x1, y1, ang + Math.PI);
      break;
    }
    case 'rect': case 'ellipse': {
      const { x, y, w, h } = o, s = o.stroke;
      ctx.beginPath();
      if (o.type === 'ellipse') ctx.ellipse(x + w / 2, y + h / 2, Math.abs(w / 2), Math.abs(h / 2), 0, 0, Math.PI * 2);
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
    case 'step': {
      withShadow(ctx, o.shadow, k);
      ctx.fillStyle = o.color; ctx.beginPath(); ctx.arc(o.x, o.y, o.r, 0, Math.PI * 2); ctx.fill();
      ctx.shadowColor = 'transparent';
      ctx.fillStyle = o.textColor; ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
      ctx.font = `700 ${o.r * (o.label.length > 2 ? .8 : 1.05)}px system-ui, -apple-system, "Segoe UI", sans-serif`;
      ctx.fillText(o.label, o.x, o.y + o.r * .05);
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

function drawBlur(ctx, o, images, page) {
  const x = Math.round(Math.min(o.x, o.x + o.w)), y = Math.round(Math.min(o.y, o.y + o.h));
  const w = Math.round(Math.abs(o.w)), h = Math.round(Math.abs(o.h));
  if (w < 2 || h < 2) return;
  if (o.mode === 'solid') { ctx.fillStyle = o.color; ctx.fillRect(x, y, w, h); return; }
  const bg = backgroundOf(page, images);
  if (!bg) return;
  const [ax, ay] = page.background.at;
  const f = Math.max(2, o.strength);
  const sw = Math.max(1, Math.round(w / f)), sh = Math.max(1, Math.round(h / f));
  const small = tmp(8, sw, sh), sx = small.getContext('2d');
  sx.imageSmoothingEnabled = o.mode === 'blur';
  sx.drawImage(bg, x - ax, y - ay, w, h, 0, 0, sw, sh);
  ctx.save();
  ctx.beginPath(); ctx.rect(x, y, w, h); ctx.clip();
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
    if (o.outline) { ctx.lineWidth = Math.max(2 * k, o.font.size / 7); ctx.strokeStyle = 'rgba(0,0,0,.8)'; ctx.strokeText(l, ax, y); }
    ctx.fillStyle = o.color; ctx.fillText(l, ax, y);
  });
}
