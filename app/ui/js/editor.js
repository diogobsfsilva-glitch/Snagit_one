// Editor do Estúdio: tela, ferramentas, seleção, propriedades e autosave.
import { invoke, invokeRaw, modKey } from './api.js';
import {
  History, PALETTE, bbox, contentSize, defaultsFor, hitTest, moveBy, normRect, normalizePage, renumberSteps, stepLabel, uid,
} from './model.js';
import { compose, ensureAssets, ensureFlipped, renderPng, renderThumbnail, rotatePoint, unrotatePoint, layoutText } from './render.js';

const TOOLS = [
  ['select', 'Selecionar', 'V'], ['arrow', 'Seta', 'A'], ['line', 'Linha', 'L'], ['rect', 'Retângulo', 'R'],
  ['ellipse', 'Elipse', 'E'], ['text', 'Texto', 'T'], ['highlight', 'Realce', 'H'], ['blur', 'Ocultar', 'B'],
  ['step', 'Passo', 'S'], ['crop', 'Recortar', 'C'],
];
const ICONS = {
  select: 'M5 3l13 8-6 1.5L9 19z', arrow: 'M5 19L19 5M19 5h-8M19 5v8', line: 'M5 19L19 5', rect: 'M4 6h16v12H4z',
  ellipse: 'M12 6c4.4 0 8 2.7 8 6s-3.6 6-8 6-8-2.7-8-6 3.6-6 8-6z', text: 'M5 6h14M12 6v13M9 19h6',
  highlight: 'M4 15h16v4H4zM8 5l8 0 0 8-8 0z', blur: 'M5 5h4v4H5zM10 10h4v4h-4zM15 15h4v4h-4zM15 5h4v4h-4zM5 15h4v4H5z',
  step: 'M12 4a8 8 0 1 0 0 16 8 8 0 0 0 0-16zM11 9l2-1v8', crop: 'M7 3v14h14M3 7h14v14',
};
const svg = (d) => `<svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`;

export function createEditor(root, { onStatus = () => {}, onSaved = () => {} } = {}) {
  root.innerHTML = `
    <nav class="tools" role="toolbar" aria-label="Ferramentas">${TOOLS.map(([id, label, key]) =>
      `<button class="tool" data-tool="${id}" title="${label} (${key})" aria-label="${label}">${svg(ICONS[id])}<span>${label}</span></button>`).join('')}
      <span class="grow"></span>
      <button class="tool" data-act="image" title="Inserir imagem (também pode colar)">${svg('M4 5h16v14H4zM8 13l3 3 5-6 4 5')}<span>Imagem</span></button>
    </nav>
    <section class="stage">
      <div class="viewport" tabindex="0"><div class="canvas-wrap"><canvas class="view"></canvas><canvas class="ui"></canvas>
        <textarea class="text-edit" spellcheck="true" hidden></textarea></div></div>
      <div class="empty">Sem documento aberto. Faça uma captura ou abra um item da biblioteca.</div>
    </section>
    <aside class="props" aria-label="Propriedades"></aside>
    <input type="file" class="file" accept="image/*" hidden>`;

  const $ = (s) => root.querySelector(s);
  const viewport = $('.viewport'), wrap = $('.canvas-wrap'), view = $('.view'), ui = $('.ui'), ta = $('.text-edit');
  const props = $('.props'), fileInput = $('.file');
  const vctx = view.getContext('2d'), uctx = ui.getContext('2d');

  let page = null, images = new Map(), meta = null, docName = '';
  let tool = 'select', selected = null, drag = null, editingText = null, cropRect = null;
  let zoom = 'fit', dirty = false, saveTimer = 0, renderPending = false, lastPad = 0;
  const history = new History();
  let style = JSON.parse(localStorage.getItem('recorte.style') || 'null') || { color: PALETTE[0], width: 6 };
  let favorites = JSON.parse(localStorage.getItem('recorte.favorites') || '[]');

  // ---------- coordenadas ----------
  const ratio = () => view.width / view.getBoundingClientRect().width; // px do canvas por px CSS
  const toContent = (e) => {
    const r = view.getBoundingClientRect(), k = view.width / r.width;
    const X = (e.clientX - r.left) * k - lastPad, Y = (e.clientY - r.top) * k - lastPad;
    return unrotatePoint(page, [X, Y]);
  };
  const toCanvas = (p) => { const [X, Y] = rotatePoint(page, p); return [X + lastPad, Y + lastPad]; };

  // ---------- render ----------
  function render() {
    if (renderPending) return;
    renderPending = true;
    requestAnimationFrame(() => {
      renderPending = false;
      if (!page) return;
      const t = performance.now();
      const { canvas, pad } = compose(page, images, { skip: editingText });
      lastPad = pad;
      if (view.width !== canvas.width || view.height !== canvas.height) {
        view.width = ui.width = canvas.width; view.height = ui.height = canvas.height; applyZoom();
      }
      vctx.clearRect(0, 0, view.width, view.height);
      vctx.drawImage(canvas, 0, 0);
      drawUi();
      onStatus({ renderMs: performance.now() - t, size: page.size, outputScale: page.outputScale, zoom: currentZoom(), objects: page.objects.length });
    });
  }

  function drawUi() {
    uctx.clearRect(0, 0, ui.width, ui.height);
    const r = ratio(), hs = 5 * r;
    uctx.lineWidth = 1.5 * r;
    if (cropRect) {
      const a = toCanvas([cropRect.x, cropRect.y]), b = toCanvas([cropRect.x + cropRect.w, cropRect.y + cropRect.h]);
      const x = Math.min(a[0], b[0]), y = Math.min(a[1], b[1]), w = Math.abs(b[0] - a[0]), h = Math.abs(b[1] - a[1]);
      uctx.fillStyle = 'rgba(0,0,0,.5)'; uctx.fillRect(0, 0, ui.width, ui.height); uctx.clearRect(x, y, w, h);
      uctx.strokeStyle = '#fff'; uctx.setLineDash([6 * r, 4 * r]); uctx.strokeRect(x, y, w, h); uctx.setLineDash([]);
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
    return keys.map((k) => [k, toCanvas(pts[k])]);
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
      const thumb = await renderThumbnail(page, images);
      await invokeRaw('doc_set_thumbnail', new Uint8Array(await thumb.arrayBuffer()));
      await invoke('doc_save', { page: clean(page), tags: meta?.tags || [] });
      onSaved();
    } catch (e) { dirty = true; onStatus({ error: 'Falha ao gravar: ' + e }); }
  }
  const snapshot = () => history.snapshot(page);

  // ---------- ferramentas ----------
  function setTool(t) {
    commitText();
    if (t !== 'crop') cropRect = null;
    tool = t;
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

  async function insertImage(bytes, at) {
    if (!page) return;
    try {
      const asset = await invokeRaw('doc_put_asset', bytes);
      images = await ensureAssets({ ...page, objects: [...page.objects, { asset }] });
      const img = images.get(asset);
      const [cw, ch] = contentSize(page);
      const s = Math.min(1, (cw * .6) / img.width, (ch * .6) / img.height);
      const w = Math.round(img.width * s), h = Math.round(img.height * s);
      const [x, y] = at || [Math.round((cw - w) / 2), Math.round((ch - h) / 2)];
      snapshot();
      const o = { id: uid(), type: 'image', asset, x, y, w, h };
      page.objects.push(o); selected = o; setTool('select'); selected = o; change();
    } catch (e) { onStatus({ error: 'Imagem inválida: ' + e }); }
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
    ui.setPointerCapture(e.pointerId);
    if (tool === 'select') {
      const h = handleAt(e);
      if (h) { drag = { kind: 'resize', h, start: p, orig: structuredClone(selected), snap: false }; return; }
      const o = hitTest(page, p, 6 * ratio());
      selected = o;
      if (o) drag = { kind: 'move', last: p, snap: false };
      render(); renderProps();
      if (o && e.detail === 2 && o.type === 'text') startTextEdit(o);
      return;
    }
    if (tool === 'crop') { drag = { kind: 'crop', start: p }; cropRect = { x: p[0], y: p[1], w: 0, h: 0 }; return; }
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
    const base = defaultsFor(tool, style.color, style.width);
    const o = { id: uid(), ...base };
    if (o.type === 'arrow' || o.type === 'line') { o.a = [...p]; o.b = [...p]; } else { o.x = p[0]; o.y = p[1]; o.w = 0; o.h = 0; }
    drag = { kind: 'create', obj: o, start: p };
  });

  ui.addEventListener('pointermove', (e) => {
    if (!page) return;
    if (!drag) {
      if (tool === 'select') ui.style.cursor = handleAt(e) ? 'nwse-resize' : hitTest(page, toContent(e), 6 * ratio()) ? 'move' : 'default';
      return;
    }
    const p = toContent(e);
    if (drag.kind === 'crop') {
      cropRect = { x: Math.min(drag.start[0], p[0]), y: Math.min(drag.start[1], p[1]), w: Math.abs(p[0] - drag.start[0]), h: Math.abs(p[1] - drag.start[1]) };
      drawUi(); return;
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
    if (!drag.snap) { snapshot(); drag.snap = true; }
    if (drag.kind === 'move') {
      moveBy(selected, p[0] - drag.last[0], p[1] - drag.last[1]); drag.last = p;
    } else if (drag.kind === 'resize') resize(selected, drag, p, e.shiftKey);
    render();
  });

  ui.addEventListener('pointerup', () => {
    if (!drag) return;
    const d = drag; drag = null;
    if (d.kind === 'create') {
      const o = d.obj, b = bbox(o);
      if (!page.objects.includes(o) || Math.max(b.w, b.h) < 4) { page.objects = page.objects.filter((x) => x !== o); render(); return; }
      if (!o.a) normRect(o);
      selected = o; change(); return;
    }
    if (d.kind === 'crop') { renderProps(); return; }
    if (selected && !selected.a && selected.type !== 'step' && selected.type !== 'text') normRect(selected);
    if (d.snap) change();
  });

  const snap45 = (a, p) => {
    const ang = Math.round(Math.atan2(p[1] - a[1], p[0] - a[0]) / (Math.PI / 4)) * (Math.PI / 4), len = Math.hypot(p[0] - a[0], p[1] - a[1]);
    return [a[0] + Math.cos(ang) * len, a[1] + Math.sin(ang) * len];
  };

  function resize(o, d, p, keep) {
    const O = d.orig;
    if (o.a) { o[d.h] = [...p]; return; }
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
    const [X, Y] = toCanvas([o.x, o.y]);
    ta.hidden = false;
    ta.value = o.text;
    Object.assign(ta.style, {
      left: X / k + 'px', top: Y / k + 'px', fontSize: o.font.size / k + 'px', color: o.color.slice(0, 7),
      fontWeight: o.font.bold ? 700 : 400, fontStyle: o.font.italic ? 'italic' : 'normal',
      width: Math.max(160, (o.w || 0) / k) + 'px', minHeight: o.font.size * 1.4 / k + 'px',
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
    if (!o.text) { page.objects = page.objects.filter((x) => x !== o); selected = null; }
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
    if (e.key === 'Escape') { cropRect = null; selected = null; render(); return renderProps(); }
    if (e.key === 'Enter' && cropRect) return applyCrop();
    if (selected && e.key.startsWith('Arrow')) {
      e.preventDefault();
      const s = e.shiftKey ? 10 : 1, dx = { ArrowLeft: -s, ArrowRight: s }[e.key] || 0, dy = { ArrowUp: -s, ArrowDown: s }[e.key] || 0;
      snapshot(); moveBy(selected, dx, dy); return change();
    }
    if (!mod && !e.altKey) {
      const t = TOOLS.find(([, , key]) => key.toLowerCase() === k);
      if (t) setTool(t[0]);
    }
  });
  document.addEventListener('paste', async (e) => {
    if (!page || editingText || root.offsetParent === null) return;
    const item = [...(e.clipboardData?.items || [])].find((i) => i.type.startsWith('image/'));
    if (item) { e.preventDefault(); await insertImage(new Uint8Array(await item.getAsFile().arrayBuffer())); }
  });

  // ---------- ações ----------
  function undo() { const p = history.undo(page); if (p) { page = p; selected = null; afterHistory(); } }
  function redo() { const p = history.redo(page); if (p) { page = p; selected = null; afterHistory(); } }
  async function afterHistory() { images = await ensureAssets(page); change(); }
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
    page.objects.splice(dir > 0 ? page.objects.length : 0, 0, selected);
    if (selected.type === 'step') renumberSteps(page);
    change();
  }
  function applyCrop() {
    if (!cropRect || cropRect.w < 4 || cropRect.h < 4) return;
    snapshot();
    const { x, y, w, h } = cropRect;
    page.background.at = [page.background.at[0] - x, page.background.at[1] - y];
    for (const o of page.objects) moveBy(o, -x, -y);
    page.size = page.rotation % 180 === 0 ? [Math.round(w), Math.round(h)] : [Math.round(h), Math.round(w)];
    cropRect = null; setTool('select'); change();
  }
  async function flip(axis) {
    snapshot();
    const f = { h: false, v: false, ...page.background.flip };
    f[axis] = !f[axis];
    page.background.flip = f;
    await ensureFlipped(page, images);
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

  function renderProps() {
    if (!page) { props.innerHTML = ''; return; }
    const o = target();
    const color = o ? (o.stroke?.color || o.color || style.color) : style.color;
    const width = o?.stroke?.width ?? style.width;
    let h = '';
    if (cropRect) {
      h += `<h3>Recortar</h3><p class="hint">${Math.round(cropRect.w)} × ${Math.round(cropRect.h)} px</p>
        <div class="row"><button data-a="crop-apply" class="primary">Aplicar (Enter)</button><button data-a="crop-cancel">Cancelar</button></div>`;
    } else if (o) {
      const name = { arrow: 'Seta', line: 'Linha', rect: 'Retângulo', ellipse: 'Elipse', text: 'Texto', highlight: 'Realce', blur: 'Ocultar', step: 'Passo', image: 'Imagem', cursor: 'Cursor' }[o.type];
      h += `<h3>${name}${o._tool ? ' <small>(estilo da ferramenta)</small>' : ''}</h3>`;
      if (!['image', 'cursor', 'blur'].includes(o.type) || o.mode === 'solid') {
        h += `<label>Cor</label><div class="swatches">${PALETTE.map((c) => `<button class="sw${c === color ? ' on' : ''}" data-color="${c}" style="--c:${c}" aria-label="${c}"></button>`).join('')}
          <input type="color" data-a="color" value="${color.slice(0, 7)}" title="Outra cor"></div>`;
      }
      if (['arrow', 'line', 'rect', 'ellipse'].includes(o.type) || o._tool) {
        h += `<label>Espessura <output>${Math.round(width)}</output></label><input type="range" min="1" max="40" value="${width}" data-a="width">`;
      }
      if (['arrow', 'line', 'rect', 'ellipse'].includes(o.type) && !o._tool) {
        h += `<label>Traço</label><div class="seg">${['solid', 'dash', 'dot'].map((d) => `<button data-dash="${d}" class="${o.stroke.dash === d ? 'on' : ''}">${{ solid: 'Contínuo', dash: 'Tracejado', dot: 'Pontilhado' }[d]}</button>`).join('')}</div>`;
      }
      if ((o.type === 'arrow' || o.type === 'line') && !o._tool) {
        h += `<label>Pontas</label><div class="seg"><button data-heads="none,arrow" class="${o.heads.start === 'none' && o.heads.end === 'arrow' ? 'on' : ''}">→</button>
          <button data-heads="arrow,arrow" class="${o.heads.start === 'arrow' && o.heads.end === 'arrow' ? 'on' : ''}">↔</button>
          <button data-heads="none,none" class="${o.heads.end === 'none' && o.heads.start === 'none' ? 'on' : ''}">—</button></div>`;
      }
      if ((o.type === 'rect' || o.type === 'ellipse') && !o._tool) {
        h += `<label class="check"><input type="checkbox" data-a="fill" ${o.fill ? 'checked' : ''}> Preenchimento</label>`;
        if (o.type === 'rect') h += `<label>Cantos <output>${o.radius}</output></label><input type="range" min="0" max="80" value="${o.radius}" data-a="radius">`;
      }
      if (o.type === 'text' && !o._tool) {
        h += `<label>Tamanho <output>${o.font.size}</output></label><input type="range" min="8" max="160" value="${o.font.size}" data-a="fontsize">
          <div class="seg"><button data-a="bold" class="${o.font.bold ? 'on' : ''}"><b>N</b></button><button data-a="italic" class="${o.font.italic ? 'on' : ''}"><i>I</i></button>
          ${['left', 'center', 'right'].map((a) => `<button data-align="${a}" class="${o.align === a ? 'on' : ''}">${{ left: '⯇', center: '≡', right: '⯈' }[a]}</button>`).join('')}</div>
          <label class="check"><input type="checkbox" data-a="textbg" ${o.background ? 'checked' : ''}> Fundo</label>
          <label class="check"><input type="checkbox" data-a="outline" ${o.outline ? 'checked' : ''}> Contorno</label>
          <button data-a="edittext">Editar texto…</button>`;
      }
      if (o.type === 'blur' && !o._tool) {
        h += `<label>Modo</label><div class="seg">${['pixelate', 'blur', 'solid'].map((m) => `<button data-mode="${m}" class="${o.mode === m ? 'on' : ''}">${{ pixelate: 'Pixelizar', blur: 'Desfocar', solid: 'Sólido' }[m]}</button>`).join('')}</div>
          ${o.mode !== 'solid' ? `<label>Intensidade <output>${o.strength}</output></label><input type="range" min="3" max="40" value="${o.strength}" data-a="strength">` : ''}`;
      }
      if (o.type === 'step' && !o._tool) {
        h += `<label>Sequência</label><div class="seg">${['numeric', 'upper', 'lower'].map((s) => `<button data-seq="${s}" class="${o.seq === s ? 'on' : ''}">${{ numeric: '1 2 3', upper: 'A B C', lower: 'a b c' }[s]}</button>`).join('')}</div>`;
      }
      if (['arrow', 'line', 'rect', 'ellipse', 'step'].includes(o.type) && !o._tool) {
        h += `<label class="check"><input type="checkbox" data-a="shadow" ${o.shadow ? 'checked' : ''}> Sombra</label>`;
      }
      if (!o._tool && o.type !== 'blur') {
        h += `<label>Opacidade <output>${Math.round((o.opacity ?? 1) * 100)}%</output></label><input type="range" min="10" max="100" value="${Math.round((o.opacity ?? 1) * 100)}" data-a="opacity">`;
      }
      if (!o._tool) h += `<div class="row"><button data-a="front">Para a frente</button><button data-a="back">Para trás</button></div>
        <div class="row"><button data-a="dup">Duplicar</button><button data-a="del" class="danger">Apagar</button></div>`;
      if (o._tool || selected) h += `<div class="row"><button data-a="fav">☆ Guardar estilo</button></div>`;
    }
    if (favorites.length) {
      h += `<h3>Estilos favoritos</h3><div class="favs">${favorites.map((f, i) => `<button class="fav" data-fav="${i}" title="${f.tool} · ${f.width}px" style="--c:${f.color}"><span></span>${f.tool}</button>`).join('')}</div>`;
    }
    const border = page.effects.find((e) => e.type === 'border'), shadow = page.effects.find((e) => e.type === 'shadow');
    h += `<h3>Imagem</h3>
      <div class="row"><button data-a="rotl" title="Rodar à esquerda">⟲ 90°</button><button data-a="rotr" title="Rodar à direita">⟳ 90°</button><button data-a="croptool">Recortar</button></div>
      <div class="row"><button data-a="fliph" class="${page.background.flip?.h ? 'on' : ''}" title="Espelhar o fundo na horizontal (as anotações não mudam)">⇋ Espelhar</button><button data-a="flipv" class="${page.background.flip?.v ? 'on' : ''}" title="Espelhar o fundo na vertical">⇵ Inverter</button></div>
      <label>Tamanho de saída <output>${Math.round(page.outputScale * 100)}% · ${Math.round(page.size[0] * page.outputScale)} × ${Math.round(page.size[1] * page.outputScale)} px</output></label>
      <input type="range" min="10" max="200" step="5" value="${Math.round(page.outputScale * 100)}" data-a="outscale">
      <h3>Efeitos</h3>
      <label class="check"><input type="checkbox" data-a="border" ${border ? 'checked' : ''}> Borda</label>
      ${border ? `<div class="row"><input type="color" data-a="bordercolor" value="${border.color.slice(0, 7)}"><input type="range" min="1" max="40" value="${border.width}" data-a="borderwidth"></div>` : ''}
      <label class="check"><input type="checkbox" data-a="shadowfx" ${shadow ? 'checked' : ''}> Sombra projetada</label>
      ${shadow ? `<input type="range" min="4" max="80" value="${shadow.blur}" data-a="shadowblur">` : ''}`;
    props.innerHTML = h;
  }

  props.addEventListener('click', (e) => {
    const b = e.target.closest('button'); if (!b || !page) return;
    const a = b.dataset.a;
    if (b.dataset.color) return edit((o) => { if (o.stroke) o.stroke.color = b.dataset.color; o.color = b.dataset.color; if (o.type === 'blur') o.color = b.dataset.color; });
    if (b.dataset.dash) return edit((o) => { o.stroke.dash = b.dataset.dash; });
    if (b.dataset.heads) return edit((o) => { const [s, en] = b.dataset.heads.split(','); o.heads = { start: s, end: en }; });
    if (b.dataset.align) return edit((o) => { o.align = b.dataset.align; });
    if (b.dataset.mode) return edit((o) => { o.mode = b.dataset.mode; });
    if (b.dataset.seq) return edit((o) => { o.seq = b.dataset.seq; });
    if (b.dataset.fav) { const f = favorites[+b.dataset.fav]; style = { color: f.color, width: f.width }; return setTool(f.tool); }
    switch (a) {
      case 'bold': return edit((o) => { o.font.bold = !o.font.bold; });
      case 'italic': return edit((o) => { o.font.italic = !o.font.italic; });
      case 'edittext': return startTextEdit(selected);
      case 'front': return reorder(1);
      case 'back': return reorder(-1);
      case 'dup': return duplicate();
      case 'del': return removeSelected();
      case 'rotl': return rotate(-90);
      case 'rotr': return rotate(90);
      case 'fliph': return flip('h');
      case 'flipv': return flip('v');
      case 'croptool': return setTool('crop');
      case 'crop-apply': return applyCrop();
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
    const out = el.previousElementSibling?.querySelector?.('output');
    switch (a) {
      case 'color': return edit((o) => { if (o.stroke) o.stroke.color = v.toUpperCase() + 'FF'; o.color = v.toUpperCase() + 'FF'; });
      case 'width': if (out) out.textContent = v; return edit((o) => { if (o.stroke) o.stroke.width = v; });
      case 'radius': return edit((o) => { o.radius = v; });
      case 'fill': return edit((o) => { o.fill = v ? o.stroke.color.slice(0, 7) + '55' : null; });
      case 'fontsize': return edit((o) => { o.font.size = v; });
      case 'textbg': return edit((o) => { o.background = v ? '#1C2024E6' : null; });
      case 'outline': return edit((o) => { o.outline = v; });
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

  // ---------- API pública ----------
  return {
    async load(docView) {
      await save();
      commitText();
      page = normalizePage(docView.page);
      meta = docView.meta; docName = docView.name;
      images = await ensureAssets(page);
      const ctx = document.createElement('canvas').getContext('2d');
      for (const o of page.objects) if (o.type === 'text') layoutText(ctx, o);
      selected = null; cropRect = null; history.clear(); zoom = 'fit'; dirty = false;
      root.classList.add('has-doc');
      setTool('select');
      render();
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    },
    get name() { return docName; },
    get meta() { return meta; },
    get page() { return page; },
    setTags(tags) { if (meta) { meta.tags = tags; dirty = true; save(); } },
    setZoom(z) { zoom = z; applyZoom(); render(); },
    zoomBy(f) { zoom = Math.min(8, Math.max(.05, currentZoom() * f)); applyZoom(); render(); },
    undo, redo,
    save,
    async exportPng() { await save(); return renderPng(page, images); },
    async renderBlob() { return renderPng(page, images); },
  };
}
