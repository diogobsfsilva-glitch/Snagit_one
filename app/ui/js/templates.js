// Modelos (TPL-02/03): galeria com categorias e pesquisa, preenchimento por secções (título, texto,
// imagens, passos repetíveis), pré-visualização ao vivo e criação de uma captura nova. As imagens
// vêm da bandeja (arrastar), de ficheiros ou das páginas do documento de passos aberto.
import { invoke, invokeRaw, loadAsset } from './api.js';
import { renderItem } from './combine.js';
import {
  BUILTIN, CATEGORIES, instantiate, addStep, fromSteps, layoutBlocks, wrapText, toTemplate, exportTemplate, importTemplate,
  filterTemplates, stepNumbers, clampText, moveStep, sectionsOf,
} from './templatecore.js';
import { t } from './i18n.js';

const MINE = 'recorte.templates';
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const NAMES = {
  guide: t('tpl.name.guide'), quickref: t('tpl.name.quickref'), beforeafter: t('tpl.name.beforeafter'),
  bug: t('tpl.name.bug'), feature: t('tpl.name.feature'), gallery: t('tpl.name.gallery'),
};
const CATS = {
  'tpl.cat.howto': t('tpl.cat.howto'), 'tpl.cat.compare': t('tpl.cat.compare'), 'tpl.cat.support': t('tpl.cat.support'),
  'tpl.cat.present': t('tpl.cat.present'), 'tpl.cat.mine': t('tpl.cat.mine'),
};
const nameOf = (tpl) => tpl.name || NAMES[tpl.id] || tpl.id;
const FONT = 'system-ui, -apple-system, "Segoe UI", sans-serif';

const mctx = document.createElement('canvas').getContext('2d');
function measure(text, size, maxW) {
  mctx.font = `${size}px ${FONT}`;
  return wrapText(text, maxW, (s) => mctx.measureText(s).width);
}

/** Desenha o documento-modelo em `canvas` à escala `k`; `sources`: slot → imagem desenhável. */
export function drawTemplate(canvas, doc, sources, k = 1, { placeholders = true } = {}) {
  const L = layoutBlocks(doc, { measure, imageSize: (s) => { const im = s && sources.get(s); return im ? [im.width, im.height] : null; } });
  canvas.width = Math.max(1, Math.round(L.width * k)); canvas.height = Math.max(1, Math.round(L.height * k));
  const x = canvas.getContext('2d');
  x.setTransform(k, 0, 0, k, 0, 0);
  x.fillStyle = '#FFFFFF'; x.fillRect(0, 0, L.width, L.height);
  const text = (tb, color, weight = 400) => {
    if (!tb?.lines.length) return;
    x.fillStyle = color; x.font = `${weight} ${tb.size}px ${FONT}`; x.textBaseline = 'top';
    tb.lines.forEach((line, i) => x.fillText(line, tb.x, tb.y + i * tb.size * 1.35));
  };
  const image = (im) => {
    const src = im.slot && sources.get(im.slot);
    if (src) {
      x.drawImage(src, im.x, im.y, im.w, im.h);
      x.strokeStyle = '#D9DDE0'; x.lineWidth = 1; x.strokeRect(im.x + 0.5, im.y + 0.5, im.w - 1, im.h - 1);
    } else if (placeholders) {
      x.fillStyle = '#F1F3F5'; x.fillRect(im.x, im.y, im.w, im.h);
      x.setLineDash([8, 6]); x.strokeStyle = '#B0B7BD'; x.lineWidth = 2; x.strokeRect(im.x + 1, im.y + 1, im.w - 2, im.h - 2); x.setLineDash([]);
      x.fillStyle = '#80878D'; x.font = `500 ${Math.max(14, Math.min(28, im.w / 14))}px ${FONT}`; x.textAlign = 'center'; x.textBaseline = 'middle';
      x.fillText(t('tpl.placeholder.image'), im.x + im.w / 2, im.y + im.h / 2); x.textAlign = 'left';
    }
    if (im.caption) text(im.caption, '#3A3F44');
  };
  for (const it of L.items) {
    const b = it.block;
    if (b.kind === 'title') {
      text(it.text.lines.length ? it.text : (placeholders ? { ...it.text, lines: [t('tpl.placeholder.title')] } : null), it.text.lines.length ? '#14181B' : '#9BA1A6', 700);
      x.fillStyle = doc.accent; x.fillRect(it.rect.x, it.rect.y + it.rect.h - 6, 120, 6);
    } else if (b.kind === 'text') text(it.text, '#30363B');
    else if (b.kind === 'step') {
      x.fillStyle = doc.accent; x.beginPath(); x.arc(it.badge.x, it.badge.y, it.badge.r, 0, Math.PI * 2); x.fill();
      x.fillStyle = '#FFFFFF'; x.font = `700 22px ${FONT}`; x.textAlign = 'center'; x.textBaseline = 'middle';
      x.fillText(String(it.n), it.badge.x, it.badge.y + 1); x.textAlign = 'left';
      text(it.text, '#14181B', 600);
    }
    it.images.forEach(image);
  }
  return L;
}

export function createTemplates(dialog, { toast, getSteps = () => null, onCreated = () => {} }) {
  let mine = JSON.parse(localStorage.getItem(MINE) || '[]');
  let filter = { category: '', query: '' };
  let doc = null, sources = new Map(), fileN = 0, busy = false;
  // Guia editável: `onUpdate` quando se reabre um guia já criado («Editar guia…»).
  let onUpdate = null;

  const all = () => [...BUILTIN, ...mine];
  const saveMine = () => localStorage.setItem(MINE, JSON.stringify(mine));

  // ---------- galeria ----------
  function gallery() {
    const steps = getSteps();
    const list = filterTemplates(all(), filter, nameOf);
    const cats = [...CATEGORIES, ...(mine.length ? ['tpl.cat.mine'] : [])];
    dialog.innerHTML = `<form method="dialog" class="combine tpl">
      <header><h2>${t('tpl.title')}</h2>
        <input type="search" class="tpl-search" placeholder="${t('tpl.search')}" value="${esc(filter.query)}" aria-label="${t('tpl.search')}">
      </header>
      <div class="tpl-cats" role="tablist">
        <button type="button" data-cat="" class="${filter.category ? '' : 'on'}">${t('tpl.cat.all')}</button>
        ${cats.map((c) => `<button type="button" data-cat="${c}" class="${filter.category === c ? 'on' : ''}">${esc(CATS[c])}</button>`).join('')}
      </div>
      <div class="tpl-grid">
        ${steps ? `<button type="button" class="tpl-card steps" data-from-steps><span class="tpl-thumb steps">${steps.n}</span><b>${t('tpl.fromSteps')}</b><small>${t('tpl.fromSteps.hint', { n: steps.n })}</small></button>` : ''}
        ${list.map((tpl) => `<div class="tpl-card" data-tpl="${tpl.id}" role="button" tabindex="0"><canvas class="tpl-thumb"></canvas><b>${esc(nameOf(tpl))}</b><small>${esc(CATS[tpl.category] || '')}</small>
          ${tpl.category === 'tpl.cat.mine' ? `<span class="tpl-card-acts"><button type="button" data-export="${tpl.id}" title="${t('tpl.export')}">⤓</button><button type="button" data-delete="${tpl.id}" title="${t('tpl.delete')}">✕</button></span>` : ''}</div>`).join('')
          || `<p class="muted">${t('tpl.none')}</p>`}
      </div>
      <footer><button type="button" data-import>${t('tpl.import')}</button><span class="grow"></span><button value="close">${t('common.close')}</button></footer>
    </form>`;
    // Miniaturas: o modelo vazio, com as zonas de imagem marcadas.
    dialog.querySelectorAll('[data-tpl]').forEach((card) => {
      const tpl = all().find((x) => x.id === card.dataset.tpl);
      const c = document.createElement('canvas');
      drawTemplate(c, instantiate(tpl), new Map(), 0.25);
      const th = card.querySelector('canvas'); th.width = c.width; th.height = c.height; th.getContext('2d').drawImage(c, 0, 0);
    });
    const search = dialog.querySelector('.tpl-search');
    search.addEventListener('input', () => { filter.query = search.value; const pos = search.selectionStart; gallery(); const s2 = dialog.querySelector('.tpl-search'); s2.focus(); s2.setSelectionRange(pos, pos); });
  }

  // ---------- preenchimento ----------
  function blockHtml(b, i, n) {
    const zone = (slot, key) => `<div class="tpl-drop${slot ? ' filled' : ''}" data-zone="${key}" tabindex="0" role="button" title="${t('tpl.drop')}">${slot ? '' : `<span>${t('tpl.drop')}</span>`}</div>`;
    const area = (v, key, ph, rows = 2) => `<textarea data-text="${key}" rows="${rows}" placeholder="${ph}">${esc(v)}</textarea>`;
    let inner = '';
    if (b.kind === 'title') inner = `<input data-text="${i}" value="${esc(b.text)}" placeholder="${t('tpl.placeholder.title')}">`;
    if (b.kind === 'text') inner = area(b.text, i, t('tpl.placeholder.text'), 3);
    if (b.kind === 'image') inner = zone(b.slot, i);
    if (b.kind === 'step') inner = `${area(b.text, i, t('tpl.placeholder.step'))}${zone(b.slot, i)}`;
    if (b.kind === 'pair') inner = `<div class="tpl-pair">${[0, 1].map((k) => `<div>${zone(b.slots[k], `${i}:${k}`)}<input data-caption="${i}:${k}" value="${esc(b.captions[k])}" placeholder="${t('tpl.placeholder.caption')}"></div>`).join('')}</div>`;
    const label = b.kind === 'step' ? t('tpl.step', { n }) : { title: t('tpl.block.title'), text: t('tpl.block.text'), image: t('tpl.block.image'), pair: t('tpl.block.pair') }[b.kind];
    const del = b.kind === 'step' ? `<button type="button" data-up="${i}" title="${t('tpl.stepUp')}">↑</button><button type="button" data-down="${i}" title="${t('tpl.stepDown')}">↓</button><button type="button" data-remove="${i}" title="${t('tpl.removeStep')}">✕</button>` : '';
    return `<fieldset class="tpl-block" data-i="${i}"><legend>${esc(label)} ${del}</legend>${inner}</fieldset>`;
  }
  function editor() {
    const nums = stepNumbers(doc.blocks);
    dialog.innerHTML = `<form method="dialog" class="combine tpl">
      <header><h2>${t('tpl.fill')}</h2><label class="tpl-accent">${t('tpl.accent')} <input type="color" data-accent value="${doc.accent}"></label></header>
      <div class="combine-body tpl-body">
        <div class="combine-stage"><canvas class="combine-preview tpl-preview"></canvas></div>
        <div class="props tpl-form">${doc.blocks.map((b, i) => blockHtml(b, i, nums[i])).join('')}
          <button type="button" data-add-step>${t('tpl.addStep')}</button></div>
      </div>
      <footer>${onUpdate ? '' : `<button type="button" data-back>${t('tpl.back')}</button>`}<button type="button" data-save-as>${t('tpl.saveAs')}</button>
        <span class="grow"></span><button value="close">${t('common.cancel')}</button><button type="button" class="primary" data-create>${onUpdate ? t('tpl.update') : t('tpl.create')}</button></footer>
      <input type="file" accept="image/*" class="tpl-file" hidden>
    </form>`;
    paintZones();
    preview();
  }
  function paintZones() {
    dialog.querySelectorAll('[data-zone]').forEach((z) => {
      const slot = slotOf(z.dataset.zone), src = slot && sources.get(slot);
      if (!src) return;
      const c = document.createElement('canvas'), k = Math.min(1, 220 / src.width, 90 / src.height);
      c.width = Math.max(1, Math.round(src.width * k)); c.height = Math.max(1, Math.round(src.height * k));
      c.getContext('2d').drawImage(src, 0, 0, c.width, c.height);
      z.replaceChildren(c);
    });
  }
  let previewQueued = false;
  function preview() {
    if (previewQueued) return;
    previewQueued = true;
    requestAnimationFrame(() => {
      previewQueued = false;
      // A janela pode ter fechado entretanto (o documento já foi descartado).
      const c = dialog.querySelector('.tpl-preview'); if (!c || !doc || !dialog.open) return;
      const stage = c.parentElement;
      const L = layoutBlocks(doc, { measure, imageSize: () => [16, 9] });
      drawTemplate(c, doc, sources, Math.min(1, (stage.clientWidth - 24) / L.width || 0.5));
    });
  }
  const slotOf = (key) => { const [i, k] = String(key).split(':').map(Number); const b = doc.blocks[i]; return k >= 0 ? b.slots[k] : b.slot; };
  function setSlot(key, slot) {
    if (!doc) return; // imagem chegou depois de a janela fechar
    const [i, k] = String(key).split(':').map(Number); const b = doc.blocks[i];
    if (k >= 0) b.slots[k] = slot; else b.slot = slot;
    paintZones(); preview();
  }
  async function fromFile(key, file) {
    try {
      const bmp = await createImageBitmap(file);
      const slot = `file:${++fileN}`; sources.set(slot, bmp); setSlot(key, slot);
    } catch { toast(t('tpl.image.invalid'), 'err'); }
  }
  async function fromItem(key, id) {
    try {
      const slot = `item:${id}`;
      if (!sources.has(slot)) {
        const [item] = await invoke('items_load', { ids: [id] });
        sources.set(slot, (await renderItem(item)).canvas);
      }
      setSlot(key, slot);
    } catch (x) { toast(t('tpl.error', { error: x.message || x }), 'err'); }
  }

  // ---------- eventos ----------
  let pendingZone = null;
  dialog.addEventListener('click', async (e) => {
    const el = e.target.closest('button,[data-tpl],[data-zone]'); if (!el) return;
    if (el.dataset.cat !== undefined) { filter.category = el.dataset.cat; return gallery(); }
    if (el.dataset.delete) { e.stopPropagation(); mine = mine.filter((m) => m.id !== el.dataset.delete); saveMine(); return gallery(); }
    if (el.dataset.export) {
      e.stopPropagation();
      const tpl = mine.find((m) => m.id === el.dataset.export);
      const path = await invoke('save_text_file', { name: tpl.name, content: exportTemplate(tpl), filter: t('tpl.fileFilter'), ext: 'json' });
      if (path) toast(t('common.exported', { path }));
      return;
    }
    if (el.dataset.import !== undefined) {
      const text = await invoke('open_text_file', { filter: t('tpl.fileFilter'), ext: 'json' });
      if (!text) return;
      try { mine.push(importTemplate(text)); saveMine(); filter.category = 'tpl.cat.mine'; gallery(); toast(t('tpl.imported')); } catch { toast(t('tpl.import.error'), 'err'); }
      return;
    }
    if (el.dataset.tpl) { doc = instantiate(all().find((x) => x.id === el.dataset.tpl)); sources = new Map(); return editor(); }
    if (el.dataset.fromSteps !== undefined) {
      const steps = getSteps(); if (!steps) return;
      el.disabled = true;
      try {
        const blobs = await steps.render();
        sources = new Map(await Promise.all(blobs.map(async (b, i) => [`page:${i}`, await createImageBitmap(b)])));
        doc = fromSteps(blobs.length, steps.name || '', steps.notes || []);
        editor();
      } catch (x) { el.disabled = false; toast(t('tpl.error', { error: x.message || x }), 'err'); }
      return;
    }
    if (el.dataset.back !== undefined) return gallery();
    if (el.dataset.addStep !== undefined) { addStep(doc); return editor(); }
    if (el.dataset.remove) { doc.blocks.splice(+el.dataset.remove, 1); return editor(); }
    if (el.dataset.up || el.dataset.down) { moveStep(doc, +(el.dataset.up || el.dataset.down), el.dataset.up ? -1 : 1); return editor(); }
    if (el.dataset.zone) { pendingZone = el.dataset.zone; return dialog.querySelector('.tpl-file').click(); }
    if (el.dataset.saveAs !== undefined) {
      const name = doc.blocks.find((b) => b.kind === 'title')?.text || t('tpl.cat.mine');
      mine.push(toTemplate(doc, name)); saveMine(); toast(t('tpl.saved', { name }));
      return;
    }
    if (el.dataset.create !== undefined) return create(el);
  });
  dialog.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && e.target.matches('[data-tpl],[data-zone]')) { e.preventDefault(); e.target.click(); } });
  dialog.addEventListener('input', (e) => {
    const el = e.target;
    if (el.dataset.text) { doc.blocks[+el.dataset.text].text = clampText(el.value); preview(); }
    if (el.dataset.caption) { const [i, k] = el.dataset.caption.split(':').map(Number); doc.blocks[i].captions[k] = clampText(el.value); preview(); }
    if (el.dataset.accent !== undefined) { doc.accent = el.value; preview(); }
  });
  dialog.addEventListener('change', (e) => {
    if (e.target.matches('.tpl-file') && e.target.files[0] && pendingZone != null) { fromFile(pendingZone, e.target.files[0]); e.target.value = ''; }
  });
  dialog.addEventListener('dragover', (e) => { const z = e.target.closest('[data-zone]'); if (z) { e.preventDefault(); z.classList.add('over'); } });
  dialog.addEventListener('dragleave', (e) => e.target.closest?.('[data-zone]')?.classList.remove('over'));
  dialog.addEventListener('drop', (e) => {
    const z = e.target.closest('[data-zone]'); if (!z) return;
    e.preventDefault(); z.classList.remove('over');
    const id = e.dataTransfer.getData('application/x-recorte-item');
    if (id) return fromItem(z.dataset.zone, id);
    const f = [...e.dataTransfer.files].find((x) => x.type.startsWith('image/'));
    if (f) fromFile(z.dataset.zone, f);
  });
  dialog.addEventListener('paste', (e) => {
    const z = document.activeElement?.closest?.('[data-zone]'); if (!z) return;
    const f = [...(e.clipboardData?.files || [])].find((x) => x.type.startsWith('image/'));
    if (f) { e.preventDefault(); fromFile(z.dataset.zone, f); }
  });
  dialog.addEventListener('close', () => { sources = new Map(); doc = null; onUpdate = null; });

  const pngOf = async (src) => {
    const c = document.createElement('canvas'); c.width = src.width; c.height = src.height;
    c.getContext('2d').drawImage(src, 0, 0);
    return new Uint8Array(await (await new Promise((ok) => c.toBlob(ok, 'image/png'))).arrayBuffer());
  };
  /**
   * Imagem final e estrutura do guia (para o voltar a editar): o modelo preenchido, as faixas de cada
   * secção e o PNG das imagens que ainda não estão no documento (as `asset:` já lá estão).
   */
  async function guidePayload() {
    const c = document.createElement('canvas');
    const L = drawTemplate(c, doc, sources, 2, { placeholders: false });
    const slots = [...new Set(doc.blocks.flatMap((b) => (b.slots || [b.slot])).filter((x) => x && !x.startsWith('asset:') && sources.has(x)))];
    return {
      png: await pngOf(c), doc: structuredClone(doc), sections: sectionsOf(L, 2),
      slotPngs: await Promise.all(slots.map(async (x) => [x, await pngOf(sources.get(x))])),
    };
  }
  async function create(btn) {
    if (busy) return;
    busy = true; btn.disabled = true; btn.textContent = t('tpl.creating');
    try {
      const g = await guidePayload();
      if (onUpdate) await onUpdate(g);
      else {
        const path = await invokeRaw('doc_create_from_png', g.png, { 'x-app': encodeURIComponent(t('tpl.appName')), 'x-scale': '2' });
        onCreated(path, g);
      }
      dialog.close();
      toast(t('tpl.done'));
    } catch (x) {
      toast(t('tpl.error', { error: x.message || x }), 'err');
      btn.disabled = false; btn.textContent = onUpdate ? t('tpl.update') : t('tpl.create');
    } finally { busy = false; }
  }

  return {
    open() { filter = { category: '', query: '' }; gallery(); dialog.showModal(); },
    /** Abre diretamente o preenchimento a partir dos passos do documento aberto. */
    openFromSteps() { this.open(); dialog.querySelector('[data-from-steps]')?.click(); },
    /** Reabre um guia criado (`page.guide`) para o mudar; `update(payload)` aplica-o no documento. */
    async openGuide(guide, update) {
      doc = structuredClone(guide.doc); sources = new Map(); onUpdate = update;
      const names = [...new Set(doc.blocks.flatMap((b) => (b.slots || [b.slot])).filter((x) => x?.startsWith('asset:')))];
      try { await Promise.all(names.map(async (x) => sources.set(x, await loadAsset(x.slice(6))))); } catch (x) { toast(t('tpl.error', { error: x.message || x }), 'err'); }
      editor(); dialog.showModal();
    },
  };
}
