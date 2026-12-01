// Editor do Estúdio: tela, ferramentas, seleção, propriedades e autosave.
import { isNeutral, floodMask, colorMask } from './pixels.js';
import { renderSvg } from './svg.js';
import { invoke, invokeRaw, modKey, isMac } from './api.js';
import {
  History, bbox, contentSize, defaultsFor, hitTest, moveBy, normRect, normalizePage, renumberSteps, stepLabel, uid, SHAPE_PTS, polygonFrom,
  currentTheme, allThemes, contrastOn, themeName,
} from './model.js';
import { compose, ensureAssets, ensureDerived, renderPng, renderThumbnail, rotatePoint, unrotatePoint, layoutText, trimBounds, backgroundOf, drawObject } from './render.js';
import { t, lang } from './i18n.js';
import { simplify as simplifyImage, toEditorObjects, toHex, fromHex } from './simplify.js';
import { remapShifts, guideBands } from './templatecore.js';
import { toObjects as annotationObjects, fitSize } from './annotate.js';

const TOOLS = [
  ['select', t('editor.tool.select'), 'V'], ['arrow', t('editor.tool.arrow'), 'A'], ['line', t('editor.tool.line'), 'L'], ['rect', t('editor.tool.rect'), 'R'],
  ['ellipse', t('editor.tool.ellipse'), 'E'], ['polygon', t('editor.tool.polygon'), 'O'], ['text', t('editor.tool.text'), 'T'], ['highlight', t('editor.tool.highlight'), 'H'], ['blur', t('editor.tool.blur'), 'B'],
  ['step', t('editor.tool.step'), 'S'], ['callout', t('editor.tool.callout'), 'K'], ['magnify', t('editor.tool.magnify'), 'M'], ['pen', t('editor.tool.pen'), 'P'],
  ['spotlight', t('editor.tool.spotlight'), 'D'], ['stamp', t('editor.tool.stamp'), 'G'], ['erase', t('editor.tool.erase'), 'X'],
  ['smartmove', t('editor.tool.smartmove'), 'J'], ['textedit', t('editor.tool.textedit'), 'Y'], ['crop', t('editor.tool.crop'), 'C'],
  ['cutout', t('editor.tool.cutout'), 'U'], ['pixsel', t('editor.tool.pixsel'), 'Q'],
  ['fill', t('editor.tool.fill'), 'F'], ['eraser', t('editor.tool.eraser'), 'W'],
];
// Nomes dos objetos no painel de propriedades.
const OBJECT_NAMES = {
  arrow: t('editor.tool.arrow'), line: t('editor.tool.line'), rect: t('editor.tool.rect'), ellipse: t('editor.tool.ellipse'),
  text: t('editor.tool.text'), highlight: t('editor.tool.highlight'), blur: t('editor.tool.blur'), step: t('editor.tool.step'),
  image: t('editor.object.image'), cursor: t('editor.object.cursor'), callout: t('editor.tool.callout'), magnify: t('editor.tool.magnify'),
  pen: t('editor.tool.pen'), spotlight: t('editor.tool.spotlight'), patch: t('editor.object.patch'),
};
const SHAPES = { rounded: t('editor.shape.rounded'), ellipse: t('editor.shape.ellipse'), rect: t('editor.shape.rect') };
const PT_SHAPES = { rect: t('editor.shape.rect'), triangle: t('editor.shape.triangle'), star: t('editor.shape.star') };
// Ícones das formas nos painéis (P24): desenhados para o Recorte; o nome vai na dica (e no leitor de ecrã).
const SHAPE_ICONS = {
  rect: '<rect x="4" y="6" width="16" height="12"/>', rounded: '<rect x="4" y="6" width="16" height="12" rx="4"/>',
  ellipse: '<ellipse cx="12" cy="12" rx="8" ry="6"/>', polygon: '<path d="M12 4l8 6-3 9H7l-3-9z"/>',
  free: '<path d="M5 15c-2-5 3-10 8-9s7 6 3 9-8 1-9-2"/>', wand: '<path d="M5 19L15 9M15 4v3M19 9h-3M18 5l-2 2"/>',
  triangle: '<path d="M12 5l8 14H4z"/>', star: '<path d="M12 4l2.4 5 5.6.6-4.2 3.8 1.2 5.6-5-3-5 3 1.2-5.6L4 9.6 9.6 9z"/>',
  circle: '<circle cx="12" cy="12" r="7"/>', square: '<rect x="5" y="5" width="14" height="14"/>', round: '<circle cx="12" cy="12" r="6"/>',
  dashed: '<rect x="4" y="6" width="16" height="12" stroke-dasharray="3 2"/>',
};
const shapeSvg = (k) => `<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" aria-hidden="true">${SHAPE_ICONS[k] || ''}</svg>`;
/** Grupo de botões com ícone: [[valor, nome]], o atributo de dados e o valor atual. */
// Suaviza o tremor da mão num traço da caneta (P24): média móvel de 5 pontos, com as pontas fixas.
const smoothPoints = (pts) => pts.map((p, i) => {
  if (i === 0 || i === pts.length - 1) return p;
  const w = pts.slice(Math.max(0, i - 2), i + 3);
  return [w.reduce((s, q) => s + q[0], 0) / w.length, w.reduce((s, q) => s + q[1], 0) / w.length];
});
const iconSeg = (items, attr, cur) => `<div class="seg icons">${items.map(([k, label, icon]) => `<button data-${attr}="${k}" title="${label}" class="${cur === k ? 'on' : ''}">${shapeSvg(icon || k)}</button>`).join('')}</div>`;
const ptShapeOf = (o) => Object.keys(SHAPE_PTS).find((k) => JSON.stringify(SHAPE_PTS[k]) === JSON.stringify(o.pts ?? null));
const stampName = (s) => t(`stamp.${s.id}`);
const ICONS = {
  select: 'M5 3l13 8-6 1.5L9 19z', arrow: 'M5 19L19 5M19 5h-8M19 5v8', line: 'M5 19L19 5', rect: 'M4 6h16v12H4z',
  ellipse: 'M12 6c4.4 0 8 2.7 8 6s-3.6 6-8 6-8-2.7-8-6 3.6-6 8-6z', polygon: 'M12 3l8 6-3 10H7L4 9z', text: 'M5 6h14M12 6v13M9 19h6',
  highlight: 'M4 15h16v4H4zM8 5l8 0 0 8-8 0z', blur: 'M5 5h4v4H5zM10 10h4v4h-4zM15 15h4v4h-4zM15 5h4v4h-4zM5 15h4v4H5z',
  step: 'M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM11 9l2-1v8', crop: 'M7 3v14h14M3 7h14v14',
  callout: 'M4 5h16v10H10l-4 4v-4H4z', magnify: 'M10 4a6 6 0 1 0 0 12 6 6 0 0 0 0-12zM14.5 14.5L20 20',
  pen: 'M4 20c3-1 4-5 7-8s6-6 9-8', spotlight: 'M3 3h18v18H3zM8 8h8v8H8z', stamp: 'M9 4h6l-1 6h3l1 4H6l1-4h3zM5 18h14v2H5z',
  erase: 'M4 15l7-7 6 6-4 4H8zM13 18h7', smartmove: 'M4 4h8v8H4zM14 14l6 6M20 14v6h-6', textedit: 'M4 7V5h10v2M9 5v12M7 17h4M14 13l6 6M20 13l-6 6',
  cutout: 'M3 8h18M3 16h18M7 4l2 4M15 4l-2 4M7 20l2-4M15 20l-2-4',
  pixsel: 'M4 7V4h3M10 4h4M17 4h3v3M20 10v4M20 17v3h-3M14 20h-4M7 20H4v-3M4 14v-4',
  fill: 'M5 11l7-7 7 7-7 7zM5 11h14M20 15c0 1.6 1 3 1 3.5a1 1 0 0 1-2 0c0-.5 1-1.9 1-3.5', eraser: 'M3 16l8-8 6 6-5 5H6zM13 19h8',
};
const svg = (d) => `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`;

export function createEditor(root, { onStatus = () => {}, onSaved = () => {}, onGuide = () => {}, onEditGuide = () => {}, onGuideVideo = () => {}, onAiSteps = () => {}, onAiAnnotate = () => {}, onAiTranslate = () => {}, onVideo = () => {} } = {}) {
  let aiReady = false; // Claude (API) ligado e com chave: mostra os botões ✨
  root.innerHTML = `
    <nav class="tools" role="toolbar" aria-label="${t('editor.tools')}">${TOOLS.map(([id, label, key]) =>
      `<button class="tool" data-tool="${id}" title="${label} (${key})" aria-label="${label}">${svg(ICONS[id])}<span>${label}</span></button>`).join('')}
      <span class="grow"></span>
      <button class="tool" data-act="image" title="${t('editor.insertImage.title')}">${svg('M4 5h16v14H4zM8 13l3 3 5-6 4 5')}<span>${t('editor.insertImage')}</span></button>
    </nav>
    <section class="stage">
      <div class="viewport" tabindex="0"><div class="canvas-wrap"><canvas class="view"></canvas><canvas class="ui"></canvas>
        <textarea class="text-edit" spellcheck="true" hidden></textarea></div></div>
      <div class="empty">${t('editor.empty')}</div>
      <div class="pages" role="listbox" aria-label="${t('editor.pages')}" hidden></div>
    </section>
    <aside class="props" aria-label="${t('editor.props')}"></aside>
    <input type="file" class="file" accept="image/*" hidden>`;

  const $ = (s) => root.querySelector(s);
  const viewport = $('.viewport'), wrap = $('.canvas-wrap'), view = $('.view'), ui = $('.ui'), ta = $('.text-edit');
  const props = $('.props'), fileInput = $('.file');
  const vctx = view.getContext('2d'), uctx = ui.getContext('2d');

  let page = null, images = new Map(), meta = null, docName = '';
  // Documento de várias páginas (STP-02): `pages` guarda todas; `page` é a que se edita.
  let pages = [], pageIndex = 0;
  let tool = 'select', selected = null, drag = null, editingText = null, cropRect = null;
  // Polígono em curso: um clique por vértice; duplo clique, Enter ou clicar no primeiro ponto termina.
  let poly = null;
  // Cortar fora (RS-03): faixa a tirar { axis: 'x'|'y', from, to } e estilo da junção.
  let cutBand = null, cutStyle = 'none';
  // Forma da ferramenta «Apagar»: retângulo, elipse, polígono ou mão livre.
  let eraseShape = 'rect';
  // Seleção de píxeis (P14): forma (retângulo, oval, polígono, mão livre ou varinha), tolerância da varinha e
  // a seleção em curso { x, y, w, h, shape?, pts?, mask? } (mask: Uint8Array w×h, da varinha).
  let selShape = 'rect', wandTol = 32, pixSel = null;
  // Fundo depois de apagar ou mover a seleção (P24): transparente ou preenchido com o que está à volta;
  // varinha e balde com «mesma cor em toda a imagem»; opacidade do balde.
  let selBg = (() => { try { return localStorage.getItem('recorte.selBg') || 'clear'; } catch { return 'clear'; } })();
  let wandGlobal = false, fillGlobal = false, fillOpacity = 100;
  // Borracha (P15): espessura do traço, em píxeis da captura.
  let eraserWidth = 24;
  // P24: borracha redonda ou quadrada, desfocar em retângulo ou oval, realce em retângulo ou à mão livre,
  // caneta com o traço suavizado.
  let eraserCap = 'round', blurShape = 'rect', hlShape = 'rect', penSmooth = true;
  // Seleção que encolhe até ao objeto, realce/ocultar só nas linhas de texto (OCR), forma do foco.
  let selSnap = false, textOnly = false, spotShape = 'rounded';
  // Objetos (P19): seleção de vários (Shift+clique, arrastar à volta, Ctrl/⌘+A ou um grupo) e a cópia
  // interna de objetos para colar (também no mesmo lugar).
  let multi = [], objClip = null;
  const BG_LEVEL = ['clear', 'fill', 'patch'];
  const leadingBg = () => { let k = 0; while (k < page.objects.length && BG_LEVEL.includes(page.objects[k].type)) k++; return k; };
  let erasedCount = 0; // zonas apagadas desde que a ferramenta Apagar foi escolhida (aviso no painel)
  let zoom = 'fit', dirty = false, saveTimer = 0, renderPending = false, lastOx = 0, lastOy = 0;
  let stamps = null, stampQuery = '';
  // Carimbos próprios (P17): guardados nas preferências da interface, como PNG pequenos (até 256 px).
  // `pendingStamp`: o que se está a guardar como carimbo (com nome e palavras-chave por escrever).
  const USTAMPS = 'recorte.customStamps';
  const customStamps = () => { try { return JSON.parse(localStorage.getItem(USTAMPS) || '[]'); } catch { return []; } };
  let pendingStamp = null;
  // Editor de temas (P17): rascunho do tema a editar.
  let themeDraft = null;
  let cursors = null;                                        // galeria de cursores (TL-14)
  let icons = null;                                          // ícones genéricos próprios (SIM-03)
  let simplifyBusy = false;
  let ocrLines = null, hoverLine = null, pickedLine = null;   // editar texto na imagem (OCR-05)
  let redactScan = null;                                     // ocultação automática (RED-01/02)
  let picking = false, replaceDraft = { from: null, to: '#FFFFFFFF', tol: 12, transparent: false }; // FX-05
  const history = new History();
  let style = JSON.parse(localStorage.getItem('recorte.style') || 'null') || { color: currentTheme().colors[0], width: 6 };
  let favorites = JSON.parse(localStorage.getItem('recorte.favorites') || '[]');

  // ---------- coordenadas ----------
  const ratio = () => view.width / view.getBoundingClientRect().width; // px do canvas por px CSS
  const toContent = (e) => {
    const r = view.getBoundingClientRect(), k = view.width / r.width;
    const X = (e.clientX - r.left) * k - lastOx, Y = (e.clientY - r.top) * k - lastOy;
    return unrotatePoint(page, [X, Y]);
  };
  const toCanvas = (p) => { const [X, Y] = rotatePoint(page, p); return [X + lastOx, Y + lastOy]; };

  // ---------- render ----------
  function render() {
    if (renderPending) return;
    renderPending = true;
    requestAnimationFrame(() => {
      renderPending = false;
      if (!page) return;
      const t0 = performance.now();
      const { canvas, ox, oy } = compose(page, images, { skip: editingText, geometric: false });
      lastOx = ox; lastOy = oy;
      if (view.width !== canvas.width || view.height !== canvas.height) {
        view.width = ui.width = canvas.width; view.height = ui.height = canvas.height; applyZoom();
      }
      vctx.clearRect(0, 0, view.width, view.height);
      vctx.drawImage(canvas, 0, 0);
      drawUi();
      onStatus({ renderMs: performance.now() - t0, size: page.size, outputScale: page.outputScale, zoom: currentZoom(), objects: page.objects.length });
    });
  }

  function drawUi() {
    uctx.clearRect(0, 0, ui.width, ui.height);
    const r = ratio(), hs = 5 * r;
    uctx.lineWidth = 1.5 * r;
    if (cutBand) {
      const [W, H] = page.size, y = cutBand.axis === 'y';
      const a = toCanvas(y ? [0, cutBand.from] : [cutBand.from, 0]), b = toCanvas(y ? [W, cutBand.to] : [cutBand.to, H]);
      uctx.fillStyle = 'rgba(229,72,77,.35)';
      uctx.fillRect(Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1]));
      uctx.strokeStyle = '#E5484D'; uctx.setLineDash([6 * r, 4 * r]);
      uctx.strokeRect(Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1])); uctx.setLineDash([]);
    }
    if (cropRect) {
      const a = toCanvas([cropRect.x, cropRect.y]), b = toCanvas([cropRect.x + cropRect.w, cropRect.y + cropRect.h]);
      const x = Math.min(a[0], b[0]), y = Math.min(a[1], b[1]), w = Math.abs(b[0] - a[0]), h = Math.abs(b[1] - a[1]);
      uctx.fillStyle = 'rgba(0,0,0,.5)'; uctx.fillRect(0, 0, ui.width, ui.height); uctx.clearRect(x, y, w, h);
      uctx.strokeStyle = '#fff'; uctx.setLineDash([6 * r, 4 * r]); uctx.strokeRect(x, y, w, h); uctx.setLineDash([]);
    }
    if (pixSel) drawSelection(r);
    const box = (b, color, dash) => {
      const a = toCanvas([b.x, b.y]), c = toCanvas([b.x + b.w, b.y + b.h]);
      uctx.strokeStyle = color; uctx.setLineDash(dash); uctx.strokeRect(Math.min(a[0], c[0]), Math.min(a[1], c[1]), Math.abs(c[0] - a[0]), Math.abs(c[1] - a[1])); uctx.setLineDash([]);
    };
    if (drag?.kind === 'marquee' && drag.rect) box(drag.rect, '#14b8a6', [5 * r, 4 * r]);
    for (const m of multi) box(bbox(m), '#14b8a6', [3 * r, 3 * r]);
    if (tool === 'textedit' && ocrLines) {
      uctx.setLineDash([4 * r, 3 * r]);
      for (const l of ocrLines) {
        const [x, y, w, h] = lineRect(l), a = toCanvas([x, y]), b = toCanvas([x + w, y + h]);
        const on = l === hoverLine || l === pickedLine;
        uctx.strokeStyle = on ? '#14b8a6' : 'rgba(20,184,166,.45)'; uctx.lineWidth = (on ? 2.5 : 1.2) * r;
        uctx.strokeRect(Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1]));
      }
      uctx.setLineDash([]); uctx.lineWidth = 1.5 * r;
    }
    if (!selected || editingText) return;
    uctx.strokeStyle = '#14b8a6'; uctx.fillStyle = '#fff';
    for (const [, [x, y]] of handles(selected)) {
      uctx.beginPath(); uctx.arc(x, y, hs, 0, Math.PI * 2); uctx.fill(); uctx.stroke();
    }
    if (!selected.a) {
      const b = bbox(selected), c = [toCanvas([b.x, b.y]), toCanvas([b.x + b.w, b.y + b.h])];
      uctx.setLineDash([4 * r, 3 * r]);
      uctx.strokeRect(Math.min(c[0][0], c[1][0]), Math.min(c[0][1], c[1][1]), Math.abs(c[1][0] - c[0][0]), Math.abs(c[1][1] - c[0][1]));
      uctx.setLineDash([]);
    }
  }

  function handles(o) {
    if (o.a) return [['a', toCanvas(o.a)], ['b', toCanvas(o.b)]];
    const b = bbox(o), pts = {
      nw: [b.x, b.y], n: [b.x + b.w / 2, b.y], ne: [b.x + b.w, b.y], e: [b.x + b.w, b.y + b.h / 2],
      se: [b.x + b.w, b.y + b.h], s: [b.x + b.w / 2, b.y + b.h], sw: [b.x, b.y + b.h], w: [b.x, b.y + b.h / 2],
    };
    const keys = o.type === 'text' ? ['e', 'w'] : o.type === 'step' ? ['se'] : Object.keys(pts);
    const list = keys.map((k) => [k, toCanvas(pts[k])]);
    if (o.type === 'callout') list.push(['tail', toCanvas(o.tail)]);
    return list;
  }

  // ---------- zoom ----------
  function fitScale() {
    const vw = viewport.clientWidth - 48, vh = viewport.clientHeight - 48;
    if (vw <= 0 || vh <= 0) return 1; // vista ainda oculta: recalcula quando ficar visível (ResizeObserver)
    const px = page.pixelScale || 1;
    return Math.max(0.05, Math.min(1, vw / (view.width / px), vh / (view.height / px)));
  }
  const currentZoom = () => (zoom === 'fit' ? fitScale() : zoom);
  function applyZoom() {
    if (!page) return;
    const z = currentZoom(), px = page.pixelScale || 1;
    const w = Math.round(view.width / px * z), h = Math.round(view.height / px * z);
    for (const c of [view, ui]) { c.style.width = w + 'px'; c.style.height = h + 'px'; }
    wrap.style.width = w + 'px'; wrap.style.height = h + 'px';
    if (selected || cropRect) drawUi();
  }
  new ResizeObserver(() => { if (page && zoom === 'fit') requestAnimationFrame(() => { applyZoom(); render(); }); }).observe(viewport);

  // ---------- alterações e autosave ----------
  function change() {
    dirty = true;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(save, 700);
    render();
    renderProps();
  }
  const clean = (p) => JSON.parse(JSON.stringify(p, (k, v) => (k.startsWith('_') ? undefined : v)));
  async function save() {
    if (!page || !dirty) return;
    dirty = false;
    try {
      if (pageIndex === 0) {
        const thumb = await renderThumbnail(page, images);
        await invokeRaw('doc_set_thumbnail', new Uint8Array(await thumb.arrayBuffer()));
      }
      pages[pageIndex] = clean(page);
      await invoke('doc_save', { page: pages[pageIndex], tags: meta?.tags || [], index: pageIndex });
      refreshPageThumb(pageIndex);
      onSaved();
    } catch (e) { dirty = true; onStatus({ error: t('editor.save.error', { error: e }) }); }
  }
  const snapshot = () => history.snapshot(page);

  // ---------- páginas (STP-02) ----------
  const pagesEl = $('.pages');
  const thumbUrls = [];
  async function pageThumb(i) {
    const p = i === pageIndex ? page : normalizePage(JSON.parse(JSON.stringify(pages[i])));
    const imgs = i === pageIndex ? images : await ensureAssets(p);
    const blob = await renderThumbnail(p, imgs);
    if (thumbUrls[i]) URL.revokeObjectURL(thumbUrls[i]);
    thumbUrls[i] = URL.createObjectURL(blob);
    return thumbUrls[i];
  }
  function refreshPageThumb(i) {
    const img = pagesEl.querySelector(`[data-page="${i}"] img`);
    if (img && pages.length > 1) pageThumb(i).then((u) => { img.src = u; }).catch(() => {});
  }
  function renderPages() {
    const multi = pages.length > 1;
    pagesEl.hidden = !multi;
    root.querySelector('.stage').classList.toggle('multi', multi);
    if (!multi) return;
    pagesEl.innerHTML = pages.map((_, i) => `<button type="button" role="option" class="page-thumb${i === pageIndex ? ' on' : ''}" data-page="${i}" aria-selected="${i === pageIndex}" title="${t('editor.page', { n: i + 1 })}"><img alt=""><span>${i + 1}</span></button>`).join('')
      + `<span class="page-acts"><button type="button" data-pg="left" title="${t('editor.page.left')}" ${pageIndex === 0 ? 'disabled' : ''}>◀</button>`
      + `<button type="button" data-pg="right" title="${t('editor.page.right')}" ${pageIndex === pages.length - 1 ? 'disabled' : ''}>▶</button>`
      + `<button type="button" data-pg="delete" title="${t('editor.page.delete')}">✕</button>`
      + (aiReady ? `<button type="button" data-pg="aitext" title="${t('editor.ai.steps.title')}">${t('editor.ai.steps')}</button>` : '')
      + `<button type="button" data-pg="guide" title="${t('editor.page.guide.title')}">${t('editor.page.guide')}</button>`
      + `<button type="button" data-pg="video" title="${t('editor.page.video.title')}">${t('editor.page.video')}</button></span>`;
    pages.forEach((_, i) => refreshPageThumb(i));
  }
  async function goPage(i) {
    if (i === pageIndex || i < 0 || i >= pages.length) return;
    await save();
    commitText();
    pageIndex = i;
    page = normalizePage(JSON.parse(JSON.stringify(pages[i])));
    images = await ensureAssets(page);
    const ctx = document.createElement('canvas').getContext('2d');
    for (const o of page.objects) if (o.type === 'text') layoutText(ctx, o);
    ocrLines = null; hoverLine = null; pickedLine = null; redactScan = null;
    selected = null; cropRect = null; history.clear(); zoom = 'fit'; dirty = false;
    applyZoom(); render(); renderProps(); renderPages();
  }
  async function reorderPages(order) {
    await save();
    const ids = order.map((i) => pages[i].id);
    const keepId = pages[pageIndex]?.id;
    pages = await invoke('doc_pages', { order: ids });
    const next = pages.findIndex((p) => p.id === keepId);
    thumbUrls.length = 0;
    if (next >= 0) { pageIndex = next; renderPages(); return; }
    pageIndex = -1;
    await goPage(Math.min(order.length ? 0 : 0, pages.length - 1));
  }
  pagesEl.addEventListener('click', async (e) => {
    const b = e.target.closest('[data-page],[data-pg]'); if (!b) return;
    if (b.dataset.page) return goPage(+b.dataset.page);
    const idx = pages.map((_, i) => i);
    if (b.dataset.pg === 'left' && pageIndex > 0) { [idx[pageIndex - 1], idx[pageIndex]] = [idx[pageIndex], idx[pageIndex - 1]]; await reorderPages(idx); }
    if (b.dataset.pg === 'right' && pageIndex < pages.length - 1) { [idx[pageIndex + 1], idx[pageIndex]] = [idx[pageIndex], idx[pageIndex + 1]]; await reorderPages(idx); }
    if (b.dataset.pg === 'guide') return onGuide();
    if (b.dataset.pg === 'aitext') return onAiSteps();
    if (b.dataset.pg === 'video') return onVideo();
    if (b.dataset.pg === 'delete' && pages.length > 1) await reorderPages(idx.filter((i) => i !== pageIndex));
  });

  // ---------- ferramentas ----------
  function setTool(t) {
    if (t === 'textedit') { selected = null; pickedLine = null; if (!ocrLines && page) loadOcrLines(); }
    commitText();
    if (t !== 'crop') cropRect = null;
    if (t !== 'cutout') cutBand = null;
    if (poly) finishPolygon();
    if (t !== 'pixsel') pixSel = null;
    if (t !== 'select') multi = [];
    tool = t;
    erasedCount = 0;
    root.querySelectorAll('[data-tool]').forEach((b) => b.classList.toggle('on', b.dataset.tool === t));
    view.style.cursor = ui.style.cursor = t === 'select' ? 'default' : t === 'text' ? 'text' : 'crosshair';
    if (t !== 'select') selected = null;
    render(); renderProps();
  }
  root.querySelectorAll('[data-tool]').forEach((b) => b.addEventListener('click', () => setTool(b.dataset.tool)));
  $('[data-act="image"]').addEventListener('click', () => fileInput.click());
  fileInput.addEventListener('change', async () => {
    const f = fileInput.files[0]; fileInput.value = '';
    if (f) await insertImage(new Uint8Array(await f.arrayBuffer()));
  });

  async function insertImage(bytes, at, maxSide) {
    if (!page) return;
    try {
      const asset = await invokeRaw('doc_put_asset', bytes);
      images = await ensureAssets({ ...page, objects: [...page.objects, { asset }] });
      const img = images.get(asset);
      const [cw, ch] = contentSize(page);
      const s = maxSide ? Math.min(maxSide / img.width, maxSide / img.height) : Math.min(1, (cw * .6) / img.width, (ch * .6) / img.height);
      const w = Math.round(img.width * s), h = Math.round(img.height * s);
      const [x, y] = at || [Math.round((cw - w) / 2), Math.round((ch - h) / 2)];
      snapshot();
      const o = { id: uid(), type: 'image', asset, x, y, w, h };
      page.objects.push(o); selected = o; setTool('select'); selected = o; change();
    } catch (e) { onStatus({ error: t('editor.image.invalid', { error: e }) }); }
  }

  // ---------- ponteiro ----------
  function handleAt(e) {
    if (!selected) return null;
    const r = view.getBoundingClientRect(), k = view.width / r.width;
    const p = [(e.clientX - r.left) * k, (e.clientY - r.top) * k], tol = 8 * ratio();
    return handles(selected).find(([, [x, y]]) => Math.hypot(p[0] - x, p[1] - y) <= tol)?.[0] || null;
  }

  ui.addEventListener('pointerdown', (e) => {
    if (!page || e.button !== 0) return;
    viewport.focus({ preventScroll: true });
    commitText();
    const p = toContent(e);
    if (picking) { const mode = picking; picking = false; ui.style.cursor = ''; pickColor(p, mode); return; }
    ui.setPointerCapture(e.pointerId);
    if (tool === 'select') {
      const h = !multi.length && handleAt(e);
      if (h) { drag = { kind: 'resize', h, start: p, orig: structuredClone(selected), snap: false }; return; }
      const o = hitTest(page, p, 6 * ratio());
      // Vários objetos: Shift+clique junta ou tira; clicar num deles (ou num grupo) arrasta todos.
      if (o && e.shiftKey) {
        const set = new Set(multi.length ? multi : selected ? [selected] : []);
        for (const m of groupOf(o)) if (set.has(m)) set.delete(m); else set.add(m);
        setMulti([...set]); render(); return renderProps();
      }
      if (o && (multi.includes(o) || groupOf(o).length > 1)) {
        if (!multi.includes(o)) setMulti(groupOf(o));
        drag = { kind: 'movemulti', last: p, snap: false }; render(); return renderProps();
      }
      multi = [];
      selected = o;
      if (o) drag = { kind: 'move', last: p, snap: false };
      else drag = { kind: 'marquee', start: p, rect: null }; // arrastar no vazio: escolher vários
      render(); renderProps();
      if (o && e.detail === 2 && (o.type === 'text' || o.type === 'callout')) startTextEdit(o);
      return;
    }
    if (tool === 'crop') { drag = { kind: 'crop', start: p }; cropRect = { x: p[0], y: p[1], w: 0, h: 0 }; return; }
    if (tool === 'cutout') { drag = { kind: 'cutout', start: p }; cutBand = null; drawUi(); return; }
    if (tool === 'step') {
      snapshot();
      const o = { id: uid(), ...defaultsFor('step', style.color, style.width), x: p[0], y: p[1] };
      o.label = stepLabel(o.seq, page.counters['step.' + o.seq] || 1);
      page.objects.push(o); renumberSteps(page); selected = o; change();
      return;
    }
    if (tool === 'text') {
      snapshot();
      const o = { id: uid(), ...defaultsFor('text', style.color, style.width), x: p[0], y: p[1] };
      page.objects.push(o); selected = o; render(); startTextEdit(o, true);
      return;
    }
    if (tool === 'stamp') return;
    if (tool === 'textedit') { pickedLine = lineAt(p); render(); renderProps(); return; }
    if (tool === 'fill') return bucketAt(p);
    if (tool === 'eraser') { drag = { kind: 'eraserbrush', obj: { id: uid(), type: 'clear', points: [[...p]], width: eraserWidth, ...(eraserCap === 'square' ? { cap: 'square' } : {}) } }; return; }
    if (tool === 'pixsel' && selShape === 'wand') return wandAt(p);
    if (tool === 'pixsel' && selShape !== 'polygon') { pixSel = null; drag = { kind: selShape === 'free' ? 'selfree' : 'selrect', start: p, points: [[...p]] }; drawUi(); return; }
    if (tool === 'pixsel' && !poly) poly = { obj: null, points: [], sel: true }; // a seleção não é um objeto
    if (tool === 'polygon' || (tool === 'erase' && eraseShape === 'polygon') || (tool === 'spotlight' && spotShape === 'polygon') || poly?.sel) {
      if (!poly) {
        snapshot();
        poly = { obj: { id: uid(), ...(tool === 'erase' ? { type: 'patch', pts: [] } : tool === 'spotlight' ? { ...defaultsFor('spotlight'), pts: [] } : defaultsFor('polygon', style.color, style.width)) }, points: [] };
        page.objects.push(poly.obj);
      }
      const first = poly.points[0];
      if (e.detail === 2 || (poly.points.length >= 3 && Math.hypot(p[0] - first[0], p[1] - first[1]) <= 8 * ratio())) return finishPolygon();
      poly.points.push([...p]); return previewPolygon(p);
    }
    if (tool === 'erase' && eraseShape === 'free') { drag = { kind: 'free', obj: { id: uid(), type: 'patch', pts: [] }, points: [[...p]] }; return; }
    if (tool === 'pen' || (tool === 'highlight' && hlShape === 'free')) {
      const o = { id: uid(), ...defaultsFor('pen', style.color, style.width), points: [[...p]] };
      if (tool === 'highlight') Object.assign(o, { marker: true, opacity: 0.5, stroke: { color: defaultsFor('highlight').color, width: Math.max(16, style.width * 4), dash: 'solid' } });
      drag = { kind: 'pen', obj: o };
      return;
    }
    const base = defaultsFor(tool, style.color, style.width);
    const o = { id: uid(), ...base };
    if (tool === 'erase' && eraseShape === 'ellipse') o.shape = 'ellipse';
    if (tool === 'blur' && blurShape === 'ellipse') o.shape = 'ellipse';
    if (tool === 'spotlight') o.shape = spotShape;
    if (o.type === 'arrow' || o.type === 'line') { o.a = [...p]; o.b = [...p]; } else { o.x = p[0]; o.y = p[1]; o.w = 0; o.h = 0; }
    drag = { kind: 'create', obj: o, start: p };
  });

  ui.addEventListener('pointermove', (e) => {
    if (tool === 'textedit' && ocrLines && !drag) { const l = lineAt(toContent(e)); if (l !== hoverLine) { hoverLine = l; render(); } }
    if (!page) return;
    if (poly && !drag) return previewPolygon(toContent(e));
    if (!drag) {
      if (tool === 'select') ui.style.cursor = handleAt(e) ? 'nwse-resize' : hitTest(page, toContent(e), 6 * ratio()) ? 'move' : 'default';
      return;
    }
    const p = toContent(e);
    if (drag.kind === 'crop') {
      cropRect = { x: Math.min(drag.start[0], p[0]), y: Math.min(drag.start[1], p[1]), w: Math.abs(p[0] - drag.start[0]), h: Math.abs(p[1] - drag.start[1]) };
      drawUi(); return;
    }
    if (drag.kind === 'cutout') {
      // Arrastar sobretudo na vertical tira uma faixa horizontal; na horizontal, uma faixa vertical.
      const dx = Math.abs(p[0] - drag.start[0]), dy = Math.abs(p[1] - drag.start[1]);
      const axis = dy >= dx ? 'y' : 'x', i = axis === 'y' ? 1 : 0, max = page.size[i];
      cutBand = { axis, from: Math.max(0, Math.min(drag.start[i], p[i])), to: Math.min(max, Math.max(drag.start[i], p[i])) };
      drawUi(); return;
    }
    if (drag.kind === 'eraserbrush') {
      const o = drag.obj, last = o.points[o.points.length - 1];
      if (Math.hypot(p[0] - last[0], p[1] - last[1]) < 2 * ratio()) return;
      if (!page.objects.includes(o)) { snapshot(); page.objects.unshift(o); } // só o fundo, como a seleção
      o.points.push([...p]); eraserBounds(o); return render();
    }
    if (drag.kind === 'selrect') {
      const [a, b] = [drag.start, p];
      pixSel = { x: Math.min(a[0], b[0]), y: Math.min(a[1], b[1]), w: Math.abs(b[0] - a[0]), h: Math.abs(b[1] - a[1]), shape: selShape };
      return drawUi();
    }
    if (drag.kind === 'selfree') {
      const last = drag.points[drag.points.length - 1];
      if (Math.hypot(p[0] - last[0], p[1] - last[1]) < 2 * ratio()) return;
      drag.points.push([...p]);
      if (drag.points.length >= 3) pixSel = polygonFrom(drag.points);
      return drawUi();
    }
    if (drag.kind === 'free') {
      const last = drag.points[drag.points.length - 1];
      if (Math.hypot(p[0] - last[0], p[1] - last[1]) < 2 * ratio()) return;
      drag.points.push([...p]);
      if (drag.points.length < 3) return;
      if (!page.objects.includes(drag.obj)) { snapshot(); page.objects.push(drag.obj); }
      Object.assign(drag.obj, polygonFrom(drag.points)); render(); return;
    }
    if (drag.kind === 'pen') {
      const o = drag.obj, last = o.points[o.points.length - 1];
      if (!page.objects.includes(o)) { snapshot(); page.objects.push(o); }
      if (Math.hypot(p[0] - last[0], p[1] - last[1]) >= 2 * ratio()) o.points.push([...p]);
      render(); return;
    }
    if (drag.kind === 'create') {
      const o = drag.obj;
      if (!page.objects.includes(o)) { snapshot(); page.objects.push(o); }
      if (o.a) { o.b = e.shiftKey ? snap45(o.a, p) : [...p]; }
      else {
        o.x = drag.start[0]; o.y = drag.start[1]; o.w = p[0] - o.x; o.h = p[1] - o.y;
        if (e.shiftKey) { const s = Math.max(Math.abs(o.w), Math.abs(o.h)); o.w = Math.sign(o.w || 1) * s; o.h = Math.sign(o.h || 1) * s; }
      }
      render(); return;
    }
    if (drag.kind === 'marquee') {
      const a = drag.start; drag.rect = { x: Math.min(a[0], p[0]), y: Math.min(a[1], p[1]), w: Math.abs(p[0] - a[0]), h: Math.abs(p[1] - a[1]) };
      return drawUi();
    }
    if (!drag.snap) { snapshot(); drag.snap = true; }
    if (drag.kind === 'movemulti') {
      for (const m of multi) moveBy(m, p[0] - drag.last[0], p[1] - drag.last[1]);
      drag.last = p; return render();
    }
    if (drag.kind === 'move') {
      moveBy(selected, p[0] - drag.last[0], p[1] - drag.last[1]); drag.last = p;
    } else if (drag.kind === 'resize') resize(selected, drag, p, e.shiftKey);
    render();
  });

  ui.addEventListener('pointerup', () => {
    if (!drag) return;
    const d = drag; drag = null;
    if (d.kind === 'cutout') { if (cutBand && cutBand.to - cutBand.from < 4) cutBand = null; drawUi(); return renderProps(); }
    if (d.kind === 'eraserbrush') {
      if (!page.objects.includes(d.obj)) { snapshot(); page.objects.unshift(d.obj); } // um clique: um ponto
      eraserBounds(d.obj); return change();
    }
    if (d.kind === 'selrect' || d.kind === 'selfree') {
      if (pixSel && (pixSel.w < 2 || pixSel.h < 2)) pixSel = null;
      if (pixSel && d.kind === 'selrect' && selSnap) {
        // Ajustar ao objeto: tira à volta o fundo da cor do canto (com metade da tolerância da varinha).
        const r = trimBounds(bgCanvas(pixSel.x, pixSel.y, pixSel.w, pixSel.h), Math.max(8, wandTol / 2));
        if (r && r.w >= 2 && r.h >= 2) pixSel = { ...pixSel, x: pixSel.x + r.x, y: pixSel.y + r.y, w: r.w, h: r.h };
      }
      drawUi(); return renderProps();
    }
    if (d.kind === 'free') {
      if (!page.objects.includes(d.obj)) return;
      selected = null; erasedCount++; change(); return;
    }
    if (d.kind === 'pen') {
      const o = d.obj;
      if (!page.objects.includes(o) || o.points.length < 2) { page.objects = page.objects.filter((x) => x !== o); render(); return; }
      if (penSmooth && !o.marker) o.points = smoothPoints(o.points);
      selected = o; change(); return;
    }
    if (d.kind === 'create') {
      const o = d.obj, b = bbox(o);
      if (!page.objects.includes(o) || Math.max(b.w, b.h) < 4) { page.objects = page.objects.filter((x) => x !== o); render(); return; }
      if (!o.a) normRect(o);
      if (o.type === 'callout') { o.tail = [o.x + o.w * 0.2, o.y + o.h + Math.max(24, o.h * 0.6)]; selected = o; change(); startTextEdit(o, true); return; }
      if (o.type === 'patch' && tool === 'smartmove') { liftRegion(o); return; }
      // Apagar: a zona já fica preenchida ao largar. Não a deixar selecionada — o botão «Apagar» do
      // painel removia o próprio preenchimento e o texto voltava (parecia que nada acontecia).
      if (o.type === 'patch' && tool === 'erase') { selected = null; erasedCount++; change(); return; }
      selected = o; change();
      if (textOnly && (o.type === 'highlight' || o.type === 'blur')) splitToText(o);
      return;
    }
    if (d.kind === 'crop') { renderProps(); return; }
    if (d.kind === 'marquee') {
      const r = d.rect;
      if (r && r.w > 3 && r.h > 3) {
        const inside = page.objects.filter((o) => !o.locked && !BG_LEVEL.includes(o.type)).filter((o) => { const b = bbox(o); return b.x >= r.x && b.y >= r.y && b.x + b.w <= r.x + r.w && b.y + b.h <= r.y + r.h; });
        setMulti([...new Set(inside.flatMap(groupOf))]);
      }
      render(); return renderProps();
    }
    if (d.kind === 'movemulti') { if (d.snap) change(); return; }
    if (selected && !selected.a && !selected.points && selected.type !== 'step' && selected.type !== 'text') normRect(selected);
    if (d.snap) change();
  });

  // Duplo clique (evento próprio: o `detail` do pointerdown não conta cliques em todos os motores):
  // termina o polígono, ou abre o campo do valor do passo selecionado.
  ui.addEventListener('dblclick', () => {
    if (poly) return finishPolygon();
    if (tool === 'select' && selected?.type === 'step') { const inp = props.querySelector('[data-a="steplabel"]'); inp?.focus(); inp?.select(); }
  });
  function previewPolygon(hover) {
    if (poly.sel) { pixSel = polygonFrom([...poly.points, hover]); return drawUi(); }
    Object.assign(poly.obj, polygonFrom([...poly.points, hover]));
    render();
  }
  /** Fecha o polígono em curso (com menos de 3 vértices, desiste). `cancel`: retira-o. */
  function finishPolygon(cancel = false) {
    const { obj } = poly;
    // Sem vértices repetidos (o duplo clique final acrescenta o mesmo ponto duas vezes).
    const points = poly.points.filter((p, i, a) => !i || Math.hypot(p[0] - a[i - 1][0], p[1] - a[i - 1][1]) > 3 * ratio());
    const sel = poly.sel;
    poly = null;
    if (sel) { pixSel = cancel || points.length < 3 ? null : polygonFrom(points); drawUi(); return renderProps(); }
    if (cancel || points.length < 3) { page.objects = page.objects.filter((x) => x !== obj); render(); return; }
    Object.assign(obj, polygonFrom(points));
    if (obj.type === 'patch') { selected = null; erasedCount++; return change(); } // apagar: como no retângulo
    selected = obj; change();
  }

  const snap45 = (a, p) => {
    const ang = Math.round(Math.atan2(p[1] - a[1], p[0] - a[0]) / (Math.PI / 4)) * (Math.PI / 4), len = Math.hypot(p[0] - a[0], p[1] - a[1]);
    return [a[0] + Math.cos(ang) * len, a[1] + Math.sin(ang) * len];
  };

  function resize(o, d, p, keep) {
    const O = d.orig;
    if (o.a) { o[d.h] = [...p]; return; }
    if (d.h === 'tail') { o.tail = [...p]; return; }
    if (o.type === 'pen') {
      const b0 = bbox(O), r = { ...b0 };
      if (d.h.includes('w')) { r.w = b0.x + b0.w - p[0]; r.x = p[0]; }
      if (d.h.includes('e')) r.w = p[0] - b0.x;
      if (d.h.includes('n')) { r.h = b0.y + b0.h - p[1]; r.y = p[1]; }
      if (d.h.includes('s')) r.h = p[1] - b0.y;
      const sx = b0.w ? r.w / b0.w : 1, sy = b0.h ? r.h / b0.h : 1;
      o.points = O.points.map(([x, y]) => [r.x + (x - b0.x) * sx, r.y + (y - b0.y) * sy]);
      return;
    }
    if (o.type === 'step') { o.r = Math.max(8, Math.hypot(p[0] - o.x, p[1] - o.y) / Math.SQRT2); return; }
    if (o.type === 'text') {
      if (d.h === 'e') o.w = Math.max(o.font.size * 2, p[0] - O.x);
      else { const right = O.x + (O.w || O._mw); o.x = Math.min(p[0], right - o.font.size * 2); o.w = right - o.x; }
      return;
    }
    let { x, y, w, h } = O;
    if (d.h.includes('w')) { w = x + w - p[0]; x = p[0]; }
    if (d.h.includes('e')) w = p[0] - x;
    if (d.h.includes('n')) { h = y + h - p[1]; y = p[1]; }
    if (d.h.includes('s')) h = p[1] - y;
    if ((keep || o.type === 'image' || o.type === 'cursor') && O.w && O.h && d.h.length === 2) {
      const ar = O.w / O.h;
      if (Math.abs(w / h) > ar) w = Math.sign(w) * Math.abs(h) * ar; else h = Math.sign(h) * Math.abs(w) / ar;
      if (d.h.includes('w')) x = O.x + O.w - w;
      if (d.h.includes('n')) y = O.y + O.h - h;
    }
    Object.assign(o, { x, y, w, h });
  }

  // ---------- texto ----------
  function startTextEdit(o, isNew = false) {
    editingText = o;
    const r = view.getBoundingClientRect(), k = view.width / r.width;
    const pad = o.type === 'callout' ? o.font.size * 0.6 : 0;
    const [X, Y] = toCanvas([o.x + pad, o.y + (o.type === 'callout' ? Math.max(0, o.h / 2 - o.font.size) : 0)]);
    ta.hidden = false;
    ta.value = o.text;
    Object.assign(ta.style, {
      left: X / k + 'px', top: Y / k + 'px', fontSize: o.font.size / k + 'px', color: o.color.slice(0, 7),
      fontWeight: o.font.bold ? 700 : 400, fontStyle: o.font.italic ? 'italic' : 'normal',
      width: Math.max(160, ((o.w || 0) - pad * 2) / k) + 'px', minHeight: o.font.size * 1.4 / k + 'px',
      textAlign: o.align || 'left',
    });
    ta.dataset.isNew = isNew ? '1' : '';
    render();
    setTimeout(() => ta.focus(), 0);
  }
  ta.addEventListener('input', () => { if (editingText) { editingText.text = ta.value; } });
  ta.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' || (e.key === 'Enter' && modKey(e))) { e.preventDefault(); commitText(); }
    e.stopPropagation();
  });
  ta.addEventListener('blur', () => commitText());
  function commitText() {
    if (!editingText) return;
    const o = editingText; editingText = null; ta.hidden = true;
    o.text = ta.value.replace(/\s+$/, '');
    if (!o.text && o.type === 'text') { page.objects = page.objects.filter((x) => x !== o); selected = null; }
    change();
  }

  // ---------- teclado ----------
  viewport.addEventListener('keydown', (e) => {
    if (!page || editingText) return;
    const mod = modKey(e), k = e.key.toLowerCase();
    if (mod && k === 'z') { e.preventDefault(); return e.shiftKey ? redo() : undo(); }
    if (mod && k === 'y') { e.preventDefault(); return redo(); }
    if (mod && k === 'd' && selected) { e.preventDefault(); return duplicate(); }
    if ((e.key === 'Delete' || e.key === 'Backspace') && selected) { e.preventDefault(); return removeSelected(); }
    if (poly && (e.key === 'Escape' || e.key === 'Enter')) { e.preventDefault(); return finishPolygon(e.key === 'Escape'); }
    if (pixSel && tool === 'pixsel') {
      if (e.key === 'Escape') { pixSel = null; drawUi(); return renderProps(); }
      if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); return eraseSel(selBg); }
      if (mod && k === 'c') { e.preventDefault(); return copySel(); }
    }
    if (e.key === 'Escape') { cropRect = null; selected = null; multi = []; render(); return renderProps(); }
    if (e.key === 'Enter' && cropRect) return applyCrop();
    if (mod && k === 'a') { e.preventDefault(); return selectAllObjects(); }
    if (mod && k === 'g') { e.preventDefault(); return groupSel(!e.shiftKey); }
    if (mod && e.shiftKey && e.altKey && k === 'v') { e.preventDefault(); return pasteObjects(false, true); }
    if (mod && e.shiftKey && k === 'v') { e.preventDefault(); return pasteObjects(true); }
    if (mod && e.shiftKey && k === 'i' && pixSel) { e.preventDefault(); return invertSel(); }
    if (mod && k === 'c' && !pixSel && copyObjects()) { markClipboard(); e.preventDefault(); return; }
    if (multi.length) {
      if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); return removeMulti(); }
      if (e.key === 'Escape') { multi = []; render(); return renderProps(); }
      if (e.key.startsWith('Arrow')) {
        e.preventDefault();
        const s = e.shiftKey ? 10 : 1, dx = { ArrowLeft: -s, ArrowRight: s }[e.key] || 0, dy = { ArrowUp: -s, ArrowDown: s }[e.key] || 0;
        snapshot(); for (const m of multi) moveBy(m, dx, dy); return change();
      }
    }
    if (selected && e.key.startsWith('Arrow')) {
      e.preventDefault();
      const s = e.shiftKey ? 10 : 1, dx = { ArrowLeft: -s, ArrowRight: s }[e.key] || 0, dy = { ArrowUp: -s, ArrowDown: s }[e.key] || 0;
      snapshot(); moveBy(selected, dx, dy); return change();
    }
    if (!mod && !e.altKey) {
      const tl = TOOLS.find(([, , key]) => key.toLowerCase() === k);
      if (tl) setTool(tl[0]);
    }
  });
  document.addEventListener('paste', async (e) => {
    if (!page || editingText || root.offsetParent === null) return;
    // Objetos copiados aqui (P19): a área de transferência tem a marca deles; senão, uma imagem colada.
    if (objClip && e.clipboardData?.getData('text/plain') === clipMark) { e.preventDefault(); return pasteObjects(false); }
    const item = [...(e.clipboardData?.items || [])].find((i) => i.type.startsWith('image/'));
    if (item) { e.preventDefault(); await insertImage(new Uint8Array(await item.getAsFile().arrayBuffer())); }
    else if (objClip) { e.preventDefault(); pasteObjects(false); }
  });

  // ---------- ações ----------
  function undo() { const p = history.undo(page); if (p) { page = p; selected = null; afterHistory(); } }
  function redo() { const p = history.redo(page); if (p) { page = p; selected = null; afterHistory(); } }
  async function afterHistory() { multi = []; images = await ensureAssets(page); change(); }
  function removeSelected() {
    snapshot();
    page.objects = page.objects.filter((o) => o !== selected);
    if (selected.type === 'step') renumberSteps(page);
    selected = null; change();
  }
  function duplicate() {
    snapshot();
    const o = structuredClone(selected); o.id = uid(); moveBy(o, 16, 16);
    page.objects.push(o); if (o.type === 'step') renumberSteps(page);
    selected = o; change();
  }
  function reorder(dir) {
    snapshot();
    const i = page.objects.indexOf(selected);
    page.objects.splice(i, 1);
    page.objects.splice(dir > 0 ? page.objects.length : leadingBg(), 0, selected); // por cima das zonas do fundo
    if (selected.type === 'step') renumberSteps(page);
    change();
  }
  // ---------- objetos: grupos, bloquear, alinhar, colar, achatar, reverter (P19) ----------
  const groupOf = (o) => (o.group ? page.objects.filter((x) => x.group === o.group) : [o]);
  /** Vários objetos selecionados; com um só, volta à seleção normal. */
  function setMulti(list) {
    multi = list.length > 1 ? list : [];
    selected = list.length === 1 ? list[0] : null;
  }
  function groupSel(on) {
    if (multi.length < 2) return;
    snapshot();
    const g = on ? 'g-' + uid() : null;
    for (const m of multi) { if (g) m.group = g; else delete m.group; }
    change();
  }
  function lockSel() {
    const list = multi.length ? multi : selected ? [selected] : []; if (!list.length) return;
    snapshot(); for (const m of list) m.locked = true;
    multi = []; selected = null; change();
  }
  function unlockAll() { snapshot(); for (const o of page.objects) delete o.locked; change(); }
  /** Alinhar entre si pela caixa de todos: esquerda, centro, direita, topo, meio, baixo. */
  function alignSel(how) {
    if (multi.length < 2) return;
    snapshot();
    const bs = multi.map(bbox), x0 = Math.min(...bs.map((b) => b.x)), y0 = Math.min(...bs.map((b) => b.y));
    const x1 = Math.max(...bs.map((b) => b.x + b.w)), y1 = Math.max(...bs.map((b) => b.y + b.h));
    multi.forEach((m, i) => {
      const b = bs[i];
      const dx = { left: x0 - b.x, center: (x0 + x1) / 2 - (b.x + b.w / 2), right: x1 - (b.x + b.w) }[how] ?? 0;
      const dy = { top: y0 - b.y, middle: (y0 + y1) / 2 - (b.y + b.h / 2), bottom: y1 - (b.y + b.h) }[how] ?? 0;
      moveBy(m, dx, dy);
    });
    change();
  }
  function removeMulti() {
    snapshot(); const gone = new Set(multi);
    page.objects = page.objects.filter((o) => !gone.has(o)); multi = []; renumberSteps(page); change();
  }
  function selectAllObjects() {
    setTool('select');
    setMulti(page.objects.filter((o) => !o.locked && !BG_LEVEL.includes(o.type)));
    render(); renderProps();
  }
  // Marca na área de transferência do sistema: assim um Ctrl/⌘+V sabe se cola os objetos ou outra coisa copiada depois.
  let clipMark = '';
  function markClipboard() { clipMark = 'recorte-objetos:' + uid(); navigator.clipboard?.writeText(clipMark).catch(() => {}); }
  function copyObjects() {
    const list = multi.length ? multi : selected ? [selected] : []; if (!list.length) return false;
    objClip = structuredClone(list); onStatus({ info: t('editor.obj.copied', { n: list.length }) }); renderProps();
    return true;
  }
  /** Colar os objetos copiados; `inPlace` no mesmo sítio, senão um pouco ao lado. Um grupo copiado fica grupo novo. */
  /** Colar; `matchStyle` (P23): com a cor e a espessura da ferramenta atual, em vez das copiadas. */
  function pasteObjects(inPlace, matchStyle = false) {
    if (!objClip) return;
    snapshot();
    const groups = new Map();
    const list = structuredClone(objClip).map((o) => {
      o.id = uid(); if (!inPlace) moveBy(o, 16, 16);
      if (matchStyle) { if (o.type !== 'image' && o.type !== 'cursor') setColor(o, style.color); if (o.stroke) o.stroke.width = style.width; }
      if (o.group) { if (!groups.has(o.group)) groups.set(o.group, 'g-' + uid()); o.group = groups.get(o.group); }
      return o;
    });
    page.objects.push(...list); renumberSteps(page);
    setTool('select'); setMulti(list); change();
  }
  // Tela e geometria (P16): ângulo e margem escritos no painel, aplicados com o botão.
  let rotDraft = 15, marginDraft = 40;
  /** Rodar a imagem por um ângulo qualquer: o fundo passa a uma imagem rodada, numa tela que a contém toda
   *  (cantos transparentes ou com a cor da tela). As anotações acompanham o sítio da imagem onde estavam,
   *  mas ficam direitas. ponytail: setas e traços não rodam a direção; achatar antes, se for preciso. */
  async function rotateByAngle(deg) {
    if (!deg || deg % 360 === 0) return;
    if (deg % 90 === 0) { for (let i = (((deg / 90) % 4) + 4) % 4; i > 0; i--) rotate(90); return; } // passos de 90° sem perder qualidade
    const [cw, ch] = contentSize(page), bg = backgroundOf(page, images); if (!bg) return;
    const a = (deg * Math.PI) / 180, W = Math.ceil(Math.abs(cw * Math.cos(a)) + Math.abs(ch * Math.sin(a))), H = Math.ceil(Math.abs(cw * Math.sin(a)) + Math.abs(ch * Math.cos(a)));
    const c = document.createElement('canvas'); c.width = W; c.height = H;
    const cx = c.getContext('2d'); cx.translate(W / 2, H / 2); cx.rotate(a);
    cx.drawImage(bg, page.background.at[0] - cw / 2, page.background.at[1] - ch / 2);
    const asset = await invokeRaw('doc_put_asset', await pngBytes(c));
    snapshot();
    // Cada anotação acompanha o ponto da imagem onde estava: o centro dela roda à volta do centro da imagem.
    for (const o of page.objects) {
      const b = bbox(o), vx = b.x + b.w / 2 - cw / 2, vy = b.y + b.h / 2 - ch / 2;
      const nx = W / 2 + vx * Math.cos(a) - vy * Math.sin(a), ny = H / 2 + vx * Math.sin(a) + vy * Math.cos(a);
      moveBy(o, nx - (b.x + b.w / 2), ny - (b.y + b.h / 2));
    }
    page.background = { asset, size: [W, H], at: [0, 0] }; page.simplify = null;
    page.size = page.rotation % 180 === 0 ? [W, H] : [H, W];
    await reloadAssets(); change();
  }
  /** Achatar: as anotações passam a fazer parte da imagem (o estado anterior fica guardado para desachatar). */
  async function flattenAll() {
    if (!page.objects.length) return;
    const [cw, ch] = contentSize(page), bg = backgroundOf(page, images);
    const c = document.createElement('canvas'); c.width = Math.round(cw); c.height = Math.round(ch);
    const cx = c.getContext('2d');
    if (bg) cx.drawImage(bg, page.background.at[0], page.background.at[1]);
    for (const o of page.objects) drawObject(cx, o, images, page, page.pixelScale || 1);
    const asset = await invokeRaw('doc_put_asset', await pngBytes(c));
    snapshot();
    page.unflatten = { background: structuredClone(page.background), objects: structuredClone(page.objects), simplify: page.simplify ?? null, prev: page.unflatten ?? null };
    page.background = { asset, size: [c.width, c.height], at: [0, 0] };
    page.objects = []; page.simplify = null; selected = null; multi = [];
    await reloadAssets(); change();
  }
  async function unflatten() {
    const u = page.unflatten; if (!u) return;
    snapshot();
    page.background = u.background; page.objects = u.objects; page.simplify = u.simplify;
    if (u.prev) page.unflatten = u.prev; else delete page.unflatten;
    await reloadAssets(); change();
  }
  /** Remover o fundo de uma fotografia (macOS, Vision no dispositivo): o fundo passa a ser só o motivo. */
  async function cutOutSubject() {
    onStatus({ info: t('editor.rmbg.subject.working') });
    try {
      await save();
      const asset = await invoke('subject_cutout_current', { index: pageIndex });
      snapshot();
      // O método por cor (ajuste removeBg) aplicava-se por cima do recorte e comia partes do motivo: desliga-se.
      const adjust = page.background.adjust?.removeBg ? { ...page.background.adjust, removeBg: null } : page.background.adjust;
      page.background = { ...page.background, asset, adjust };
      await reloadAssets(); change();
      onStatus({ info: t('editor.rmbg.subject.done') });
    } catch (e) { onStatus({ error: String(e) }); }
  }
  // ---------- guia editável: anotações presas às secções ----------
  /** Guarda no documento as imagens novas do guia e troca as referências por `asset:`. */
  async function guideAssets(g) {
    const names = new Map();
    for (const [slot, bytes] of g.slotPngs) names.set(slot, 'asset:' + (await invokeRaw('doc_put_asset', bytes)));
    const fix = (x) => names.get(x) ?? x;
    for (const b of g.doc.blocks) { if (b.slots) b.slots = b.slots.map(fix); else if (b.slot) b.slot = fix(b.slot); }
    return { doc: g.doc, sections: g.sections };
  }
  /** Logo a seguir a «Criar guia»: o documento novo fica a saber a estrutura (para «Editar guia…»). */
  async function attachGuide(g) {
    page.guide = await guideAssets(g);
    dirty = true; await save(); renderProps();
  }
  /**
   * «Atualizar» o guia: imagem nova e cada anotação desloca-se com a secção onde estava o centro dela;
   * as de secções apagadas saem. Recorte e rotação voltam ao início. Ctrl+Z desfaz tudo.
   */
  async function updateGuide(g) {
    const old = page.guide; if (!old) return;
    const next = await guideAssets(g);
    const asset = await invokeRaw('doc_put_asset', g.png);
    const bmp = await createImageBitmap(new Blob([g.png], { type: 'image/png' }));
    const [W, H] = [bmp.width, bmp.height]; bmp.close?.();
    snapshot();
    const [ax, ay] = page.background.at;
    const centres = page.objects.map((o) => { const b = bbox(o); return b.y + b.h / 2 - ay; });
    const shifts = remapShifts(old.sections, next.sections, centres);
    page.objects = page.objects.filter((o, i) => {
      if (shifts[i] === null) return false;
      moveBy(o, -ax, -ay + shifts[i]);
      return true;
    });
    page.background = { asset, size: [W, H], at: [0, 0] };
    page.size = [W, H]; page.rotation = 0; page.crop = null; page.simplify = null; delete page.unflatten;
    page.guide = next; selected = null; multi = [];
    await reloadAssets(); change();
  }
  /** Guia → vídeo: a imagem do guia (com as anotações, sem os efeitos) cortada num diapositivo por faixa. */
  async function guideSlides() {
    if (!page.guide) return [];
    const { canvas } = compose({ ...page, rotation: 0, effects: [] }, images, { effects: false });
    const ay = page.background.at[1], out = [];
    for (const b of guideBands(page.guide)) {
      const y0 = Math.max(0, Math.round(b.y0 + ay)), y1 = Math.min(canvas.height, Math.round(b.y1 + ay));
      if (y1 - y0 < 8) continue;
      // Pelo menos 16:9, com fundo branco e a faixa ao centro (a abertura é baixa e ficaria uma tira no vídeo).
      const h = y1 - y0, c = document.createElement('canvas'); c.width = canvas.width; c.height = Math.max(h, Math.round(canvas.width * 9 / 16));
      const cx = c.getContext('2d'); cx.fillStyle = '#FFFFFF'; cx.fillRect(0, 0, c.width, c.height);
      cx.drawImage(canvas, 0, y0, canvas.width, h, 0, Math.round((c.height - h) / 2), c.width, h);
      const text = b.text.split('\n')[0].slice(0, 60);
      out.push({ blob: await new Promise((ok) => c.toBlob(ok, 'image/png')), name: b.step ? t('editor.guide.slide.step', { n: b.step }) + (text ? ` · ${text}` : '') : text || t('editor.guide.slide.intro') });
    }
    return out;
  }
  /** Voltar à captura original: sem anotações, efeitos, recorte, rotação, espelho nem ajustes (Ctrl+Z repõe). */
  async function revertToOriginal() {
    snapshot();
    let u = page.unflatten, b = page.background;
    while (u) { b = u.background; u = u.prev; } // antes do primeiro achatamento
    page.background = { asset: b.asset, size: [...b.size], at: [0, 0] };
    page.size = [...b.size]; page.rotation = 0; page.crop = null; page.objects = []; page.effects = [];
    page.simplify = null; delete page.unflatten; selected = null; multi = [];
    page.counters = { 'step.numeric': 1, 'step.lower': 1, 'step.upper': 1 };
    await reloadAssets(); change();
  }

  function applyCrop() {
    if (!cropRect || cropRect.w < 4 || cropRect.h < 4) return;
    snapshot();
    cropTo(cropRect);
  }
  /** Recorta a página ao retângulo (conteúdo); sem `snapshot`, para quem chama juntar outras mudanças. */
  function cropTo({ x, y, w, h }) {
    page.background.at = [page.background.at[0] - x, page.background.at[1] - y];
    for (const o of page.objects) moveBy(o, -x, -y);
    page.size = page.rotation % 180 === 0 ? [Math.round(w), Math.round(h)] : [Math.round(h), Math.round(w)];
    cropRect = null; setTool('select'); change();
  }
  /** Junção do cortar fora: uma linha transparente ondulada ou rasgada ao longo do corte. */
  function cutSeam(ctx, w, h, axis, at, kind) {
    const len = axis === 'y' ? w : h, amp = Math.max(3, Math.round(Math.min(w, h) * 0.006));
    let seed = 7; const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    ctx.save(); ctx.globalCompositeOperation = 'destination-out'; ctx.lineWidth = Math.max(2, amp * 0.8); ctx.beginPath();
    for (let i = 0; i <= len; i += 4) {
      const d = kind === 'wave' ? Math.sin((i / (amp * 6)) * Math.PI) * amp : (rnd() - 0.5) * 2 * amp;
      const [px, py] = axis === 'y' ? [i, at + d] : [at + d, i];
      if (i) ctx.lineTo(px, py); else ctx.moveTo(px, py);
    }
    ctx.stroke(); ctx.restore();
  }
  /** Cortar fora (RS-03): tira a faixa e junta as partes. O fundo novo já leva o espelho e os ajustes;
   *  as anotações dentro da faixa saem e as que estão depois dela recuam. Desfazer repõe tudo. */
  async function applyCutout() {
    if (!cutBand || (page.rotation || 0) % 360) return;
    const [W, H] = page.size, { axis } = cutBand;
    const a = Math.round(cutBand.from), b = Math.round(cutBand.to), gap = b - a;
    if (gap < 4 || gap >= (axis === 'y' ? H : W)) return;
    const full = bgCanvas(0, 0, W, H), c = document.createElement('canvas');
    c.width = axis === 'x' ? W - gap : W; c.height = axis === 'y' ? H - gap : H;
    const x = c.getContext('2d');
    if (axis === 'y') { x.drawImage(full, 0, 0, W, a, 0, 0, W, a); x.drawImage(full, 0, b, W, H - b, 0, a, W, H - b); }
    else { x.drawImage(full, 0, 0, a, H, 0, 0, a, H); x.drawImage(full, b, 0, W - b, H, a, 0, W - b, H); }
    if (cutStyle !== 'none') cutSeam(x, c.width, c.height, axis, a, cutStyle);
    const bytes = new Uint8Array(await (await new Promise((ok) => c.toBlob(ok, 'image/png'))).arrayBuffer());
    const asset = await invokeRaw('doc_put_asset', bytes);
    images = await ensureAssets({ ...page, background: { ...page.background, asset } });
    snapshot();
    page.background = { asset, at: [0, 0], size: [c.width, c.height] };
    page.size = [c.width, c.height];
    const span = (o) => { const bb = bbox(o); return axis === 'y' ? [bb.y, bb.y + bb.h] : [bb.x, bb.x + bb.w]; };
    page.objects = page.objects.filter((o) => { const [lo, hi] = span(o); return !(lo >= a && hi <= b); });
    for (const o of page.objects) if (span(o)[0] >= b) moveBy(o, axis === 'x' ? -gap : 0, axis === 'y' ? -gap : 0);
    cutBand = null; selected = null; setTool('select'); change();
  }
  async function flip(axis) {
    snapshot();
    const f = { h: false, v: false, ...page.background.flip };
    f[axis] = !f[axis];
    page.background.flip = f;
    await ensureDerived(page, images);
    change();
  }
  async function setAdjust(key, value) {
    snapshot();
    page.background.adjust = { brightness: 100, contrast: 100, saturation: 100, grayscale: false, invert: false, ...page.background.adjust, [key]: value };
    await ensureDerived(page, images);
    change();
  }
  function autoTrim() {
    const bg = backgroundOf(page, images), b = bg && trimBounds(bg);
    if (!b) return onStatus({ error: t('editor.trim.none') });
    const [ax, ay] = page.background.at;
    cropRect = { x: b.x + ax, y: b.y + ay, w: b.w, h: b.h };
    applyCrop();
  }
  async function insertStamp(st) {
    const svgText = await (await fetch(new URL('../stamps/' + st.file, import.meta.url))).text();
    const img = new Image();
    img.src = URL.createObjectURL(new Blob([svgText], { type: 'image/svg+xml' }));
    await img.decode();
    const size = Math.round(256 * (page.pixelScale || 1)), c = document.createElement('canvas');
    c.width = size; c.height = size;
    c.getContext('2d').drawImage(img, 0, 0, size, size);
    URL.revokeObjectURL(img.src);
    const blob = await new Promise((ok) => c.toBlob(ok, 'image/png'));
    await insertImage(new Uint8Array(await blob.arrayBuffer()), null, Math.round(size / 2));
  }
  /** Imagem (até 256 px) → PNG em data URL, para guardar como carimbo. */
  function stampData(src, w, h) {
    const k = Math.min(1, 256 / Math.max(w, h)), c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(w * k)); c.height = Math.max(1, Math.round(h * k));
    c.getContext('2d').drawImage(src, 0, 0, c.width, c.height);
    return c.toDataURL('image/png');
  }
  /** Importar uma imagem do disco como carimbo próprio. */
  function importStampFile() {
    const inp = document.createElement('input'); inp.type = 'file'; inp.accept = 'image/png,image/jpeg,image/gif,image/webp,image/svg+xml';
    inp.onchange = async () => {
      const f = inp.files?.[0]; if (!f) return;
      const img = await createImageBitmap(f).catch(() => null);
      if (!img) return onStatus({ error: t('editor.image.invalid', { error: f.name }) });
      pendingStamp = { name: f.name.replace(/\.[^.]+$/, ''), data: stampData(img, img.width, img.height) };
      setTool('stamp'); renderProps();
    };
    inp.click();
  }
  /** «Guardar como carimbo» a partir da imagem selecionada ou da seleção de píxeis. */
  function stampFromSelection() {
    let src = null, w = 0, h = 0;
    if (pixSel) { src = selPixels(pixSel); w = src.width; h = src.height; }
    else if (selected?.type === 'image' && images.get(selected.asset)) { src = images.get(selected.asset); w = src.width; h = src.height; }
    if (!src) return;
    pendingStamp = { name: t('editor.stamps.defaultName'), data: stampData(src, w, h) };
    pixSel = null; setTool('stamp'); renderProps();
  }
  function saveStamp() {
    const name = props.querySelector('[data-sf="name"]').value.trim() || t('editor.stamps.defaultName');
    const keywords = props.querySelector('[data-sf="keywords"]').value.split(',').map((k) => k.trim().toLowerCase()).filter(Boolean);
    const list = customStamps(); list.push({ id: 'u-' + uid(), name, keywords: [...new Set([name.toLowerCase(), ...keywords])], data: pendingStamp.data });
    try { localStorage.setItem(USTAMPS, JSON.stringify(list)); } catch (e) { return onStatus({ error: String(e) }); }
    pendingStamp = null; onStatus({ info: t('editor.stamps.saved', { name }) }); renderProps();
  }
  const saveCustomThemes = (list) => localStorage.setItem('recorte.customThemes', JSON.stringify(list));
  function saveThemeDraft() {
    const d = { ...themeDraft, name: props.querySelector('[data-tf="name"]').value.trim() || themeDraft.name, font: props.querySelector('[data-tf="font"]').value };
    const custom = allThemes().filter((x) => x.id.startsWith('u-') && x.id !== d.id);
    saveCustomThemes([...custom, d]); localStorage.setItem('recorte.theme', d.id);
    themeDraft = null; style.color = d.colors[0]; renderProps();
  }
  /** Conta-gotas (FX-05): cor do fundo original (com espelho) no ponto do conteúdo. */
  function pickColor([x, y], mode) {
    const src = images.get(page.background.asset); if (!src) return;
    const [ax, ay] = page.background.at, f = page.background.flip || {};
    let bx = Math.floor(x - ax), by = Math.floor(y - ay);
    if (bx < 0 || by < 0 || bx >= src.width || by >= src.height) return;
    if (f.h) bx = src.width - 1 - bx;
    if (f.v) by = src.height - 1 - by;
    const c = document.createElement('canvas'); c.width = c.height = 1;
    const x2 = c.getContext('2d', { willReadFrequently: true }); x2.drawImage(src, bx, by, 1, 1, 0, 0, 1, 1);
    const d = x2.getImageData(0, 0, 1, 1).data;
    const hex = '#' + [d[0], d[1], d[2]].map((v) => v.toString(16).padStart(2, '0')).join('').toUpperCase();
    if (mode === 'style') style.color = hex + 'FF'; // conta-gotas do balde (P24): passa a ser a cor atual
    else replaceDraft.from = hex;
    renderProps();
  }
  async function addReplace() {
    if (!replaceDraft.from) return;
    const to = replaceDraft.transparent ? replaceDraft.to.slice(0, 7) + '00' : replaceDraft.to;
    const list = [...(page.background.adjust?.replace || []), { from: replaceDraft.from, to, tol: replaceDraft.tol }];
    replaceDraft.from = null;
    await setAdjust('replace', list);
  }
  /** Cursor (TL-14): insere um cursor próprio ou substitui o selecionado mantendo a ponta no mesmo sítio. */
  async function applyCursor(c, mode) {
    const svg = await (await fetch(new URL('../cursors/' + c.file, import.meta.url))).text();
    const img = new Image(); img.src = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
    await img.decode();
    const k = page.pixelScale || 1, size = Math.round(32 * k), cv = document.createElement('canvas');
    cv.width = cv.height = size; cv.getContext('2d').drawImage(img, 0, 0, size, size);
    URL.revokeObjectURL(img.src);
    const bytes = new Uint8Array(await (await new Promise((ok) => cv.toBlob(ok, 'image/png'))).arrayBuffer());
    const asset = await invokeRaw('doc_put_asset', bytes);
    images = await ensureAssets({ ...page, objects: [...page.objects, { asset }] });
    const hs = [c.hotspot[0] * k, c.hotspot[1] * k];
    snapshot();
    if (mode === 'replace' && selected?.type === 'cursor') {
      const o = selected, oh = o.hotspot || [0, 0];
      const tip = [o.x + oh[0] * (o.w / (images.get(o.asset)?.width || o.w)), o.y + oh[1] * (o.h / (images.get(o.asset)?.height || o.h))];
      Object.assign(o, { asset, w: size, h: size, hotspot: hs, x: Math.round(tip[0] - hs[0]), y: Math.round(tip[1] - hs[1]) });
    } else {
      const [cw, ch] = contentSize(page);
      const o = { id: uid(), type: 'cursor', asset, x: Math.round(cw / 2 - hs[0]), y: Math.round(ch / 2 - hs[1]), w: size, h: size, hotspot: hs };
      page.objects.push(o); selected = o; setTool('select'); selected = o;
    }
    change();
  }
  // ---------- simplificar (SIM-01/02) ----------
  const PALETTES = 'recorte.palettes';
  const savedPalettes = () => JSON.parse(localStorage.getItem(PALETTES) || '[]');
  /** Recria os objetos do esquema a partir de `page.simplify` (paleta, opacidade, original). */
  function applyScheme() {
    const sp = page.simplify;
    page.objects = page.objects.filter((o) => !o.simplify);
    if (!sp) return;
    const [ax, ay] = page.background.at || [0, 0];
    const objs = toEditorObjects(sp.scheme, { palette: sp.palette.map(fromHex), opacity: sp.opacity, showOriginal: sp.showOriginal, size: sp.size })
      .map((o) => ({ ...o, id: uid(), x: o.x + ax, y: o.y + ay }));
    page.objects.unshift(...objs); // por baixo das anotações que já existiam
  }
  async function runSimplify(detail) {
    const bg = backgroundOf(page, images);
    if (!bg || simplifyBusy) return;
    simplifyBusy = true; renderProps();
    await new Promise((r) => setTimeout(r, 20));
    try {
      // Imagens grandes: analisar numa cópia reduzida (o esquema é a traço grosso) e voltar à escala.
      const k = Math.min(1, 1600 / Math.max(bg.width, bg.height));
      const c = document.createElement('canvas'); c.width = Math.round(bg.width * k); c.height = Math.round(bg.height * k);
      const x = c.getContext('2d', { willReadFrequently: true }); x.drawImage(bg, 0, 0, c.width, c.height);
      const s = simplifyImage(x.getImageData(0, 0, c.width, c.height), { detail });
      const up = (v) => Math.round(v / k);
      s.objects = s.objects.map((o) => ({ ...o, x: up(o.x), y: up(o.y), w: up(o.w), h: up(o.h) }));
      const extracted = s.palette.map((p) => toHex(p));
      snapshot();
      const prev = page.simplify;
      page.simplify = {
        detail, scheme: { palette: s.palette, objects: s.objects }, extracted, size: [bg.width, bg.height],
        palette: prev?.custom ? prev.palette : extracted, custom: prev?.custom || false,
        opacity: prev?.opacity ?? 1, showOriginal: prev?.showOriginal ?? false,
      };
      applyScheme();
      change();
    } finally { simplifyBusy = false; renderProps(); }
  }
  function setSimplify(patch) { snapshot(); Object.assign(page.simplify, patch); applyScheme(); change(); }
  function simplifyPanel() {
    const sp = page.simplify, saved = savedPalettes();
    if (!sp) return `<button data-a="simplify" ${simplifyBusy ? 'disabled' : ''}>${t(simplifyBusy ? 'editor.simplify.busy' : 'editor.simplify.run')}</button><p class="hint">${t('editor.simplify.hint')}</p>`;
    const n = page.objects.filter((o) => o.simplify && o.simplify !== 'cover').length;
    return `<p class="hint">${t('editor.simplify.count', { n })}</p>
      <label>${t('editor.simplify.detail')} <output>${sp.detail}</output></label><input type="range" min="1" max="5" value="${sp.detail}" data-c="simp:detail" ${simplifyBusy ? 'disabled' : ''}>
      <label>${t('editor.simplify.palette')}</label>
      <div class="row">${sp.palette.map((c, i) => `<input type="color" data-c="simp:pal:${i}" value="${c.slice(0, 7)}" title="${t('editor.simplify.paletteColor', { n: i + 1 })}">`).join('')}</div>
      <select data-c="simp:palsel" style="width:100%"><option value="">${t('editor.simplify.paletteChoose')}</option><option value="extracted">${t('editor.simplify.paletteExtracted')}</option>
        ${saved.map((p, i) => `<option value="${i}">${escAttr(p.name)}</option>`).join('')}</select>
      <div class="row"><button data-a="palsave">${t('editor.simplify.paletteSave')}</button>${saved.length ? `<button data-a="paldel" title="${t('editor.simplify.paletteDelete.title')}">${t('editor.simplify.paletteDelete')}</button>` : ''}</div>
      <label class="check"><input type="checkbox" data-c="simp:orig" ${sp.showOriginal ? 'checked' : ''}> ${t('editor.simplify.original')}</label>
      <label>${t('editor.simplify.opacity')} <output>${Math.round(sp.opacity * 100)}%</output></label><input type="range" min="10" max="100" value="${Math.round(sp.opacity * 100)}" data-c="simp:opacity">
      <button data-a="simpremove" class="danger">${t('editor.simplify.remove')}</button>`;
  }
  // ---------- ícones genéricos (SIM-03) ----------
  async function insertIcon(ic) {
    let svg = await (await fetch(new URL('../icons/' + ic.file, import.meta.url))).text();
    svg = svg.replaceAll('currentColor', style.color.slice(0, 7));
    const img = new Image(); img.src = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
    await img.decode();
    const k = page.pixelScale || 1, size = Math.round(96 * k), cv = document.createElement('canvas');
    cv.width = cv.height = size; cv.getContext('2d').drawImage(img, 0, 0, size, size);
    URL.revokeObjectURL(img.src);
    const bytes = new Uint8Array(await (await new Promise((ok) => cv.toBlob(ok, 'image/png'))).arrayBuffer());
    const asset = await invokeRaw('doc_put_asset', bytes);
    images = await ensureAssets({ ...page, objects: [...page.objects, { asset }] });
    const [cw, ch] = contentSize(page);
    snapshot();
    const o = { id: uid(), type: 'image', asset, x: Math.round(cw / 2 - size / 2), y: Math.round(ch / 2 - size / 2), w: size, h: size };
    page.objects.push(o); selected = o; setTool('select'); selected = o;
    change();
  }
  function iconGallery() {
    if (!icons) fetch(new URL('../icons/index.json', import.meta.url)).then((r) => r.json()).then((j) => { icons = j; renderProps(); });
    return `<div class="stamps icons" style="--ic:${style.color.slice(0, 7)}">${icons
      ? icons.map((c) => `<button class="stamp" data-icon="${c.id}" title="${t(`icon.${c.id}`)}"><img src="${new URL('../icons/' + c.file, import.meta.url)}" alt="${t(`icon.${c.id}`)}"></button>`).join('')
      : `<p class="hint">${t('common.loading')}</p>`}</div><p class="hint">${t('editor.icons.hint')}</p>`;
  }
  function cursorGallery(mode) {
    if (!cursors) fetch(new URL('../cursors/index.json', import.meta.url)).then((r) => r.json()).then((j) => { cursors = j; renderProps(); });
    return `<h3>${t(mode === 'replace' ? 'editor.cursor.replace' : 'editor.cursor.insert')}</h3><div class="stamps cursors">${cursors
      ? cursors.map((c) => `<button class="stamp" data-cursor="${c.id}" data-cmode="${mode}" title="${t(`cursor.${c.id}`)}"><img src="${new URL('../cursors/' + c.file, import.meta.url)}" alt="${t(`cursor.${c.id}`)}"></button>`).join('')
      : `<p class="hint">${t('common.loading')}</p>`}</div>`;
  }
  // ---------- preenchimento, mover inteligente e texto na imagem (RS-04/05, OCR-05) ----------
  const bgRect = ([x, y, w, h]) => { const [ax, ay] = page.background.at; return [x + ax, y + ay, w, h]; };
  const lineRect = (l) => bgRect(l.rect);
  function lineAt([px, py]) {
    if (!ocrLines) return null;
    const pad = 4 * ratio();
    return ocrLines.find((l) => { const [x, y, w, h] = lineRect(l); return px >= x - pad && py >= y - pad && px <= x + w + pad && py <= y + h + pad; }) || null;
  }
  /** Aplicar só ao texto: troca o retângulo desenhado por um por linha de texto que tenha dentro (OCR no
   *  dispositivo, pedido de novo de cada vez: a página pode ter mudado). Sem texto, fica o retângulo. */
  async function splitToText(o) {
    let lines = [];
    try { lines = await invoke('ocr_layout_current', { index: pageIndex }); } catch (e) { onStatus({ error: String(e) }); return; }
    const i = page.objects.indexOf(o); if (i < 0) return;
    const pad = Math.max(1, 2 * ratio());
    const parts = lines.map(lineRect).map(([x, y, w, h]) => {
      const x1 = Math.max(x - pad, o.x), y1 = Math.max(y - pad, o.y), x2 = Math.min(x + w + pad, o.x + o.w), y2 = Math.min(y + h + pad, o.y + o.h);
      return x2 - x1 > 2 && y2 - y1 > 2 ? { ...structuredClone(o), id: uid(), x: x1, y: y1, w: x2 - x1, h: y2 - y1 } : null;
    }).filter(Boolean);
    if (!parts.length) return onStatus({ info: t('editor.textOnly.none') });
    page.objects.splice(i, 1, ...parts); // o histórico já guardou o estado antes do retângulo
    selected = null; if (parts.length > 1) setMulti(parts); else selected = parts[0];
    change();
  }
  async function loadOcrLines() {
    onStatus({ info: t('editor.textedit.busy') });
    try { ocrLines = await invoke('ocr_layout_current', { index: pageIndex }); }
    catch (e) { ocrLines = []; onStatus({ error: String(e) }); }
    render(); renderProps();
  }
  /** Pixeis do fundo (com espelho/ajustes) numa área do conteúdo, para recortar ou amostrar. */
  function bgCanvas(x, y, w, h) {
    const c = document.createElement('canvas'); c.width = Math.max(1, Math.round(w)); c.height = Math.max(1, Math.round(h));
    const [ax, ay] = page.background.at;
    c.getContext('2d', { willReadFrequently: true }).drawImage(backgroundOf(page, images), -(x - ax), -(y - ay));
    return c;
  }
  /** Mover inteligente: o conteúdo da área passa a uma imagem móvel e o buraco é preenchido. */
  async function liftRegion(patchObj) {
    const { x, y, w, h } = patchObj;
    const c = bgCanvas(x, y, w, h);
    const bytes = new Uint8Array(await (await new Promise((ok) => c.toBlob(ok, 'image/png'))).arrayBuffer());
    const asset = await invokeRaw('doc_put_asset', bytes);
    images = await ensureAssets({ ...page, objects: [...page.objects, { asset }] });
    const img = { id: uid(), type: 'image', asset, x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h) };
    page.objects.push(img); selected = img; setTool('select'); selected = img; change();
  }
  // ---------- seleção de píxeis (P14) ----------
  // As ações trabalham sobre os píxeis do fundo (como «Mover inteligente»); as anotações ficam como estão.
  // O buraco (apagar ou mover) entra no início dos objetos, para mexer só no fundo e não nas anotações.
  const ellipsePts = (s) => Array.from({ length: 48 }, (_, i) => { const a = (i / 48) * Math.PI * 2; return [s.x + s.w / 2 + Math.cos(a) * s.w / 2, s.y + s.h / 2 + Math.sin(a) * s.h / 2]; });
  const selOutline = (s) => s.pts ? s.pts.map(([u, v]) => [s.x + u * s.w, s.y + v * s.h]) : s.shape === 'ellipse' ? ellipsePts(s) : [[s.x, s.y], [s.x + s.w, s.y], [s.x + s.w, s.y + s.h], [s.x, s.y + s.h]];
  /** Máscara da seleção num canvas do tamanho da caixa: branco opaco dentro (`invert`: fora). */
  function selMask(s, invert = false) {
    const c = document.createElement('canvas'); c.width = Math.max(1, Math.round(s.w)); c.height = Math.max(1, Math.round(s.h));
    const cx = c.getContext('2d');
    if (s.mask) {
      const im = cx.createImageData(c.width, c.height);
      for (let i = 0; i < s.mask.length; i++) if (!s.mask[i] !== !invert) im.data.set([255, 255, 255, 255], i * 4);
      cx.putImageData(im, 0, 0);
      return c;
    }
    cx.fillStyle = '#fff';
    if (invert) cx.fillRect(0, 0, c.width, c.height);
    cx.globalCompositeOperation = invert ? 'destination-out' : 'source-over';
    cx.beginPath(); selOutline(s).forEach(([x, y], i) => cx[i ? 'lineTo' : 'moveTo'](x - s.x, y - s.y)); cx.closePath(); cx.fill();
    return c;
  }
  const pngBytes = async (c) => new Uint8Array(await (await new Promise((ok) => c.toBlob(ok, 'image/png'))).arrayBuffer());
  /** Os píxeis do fundo dentro da seleção, com transparência fora dela. */
  function selPixels(s) {
    const c = bgCanvas(s.x, s.y, s.w, s.h), cx = c.getContext('2d');
    cx.globalCompositeOperation = 'destination-in'; cx.drawImage(selMask(s), 0, 0);
    return c;
  }
  /** Forma da seleção nos campos de um objeto `patch` ou `clear` (a máscara da varinha vai como recurso). */
  async function selShapeFields(s, invert = false) {
    const box = { x: Math.round(s.x), y: Math.round(s.y), w: Math.round(s.w), h: Math.round(s.h) };
    if (s.mask || invert) return { ...box, mask: await invokeRaw('doc_put_asset', await pngBytes(selMask(s, invert))) };
    return s.pts ? { ...box, pts: s.pts } : s.shape === 'ellipse' ? { ...box, shape: 'ellipse' } : box;
  }
  async function reloadAssets(extra = []) { images = await ensureAssets({ ...page, objects: [...page.objects, ...extra] }); }
  /** Apagar a seleção: `fill` preenche com o fundo à volta; `clear` deixa transparente. */
  async function eraseSel(mode) {
    const s = pixSel; if (!s) return;
    const o = { id: uid(), type: mode === 'fill' ? 'patch' : 'clear', ...(await selShapeFields(s)) };
    await reloadAssets([o]);
    snapshot(); page.objects.unshift(o); pixSel = null; change();
  }
  /** Mover (deixa o buraco preenchido) ou duplicar a seleção como imagem móvel por cima. */
  async function liftSel(keep) {
    const s = pixSel; if (!s) return;
    const asset = await invokeRaw('doc_put_asset', await pngBytes(selPixels(s)));
    const hole = keep ? null : { id: uid(), type: selBg === 'fill' ? 'patch' : 'clear', ...(await selShapeFields(s)) };
    const img = { id: uid(), type: 'image', asset, x: Math.round(s.x) + (keep ? 12 : 0), y: Math.round(s.y) + (keep ? 12 : 0), w: Math.round(s.w), h: Math.round(s.h) };
    await reloadAssets([img, ...(hole ? [hole] : [])]);
    snapshot(); if (hole) page.objects.unshift(hole); page.objects.push(img);
    pixSel = null; setTool('select'); selected = img; change();
  }
  async function copySel() {
    if (!pixSel) return;
    try { await invokeRaw('clipboard_copy', await pngBytes(selPixels(pixSel))); onStatus({ info: t('editor.sel.copied') }); }
    catch (e) { onStatus({ error: String(e) }); }
  }
  /** Recortar à seleção: a página fica com a caixa dela e, fora de um retângulo, transparente (p. ex. redonda). */
  async function cropSel() {
    const s = pixSel; if (!s) return;
    const rect = !s.mask && !s.pts && s.shape !== 'ellipse';
    const o = rect ? null : { id: uid(), type: 'clear', ...(await selShapeFields(s, true)) };
    if (o) await reloadAssets([o]);
    snapshot(); if (o) page.objects.unshift(o);
    pixSel = null; cropTo({ x: s.x, y: s.y, w: s.w, h: s.h });
  }
  /** Caixa do traço da borracha (para o objeto ter x, y, w, h como os outros). */
  function eraserBounds(o) {
    const xs = o.points.map((q) => q[0]), ys = o.points.map((q) => q[1]), r = o.width / 2;
    Object.assign(o, { x: Math.min(...xs) - r, y: Math.min(...ys) - r, w: Math.max(...xs) - Math.min(...xs) + o.width, h: Math.max(...ys) - Math.min(...ys) + o.width });
  }
  /** Balde de tinta (P15): pinta a zona ligada de cor parecida ao ponto (como a varinha) com a cor atual. */
  async function bucketAt(p) {
    const s = floodAt(p, fillGlobal); if (!s) return;
    const o = { id: uid(), type: 'fill', color: style.color, opacity: fillOpacity / 100, ...(await selShapeFields(s)) };
    await reloadAssets([o]);
    snapshot(); page.objects.unshift(o); change();
  }
  /** A zona ligada de cor parecida ao ponto, no fundo, como seleção { x, y, w, h, mask }. */
  function floodAt(p, global = false) {
    const bg = backgroundOf(page, images); if (!bg) return null;
    const [ax, ay] = page.background.at;
    const c = document.createElement('canvas'); c.width = bg.width; c.height = bg.height;
    const cx = c.getContext('2d', { willReadFrequently: true }); cx.drawImage(bg, 0, 0);
    const m = (global ? colorMask : floodMask)(cx.getImageData(0, 0, c.width, c.height).data, c.width, c.height, p[0] - ax, p[1] - ay, wandTol);
    return m ? { x: m.x + ax, y: m.y + ay, w: m.w, h: m.h, mask: m.mask } : null;
  }
  /** Inverter a seleção (P23): passa a ser o resto da página (como máscara, do tamanho do conteúdo). */
  function invertSel() {
    const s = pixSel; if (!s) return;
    const [cw, ch] = contentSize(page), W = Math.round(cw), H = Math.round(ch);
    const c = document.createElement('canvas'); c.width = W; c.height = H;
    const cx = c.getContext('2d', { willReadFrequently: true });
    cx.fillStyle = '#fff'; cx.fillRect(0, 0, W, H);
    cx.globalCompositeOperation = 'destination-out'; cx.drawImage(selMask(s), Math.round(s.x), Math.round(s.y));
    const d = cx.getImageData(0, 0, W, H).data, mask = new Uint8Array(W * H);
    for (let i = 0; i < mask.length; i++) mask[i] = d[i * 4 + 3] > 127 ? 1 : 0;
    pixSel = { x: 0, y: 0, w: W, h: H, mask }; selTint = null;
    drawUi(); renderProps();
  }
  /** Varinha mágica: a zona ligada de cor parecida ao ponto clicado, no fundo. */
  function wandAt(p) {
    pixSel = floodAt(p, wandGlobal);
    drawUi(); renderProps();
  }
  let selTint = null; // cache do desenho da máscara da varinha
  function drawSelection(r) {
    const s = pixSel, rot = (page.rotation || 0) % 360;
    uctx.save();
    if (s.mask && !rot) {
      if (selTint?.s !== s) { const c = selMask(s), cx = c.getContext('2d'); cx.globalCompositeOperation = 'source-in'; cx.fillStyle = 'rgba(20,184,166,.45)'; cx.fillRect(0, 0, c.width, c.height); selTint = { s, c }; }
      const a = toCanvas([s.x, s.y]), b = toCanvas([s.x + s.w, s.y + s.h]);
      uctx.drawImage(selTint.c, a[0], a[1], b[0] - a[0], b[1] - a[1]);
    }
    uctx.beginPath();
    (s.mask ? [[s.x, s.y], [s.x + s.w, s.y], [s.x + s.w, s.y + s.h], [s.x, s.y + s.h]] : selOutline(s)).forEach((q, i) => { const c = toCanvas(q); uctx[i ? 'lineTo' : 'moveTo'](c[0], c[1]); });
    uctx.closePath();
    if (!s.mask) { uctx.fillStyle = 'rgba(20,184,166,.15)'; uctx.fill(); }
    uctx.lineWidth = 1.5 * r; uctx.setLineDash([5 * r, 4 * r]);
    uctx.strokeStyle = '#fff'; uctx.stroke(); uctx.lineDashOffset = 5 * r; uctx.strokeStyle = '#14b8a6'; uctx.stroke();
    uctx.restore();
  }

  /** Cor do texto numa área: o píxel mais distante da cor do fundo (amostrada nas orlas). */
  function textColorIn([x, y, w, h]) {
    const c = bgCanvas(x - 2, y - 2, w + 4, h + 4), d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    const at = (i) => [d[i], d[i + 1], d[i + 2]];
    const edge = at(0), dist = (p) => Math.hypot(p[0] - edge[0], p[1] - edge[1], p[2] - edge[2]);
    let best = edge, bd = 0;
    for (let i = 0; i < d.length; i += 4) { const p = at(i), dd = dist(p); if (dd > bd) { bd = dd; best = p; } }
    return '#' + best.map((v) => v.toString(16).padStart(2, '0')).join('').toUpperCase() + 'FF';
  }
  function eraseLine(l, replace) {
    const [x, y, w, h] = lineRect(l), m = Math.max(2, h * 0.15);
    const color = replace ? textColorIn([x, y, w, h]) : null;
    snapshot();
    page.objects.push({ id: uid(), type: 'patch', x: x - m, y: y - m, w: w + 2 * m, h: h + 2 * m });
    ocrLines = ocrLines.filter((o) => o !== l); pickedLine = null;
    if (replace) {
      const o = { id: uid(), ...defaultsFor('text', color, style.width), x, y: y - h * 0.12, text: l.text, outline: false, background: null };
      o.font = { ...o.font, size: Math.max(8, Math.round(h * 1.05)), bold: false };
      page.objects.push(o); selected = o; setTool('select'); selected = o; change(); startTextEdit(o);
      return;
    }
    change();
  }
  // ---------- ocultação automática por categoria (RED-01/02) ----------
  async function scanRedactions() {
    redactScan = { busy: true }; renderProps();
    try { redactScan = await invoke('redact_scan_current', { index: pageIndex }); }
    catch (e) { redactScan = { error: String(e) }; }
    renderProps();
  }
  /** Estilo da ocultação automática (P4): pixelizar, desfocar ou tapar; lembrado entre sessões. */
  function redactStyle() {
    try { const s = localStorage.getItem('recorte.redactStyle'); return ['pixelate', 'blur', 'solid'].includes(s) ? s : 'pixelate'; } catch { return 'pixelate'; }
  }
  function setRedactStyle(s) {
    try { localStorage.setItem('recorte.redactStyle', s); } catch { /* sem armazenamento: só esta vez */ }
    snapshot();
    for (const o of page.objects) if (o.redact) o.mode = s;
    change();
  }
  function setRedactCategory(cat, on) {
    snapshot();
    page.objects = page.objects.filter((o) => o.redact !== cat);
    if (on) {
      for (const d of redactScan.detections.filter((x) => x.category === cat)) {
        const [x, y, w, h] = bgRect(d.rect), m = Math.max(3, h * 0.2);
        page.objects.push({ id: uid(), type: 'blur', mode: redactStyle(), strength: 12, color: '#1C2024FF', x: x - m, y: y - m, w: w + 2 * m, h: h + 2 * m, redact: cat });
      }
    }
    change();
  }
  function rotate(deg) {
    snapshot();
    page.rotation = (page.rotation + deg + 360) % 360;
    page.size = [page.size[1], page.size[0]];
    change();
  }
  function setEffect(type, on, values) {
    snapshot();
    page.effects = page.effects.filter((e) => e.type !== type);
    if (on) page.effects.push({ type, ...values });
    change();
  }

  // ---------- painel de propriedades ----------
  const target = () => selected || (tool !== 'select' && tool !== 'crop' ? { ...defaultsFor(tool, style.color, style.width), _tool: true } : null);
  function edit(fn) {
    if (selected) { snapshot(); fn(selected); if (selected.type === 'step') renumberSteps(page); change(); }
    else { fn(styleProxy); localStorage.setItem('recorte.style', JSON.stringify(style)); renderProps(); }
  }
  // Para a ferramenta ativa (sem seleção) só guardamos cor e espessura como estilo atual.
  const styleProxy = new Proxy({}, {
    set(_, k, v) { if (k === 'color') style.color = v; if (k === 'width') style.width = v; return true; },
    get(_, k) { return k === 'stroke' ? styleProxy : k === 'font' ? {} : undefined; },
  });

  // Fonte de um texto ou balão (P23): as do sistema mais comuns; a do tema fica como «do tema».
  const FONTS = ['system-ui', 'Helvetica Neue', 'Arial', 'Verdana', 'Georgia', 'Times New Roman', 'Courier New', 'ui-monospace'];
  const fontSelect = (o) => `<label>${t('editor.props.font')}</label><select data-c="fontfamily" style="width:100%">${[...new Set([o.font.family, ...FONTS])].map((f) => `<option value="${escAttr(f)}" ${o.font.family === f ? 'selected' : ''} style="font-family:${escAttr(f)}">${f === 'system-ui' ? t('editor.props.font.system') : escAttr(f)}</option>`).join('')}</select>`;
  function renderProps() {
    if (!page) { props.innerHTML = ''; return; }
    const o = target();
    const color = o ? (o.type === 'callout' ? o.fill : o.stroke?.color || o.color || style.color) : style.color;
    const width = o?.stroke?.width ?? style.width;
    let h = '';
    if (tool === 'textedit' && !selected) {
      h += `<h3>${t('editor.tool.textedit')}</h3>`;
      if (!ocrLines) h += `<p class="hint">${t('editor.textedit.busy')}</p>`;
      else if (!ocrLines.length) h += `<p class="hint">${t('editor.textedit.none')}</p>`;
      else if (!pickedLine) h += `<p class="hint">${t('editor.textedit.hint', { n: ocrLines.length })}</p>`;
      else h += `<p class="textedit-line">«${escAttr(pickedLine.text)}»</p><div class="row"><button data-a="lineerase">${t('editor.textedit.erase')}</button><button data-a="linereplace" class="primary">${t('editor.textedit.replace')}</button></div>`;
    } else if (tool === 'stamp' && !selected) {
      const q = stampQuery.trim().toLowerCase();
      const list = (stamps || []).filter((s) => !q || s.keywords.some((k) => k.includes(q)) || s.name.toLowerCase().includes(q) || stampName(s).toLowerCase().includes(q));
      const mine = customStamps().filter((s) => !q || s.name.toLowerCase().includes(q) || s.keywords.some((k) => k.toLowerCase().includes(q)));
      h += `<h3>${t('editor.stamps')}</h3><input type="search" data-c="stampq" placeholder="${t('editor.stamps.search')}" value="${stampQuery}" style="width:100%">`;
      if (pendingStamp) {
        h += `<div class="stamp-form"><img src="${pendingStamp.data}" alt="" style="max-width:96px;max-height:96px">
          <label>${t('editor.stamps.name')}</label><input data-sf="name" value="${escAttr(pendingStamp.name)}" style="width:100%">
          <label>${t('editor.stamps.keywords')}</label><input data-sf="keywords" placeholder="${t('editor.stamps.keywords.placeholder')}" style="width:100%">
          <div class="row"><button data-a="stampsave" class="primary">${t('common.save')}</button><button data-a="stampcancel">${t('common.cancel')}</button></div></div>`;
      }
      h += `<h4>${t('editor.stamps.mine')}</h4><div class="stamps">${mine.map((s) => `<span class="stamp-own"><button class="stamp" data-ustamp="${s.id}" title="${escAttr(s.name)}"><img src="${s.data}" alt="${escAttr(s.name)}"></button><button class="icon" data-ustamprm="${s.id}" title="${t('editor.stamps.remove')}">✕</button></span>`).join('') || `<p class="hint">${t('editor.stamps.mineNone')}</p>`}</div>
        <button data-a="stampimport">${t('editor.stamps.import')}</button>
        <h4>${t('editor.stamps.builtin')}</h4>`;
      h += `
        <div class="stamps">${stamps ? list.map((s) => `<button class="stamp" data-stamp="${s.id}" title="${stampName(s)}"><img src="${new URL('../stamps/' + s.file, import.meta.url)}" alt="${stampName(s)}"></button>`).join('') || `<p class="hint">${t('editor.stamps.none')}</p>` : `<p class="hint">${t('common.loading')}</p>`}</div>`;
      if (!stamps) fetch(new URL('../stamps/index.json', import.meta.url)).then((r) => r.json()).then((j) => { stamps = j; renderProps(); });
      h += cursorGallery('insert');
    } else if ((tool === 'fill' || tool === 'eraser') && !selected) {
      h += `<h3>${t(tool === 'fill' ? 'editor.tool.fill' : 'editor.tool.eraser')}</h3><p class="hint">${t(tool === 'fill' ? 'editor.fill.hint' : 'editor.eraser.hint')}</p>`;
      if (tool === 'fill') {
        h += `<label>${t('editor.props.color')}</label><div class="swatches">${currentTheme().colors.map((c) => `<button class="sw${c === style.color ? ' on' : ''}" data-color="${c}" style="--c:${c}" aria-label="${c}"></button>`).join('')}
            <input type="color" data-a="color" value="${style.color.slice(0, 7)}" title="${t('editor.props.otherColor')}"></div>
          <button data-a="pickstyle" class="${picking === 'style' ? 'on' : ''}" title="${t('editor.fill.pick.title')}">${t('editor.fill.pick')}</button>
          <label>${t('editor.replace.tolerance')} <output>${wandTol}</output></label><input type="range" min="0" max="128" value="${wandTol}" data-a="wandtol">
          <label>${t('editor.props.opacity')} <output>${fillOpacity}%</output></label><input type="range" min="10" max="100" value="${fillOpacity}" data-a="fillopacity">
          <label class="check"><input type="checkbox" data-c="fillglobal" ${fillGlobal ? 'checked' : ''}> ${t('editor.sel.global')}</label>`;
      } else h += `<label>${t('editor.props.width')} <output>${eraserWidth}</output></label><input type="range" min="2" max="200" value="${eraserWidth}" data-a="erasewidth">
        <label>${t('editor.props.shape')}</label>${iconSeg([['round', t('editor.eraser.round'), 'ellipse'], ['square', t('editor.eraser.square'), 'rect']], 'ercap', eraserCap)}`;
    } else if (tool === 'pixsel' && !selected) {
      // Seleção de píxeis (P14, painel como o da P24): forma por ícones, fundo para apagar e mover, ações.
      h += `<h3>${t('editor.tool.pixsel')}</h3><p class="hint">${t(pixSel ? 'editor.sel.ready' : 'editor.sel.hint')}</p>
        <label>${t('editor.props.shape')}</label>${iconSeg([['rect', t('editor.shape.rect')], ['ellipse', t('editor.shape.ellipse')], ['polygon', t('editor.tool.polygon')], ['free', t('editor.erase.free')], ['wand', t('editor.sel.wand')]], 'sshape', selShape)}
        ${selShape === 'wand' ? `<label>${t('editor.replace.tolerance')} <output>${wandTol}</output></label><input type="range" min="0" max="128" value="${wandTol}" data-a="wandtol">
          <label class="check"><input type="checkbox" data-c="wandglobal" ${wandGlobal ? 'checked' : ''}> ${t('editor.sel.global')}</label>` : ''}
        ${selShape === 'polygon' ? `<p class="hint">${t('editor.polygon.hint')}</p>` : ''}
        ${selShape === 'rect' || selShape === 'ellipse' ? `<label class="check" title="${t('editor.sel.snap.title')}"><input type="checkbox" data-c="selsnap" ${selSnap ? 'checked' : ''}> ${t('editor.sel.snap')}</label>` : ''}
        <label>${t('editor.sel.background')}</label><div class="seg">${[['clear', t('editor.sel.bg.clear')], ['fill', t('editor.sel.bg.fill')]].map(([k, l]) => `<button data-selbg="${k}" class="${selBg === k ? 'on' : ''}">${l}</button>`).join('')}</div>
        ${pixSel ? `<div class="row"><button data-a="selmove" class="primary">${t('editor.sel.move')}</button><button data-a="seldup">${t('editor.sel.duplicate')}</button><button data-a="selcopy">${t('editor.sel.copy')}</button></div>
          <div class="row"><button data-a="selerase" title="${t('editor.sel.erase.title')}">${t('editor.sel.erase')}</button><button data-a="selcrop" title="${t('editor.sel.crop.title')}">${t('editor.sel.crop')}</button></div>
          <div class="row"><button data-a="selinvert" title="${t('editor.sel.invert.title')}">${t('editor.sel.invert')}</button><button data-a="seldeselect">${t('editor.sel.deselect')}</button><button data-a="saveasstamp">${t('editor.stamps.saveAs')}</button></div>` : ''}`;
    } else if (tool === 'cutout' && !selected) {
      h += `<h3>${t('editor.tool.cutout')}</h3>`;
      if ((page.rotation || 0) % 360) h += `<p class="hint">${t('editor.cutout.rotated')}</p>`;
      else if (!cutBand) h += `<p class="hint">${t('editor.cutout.hint')}</p>`;
      else h += `<p class="hint">${t(cutBand.axis === 'y' ? 'editor.cutout.bandH' : 'editor.cutout.bandV', { n: Math.round(cutBand.to - cutBand.from) })}</p>
        <label>${t('editor.cutout.seam')}</label><select data-a="cutstyle">${[['none', t('editor.cutout.seam.none')], ['wave', t('editor.cutout.seam.wave')], ['torn', t('editor.cutout.seam.torn')]].map(([k, l]) => `<option value="${k}" ${cutStyle === k ? 'selected' : ''}>${l}</option>`).join('')}</select>
        <div class="row"><button data-a="cut-apply" class="primary">${t('editor.cutout.apply')}</button><button data-a="cut-cancel">${t('common.cancel')}</button></div>`;
    } else if (cropRect) {
      h += `<h3>${t('editor.tool.crop')}</h3><p class="hint">${Math.round(cropRect.w)} × ${Math.round(cropRect.h)} px</p>
        <div class="row"><button data-a="crop-apply" class="primary">${t('editor.crop.apply')}</button><button data-a="crop-cancel">${t('common.cancel')}</button></div>`;
    } else if (o && o.type === 'patch' && (!o._tool || tool === 'erase')) {
      if (o._tool) {
        h += `<h3>${t('editor.tool.erase')}</h3><p class="hint">${t('editor.erase.hint')}</p>
          <label>${t('editor.props.shape')}</label>${iconSeg([['rect', t('editor.shape.rect')], ['ellipse', t('editor.shape.ellipse')], ['polygon', t('editor.tool.polygon')], ['free', t('editor.erase.free')]], 'eshape', eraseShape)}
          ${eraseShape === 'polygon' ? `<p class="hint">${t('editor.polygon.hint')}</p>` : ''}`;
        if (erasedCount) h += `<p class="hint ok">${t('editor.erase.done', { n: erasedCount })}</p>`;
      } else {
        h += `<h3>${t('editor.erase.selected')}</h3><p class="hint">${t('editor.erase.selectedHint')}</p>
          <div class="row"><button data-a="deselect" class="primary">${t('editor.erase.finish')}</button><button data-a="del" title="${t('editor.erase.restore.title')}">${t('editor.erase.restore')}</button></div>`;
      }
    } else if (multi.length > 1) {
      const grouped = multi[0].group && multi.every((m) => m.group === multi[0].group);
      h += `<h3>${t('editor.obj.multi', { n: multi.length })}</h3>
        <div class="row">${grouped ? `<button data-a="ungroup">${t('editor.obj.ungroup')}</button>` : `<button data-a="group" class="primary">${t('editor.obj.group')}</button>`}<button data-a="lock">${t('editor.obj.lock')}</button></div>
        <label>${t('editor.obj.align')}</label><div class="seg">${[['left', '⇤', t('editor.obj.align.left')], ['center', '↔', t('editor.obj.align.center')], ['right', '⇥', t('editor.obj.align.right')], ['top', '⤒', t('editor.obj.align.top')], ['middle', '↕', t('editor.obj.align.middle')], ['bottom', '⤓', t('editor.obj.align.bottom')]].map(([k, sym, tip]) => `<button data-align2="${k}" title="${tip}">${sym}</button>`).join('')}</div>
        <div class="row"><button data-a="copyobj">${t('editor.sel.copy')}</button><button data-a="delmulti" class="danger">${t('editor.props.delete')}</button></div>
        <p class="hint">${t('editor.obj.hint')}</p>`;
    } else if (o) {
      const name = o.type === 'rect' && o.pts ? t('editor.shape.shape') : OBJECT_NAMES[o.type];
      h += `<h3>${name}${o._tool ? ` <small>${t('editor.props.toolStyle')}</small>` : ''}</h3>`;
      if (o._tool && tool === 'polygon') h += `<p class="hint">${t('editor.polygon.hint')}</p>`;
      if (!['image', 'cursor', 'blur', 'spotlight'].includes(o.type) || o.mode === 'solid') {
        h += `<label>${t('editor.props.color')}</label><div class="swatches">${currentTheme().colors.map((c) => `<button class="sw${c === color ? ' on' : ''}" data-color="${c}" style="--c:${c}" aria-label="${c}"></button>`).join('')}
          <input type="color" data-a="color" value="${color.slice(0, 7)}" title="${t('editor.props.otherColor')}"></div>`;
      }
      if (['arrow', 'line', 'rect', 'ellipse', 'pen', 'magnify'].includes(o.type) || o._tool) {
        h += `<label>${t('editor.props.width')} <output>${Math.round(width)}</output></label><input type="range" min="1" max="40" value="${width}" data-a="width">`;
      }
      if (['arrow', 'line', 'rect', 'ellipse'].includes(o.type) && !o._tool) {
        h += `<label>${t('editor.props.dash')}</label><div class="seg">${['solid', 'dash', 'dot'].map((d) => `<button data-dash="${d}" class="${o.stroke.dash === d ? 'on' : ''}">${{ solid: t('editor.dash.solid'), dash: t('editor.dash.dash'), dot: t('editor.dash.dot') }[d]}</button>`).join('')}</div>`;
      }
      if ((o.type === 'arrow' || o.type === 'line') && !o._tool) {
        // Pontas (P24): tipo de cada ponta e tamanho.
        const kinds = [['none', t('editor.heads.none')], ['arrow', t('editor.heads.arrow')], ['open', t('editor.heads.open')], ['dot', t('editor.heads.dot')]];
        const sym = { start: { none: '—', arrow: '◀', open: '‹', dot: '●' }, end: { none: '—', arrow: '▶', open: '›', dot: '●' } };
        for (const w of ['start', 'end']) h += `<label>${w === 'start' ? t('editor.heads.startLabel') : t('editor.heads.endLabel')}</label><div class="seg">${kinds.map(([kd, tip]) => `<button data-head="${w}:${kd}" title="${tip}" class="${(o.heads[w] || 'none') === kd ? 'on' : ''}">${sym[w][kd]}</button>`).join('')}</div>`;
        if (o.heads.start !== 'none' || o.heads.end !== 'none') h += `<label>${t('editor.heads.size')} <output>${Math.round((o.headSize ?? 1) * 100)}%</output></label><input type="range" min="50" max="300" step="10" value="${Math.round((o.headSize ?? 1) * 100)}" data-a="headsize">`;
      }
      if ((o.type === 'rect' || o.type === 'ellipse') && !o._tool) {
        h += `<label class="check"><input type="checkbox" data-a="fill" ${o.fill ? 'checked' : ''}> ${t('editor.props.fill')}</label>
          ${o.fill ? `<div class="row"><input type="color" data-a="fillcolor" value="${o.fill.slice(0, 7)}" aria-label="${t('editor.props.fillColor')}"><span class="hint">${t('editor.props.fillColor')}</span></div>` : ''}`;
        if (o.type === 'rect') {
          const cur = ptShapeOf(o);
          h += `<label>${t('editor.props.shape')}</label>${iconSeg(Object.keys(PT_SHAPES).map((f) => [f, PT_SHAPES[f]]), 'ptshape', cur)}`;
        }
        if (o.type === 'rect' && !o.pts) h += `<label>${t('editor.props.radius')} <output>${o.radius}</output></label><input type="range" min="0" max="80" value="${o.radius}" data-a="radius">`;
      }
      if (o.type === 'text' && !o._tool) {
        h += `${fontSelect(o)}<label>${t('editor.props.size')} <output>${o.font.size}</output></label><input type="range" min="8" max="160" value="${o.font.size}" data-a="fontsize">
          <div class="seg"><button data-a="bold" class="${o.font.bold ? 'on' : ''}"><b>${t('editor.props.boldShort')}</b></button><button data-a="italic" class="${o.font.italic ? 'on' : ''}"><i>${t('editor.props.italicShort')}</i></button><button data-a="underline" class="${o.font.underline ? 'on' : ''}" title="${t('editor.props.underline')}"><u>S</u></button><button data-a="strike" class="${o.font.strike ? 'on' : ''}" title="${t('editor.props.strike')}"><s>S</s></button>
          ${['left', 'center', 'right'].map((a) => `<button data-align="${a}" title="${{ left: t('editor.align.left'), center: t('editor.align.center'), right: t('editor.align.right') }[a]}" class="${o.align === a ? 'on' : ''}">${{ left: '⯇', center: '≡', right: '⯈' }[a]}</button>`).join('')}</div>
          <label class="check"><input type="checkbox" data-a="textbg" ${o.background ? 'checked' : ''}> ${t('editor.props.background')}</label>
          <label class="check"><input type="checkbox" data-a="outline" ${o.outline ? 'checked' : ''}> ${t('editor.props.outline')}</label>
          ${o.outline ? `<div class="row"><input type="color" data-a="outlinecolor" value="${(o.outlineColor || '#000000').slice(0, 7)}" aria-label="${t('editor.props.outlineColor')}"><span class="hint">${t('editor.props.outlineColor')}</span></div>
            <label>${t('editor.props.outlineWidth')} <output>${Math.round(o.outlineWidth || o.font.size / 7)}</output></label><input type="range" min="1" max="24" value="${Math.round(o.outlineWidth || o.font.size / 7)}" data-a="outlinewidth">` : ''}
          <button data-a="edittext">${t('editor.props.editText')}</button>`;
      }
      if (o.type === 'blur') h += `<label>${t('editor.props.shape')}</label>${iconSeg([['rect', t('editor.shape.rect')], ['ellipse', t('editor.shape.ellipse')]], 'blurshape', o._tool ? blurShape : o.shape || 'rect')}`;
      if (o._tool && o.type === 'highlight') h += `<label>${t('editor.props.shape')}</label>${iconSeg([['rect', t('editor.shape.rect')], ['free', t('editor.erase.free')]], 'hlshape', hlShape)}`;
      if (o._tool && (o.type === 'blur' || (o.type === 'highlight' && hlShape === 'rect'))) h += `<label class="check" title="${t('editor.textOnly.title')}"><input type="checkbox" data-c="textonly" ${textOnly ? 'checked' : ''}> ${t('editor.textOnly')}</label>`;
      if (o._tool && o.type === 'spotlight') h += `<label>${t('editor.props.shape')}</label>${iconSeg([...['rounded', 'ellipse', 'rect'].map((f) => [f, SHAPES[f]]), ['polygon', t('editor.tool.polygon')]], 'spotshape', spotShape)}
        ${spotShape === 'polygon' ? `<p class="hint">${t('editor.polygon.hint')}</p>` : ''}`;
      if (o._tool && o.type === 'pen') h += `<label class="check"><input type="checkbox" data-c="pensmooth" ${penSmooth ? 'checked' : ''}> ${t('editor.pen.smooth')}</label>`;
      if (o.type === 'blur' && !o._tool) {
        h += `<label>${t('editor.props.mode')}</label><div class="seg">${['pixelate', 'blur', 'solid'].map((m) => `<button data-mode="${m}" class="${o.mode === m ? 'on' : ''}">${{ pixelate: t('editor.blur.pixelate'), blur: t('editor.blur.blur'), solid: t('editor.blur.solid') }[m]}</button>`).join('')}</div>
          ${o.mode !== 'solid' ? `<label>${t('editor.props.strength')} <output>${o.strength}</output></label><input type="range" min="3" max="40" value="${o.strength}" data-a="strength">` : ''}`;
      }
      if (o.type === 'callout' && !o._tool) {
        h += `<label>${t('editor.props.shape')}</label>${iconSeg(['rounded', 'ellipse', 'rect'].map((f) => [f, SHAPES[f]]), 'shape', o.shape)}
          ${fontSelect(o)}<label>${t('editor.props.textSize')} <output>${o.font.size}</output></label><input type="range" min="8" max="120" value="${o.font.size}" data-a="fontsize">
          <div class="seg"><button data-a="bold" class="${o.font.bold ? 'on' : ''}"><b>${t('editor.props.boldShort')}</b></button><button data-a="underline" class="${o.font.underline ? 'on' : ''}" title="${t('editor.props.underline')}"><u>S</u></button><button data-a="strike" class="${o.font.strike ? 'on' : ''}" title="${t('editor.props.strike')}"><s>S</s></button>${['left', 'center', 'right'].map((a) => `<button data-align="${a}" title="${{ left: t('editor.align.left'), center: t('editor.align.center'), right: t('editor.align.right') }[a]}" class="${o.align === a ? 'on' : ''}">${{ left: '⯇', center: '≡', right: '⯈' }[a]}</button>`).join('')}</div>
          <div class="row"><input type="color" data-a="textcolor" value="${o.color.slice(0, 7)}" aria-label="${t('editor.props.textColor')}"><span class="hint">${t('editor.props.textColor')}</span></div>
          <div class="row"><input type="color" data-a="bordercolor" value="${(o.stroke?.width > 0 ? o.stroke.color : '#000000').slice(0, 7)}" aria-label="${t('editor.props.borderColor')}"><span class="hint">${t('editor.props.borderColor')}</span></div>
          <label>${t('editor.props.borderWidth')} <output>${o.stroke?.width || 0}</output></label><input type="range" min="0" max="20" value="${o.stroke?.width || 0}" data-a="borderwidth">
          <label>${t('editor.props.tailWidth')} <output>${Math.round((o.tailWidth ?? 1) * 100)}%</output></label><input type="range" min="30" max="300" step="10" value="${Math.round((o.tailWidth ?? 1) * 100)}" data-a="tailwidth">
          <label>${t('editor.props.valign')}</label><div class="seg">${[['top', '⤒', t('editor.obj.align.top')], ['middle', '↕', t('editor.obj.align.middle')], ['bottom', '⤓', t('editor.obj.align.bottom')]].map(([k, sym, tip]) => `<button data-valign="${k}" title="${tip}" class="${(o.valign || 'middle') === k ? 'on' : ''}">${sym}</button>`).join('')}</div>
          <button data-a="edittext">${t('editor.props.editText')}</button>`;
      }
      if ((o.type === 'magnify' || o.type === 'spotlight') && !o._tool) {
        h += `<label>${t('editor.props.shape')}</label>${iconSeg((o.type === 'magnify' ? ['ellipse', 'rect'] : ['rounded', 'ellipse', 'rect']).map((f) => [f, SHAPES[f]]), 'shape', o.pts ? 'polygon' : o.shape)}`;
        h += o.type === 'magnify'
          ? `<label>${t('editor.props.magnification')} <output>${o.scale.toFixed(1)}×</output></label><input type="range" min="1.2" max="5" step="0.1" value="${o.scale}" data-a="magscale">`
          : `<label>${t('editor.props.dim')} <output>${Math.round(o.dim * 100)}%</output></label><input type="range" min="0" max="90" value="${Math.round(o.dim * 100)}" data-a="dim">
            <div class="row"><input type="color" data-a="dimcolor" value="${(o.dimColor || '#000000').slice(0, 7)}" aria-label="${t('editor.props.dimColor')}"><span class="hint">${t('editor.props.dimColor')}</span></div>
            <label>${t('editor.props.blurAround')} <output>${o.blur || 0}</output></label><input type="range" min="0" max="30" value="${o.blur || 0}" data-a="spotblur">`;
      }
      if (o.type === 'step' && !o._tool) {
        h += `<label>${t('editor.props.sequence')}</label><div class="seg">${['numeric', 'upper', 'lower'].map((s) => `<button data-seq="${s}" class="${o.seq === s ? 'on' : ''}">${{ numeric: '1 2 3', upper: 'A B C', lower: 'a b c' }[s]}</button>`).join('')}</div>
          <label>${t('editor.props.shape')}</label>${iconSeg([['ellipse', t('editor.step.circle')], ['rect', t('editor.step.square')]], 'stepshape', o.shape === 'square' ? 'rect' : 'ellipse')}
          <div class="row"><input type="color" data-a="textcolor" value="${o.textColor.slice(0, 7)}" aria-label="${t('editor.props.textColor')}"><span class="hint">${t('editor.props.textColor')}</span></div>
          <label>${t('editor.step.value')}</label><input data-a="steplabel" value="${escAttr(o.fixed ? o.label : '')}" placeholder="${escAttr(o.label)}" maxlength="4" style="width:100%">
          <small class="hint">${t('editor.step.valueHint')}</small>
          <div class="row"><button data-a="steprestart" title="${t('editor.step.restart.title')}">${t('editor.step.restart')}</button></div>`;
      }
      if (['arrow', 'line', 'rect', 'ellipse', 'step', 'callout', 'magnify'].includes(o.type) && !o._tool) {
        h += `<label class="check"><input type="checkbox" data-a="shadow" ${o.shadow ? 'checked' : ''}> ${t('editor.props.shadow')}</label>`;
      }
      if (!o._tool && !['blur', 'spotlight', 'magnify'].includes(o.type)) {
        h += `<label>${t('editor.props.opacity')} <output>${Math.round((o.opacity ?? 1) * 100)}%</output></label><input type="range" min="10" max="100" value="${Math.round((o.opacity ?? 1) * 100)}" data-a="opacity">`;
      }
      if (!o._tool) h += `<div class="row"><button data-a="front">${t('editor.props.front')}</button><button data-a="back">${t('editor.props.back')}</button></div>
        <div class="row"><button data-a="dup">${t('editor.props.duplicate')}</button><button data-a="del" class="danger">${t('editor.props.delete')}</button></div>
        <div class="row"><button data-a="copyobj">${t('editor.sel.copy')}</button><button data-a="lock" title="${t('editor.obj.lock.title')}">${t('editor.obj.lock')}</button></div>
        ${o.type === 'image' ? `<div class="row"><button data-a="saveasstamp">${t('editor.stamps.saveAs')}</button></div>` : ''}`;
      if (o._tool || selected) h += `<div class="row"><button data-a="fav">${t('editor.props.saveStyle')}</button></div>`;
    }
    if (o && o.type === 'cursor' && !o._tool) h += cursorGallery('replace');
    if (favorites.length) {
      h += `<h3>${t('editor.favorites')}</h3><div class="favs">${favorites.map((f, i) => `<button class="fav" data-fav="${i}" title="${f.tool} · ${f.width}px" style="--c:${f.color}"><span></span>${f.tool}</button>`).join('')}</div>`;
    }
    const fx = (t) => page.effects.find((e) => e.type === t);
    const border = fx('border'), shadow = fx('shadow'), edge = fx('edge'), wm = fx('watermark'), cap = fx('caption'), persp = fx('perspective'), curl = fx('curl'), refl = fx('reflection');
    const adj = { brightness: 100, contrast: 100, saturation: 100, grayscale: false, invert: false, sepia: 0, blur: 0, sharpen: 0, replace: [], ...page.background.adjust };
    const theme = currentTheme();
    // Texto do passo (P3): preenchido no modo passos a partir do elemento clicado, editável aqui.
    if (!o && (pages.length > 1 || page.note)) {
      h += `<h3>${t('editor.page.note')}</h3><textarea data-a="pagenote" rows="2" style="width:100%" placeholder="${escAttr(t('editor.page.note.placeholder'))}">${escAttr(page.note || '')}</textarea>`;
    }
    h += `<h3>${t('editor.redact')}</h3>` + (() => {
      if (!redactScan) return `<button data-a="redactscan">${t('editor.redact.scan')}</button><p class="hint">${t('editor.redact.hint')}</p>`;
      if (redactScan.busy) return `<p class="hint">${t('editor.redact.busy')}</p>`;
      if (redactScan.error) return `<p class="err">${escAttr(redactScan.error)}</p><button data-a="redactscan">${t('editor.redact.scan')}</button>`;
      const counts = {}; for (const d of redactScan.detections) counts[d.category] = (counts[d.category] || 0) + 1;
      const cats = Object.keys(counts);
      const labels = { face: t('redact.cat.face'), email: t('redact.cat.email'), phone: t('redact.cat.phone'), nif: t('redact.cat.nif'), niss: t('redact.cat.niss'), iban: t('redact.cat.iban'), card: t('redact.cat.card'), ip: t('redact.cat.ip'), url: t('redact.cat.url'), date: t('redact.cat.date'), address: t('redact.cat.address') };
      const st = redactStyle();
      const styleSel = `<label>${t('editor.redact.style')}</label><select data-c="redactstyle">${[['pixelate', t('editor.redact.style.pixelate')], ['blur', t('editor.redact.style.blur')], ['solid', t('editor.redact.style.solid')]].map(([k, l]) => `<option value="${k}" ${st === k ? 'selected' : ''}>${l}</option>`).join('')}</select>`;
      return (cats.length ? cats.map((c) => `<label class="check"><input type="checkbox" data-c="redact:${c}" ${page.objects.some((o) => o.redact === c) ? 'checked' : ''}> ${labels[c] || c} <small>(${counts[c]})</small></label>`).join('')
        + styleSel + `<div class="row"><button data-a="redactall">${t('editor.redact.all')}</button><button data-a="redactscan">${t('editor.redact.rescan')}</button></div>`
        : `<p class="hint">${t('editor.redact.nothing')}</p><button data-a="redactscan">${t('editor.redact.rescan')}</button>`)
        + (redactScan.facesError ? `<p class="hint">${t('editor.redact.noFaces')}</p>` : '');
    })();
    const nLocked = page.objects.filter((x) => x.locked).length;
    h += `<h3>${t('editor.section.objects')}</h3>
      ${aiReady ? `<div class="row"><button data-a="aiannotate" title="${t('editor.ai.annotate.title')}">${t('editor.ai.annotate')}</button><button data-a="aitranslate" title="${t('editor.ai.translate.title')}">${t('editor.ai.translate')}</button></div>` : ''}
      <div class="row"><button data-a="selall" title="${t('editor.obj.selectAll.title')}">${t('editor.obj.selectAll')}</button>${objClip ? `<button data-a="pasteinplace" title="${t('editor.obj.pasteInPlace.title')}">${t('editor.obj.pasteInPlace')}</button><button data-a="pastestyle" title="${t('editor.obj.pasteStyle.title')}">${t('editor.obj.pasteStyle')}</button>` : ''}</div>
      <div class="row"><button data-a="flatten" title="${t('editor.obj.flatten.title')}" ${page.objects.length ? '' : 'disabled'}>${t('editor.obj.flatten')}</button>${page.unflatten ? `<button data-a="unflatten">${t('editor.obj.unflatten')}</button>` : ''}${nLocked ? `<button data-a="unlockall">${t('editor.obj.unlockAll', { n: nLocked })}</button>` : ''}</div>
      <div class="row"><button data-a="revert" title="${t('editor.obj.revert.title')}">${t('editor.obj.revert')}</button>${page.guide ? `<button data-a="editguide" title="${t('editor.guide.edit.title')}">${t('editor.guide.edit')}</button><button data-a="guidevideo" title="${t('editor.guide.video.title')}">${t('editor.guide.video')}</button>` : ''}</div>`;
    h += `<h3>${t('editor.section.image')}</h3>
      <div class="row"><button data-a="rotl" title="${t('editor.image.rotateLeft')}">⟲ 90°</button><button data-a="rotr" title="${t('editor.image.rotateRight')}">⟳ 90°</button><button data-a="croptool">${t('editor.tool.crop')}</button></div>
      <div class="row"><button data-a="fliph" class="${page.background.flip?.h ? 'on' : ''}" title="${t('editor.image.flipH.title')}">${t('editor.image.flipH')}</button><button data-a="flipv" class="${page.background.flip?.v ? 'on' : ''}" title="${t('editor.image.flipV.title')}">${t('editor.image.flipV')}</button></div>
      <div class="row"><button data-a="trim" title="${t('editor.image.trim.title')}">${t('editor.image.trim')}</button></div>
      <label>${t('editor.image.outputSize')} <output>${Math.round(page.outputScale * 100)}% · ${Math.round(page.size[0] * page.outputScale)} × ${Math.round(page.size[1] * page.outputScale)} px</output></label>
      <input type="range" min="10" max="200" step="5" value="${Math.round(page.outputScale * 100)}" data-a="outscale">
      <div class="row"><input type="number" min="8" max="20000" value="${Math.round(page.size[0] * page.outputScale)}" data-c="outpx:w" aria-label="${t('editor.image.widthPx')}" style="width:6em"> × <input type="number" min="8" max="20000" value="${Math.round(page.size[1] * page.outputScale)}" data-c="outpx:h" aria-label="${t('editor.image.heightPx')}" style="width:6em"> px</div>
      <label>${t('editor.image.rotateBy')}</label>
      <div class="row"><input type="number" min="-359" max="359" step="1" value="${rotDraft}" data-c="rotdeg" aria-label="${t('editor.image.rotateBy')}" style="width:5em">°<button data-a="rotapply" title="${t('editor.image.rotateBy.title')}">${t('editor.image.rotate')}</button></div>
      <label>${t('editor.canvas')}</label>
      <div class="row"><input type="color" data-c="canvasfill" value="${(page.canvas?.fill && !/00$/i.test(page.canvas.fill) ? page.canvas.fill : '#FFFFFF').slice(0, 7)}" aria-label="${t('editor.canvas.color')}"><label class="check"><input type="checkbox" data-c="canvason" ${page.canvas?.fill && !/00$/i.test(page.canvas.fill) ? 'checked' : ''}> ${t('editor.canvas.color')}</label></div>
      <div class="row"><input type="number" min="1" max="2000" value="${marginDraft}" data-c="margin" aria-label="${t('editor.canvas.margin')}" style="width:5em"> px <button data-a="addmargin" title="${t('editor.canvas.margin.title')}">${t('editor.canvas.margin')}</button></div>
      <details ${!isNeutralAdj(adj) ? 'open' : ''}><summary>${t('editor.adjust')}</summary>
        <label>${t('editor.adjust.brightness')} <output>${adj.brightness}%</output></label><input type="range" min="20" max="200" value="${adj.brightness}" data-c="adj:brightness">
        <label>${t('editor.adjust.contrast')} <output>${adj.contrast}%</output></label><input type="range" min="20" max="200" value="${adj.contrast}" data-c="adj:contrast">
        <label>${t('editor.adjust.saturation')} <output>${adj.saturation}%</output></label><input type="range" min="0" max="200" value="${adj.saturation}" data-c="adj:saturation">
        <label class="check"><input type="checkbox" data-c="adj:grayscale" ${adj.grayscale ? 'checked' : ''}> ${t('editor.adjust.grayscale')}</label>
        <label class="check"><input type="checkbox" data-c="adj:invert" ${adj.invert ? 'checked' : ''}> ${t('editor.adjust.invert')}</label>
        <label>${t('editor.filter.sepia')} <output>${adj.sepia}%</output></label><input type="range" min="0" max="100" value="${adj.sepia}" data-c="adj:sepia">
        <label>${t('editor.filter.blur')} <output>${adj.blur}%</output></label><input type="range" min="0" max="100" value="${adj.blur}" data-c="adj:blur">
        <label>${t('editor.filter.sharpen')} <output>${adj.sharpen}%</output></label><input type="range" min="0" max="100" value="${adj.sharpen}" data-c="adj:sharpen">
        ${!isNeutralAdj(adj) ? `<button data-a="adjreset">${t('editor.adjust.reset')}</button>` : ''}
      </details>
      <details ${replaceDraft.from || adj.replace.length ? 'open' : ''}><summary>${t('editor.replace')}</summary>
        <div class="row"><button data-a="pickcolor" class="${picking === true ? 'on' : ''}" title="${t('editor.replace.pick.title')}">${t('editor.replace.pick')}</button>
          ${replaceDraft.from ? `<span class="swatch-mini" style="--c:${replaceDraft.from}" title="${replaceDraft.from}"></span> →` : ''}
          <input type="color" data-c="rep:to" aria-label="${t('editor.replace.to')}" value="${replaceDraft.to.slice(0, 7)}" ${replaceDraft.transparent ? 'disabled' : ''}></div>
        <label class="check"><input type="checkbox" data-c="rep:transparent" ${replaceDraft.transparent ? 'checked' : ''}> ${t('editor.replace.transparent')}</label>
        <label>${t('editor.replace.tolerance')} <output>${replaceDraft.tol}%</output></label><input type="range" min="0" max="60" value="${replaceDraft.tol}" data-c="rep:tol">
        <button data-a="repadd" ${replaceDraft.from ? '' : 'disabled'}>${t('editor.replace.apply')}</button>
        ${adj.replace.map((r, i) => `<div class="row rep-rule"><span class="swatch-mini" style="--c:${r.from}"></span>→<span class="swatch-mini" style="--c:${r.to.endsWith('00') ? 'transparent' : r.to.slice(0, 7)}"></span><small>${r.tol}%</small><button class="icon" data-reprm="${i}" title="${t('common.remove')}">✕</button></div>`).join('')}
      </details>
      <details ${adj.removeBg ? 'open' : ''}><summary>${t('editor.rmbg')}</summary>
        <label class="check"><input type="checkbox" data-c="rmbg:on" ${adj.removeBg ? 'checked' : ''}> ${t('editor.rmbg.on')}</label>
        ${adj.removeBg ? `<label>${t('editor.rmbg.tolerance')} <output>${adj.removeBg.tol}%</output></label><input type="range" min="1" max="60" value="${adj.removeBg.tol}" data-c="rmbg:tol">
          <label>${t('editor.rmbg.feather')} <output>${adj.removeBg.feather} px</output></label><input type="range" min="0" max="6" value="${adj.removeBg.feather}" data-c="rmbg:feather">
          <label class="check"><input type="checkbox" data-c="rmbg:solid" ${adj.removeBg.fill ? 'checked' : ''}> ${t('editor.rmbg.solid')}</label>
          ${adj.removeBg.fill ? `<input type="color" data-c="rmbg:fill" value="${adj.removeBg.fill}">` : ''}` : `<p class="hint">${t('editor.rmbg.hint')}</p>`}
        ${isMac ? `<button data-a="subject" title="${t('editor.rmbg.subject.title')}">${t('editor.rmbg.subject')}</button>` : ''}
      </details>
      <details ${page.simplify ? 'open' : ''}><summary>${t('editor.simplify')}</summary>${simplifyPanel()}</details>
      <details><summary>${t('editor.icons')}</summary>${iconGallery()}</details>
      <h3>${t('editor.effects')}</h3>
      <label class="check"><input type="checkbox" data-a="border" ${border ? 'checked' : ''}> ${t('editor.effects.border')}</label>
      ${border ? `<div class="row"><input type="color" data-a="bordercolor" aria-label="${t('editor.effects.border')}: ${t('editor.props.color')}" value="${border.color.slice(0, 7)}"><input type="range" min="1" max="40" value="${border.width}" data-a="borderwidth" aria-label="${t('editor.effects.border')}: ${t('editor.props.width')}"></div>` : ''}
      <label class="check"><input type="checkbox" data-a="shadowfx" ${shadow ? 'checked' : ''}> ${t('editor.effects.shadow')}</label>
      ${shadow ? `<input type="range" min="4" max="80" value="${shadow.blur}" data-a="shadowblur">` : ''}
      <label>${t('editor.effects.edges')}</label><div class="seg">${['none', 'torn', 'wave', 'fade'].map((st) => `<button data-edge="${st}" class="${(edge?.style || 'none') === st ? 'on' : ''}">${{ none: t('editor.edge.none'), torn: t('editor.edge.torn'), wave: t('editor.edge.wave'), fade: t('editor.edge.fade') }[st]}</button>`).join('')}</div>
      ${edge ? `<div class="row sides">${['top', 'right', 'bottom', 'left'].map((sd) => `<label class="check"><input type="checkbox" data-c="side:${sd}" ${(edge.sides || ['top', 'right', 'bottom', 'left']).includes(sd) ? 'checked' : ''}>${{ top: t('common.top'), right: t('common.right'), bottom: t('common.bottom'), left: t('common.left') }[sd]}</label>`).join('')}</div>` : ''}
      <label>${t('editor.effects.perspective')}</label><div class="seg">${['none', 'perspective', 'skew'].map((st) => `<button data-persp="${st}" class="${(persp?.style || 'none') === st ? 'on' : ''}">${{ none: t('editor.perspective.none'), perspective: t('editor.perspective.perspective'), skew: t('editor.perspective.skew') }[st]}</button>`).join('')}</div>
      ${persp ? `<div class="seg">${['y', 'x'].map((ax) => `<button data-paxis="${ax}" class="${(persp.axis || 'y') === ax ? 'on' : ''}">${{ y: t('editor.perspective.axis.y'), x: t('editor.perspective.axis.x') }[ax]}</button>`).join('')}</div>
        <label>${t('editor.perspective.amount')} <output>${persp.amount}°</output></label><input type="range" min="-60" max="60" value="${persp.amount}" data-c="fx:perspective:amount">` : ''}
      <label class="check"><input type="checkbox" data-a="curl" ${curl ? 'checked' : ''}> ${t('editor.effects.curl')}</label>
      ${curl ? `<div class="seg">${['tl', 'tr', 'bl', 'br'].map((c) => `<button data-curl="${c}" class="${(curl.corner || 'br') === c ? 'on' : ''}">${{ tl: t('editor.curl.tl'), tr: t('editor.curl.tr'), bl: t('editor.curl.bl'), br: t('editor.curl.br') }[c]}</button>`).join('')}</div>
        <label>${t('editor.curl.size')} <output>${curl.size}%</output></label><input type="range" min="5" max="45" value="${curl.size}" data-c="fx:curl:size">` : ''}
      ${persp || curl ? `<p class="hint">${t('editor.geometric.hint')}</p>` : ''}
      <label class="check"><input type="checkbox" data-a="reflection" ${refl ? 'checked' : ''}> ${t('editor.effects.reflection')}</label>
      ${refl ? `<label>${t('editor.reflection.height')} <output>${refl.height}%</output></label><input type="range" min="10" max="80" value="${refl.height}" data-c="fx:reflection:height">
        <label>${t('editor.props.opacity')} <output>${refl.opacity}%</output></label><input type="range" min="5" max="80" value="${refl.opacity}" data-c="fx:reflection:opacity">` : ''}
      <label class="check"><input type="checkbox" data-a="wm" ${wm ? 'checked' : ''}> ${t('editor.effects.watermark')}</label>
      ${wm ? `<input data-c="wmtext" value="${escAttr(wm.text)}" placeholder="${t('editor.watermark.placeholder')}" style="width:100%">
        <div class="seg">${['corner', 'center', 'tile'].map((ps) => `<button data-wmpos="${ps}" class="${(wm.position || 'corner') === ps ? 'on' : ''}">${{ corner: t('editor.watermark.corner'), center: t('common.center'), tile: t('editor.watermark.tile') }[ps]}</button>`).join('')}</div>` : ''}
      <label class="check"><input type="checkbox" data-a="caption" ${cap ? 'checked' : ''}> ${t('editor.effects.caption')}</label>
      ${cap ? `<input data-c="captext" value="${escAttr(cap.text)}" style="width:100%">
        <div class="seg"><button data-cappos="top" class="${cap.position === 'top' ? 'on' : ''}">${t('editor.caption.top')}</button><button data-cappos="bottom" class="${cap.position !== 'top' ? 'on' : ''}">${t('editor.caption.bottom')}</button></div>` : ''}
      <h3>${t('editor.theme')}</h3>
      <select data-c="theme" style="width:100%">${allThemes().map((th) => `<option value="${th.id}" ${th.id === theme.id ? 'selected' : ''}>${themeName(th)}</option>`).join('')}</select>
      <div class="theme-preview">${theme.colors.map((c) => `<span style="--c:${c}"></span>`).join('')}</div>
      <div class="row"><button data-a="themeexport">${t('editor.theme.export')}</button><button data-a="themeimport">${t('editor.theme.import')}</button><button data-a="themeedit">${t('editor.theme.edit')}</button></div>`;
    if (themeDraft) {
      h += `<div class="theme-editor"><label>${t('editor.theme.name')}</label><input data-tf="name" value="${escAttr(themeDraft.name)}" style="width:100%">
        <label>${t('editor.theme.colors')}</label><div class="row">${themeDraft.colors.map((c, i) => `<input type="color" data-c="themecol:${i}" value="${c.slice(0, 7)}" aria-label="${t('editor.theme.color', { n: i + 1 })}">`).join('')}</div>
        <label>${t('editor.theme.font')}</label><select data-tf="font">${['system-ui', 'Georgia', 'Helvetica Neue', 'Times New Roman', 'ui-monospace'].map((f) => `<option ${themeDraft.font === f ? 'selected' : ''}>${f}</option>`).join('')}</select>
        <div class="row"><button data-a="themesave" class="primary">${t('common.save')}</button><button data-a="themecancel">${t('common.cancel')}</button>${themeDraft.id.startsWith('u-') && allThemes().some((x) => x.id === themeDraft.id) ? `<button data-a="themedelete" class="danger">${t('editor.theme.delete')}</button>` : ''}</div></div>`;
    }
    props.innerHTML = h;
    addNumberFields();
  }
  /** Cada barra de deslizar tem ao lado o número, que também se escreve (P24). */
  function addNumberFields() {
    for (const r of props.querySelectorAll('input[type="range"]')) {
      const n = document.createElement('input');
      Object.assign(n, { type: 'number', min: r.min, max: r.max, step: r.step || 1, value: r.value, className: 'num' });
      const cap = r.previousElementSibling?.cloneNode(true); cap?.querySelectorAll('output').forEach((x) => x.remove());
      n.setAttribute('aria-label', r.getAttribute('aria-label') || cap?.textContent.trim() || '');
      n.addEventListener('change', () => {
        const v = Math.min(Number(r.max), Math.max(Number(r.min), Number(n.value) || 0));
        r.value = v; n.value = v;
        r.dispatchEvent(new Event('input', { bubbles: true })); r.dispatchEvent(new Event('change', { bubbles: true }));
      });
      r.addEventListener('input', () => { n.value = r.value; });
      const box = document.createElement('div'); box.className = 'rng';
      r.replaceWith(box); box.append(r, n);
    }
  }

  props.addEventListener('click', (e) => {
    const b = e.target.closest('button'); if (!b || !page) return;
    const a = b.dataset.a;
    if (b.dataset.color) return edit((o) => { setColor(o, b.dataset.color); });
    if (b.dataset.dash) return edit((o) => { o.stroke.dash = b.dataset.dash; });
    if (b.dataset.head) return edit((o) => { const [w, kd] = b.dataset.head.split(':'); o.heads = { ...o.heads, [w]: kd }; });
    if (b.dataset.stepshape) return edit((o) => { o.shape = b.dataset.stepshape === 'rect' ? 'square' : 'circle'; });
    if (a === 'steprestart') return edit((o) => { o.label = stepLabel(o.seq, 1); o.fixed = true; });
    if (b.dataset.align) return edit((o) => { o.align = b.dataset.align; });
    if (b.dataset.valign) return edit((o) => { o.valign = b.dataset.valign; });
    if (b.dataset.mode) return edit((o) => { o.mode = b.dataset.mode; });
    if (b.dataset.seq) return edit((o) => { o.seq = b.dataset.seq; });
    if (b.dataset.eshape) { if (poly) finishPolygon(true); eraseShape = b.dataset.eshape; return renderProps(); }
    if (b.dataset.shape) return edit((o) => { o.shape = b.dataset.shape; delete o.pts; });
    if (b.dataset.spotshape) { if (poly) finishPolygon(true); spotShape = b.dataset.spotshape; return renderProps(); }
    if (b.dataset.ercap) { eraserCap = b.dataset.ercap; return renderProps(); }
    if (b.dataset.hlshape) { hlShape = b.dataset.hlshape; return renderProps(); }
    if (b.dataset.blurshape) { if (!selected) { blurShape = b.dataset.blurshape; return renderProps(); } return edit((o) => { o.shape = b.dataset.blurshape === 'ellipse' ? 'ellipse' : undefined; }); }
    if (b.dataset.ptshape) return edit((o) => { o.pts = structuredClone(SHAPE_PTS[b.dataset.ptshape]); });
    if (b.dataset.stamp) return insertStamp(stamps.find((x) => x.id === b.dataset.stamp));
    if (b.dataset.ustamp) {
      const s = customStamps().find((x) => x.id === b.dataset.ustamp);
      if (s) fetch(s.data).then((r) => r.arrayBuffer()).then((buf) => insertImage(new Uint8Array(buf), null, Math.round(128 * (page.pixelScale || 1))));
      return;
    }
    if (b.dataset.ustamprm) { localStorage.setItem(USTAMPS, JSON.stringify(customStamps().filter((x) => x.id !== b.dataset.ustamprm))); return renderProps(); }
    if (a === 'stampimport') return importStampFile();
    if (a === 'stampcancel') { pendingStamp = null; return renderProps(); }
    if (a === 'stampsave') return saveStamp();
    if (a === 'saveasstamp') return stampFromSelection();
    if (a === 'themeedit') { const th = currentTheme(); themeDraft = th.id.startsWith('u-') ? structuredClone(th) : { ...structuredClone(th), id: 'u-' + uid(), name: t('editor.theme.copyName', { name: themeName(th) }) }; return renderProps(); }
    if (a === 'themecancel') { themeDraft = null; return renderProps(); }
    if (a === 'themesave') return saveThemeDraft();
    if (a === 'themedelete') { saveCustomThemes(allThemes().filter((x) => x.id.startsWith('u-') && x.id !== themeDraft.id)); localStorage.removeItem('recorte.theme'); themeDraft = null; style.color = currentTheme().colors[0]; return renderProps(); }
    if (b.dataset.cursor) return applyCursor(cursors.find((c) => c.id === b.dataset.cursor), b.dataset.cmode);
    if (b.dataset.icon) return insertIcon(icons.find((c) => c.id === b.dataset.icon));
    if (b.dataset.align2) return alignSel(b.dataset.align2);
    if (a === 'group') return groupSel(true);
    if (a === 'ungroup') return groupSel(false);
    if (a === 'lock') return lockSel();
    if (a === 'unlockall') return unlockAll();
    if (a === 'delmulti') return removeMulti();
    if (a === 'copyobj') { if (copyObjects()) markClipboard(); return; }
    if (a === 'pasteinplace') return pasteObjects(true);
    if (a === 'selall') return selectAllObjects();
    if (a === 'flatten') return flattenAll();
    if (a === 'rotapply') return rotateByAngle(rotDraft);
    if (a === 'addmargin') { snapshot(); const m = marginDraft, [cw, ch] = contentSize(page); return cropTo({ x: -m, y: -m, w: cw + 2 * m, h: ch + 2 * m }); }
    if (a === 'unflatten') return unflatten();
    if (a === 'revert') return revertToOriginal();
    if (a === 'subject') return cutOutSubject();
    if (a === 'aiannotate') return onAiAnnotate();
    if (a === 'aitranslate') return onAiTranslate();
    if (a === 'editguide') return onEditGuide(structuredClone(page.guide));
    if (a === 'guidevideo') return onGuideVideo();
    if (b.dataset.sshape) { if (poly) finishPolygon(true); selShape = b.dataset.sshape; pixSel = null; drawUi(); return renderProps(); }
    if (a === 'selmove') return liftSel(false);
    if (a === 'seldup') return liftSel(true);
    if (a === 'selcopy') return copySel();
    if (a === 'selerase') return eraseSel(selBg);
    if (b.dataset.selbg) { selBg = b.dataset.selbg; try { localStorage.setItem('recorte.selBg', selBg); } catch { /* sem armazenamento */ } return renderProps(); }
    if (a === 'pickstyle') { picking = picking === 'style' ? false : 'style'; ui.style.cursor = picking ? 'copy' : ''; return renderProps(); }
    if (a === 'selcrop') return cropSel();
    if (a === 'seldeselect') { pixSel = null; drawUi(); return renderProps(); }
    if (a === 'selinvert') return invertSel();
    if (a === 'pastestyle') return pasteObjects(false, true);
    if (a === 'simplify') return runSimplify(page.simplify?.detail || 3);
    if (a === 'simpremove') { snapshot(); page.simplify = null; applyScheme(); return change(); }
    if (a === 'palsave') { const list = savedPalettes(); list.push({ name: t('editor.simplify.paletteName', { n: list.length + 1 }), colors: [...page.simplify.palette] }); localStorage.setItem(PALETTES, JSON.stringify(list)); onStatus({ info: t('editor.simplify.paletteSaved') }); return renderProps(); }
    if (a === 'paldel') { const list = savedPalettes(); list.pop(); localStorage.setItem(PALETTES, JSON.stringify(list)); return renderProps(); }
    if (b.dataset.persp) { const st = b.dataset.persp; return setEffect('perspective', st !== 'none', { style: st, axis: fxOf('perspective')?.axis || 'y', amount: fxOf('perspective')?.amount || 25 }); }
    if (b.dataset.paxis) { snapshot(); fxOf('perspective').axis = b.dataset.paxis; return change(); }
    if (b.dataset.curl) { snapshot(); fxOf('curl').corner = b.dataset.curl; return change(); }
    if (b.dataset.reprm !== undefined) { const list = [...(page.background.adjust?.replace || [])]; list.splice(+b.dataset.reprm, 1); return setAdjust('replace', list); }
    if (b.dataset.edge) { const st = b.dataset.edge; return setEffect('edge', st !== 'none', { style: st, size: 14, sides: fxOf('edge')?.sides || ['top', 'right', 'bottom', 'left'] }); }
    if (b.dataset.wmpos) { snapshot(); fxOf('watermark').position = b.dataset.wmpos; return change(); }
    if (b.dataset.cappos) { snapshot(); fxOf('caption').position = b.dataset.cappos; return change(); }
    if (b.dataset.fav) { const f = favorites[+b.dataset.fav]; style = { color: f.color, width: f.width }; return setTool(f.tool); }
    switch (a) {
      case 'bold': return edit((o) => { o.font.bold = !o.font.bold; });
      case 'italic': return edit((o) => { o.font.italic = !o.font.italic; });
      case 'underline': return edit((o) => { o.font.underline = !o.font.underline; });
      case 'strike': return edit((o) => { o.font.strike = !o.font.strike; });
      case 'edittext': return startTextEdit(selected);
      case 'front': return reorder(1);
      case 'back': return reorder(-1);
      case 'dup': return duplicate();
      case 'del': return removeSelected();
      case 'deselect': selected = null; render(); return renderProps();
      case 'rotl': return rotate(-90);
      case 'rotr': return rotate(90);
      case 'fliph': return flip('h');
      case 'flipv': return flip('v');
      case 'croptool': return setTool('crop');
      case 'trim': return autoTrim();
      case 'redactscan': return scanRedactions();
      case 'redactall': { const cats = [...new Set(redactScan.detections.map((d) => d.category))]; snapshot(); for (const c of cats) setRedactCategory(c, true); return; }
      case 'lineerase': return eraseLine(pickedLine, false);
      case 'linereplace': return eraseLine(pickedLine, true);
      case 'pickcolor': picking = !picking; ui.style.cursor = picking ? 'copy' : ''; return renderProps();
      case 'repadd': return addReplace();
      case 'adjreset': snapshot(); delete page.background.adjust; return ensureDerived(page, images).then(change);
      case 'themeexport': return onThemeIO('export', currentTheme());
      case 'themeimport': return onThemeIO('import');
      case 'crop-apply': return applyCrop();
      case 'cut-apply': return applyCutout();
      case 'cut-cancel': cutBand = null; drawUi(); return renderProps();
      case 'crop-cancel': cropRect = null; return setTool('select');
      case 'fav': {
        const src = selected || { type: tool };
        favorites = [{ tool: selected ? selected.type : tool, color: selected?.stroke?.color || selected?.color || style.color, width: selected?.stroke?.width || style.width }, ...favorites].slice(0, 8);
        localStorage.setItem('recorte.favorites', JSON.stringify(favorites)); void src; return renderProps();
      }
    }
  });
  props.addEventListener('input', (e) => {
    const el = e.target, a = el.dataset.a; if (!a || !page) return;
    const v = el.type === 'checkbox' ? el.checked : el.type === 'range' ? Number(el.value) : el.value;
    const out = (el.closest('.rng') || el).previousElementSibling?.querySelector?.('output');
    switch (a) {
      // Sem voltar a desenhar o painel (perderia o foco do campo): só marcar e gravar mais tarde.
      case 'cutstyle': cutStyle = v; return;
      case 'pagenote': page.note = v; dirty = true; clearTimeout(saveTimer); saveTimer = setTimeout(save, 700); return;
      case 'color': return edit((o) => { setColor(o, v.toUpperCase() + 'FF'); });
      case 'magscale': return edit((o) => { o.scale = v; });
      case 'dim': return edit((o) => { o.dim = v / 100; });
      case 'steplabel': {
        // Sem voltar a desenhar o painel (perderia o foco): uma entrada no histórico por edição.
        const o = selected; if (!o || o.type !== 'step') return;
        if (!el.dataset.snap) { snapshot(); el.dataset.snap = '1'; }
        o.label = String(v).trim(); o.fixed = !!o.label; renumberSteps(page);
        dirty = true; clearTimeout(saveTimer); saveTimer = setTimeout(save, 700); return render();
      }
      case 'spotblur': return edit((o) => { o.blur = v; });
      case 'wandtol': wandTol = v; if (out) out.textContent = v; return;
      case 'erasewidth': eraserWidth = v; if (out) out.textContent = v; return;
      case 'fillopacity': fillOpacity = v; if (out) out.textContent = v + '%'; return;
      case 'curl': return setEffect('curl', v, { corner: 'br', size: 18 });
      case 'reflection': return setEffect('reflection', v, { height: 35, opacity: 35, gap: 0 });
      case 'wm': return setEffect('watermark', v, { text: '© ' + new Date().getFullYear(), position: 'corner', opacity: 0.3 });
      case 'caption': return setEffect('caption', v, { text: captionText(), position: 'bottom' });
      case 'width': if (out) out.textContent = v; return edit((o) => { if (o.stroke) o.stroke.width = v; });
      case 'radius': return edit((o) => { o.radius = v; });
      case 'fill': return edit((o) => { o.fill = v ? o.stroke.color.slice(0, 7) + '55' : null; });
      case 'fillcolor': return edit((o) => { o.fill = v.toUpperCase() + (o.fill?.slice(7) || 'FF'); });
      case 'fontsize': return edit((o) => { o.font.size = v; });
      case 'textbg': return edit((o) => { o.background = v ? '#1C2024E6' : null; });
      case 'outline': return edit((o) => { o.outline = v; });
      case 'outlinecolor': return edit((o) => { o.outlineColor = v.toUpperCase() + 'CC'; });
      case 'outlinewidth': if (out) out.textContent = v; return edit((o) => { o.outlineWidth = v; });
      case 'headsize': if (out) out.textContent = v + '%'; return edit((o) => { o.headSize = v / 100; });
      case 'textcolor': return edit((o) => { if (o.type === 'step') o.textColor = v.toUpperCase() + 'FF'; else o.color = v.toUpperCase() + 'FF'; });
      case 'bordercolor': return edit((o) => { o.stroke = { dash: 'solid', ...o.stroke, color: v.toUpperCase() + 'FF', width: o.stroke?.width || 2 }; });
      case 'borderwidth': if (out) out.textContent = v; return edit((o) => { o.stroke = { dash: 'solid', color: '#000000FF', ...o.stroke, width: v }; if (v && o.stroke.color.endsWith('00')) o.stroke.color = '#000000FF'; });
      case 'tailwidth': if (out) out.textContent = v + '%'; return edit((o) => { o.tailWidth = v / 100; });
      case 'dimcolor': return edit((o) => { o.dimColor = v.toUpperCase(); });
      case 'strength': return edit((o) => { o.strength = v; });
      case 'shadow': return edit((o) => { o.shadow = v; });
      case 'opacity': return edit((o) => { o.opacity = v / 100; });
      case 'outscale': snapshot(); page.outputScale = v / 100; return change();
      case 'border': return setEffect('border', v, { color: '#1C2024FF', width: Math.round(4 * (page.pixelScale || 1)) });
      case 'bordercolor': { const b = page.effects.find((x) => x.type === 'border'); snapshot(); b.color = v.toUpperCase() + 'FF'; return change(); }
      case 'borderwidth': { const b = page.effects.find((x) => x.type === 'border'); snapshot(); b.width = v; return change(); }
      case 'shadowfx': return setEffect('shadow', v, { color: 'rgba(0,0,0,0.45)', blur: Math.round(16 * (page.pixelScale || 1)), dx: 0, dy: Math.round(6 * (page.pixelScale || 1)) });
      case 'shadowblur': { const s = page.effects.find((x) => x.type === 'shadow'); snapshot(); s.blur = v; return change(); }
    }
  });

  props.addEventListener('change', async (e) => {
    const el = e.target, c = el.dataset.c; if (!c || !page) return;
    const v = el.type === 'checkbox' ? el.checked : el.type === 'range' ? Number(el.value) : el.value;
    if (c.startsWith('adj:')) return setAdjust(c.slice(4), v);
    if (c.startsWith('rmbg:')) {
      const k = c.slice(5), cur = page.background.adjust?.removeBg;
      if (k === 'on') return setAdjust('removeBg', v ? { tol: 12, feather: 1, fill: null } : null);
      if (k === 'solid') return setAdjust('removeBg', { ...cur, fill: v ? '#ffffff' : null });
      return setAdjust('removeBg', { ...cur, [k]: v });
    }
    if (c.startsWith('simp:')) {
      const k = c.slice(5);
      if (k === 'detail') return runSimplify(v);
      if (k === 'orig') return setSimplify({ showOriginal: v });
      if (k === 'opacity') return setSimplify({ opacity: v / 100 });
      if (k.startsWith('pal:')) { const pal = [...page.simplify.palette]; pal[+k.slice(4)] = v.toUpperCase(); return setSimplify({ palette: pal, custom: true }); }
      if (k === 'palsel' && v) { const pal = v === 'extracted' ? page.simplify.extracted : savedPalettes()[+v].colors; return setSimplify({ palette: [...pal], custom: v !== 'extracted' }); }
      return;
    }
    if (c === 'redactstyle') return setRedactStyle(v);
    if (c.startsWith('redact:')) return setRedactCategory(c.slice(7), v);
    if (c.startsWith('rep:')) { const k = c.slice(4); replaceDraft[k] = k === 'to' ? v.toUpperCase() + 'FF' : v; return renderProps(); }
    if (c.startsWith('outpx:')) {
      // Tamanho de saída em píxeis (P16): a escala que dá essa largura ou altura, sem deformar.
      const n = Math.max(8, Number(v) || 0), i = c.endsWith(':w') ? 0 : 1;
      snapshot(); page.outputScale = Math.min(4, Math.max(0.05, n / page.size[i])); return change();
    }
    if (c === 'rotdeg') { rotDraft = Math.max(-359, Math.min(359, Number(v) || 0)); return; }
    if (c === 'margin') { marginDraft = Math.max(1, Math.min(2000, Number(v) || 0)); return; }
    if (c === 'canvason' || c === 'canvasfill') {
      snapshot();
      const color = props.querySelector('[data-c="canvasfill"]').value.toUpperCase() + 'FF';
      const on = c === 'canvasfill' ? true : v;
      page.canvas = { ...(page.canvas || { padding: 0 }), fill: on ? color : '#00000000' };
      return change();
    }
    if (c.startsWith('fx:')) { const [, type, key] = c.split(':'); snapshot(); fxOf(type)[key] = v; return change(); }
    if (c.startsWith('side:')) {
      const ed = fxOf('edge'); snapshot();
      const set = new Set(ed.sides || ['top', 'right', 'bottom', 'left']);
      v ? set.add(c.slice(5)) : set.delete(c.slice(5));
      ed.sides = [...set]; return change();
    }
    if (c === 'wmtext') { snapshot(); fxOf('watermark').text = v; return change(); }
    if (c === 'captext') { snapshot(); fxOf('caption').text = v; return change(); }
    if (c === 'fontfamily') return edit((o) => { if (o.font) o.font.family = v; });
    if (c === 'wandglobal') { wandGlobal = v; return; }
    if (c === 'pensmooth') { penSmooth = v; return; }
    if (c === 'textonly') { textOnly = v; return; }
    if (c === 'selsnap') { selSnap = v; return; }
    if (c === 'fillglobal') { fillGlobal = v; return; }
    if (c.startsWith('themecol:') && themeDraft) { themeDraft.colors[+c.slice(9)] = v.toUpperCase() + 'FF'; return; }
    if (c === 'theme') { localStorage.setItem('recorte.theme', v); style.color = currentTheme().colors[0]; return renderProps(); }
  });
  props.addEventListener('input', (e) => {
    if (e.target.dataset.c === 'stampq') { stampQuery = e.target.value; const pos = e.target.selectionStart; renderProps(); const i = props.querySelector('[data-c="stampq"]'); i.focus(); i.setSelectionRange(pos, pos); }
  });
  const fxOf = (t) => page.effects.find((e) => e.type === t);
  function setColor(o, c) {
    if (o.type === 'callout') { o.fill = c; o.color = contrastOn(c); return; }
    if (o.stroke) o.stroke.color = c;
    o.color = c;
  }
  function captionText() {
    // Informações da captura: app, título da janela e URL (só se as definições de privacidade os
    // deixaram guardar), sistema e data.
    const s = meta?.source || {}, when = meta?.createdAt ? new Date(meta.createdAt) : new Date();
    return [s.app, s.window, s.url, s.os, when.toLocaleString(lang, { dateStyle: 'short', timeStyle: 'short' })].filter(Boolean).join(' · ');
  }
  let onThemeIO = () => {};

  // ---------- API pública ----------
  return {
    async load(docView) {
      await save();
      commitText();
      pages = (docView.pages?.length ? docView.pages : [docView.page]).map((p) => JSON.parse(JSON.stringify(p)));
      pageIndex = 0; thumbUrls.length = 0;
      page = normalizePage(JSON.parse(JSON.stringify(pages[0])));
      meta = docView.meta; docName = docView.name;
      ocrLines = null; hoverLine = null; pickedLine = null; redactScan = null;
      images = await ensureAssets(page);
      const ctx = document.createElement('canvas').getContext('2d');
      for (const o of page.objects) if (o.type === 'text') layoutText(ctx, o);
      selected = null; cropRect = null; history.clear(); zoom = 'fit'; dirty = false;
      root.classList.add('has-doc');
      setTool('select');
      renderPages();
      render();
      // Esperar pela pintura só com a janela visível: o WebKit (macOS) não dispara rAF em janelas escondidas.
      if (document.visibilityState === 'visible') await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    },
    get name() { return docName; },
    get meta() { return meta; },
    get page() { return page; },
    get pageCount() { return pages.length; },
    /** Texto de cada página (P3), pela ordem do documento; vazio onde não houver. */
    get pageNotes() { return pages.map((p, i) => ((i === pageIndex ? page : p)?.note || '').trim()); },
    get pageIndex() { return pageIndex; },
    goPage,
    attachGuide, updateGuide, guideSlides,
    setAi(v) { if (aiReady !== !!v) { aiReady = !!v; renderPages(); if (page) renderProps(); } },
    /**
     * Traduzir a captura (Claude): cada linha traduzida é tapada com o fundo à volta (como «Editar texto») e a
     * tradução escrita por cima, com a cor do texto original e a letra reduzida para caber. Um só desfazer.
     */
    async aiTranslate(target) {
      await save();
      const rows = await invoke('ai_translate', { index: pageIndex, target });
      if (!rows.length) return 0;
      const [ax, ay] = page.background.at, mctx = document.createElement('canvas').getContext('2d');
      snapshot();
      const lead = page.objects.findIndex((o) => !['clear', 'fill', 'patch'].includes(o.type));
      const patches = [], texts = [];
      for (const r of rows) {
        const [x, y, w, h] = [r.rect[0] + ax, r.rect[1] + ay, r.rect[2], r.rect[3]], m = Math.max(2, h * 0.15);
        patches.push({ id: uid(), type: 'patch', x: x - m, y: y - m, w: w + 2 * m, h: h + 2 * m });
        const o = { id: uid(), ...defaultsFor('text', textColorIn([x, y, w, h]), style.width), x, y: y - h * 0.12, text: r.text, outline: false, background: null };
        const size = fitSize(r.text, w, h, (txt, sz) => { mctx.font = `${sz}px ${o.font.family}`; return mctx.measureText(txt).width; });
        o.font = { ...o.font, size, bold: false };
        texts.push(o);
      }
      // As zonas tapadas mexem só no fundo: entram antes das anotações (como as outras zonas de fundo).
      page.objects.splice(lead < 0 ? page.objects.length : lead, 0, ...patches);
      page.objects.push(...texts);
      for (const o of texts) layoutText(mctx, o);
      ocrLines = null; selected = null; multi = texts; change();
      return rows.length;
    },
    /** Anotar por frase (Claude): pede as anotações ao núcleo e junta-as à página num só passo de desfazer. */
    async aiAnnotate(instruction) {
      await save();
      const anns = await invoke('ai_annotate', { index: pageIndex, instruction });
      const objs = annotationObjects(anns, { size: contentSize(page), at: page.background.at, make: (tool) => defaultsFor(tool, style.color, style.width), uid });
      if (!objs.length) return 0;
      snapshot();
      page.objects.push(...objs);
      if (objs.some((o) => o.type === 'step')) renumberSteps(page);
      selected = null; multi = objs; change();
      return objs.length;
    },
    /** Texto de cada página (P3) vindo do Claude; vazio mantém o atual. Devolve quantos mudaram. */
    async setPageNotes(texts) {
      await save();
      let n = 0;
      for (const [i, text] of texts.entries()) {
        if (!text || !pages[i] || (i === pageIndex ? page : pages[i]).note === text) continue;
        n++;
        if (i === pageIndex) { page.note = text; dirty = true; continue; }
        pages[i] = { ...pages[i], note: text };
        await invoke('doc_save', { page: pages[i], tags: meta?.tags || [], index: i });
      }
      await save(); renderProps();
      return n;
    },
    /** Todas as páginas em PNG, pela ordem do documento (STP-02). */
    async renderAllPng() {
      await save();
      const out = [];
      for (let i = 0; i < pages.length; i++) {
        if (i === pageIndex) { out.push(await renderPng(page, images)); continue; }
        const p = normalizePage(JSON.parse(JSON.stringify(pages[i])));
        const ctx = document.createElement('canvas').getContext('2d');
        for (const o of p.objects) if (o.type === 'text') layoutText(ctx, o);
        out.push(await renderPng(p, await ensureAssets(p)));
      }
      return out;
    },
    setTags(tags) { if (meta) { meta.tags = tags; dirty = true; save(); } },
    setZoom(z) { zoom = z; applyZoom(); render(); },
    zoomBy(f) { zoom = Math.min(8, Math.max(.05, currentZoom() * f)); applyZoom(); render(); },
    undo, redo,
    setThemeIO(fn) { onThemeIO = fn; },
    refreshProps() { renderProps(); },
    save,
    async exportPng() { await save(); return renderPng(page, images); },
    async renderBlob() { return renderPng(page, images); },
    /** SVG (OUT-01): anotações vetoriais sobre o fundo em PNG embutido. */
    async exportSvg() { await save(); return renderSvg(page, images, { title: docName }); },
  };
}

function isNeutralAdj(a) {
  return isNeutral(a);
}
function escAttr(t) { return String(t ?? '').replace(/[&"<>]/g, (c) => ({ '&': '&amp;', '"': '&quot;', '<': '&lt;', '>': '&gt;' }[c])); }
