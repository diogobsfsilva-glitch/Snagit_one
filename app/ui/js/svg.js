// Exportação SVG (OUT-01): o fundo e os objetos que só existem em raster ficam numa imagem PNG
// embutida; as anotações e os efeitos simples são vetoriais (editáveis noutros programas).
//
// Ordem de empilhamento preservada: tudo até ao último objeto só-raster (ocultar, lupa, imagem,
// cursor) entra na imagem de base; daí para cima, tudo é vetorial. As arestas (rasgada, ondulada,
// esbatida), a perspetiva e a dobra de página não têm equivalente vetorial simples: nesse caso a
// página inteira vai em raster.
import { compose, layoutText } from './render.js';
import { arrowGeom, contentSize } from './model.js';

// `patch` (apagar, mover inteligente): preenchimento calculado dos píxeis, só em raster.
const RASTER = new Set(['blur', 'magnify', 'image', 'cursor', 'patch', 'clear', 'fill']);
// O destaque com desfoque mexe nos píxeis de baixo: só existe em raster.
const isRaster = (o) => RASTER.has(o.type) || (o.type === 'spotlight' && o.blur > 0);
const FONT = 'system-ui, -apple-system, "Segoe UI", sans-serif';
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const n = (v) => Math.round(v * 100) / 100;

/** '#RRGGBBAA' → atributos de cor + opacidade (compatível com editores que não leem 8 dígitos). */
function paint(hex, attr) {
  if (!hex) return `${attr}="none"`;
  const m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(hex);
  if (!m) return `${attr}="${esc(hex)}"`;
  const a = m[2] ? parseInt(m[2], 16) / 255 : 1;
  return `${attr}="#${m[1]}"${a < 1 ? ` ${attr}-opacity="${n(a)}"` : ''}`;
}
// Sublinhado e rasurado (P21) em SVG.
const deco = (f) => (f.underline || f.strike ? ` text-decoration="${[f.underline && 'underline', f.strike && 'line-through'].filter(Boolean).join(' ')}"` : '');
const dashArr = (s) => (s.dash === 'dash' ? ` stroke-dasharray="${n(s.width * 2.2)} ${n(s.width * 1.6)}"` : s.dash === 'dot' ? ` stroke-dasharray="${n(s.width * 0.1)} ${n(s.width * 2)}"` : '');

function shape(sh, x, y, w, h, attrs) {
  if (sh === 'ellipse') return `<ellipse cx="${n(x + w / 2)}" cy="${n(y + h / 2)}" rx="${n(Math.abs(w / 2))}" ry="${n(Math.abs(h / 2))}" ${attrs}/>`;
  const r = sh === 'rounded' ? Math.min(Math.abs(w), Math.abs(h)) * 0.18 : 0;
  return `<rect x="${n(x)}" y="${n(y)}" width="${n(w)}" height="${n(h)}"${r ? ` rx="${n(r)}"` : ''} ${attrs}/>`;
}
function shapePathD(sh, x, y, w, h) {
  if (sh === 'ellipse') {
    const rx = Math.abs(w / 2), ry = Math.abs(h / 2), cx = x + w / 2, cy = y + h / 2;
    return `M${n(cx - rx)} ${n(cy)}a${n(rx)} ${n(ry)} 0 1 0 ${n(rx * 2)} 0a${n(rx)} ${n(ry)} 0 1 0 ${n(-rx * 2)} 0Z`;
  }
  const r = sh === 'rounded' ? Math.min(Math.abs(w), Math.abs(h)) * 0.18 : 0;
  if (!r) return `M${n(x)} ${n(y)}h${n(w)}v${n(h)}h${n(-w)}Z`;
  return `M${n(x + r)} ${n(y)}h${n(w - 2 * r)}a${n(r)} ${n(r)} 0 0 1 ${n(r)} ${n(r)}v${n(h - 2 * r)}a${n(r)} ${n(r)} 0 0 1 ${n(-r)} ${n(r)}h${n(-(w - 2 * r))}a${n(r)} ${n(r)} 0 0 1 ${n(-r)} ${n(-r)}v${n(-(h - 2 * r))}a${n(r)} ${n(r)} 0 0 1 ${n(r)} ${n(-r)}Z`;
}

function textLines(lines, x, y0, lh, size, anchor, fill, outline, k) {
  // `outline`: falso, verdadeiro (preto a 80 %) ou o próprio texto, com `outlineColor` e `outlineWidth` (P24).
  const stroke = outline ? ` ${paint(outline.outlineColor || '#000000CC', 'stroke')} stroke-width="${n(outline.outlineWidth || Math.max(2 * k, size / 7))}" paint-order="stroke" stroke-linejoin="round"` : '';
  return lines.map((l, i) => `<text x="${n(x)}" y="${n(y0 + i * lh + (lh - size) / 2)}" dominant-baseline="text-before-edge" text-anchor="${anchor}" ${fill}${stroke} xml:space="preserve">${esc(l)}</text>`).join('');
}

function objectSvg(o, page, ctx) {
  const k = page.pixelScale || 1, op = o.opacity ?? 1;
  const g = (inner, shadow = false) => `<g${op < 1 ? ` opacity="${n(op)}"` : ''}${shadow ? ' filter="url(#sombra)"' : ''}>${inner}</g>`;
  switch (o.type) {
    case 'arrow': case 'line': {
      const s = o.stroke, ag = arrowGeom(o, k), [sx, sy, ex, ey] = ag.line;
      const tip = (hd) => hd.kind === 'dot' ? `<circle cx="${n(hd.x)}" cy="${n(hd.y)}" r="${n(hd.r)}" ${paint(s.color, 'fill')}/>`
        : `<path d="M${hd.pts.map(([px, py]) => `${n(px)} ${n(py)}`).join('L')}${hd.kind === 'open' ? `" fill="none" ${paint(s.color, 'stroke')} stroke-width="${n(s.width)}" stroke-linecap="round" stroke-linejoin="round"` : `Z" ${paint(s.color, 'fill')}`}/>`;
      return g(`<line x1="${n(sx)}" y1="${n(sy)}" x2="${n(ex)}" y2="${n(ey)}" ${paint(s.color, 'stroke')} stroke-width="${n(s.width)}" stroke-linecap="round"${dashArr(s)}/>`
        + ag.heads.map(tip).join(''), o.shadow);
    }
    case 'rect': case 'ellipse': {
      const s = o.stroke, sh = o.type === 'ellipse' ? 'ellipse' : 'rect';
      const r = o.type === 'rect' && o.radius > 0 ? Math.min(o.radius, Math.abs(o.w) / 2, Math.abs(o.h) / 2) : 0;
      const attrs = `${paint(o.fill, 'fill')} ${s.width > 0 ? `${paint(s.color, 'stroke')} stroke-width="${n(s.width)}"${dashArr(s)}` : ''}`;
      if (o.type === 'rect' && o.pts?.length > 2) {
        return g(`<polygon points="${o.pts.map(([u, v]) => `${n(o.x + u * o.w)},${n(o.y + v * o.h)}`).join(' ')}" stroke-linejoin="round" ${attrs}/>`, o.shadow);
      }
      const el = sh === 'rect' ? `<rect x="${n(Math.min(o.x, o.x + o.w))}" y="${n(Math.min(o.y, o.y + o.h))}" width="${n(Math.abs(o.w))}" height="${n(Math.abs(o.h))}"${r ? ` rx="${n(r)}"` : ''} ${attrs}/>` : shape('ellipse', o.x, o.y, o.w, o.h, attrs);
      return g(el, o.shadow);
    }
    case 'highlight':
      return `<rect x="${n(o.x)}" y="${n(o.y)}" width="${n(o.w)}" height="${n(o.h)}" ${paint(o.color, 'fill')} opacity="${n(o.opacity ?? 0.5)}" style="mix-blend-mode:multiply"/>`;
    case 'step': {
      const size = o.r * (o.label.length > 2 ? 0.8 : 1.05);
      return g(o.shape === 'square' ? `<rect x="${n(o.x - o.r)}" y="${n(o.y - o.r)}" width="${n(o.r * 2)}" height="${n(o.r * 2)}" rx="${n(o.r * 0.25)}" ${paint(o.color, 'fill')}/>` : `<circle cx="${n(o.x)}" cy="${n(o.y)}" r="${n(o.r)}" ${paint(o.color, 'fill')}/>`, o.shadow)
        + `<text x="${n(o.x)}" y="${n(o.y + o.r * 0.05)}" text-anchor="middle" dominant-baseline="central" font-family='${FONT}' font-weight="700" font-size="${n(size)}" ${paint(o.textColor, 'fill')}>${esc(o.label)}</text>`;
    }
    case 'pen': {
      const p = o.points;
      if (p.length < 2) return '';
      let d = `M${n(p[0][0])} ${n(p[0][1])}`;
      for (let i = 1; i < p.length - 1; i++) d += `Q${n(p[i][0])} ${n(p[i][1])} ${n((p[i][0] + p[i + 1][0]) / 2)} ${n((p[i][1] + p[i + 1][1]) / 2)}`;
      d += `L${n(p[p.length - 1][0])} ${n(p[p.length - 1][1])}`;
      return g(`<path d="${d}" fill="none" ${paint(o.stroke.color, 'stroke')} stroke-width="${n(o.stroke.width)}" stroke-linecap="round" stroke-linejoin="round"${dashArr(o.stroke)}${o.marker ? ' style="mix-blend-mode:multiply"' : ''}/>`);
    }
    case 'spotlight': {
      const [cw, ch] = contentSize(page);
      return `<path d="M${-cw} ${-ch}h${cw * 3}v${ch * 3}h${-cw * 3}Z${o.pts ? `M${o.pts.map(([u, v]) => `${n(o.x + u * o.w)} ${n(o.y + v * o.h)}`).join('L')}Z` : shapePathD(o.shape, o.x, o.y, o.w, o.h)}" fill="${(o.dimColor || '#000000').slice(0, 7)}" fill-opacity="${n(o.dim ?? 0.55)}" fill-rule="evenodd"/>`;
    }
    case 'callout': {
      const { x, y, w, h } = o, [tx, ty] = o.tail, cx = x + w / 2, cy = y + h / 2;
      const ang = Math.atan2(ty - cy, tx - cx), base = Math.max(10 * k, Math.min(w, h) * 0.22) * (o.tailWidth ?? 1);
      const bx = Math.cos(ang + Math.PI / 2) * base / 2, by = Math.sin(ang + Math.PI / 2) * base / 2;
      let out = g(shape(o.shape, x, y, w, h, paint(o.fill, 'fill')) + `<path d="M${n(cx + bx)} ${n(cy + by)}L${n(tx)} ${n(ty)}L${n(cx - bx)} ${n(cy - by)}Z" ${paint(o.fill, 'fill')}/>`, o.shadow);
      if (o.stroke?.width > 0) out += shape(o.shape, x, y, w, h, `fill="none" ${paint(o.stroke.color, 'stroke')} stroke-width="${n(o.stroke.width)}"`);
      if (o.text) {
        const pad = o.font.size * 0.6;
        const { lines, lh } = layoutText(ctx, { ...o, x: x + pad, w: Math.max(o.font.size, w - pad * 2), background: null, outline: false });
        const anchor = o.align === 'left' ? 'start' : o.align === 'right' ? 'end' : 'middle';
        const ax = o.align === 'left' ? x + pad : o.align === 'right' ? x + w - pad : cx;
        out += `<g font-family='${esc(o.font.family)}, ${FONT}' font-size="${n(o.font.size)}" font-weight="${o.font.bold ? 700 : 400}"${o.font.italic ? ' font-style="italic"' : ''}${deco(o.font)}>`
          + textLines(lines, ax, o.valign === 'top' ? y + pad : o.valign === 'bottom' ? y + h - pad - lines.length * lh : cy - lines.length * lh / 2, lh, o.font.size, anchor, paint(o.color, 'fill'), false, k) + '</g>';
      }
      return g(out);
    }
    case 'text': {
      const { lines, lh, padX } = layoutText(ctx, o);
      const anchor = o.align === 'center' ? 'middle' : o.align === 'right' ? 'end' : 'start';
      const ax = o.align === 'center' ? o.x + o._mw / 2 : o.align === 'right' ? o.x + o._mw - padX : o.x + padX;
      const top = o.y + (o.background ? o.font.size * 0.15 : 0);
      const bg = o.background ? `<rect x="${n(o.x)}" y="${n(o.y)}" width="${n(o._mw)}" height="${n(o._mh)}" rx="${n(o.font.size * 0.25)}" ${paint(o.background, 'fill')}/>` : '';
      return g(bg + `<g font-family='${esc(o.font.family)}, ${FONT}' font-size="${n(o.font.size)}" font-weight="${o.font.bold ? 700 : 400}"${o.font.italic ? ' font-style="italic"' : ''}${deco(o.font)}>`
        + textLines(lines, ax, top, lh, o.font.size, anchor, paint(o.color, 'fill'), o.outline && o, k) + '</g>');
    }
    default: return '';
  }
}

function rotationTransform(page) {
  const [W, H] = page.size;
  return page.rotation === 90 ? `translate(${W} 0) rotate(90)` : page.rotation === 180 ? `translate(${W} ${H}) rotate(180)` : page.rotation === 270 ? `translate(0 ${H}) rotate(-90)` : '';
}

const pngData = (canvas) => canvas.toDataURL('image/png');

/** Gera o SVG da página. `meta`: { title } opcional. */
export function renderSvg(page, images, meta = {}) {
  const [W, H] = page.size, k = page.pixelScale || 1, os = page.outputScale || 1;
  const header = (w, h, body, defs = '') => `<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="${n(w * os)}" height="${n(h * os)}" viewBox="0 0 ${n(w)} ${n(h)}">
<title>${esc(meta.title || 'Recorte')}</title><desc>Recorte</desc>
<defs><filter id="sombra" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="${n(1.5 * k)}" dy="${n(2 * k)}" stdDeviation="${n(3 * k)}" flood-color="#000000" flood-opacity="0.35"/></filter>${defs}</defs>
${body}
</svg>`;

  // Arestas: sem equivalente vetorial → página inteira em raster (ainda assim um SVG válido).
  if (page.effects.some((e) => e.type === 'edge' || e.type === 'perspective' || e.type === 'curl' || e.type === 'reflection') || (page.canvas?.fill && !/00$/i.test(page.canvas.fill))) {
    const { canvas } = compose(page, images);
    return header(canvas.width, canvas.height, `<image width="${canvas.width}" height="${canvas.height}" href="${pngData(canvas)}"/>`);
  }

  // Base raster: fundo + objetos até ao último só-raster (inclusive).
  let last = -1;
  page.objects.forEach((o, i) => { if (isRaster(o)) last = i; });
  const basePage = { ...page, objects: page.objects.slice(0, last + 1), effects: [] };
  const { canvas: base } = compose(basePage, images, { effects: false });
  const mctx = document.createElement('canvas').getContext('2d');
  const vector = page.objects.slice(last + 1).map((o) => objectSvg(structuredClone(o), page, mctx)).join('\n');
  const rot = rotationTransform(page);
  let body = `<image width="${W}" height="${H}" href="${pngData(base)}"/>\n<g${rot ? ` transform="${rot}"` : ''}>\n${vector}\n</g>`;
  let w = W, h = H, defs = '';

  // Efeitos vetoriais, pela mesma ordem do raster: marca de água, legenda, borda, sombra.
  const fx = (t) => page.effects.find((e) => e.type === t);
  const wm = fx('watermark');
  if (wm?.text) {
    const size = wm.size || Math.round(Math.max(18, Math.min(w, h) / 14));
    mctx.font = `700 ${size}px ${FONT}`;
    const tw = mctx.measureText(wm.text).width, m = size * 0.8;
    const attrs = `font-family='${FONT}' font-weight="700" font-size="${size}" ${paint(wm.color || '#FFFFFFFF', 'fill')} stroke="#000000" stroke-opacity="0.5" stroke-width="${n(Math.max(1, size / 16))}" paint-order="stroke" dominant-baseline="central"`;
    let marks = '';
    if (wm.position === 'tile') {
      const step = tw + size * 3;
      for (let y = -h; y < h * 2; y += size * 4) for (let x = -w; x < w * 2; x += step) marks += `<text x="${n(x)}" y="${n(y)}" ${attrs}>${esc(wm.text)}</text>`;
      marks = `<g transform="rotate(${n(-22.5)})">${marks}</g>`;
    } else {
      const [x, y] = wm.position === 'center' ? [(w - tw) / 2, h / 2] : [w - tw - m, h - size * 0.9];
      marks = `<text x="${n(x)}" y="${n(y)}" ${attrs}>${esc(wm.text)}</text>`;
    }
    defs += `<clipPath id="pagina"><rect width="${w}" height="${h}"/></clipPath>`;
    body += `\n<g opacity="${n(wm.opacity ?? 0.25)}" clip-path="url(#pagina)">${marks}</g>`;
  }
  const cap = fx('caption');
  if (cap?.text) {
    const size = cap.size || Math.round(Math.max(14 * k, w / 70)), band = Math.round(size * 2.2), top = cap.position === 'top';
    const textX = cap.align === 'center' ? w / 2 : size * 0.8;
    body = `<g${top ? ` transform="translate(0 ${band})"` : ''}>${body}</g>\n<rect x="0" y="${top ? 0 : h}" width="${w}" height="${band}" ${paint(cap.background || '#FFFFFFFF', 'fill')}/>`
      + `<text x="${n(textX)}" y="${n((top ? 0 : h) + band / 2)}" text-anchor="${cap.align === 'center' ? 'middle' : 'start'}" dominant-baseline="central" font-family='${FONT}' font-size="${size}" ${paint(cap.color || '#1C2024FF', 'fill')}>${esc(cap.text)}</text>`;
    h += band;
  }
  const border = fx('border');
  if (border?.width > 0) {
    const s = border.width;
    body = `<rect width="${w + s * 2}" height="${h + s * 2}" ${paint(border.color, 'fill')}/>\n<g transform="translate(${s} ${s})">${body}</g>`;
    w += s * 2; h += s * 2;
  }
  const shadow = fx('shadow');
  if (shadow) {
    const m = Math.ceil(shadow.blur + Math.max(Math.abs(shadow.dx), Math.abs(shadow.dy)));
    const c = /rgba?\(([^)]+)\)/.exec(shadow.color || '');
    const [r, gg, b, a] = c ? c[1].split(',').map(Number) : [0, 0, 0, 0.45];
    defs += `<filter id="sombra-pagina" x="-50%" y="-50%" width="200%" height="200%"><feDropShadow dx="${shadow.dx}" dy="${shadow.dy}" stdDeviation="${n(shadow.blur / 2)}" flood-color="rgb(${r},${gg},${b})" flood-opacity="${a ?? 1}"/></filter>`;
    body = `<g transform="translate(${m} ${m})" filter="url(#sombra-pagina)">${body}</g>`;
    w += m * 2; h += m * 2;
  }
  return header(w, h, body, defs);
}
