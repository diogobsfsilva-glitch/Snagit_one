// Modelo da página (subconjunto editável do formato .rcx) e histórico de desfazer/refazer.
//
// Página: { id, size:[w,h], pixelScale, background:{asset,size:[w,h],at:[x,y]}, crop, rotation,
//           outputScale, objects:[…], effects:[…], counters:{…} }
// Objetos (coordenadas no «espaço do conteúdo», antes da rotação):
//   arrow|line  { a:[x,y], b:[x,y], stroke:{color,width,dash}, heads:{start,end}, shadow, opacity }
//   rect|ellipse{ x,y,w,h, stroke, fill, radius, shadow, opacity }
//   text        { x,y,w, text, font:{family,size,bold,italic}, color, background, outline, align }
//   highlight   { x,y,w,h, color, opacity }
//   blur        { x,y,w,h, mode:'pixelate'|'blur'|'solid', strength, color }
//   step        { x,y, r, label, seq:'numeric'|'lower'|'upper', color, textColor, shadow }
//   image|cursor{ x,y,w,h, asset, hotspot? }
//   callout     { x,y,w,h, tail:[x,y], shape:'rounded'|'ellipse'|'rect', fill, stroke, text, font, color, align, shadow }
//   magnify     { x,y,w,h, scale, shape:'ellipse'|'rect', stroke, shadow }
//   pen         { points:[[x,y]…], stroke, opacity }
//   spotlight   { x,y,w,h, shape:'rounded'|'ellipse', dim }

import { t } from './i18n.js';

export const uid = () => (crypto.randomUUID ? crypto.randomUUID() : Math.random().toString(36).slice(2));

export function normalizePage(p) {
  const page = structuredClone(p);
  page.background = { at: [0, 0], ...page.background };
  page.objects ??= [];
  page.effects ??= [];
  page.counters ??= { 'step.numeric': 1, 'step.lower': 1, 'step.upper': 1 };
  page.rotation ??= 0;
  page.outputScale ??= 1;
  page.size ??= page.background.size;
  for (const o of page.objects) o.id ??= uid();
  return page;
}

/** Tamanho do conteúdo (antes da rotação). */
export function contentSize(page) {
  const [w, h] = page.size;
  return page.rotation % 180 === 0 ? [w, h] : [h, w];
}

// --- sequências de passos (TL-09) ----------------------------------------------------------------
const LETTERS = 'abcdefghijklmnopqrstuvwxyz';
export function stepLabel(seq, n) {
  if (seq === 'lower' || seq === 'upper') {
    let s = '', i = n - 1;
    do { s = LETTERS[i % 26] + s; i = Math.floor(i / 26) - 1; } while (i >= 0);
    return seq === 'upper' ? s.toUpperCase() : s;
  }
  return String(n);
}
/** O inverso de `stepLabel` («12» → 12, «c» → 3, «aa» → 27); 0 se o texto não pertencer à sequência. */
export function stepValue(seq, label) {
  const s = String(label ?? '').trim();
  if (seq === 'lower' || seq === 'upper') {
    if (!/^[a-z]+$/i.test(s)) return 0;
    let n = 0;
    for (const c of s.toLowerCase()) n = n * 26 + (c.charCodeAt(0) - 96);
    return n;
  }
  return /^\d+$/.test(s) ? parseInt(s, 10) : 0;
}
/** Renumera os passos de cada sequência pela ordem em que aparecem (ao apagar ou reordenar). Um passo com
 *  valor escrito à mão (`fixed`) fica como está, e os seguintes continuam a partir dele. */
export function renumberSteps(page) {
  const n = { numeric: 0, lower: 0, upper: 0 };
  for (const o of page.objects) {
    if (o.type !== 'step') continue;
    if (o.fixed) { const v = stepValue(o.seq, o.label); if (v) n[o.seq] = v; } else o.label = stepLabel(o.seq, ++n[o.seq]);
  }
  page.counters = { 'step.numeric': n.numeric + 1, 'step.lower': n.lower + 1, 'step.upper': n.upper + 1 };
}

// --- caixas e transformações ---------------------------------------------------------------------
export function bbox(o) {
  switch (o.type) {
    case 'arrow': case 'line': {
      const x = Math.min(o.a[0], o.b[0]), y = Math.min(o.a[1], o.b[1]);
      return { x, y, w: Math.abs(o.b[0] - o.a[0]), h: Math.abs(o.b[1] - o.a[1]) };
    }
    case 'step': return { x: o.x - o.r, y: o.y - o.r, w: o.r * 2, h: o.r * 2 };
    case 'pen': {
      const xs = o.points.map((p) => p[0]), ys = o.points.map((p) => p[1]);
      const x = Math.min(...xs), y = Math.min(...ys);
      return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
    }
    case 'text': return { x: o.x, y: o.y, w: o.w || o._mw || 10, h: o._mh || o.font.size * 1.3 };
    default: return { x: o.x, y: o.y, w: o.w, h: o.h };
  }
}

export function moveBy(o, dx, dy) {
  if (o.a) { o.a = [o.a[0] + dx, o.a[1] + dy]; o.b = [o.b[0] + dx, o.b[1] + dy]; }
  else if (o.points) o.points = o.points.map(([x, y]) => [x + dx, y + dy]);
  else { o.x += dx; o.y += dy; if (o.tail) o.tail = [o.tail[0] + dx, o.tail[1] + dy]; }
}

/** Distância de um ponto a uma linha poligonal (caneta). */
export function distToPolyline(p, pts) {
  let d = Infinity;
  for (let i = 1; i < pts.length; i++) d = Math.min(d, distToSegment(p, pts[i - 1], pts[i]));
  return pts.length === 1 ? Math.hypot(p[0] - pts[0][0], p[1] - pts[0][1]) : d;
}

/** Normaliza retângulos com largura/altura negativas depois de redimensionar. */
export function normRect(o) {
  if (o.w < 0) { o.x += o.w; o.w = -o.w; }
  if (o.h < 0) { o.y += o.h; o.h = -o.h; }
}

/** Distância de um ponto a um segmento. */
export function distToSegment(p, a, b) {
  const dx = b[0] - a[0], dy = b[1] - a[1];
  const l2 = dx * dx + dy * dy || 1;
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2));
  return Math.hypot(p[0] - (a[0] + t * dx), p[1] - (a[1] + t * dy));
}

export function hitTest(page, p, tol) {
  for (let i = page.objects.length - 1; i >= 0; i--) {
    const o = page.objects[i];
    if (o.type === 'arrow' || o.type === 'line') {
      if (distToSegment(p, o.a, o.b) <= Math.max(tol, o.stroke.width)) return o;
      continue;
    }
    if (o.locked || o.type === 'clear' || o.type === 'fill') continue; // bloqueados (P19) também não // zonas transparentes e pintadas (P14, P15) não se agarram; desfazem-se com Ctrl+Z
    if (o.type === 'step') { if (Math.hypot(p[0] - o.x, p[1] - o.y) <= o.r + tol) return o; continue; }
    if (o.type === 'pen') { if (distToPolyline(p, o.points) <= Math.max(tol, o.stroke.width)) return o; continue; }
    if (o.type === 'callout' && distToSegment(p, o.tail, [o.x + o.w / 2, o.y + o.h / 2]) <= tol) return o;
    if (o.type === 'spotlight') {
      // Só a moldura é «agarrável»: o interior deixa clicar nos objetos que estão por baixo.
      const b = bbox(o), inX = p[0] > b.x + tol && p[0] < b.x + b.w - tol, inY = p[1] > b.y + tol && p[1] < b.y + b.h - tol;
      const onBox = p[0] >= b.x - tol && p[0] <= b.x + b.w + tol && p[1] >= b.y - tol && p[1] <= b.y + b.h + tol;
      if (onBox && !(inX && inY)) return o;
      continue;
    }
    const b = bbox(o);
    if (p[0] >= b.x - tol && p[0] <= b.x + b.w + tol && p[1] >= b.y - tol && p[1] <= b.y + b.h + tol) return o;
  }
  return null;
}

// --- histórico -----------------------------------------------------------------------------------
export class History {
  constructor(limit = 200) { this.undoStack = []; this.redoStack = []; this.limit = limit; }
  snapshot(page) {
    this.undoStack.push(JSON.stringify(page));
    if (this.undoStack.length > this.limit) this.undoStack.shift();
    this.redoStack = [];
  }
  undo(page) {
    if (!this.undoStack.length) return null;
    this.redoStack.push(JSON.stringify(page));
    return JSON.parse(this.undoStack.pop());
  }
  redo(page) {
    if (!this.redoStack.length) return null;
    this.undoStack.push(JSON.stringify(page));
    return JSON.parse(this.redoStack.pop());
  }
  clear() { this.undoStack = []; this.redoStack = []; }
}

// --- temas (ST-02/03): 8 cores + fonte; criados de raiz para o Recorte --------------------------------
export const THEMES = [
  { id: 'recorte', name: 'Recorte', font: 'system-ui', colors: ['#E5484DFF', '#F76B15FF', '#FFC53DFF', '#30A46CFF', '#0090FFFF', '#8E4EC6FF', '#1C2024FF', '#FFFFFFFF'] },
  { id: 'pastel', name: 'Pastel', font: 'system-ui', colors: ['#F2A7B6FF', '#F7C59FFF', '#F9E79FFF', '#A9DFBFFF', '#A9CCE3FF', '#D2B4DEFF', '#5D6D7EFF', '#FFFFFFFF'] },
  { id: 'contraste', name: 'Alto contraste', font: 'system-ui', colors: ['#FF0033FF', '#FFDD00FF', '#00E5FFFF', '#00FF66FF', '#FF00CCFF', '#FFFFFFFF', '#000000FF', '#3A3A3AFF'] },
  { id: 'sobrio', name: 'Sóbrio', font: 'Georgia', colors: ['#1F3A5FFF', '#3E6990FF', '#8BA6C1FF', '#C9A227FF', '#7A1F1FFF', '#4A4A4AFF', '#111111FF', '#F4F1EAFF'] },
];
export function currentTheme() {
  const custom = JSON.parse(localStorage.getItem('recorte.customThemes') || '[]');
  const id = localStorage.getItem('recorte.theme') || 'recorte';
  return [...THEMES, ...custom].find((t) => t.id === id) || THEMES[0];
}
export const allThemes = () => [...THEMES, ...JSON.parse(localStorage.getItem('recorte.customThemes') || '[]')];
/** Nome a mostrar: os temas de origem traduzem-se pela chave `theme.<id>`; os importados mantêm o nome. */
export const themeName = (th) => (THEMES.some((x) => x.id === th.id) ? t(`theme.${th.id}`) : th.name);
export const PALETTE = currentTheme().colors;

// --- formas com pontos (triângulo, estrela, polígono): `pts` em frações da caixa do retângulo, -----
// assim mover e redimensionar funcionam como num retângulo.
const starPts = (() => {
  const raw = Array.from({ length: 10 }, (_, i) => {
    const a = -Math.PI / 2 + i * Math.PI / 5, r = i % 2 ? 0.382 : 1;
    return [Math.cos(a) * r, Math.sin(a) * r];
  });
  const xs = raw.map((p) => p[0]), ys = raw.map((p) => p[1]);
  const [x0, y0, x1, y1] = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
  return raw.map(([x, y]) => [(x - x0) / (x1 - x0), (y - y0) / (y1 - y0)]);
})();
export const SHAPE_PTS = { rect: null, triangle: [[0.5, 0], [1, 1], [0, 1]], star: starPts };

/** Pontos absolutos → caixa e pontos relativos (polígono desenhado ponto a ponto). */
export function polygonFrom(points) {
  const xs = points.map((p) => p[0]), ys = points.map((p) => p[1]);
  const x = Math.min(...xs), y = Math.min(...ys), w = Math.max(...xs) - x || 1, h = Math.max(...ys) - y || 1;
  return { x, y, w, h, pts: points.map(([px, py]) => [(px - x) / w, (py - y) / h]) };
}

export function defaultsFor(tool, color, width) {
  const stroke = { color, width, dash: 'solid' };
  switch (tool) {
    case 'arrow': return { type: 'arrow', stroke, heads: { start: 'none', end: 'arrow' }, shadow: true, opacity: 1 };
    case 'line': return { type: 'line', stroke, heads: { start: 'none', end: 'none' }, shadow: false, opacity: 1 };
    case 'rect': return { type: 'rect', stroke, fill: null, radius: 0, shadow: true, opacity: 1 };
    case 'ellipse': return { type: 'ellipse', stroke, fill: null, radius: 0, shadow: true, opacity: 1 };
    case 'highlight': return { type: 'highlight', color: '#FFE629FF', opacity: 0.5 };
    case 'blur': return { type: 'blur', mode: 'pixelate', strength: 12, color: '#1C2024FF' };
    case 'text': return { type: 'text', text: '', w: 0, font: { family: 'system-ui', size: Math.max(18, width * 4), bold: true, italic: false }, color, background: null, outline: true, align: 'left', opacity: 1 };
    case 'step': return { type: 'step', r: Math.max(16, width * 2.4), seq: 'numeric', color, textColor: '#FFFFFFFF', shadow: true };
    case 'callout': return { type: 'callout', shape: 'rounded', fill: color, stroke: { color: '#00000000', width: 0, dash: 'solid' }, text: '', font: { family: currentTheme().font, size: Math.max(18, width * 3.5), bold: true, italic: false }, color: contrastOn(color), align: 'center', shadow: true, opacity: 1 };
    case 'magnify': return { type: 'magnify', scale: 2, shape: 'ellipse', stroke: { color: '#FFFFFFFF', width: Math.max(3, width / 2), dash: 'solid' }, shadow: true };
    case 'pen': return { type: 'pen', points: [], stroke: { color, width, dash: 'solid' }, opacity: 1 };
    case 'polygon': return { type: 'rect', stroke, fill: null, radius: 0, pts: [], shadow: true, opacity: 1 };
    case 'spotlight': return { type: 'spotlight', shape: 'rounded', dim: 0.55, blur: 0 };
    case 'erase': case 'smartmove': return { type: 'patch' };
    default: return {};
  }
}

/** Geometria de uma seta (P24): cada ponta tem um tipo (`arrow` cheia, `open` aberta, `dot` círculo,
 *  `none`) e todas um tamanho relativo (`headSize`). Comum ao desenho no ecrã e à exportação em SVG. */
export function arrowGeom(o, k = 1) {
  const [x1, y1] = o.a, [x2, y2] = o.b, ang = Math.atan2(y2 - y1, x2 - x1), c = Math.cos(ang), s = Math.sin(ang);
  const head = Math.max(10 * k, o.stroke.width * 3.2) * (o.headSize ?? 1);
  const end = (kind, x, y, a) => ({ kind, x, y, r: head * 0.4,
    pts: [[x - head * Math.cos(a - 0.42), y - head * Math.sin(a - 0.42)], [x, y], [x - head * Math.cos(a + 0.42), y - head * Math.sin(a + 0.42)]] });
  const ks = o.heads?.start || 'none', ke = o.heads?.end || 'none', inset = (kd) => (kd === 'arrow' ? head * 0.75 : 0);
  return {
    line: [x1 + c * inset(ks), y1 + s * inset(ks), x2 - c * inset(ke), y2 - s * inset(ke)],
    heads: [end(ks, x1, y1, ang + Math.PI), end(ke, x2, y2, ang)].filter((h) => h.kind !== 'none'),
  };
}

/** Cor de texto legível (preto ou branco) sobre um fundo #RRGGBBAA. */
export function contrastOn(hex) {
  const n = parseInt(hex.slice(1, 7), 16), r = n >> 16, g = (n >> 8) & 255, b = n & 255;
  return (0.299 * r + 0.587 * g + 0.114 * b) > 150 ? '#1C2024FF' : '#FFFFFFFF';
}
