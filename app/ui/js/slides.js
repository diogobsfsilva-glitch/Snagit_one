// Vídeo a partir de imagens (VID-09): ordem e duração de cada imagem, transição, narração opcional
// gravada pelo microfone enquanto os diapositivos passam, e criação do MP4 na biblioteca.
import { invoke, invokeRaw, packBlobs } from './api.js';
import { renderItem } from './combine.js';
import { t, lang } from './i18n.js';

const PREFS = 'recorte.slides';
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const secs = (ms) => (ms / 1000).toLocaleString(lang, { maximumFractionDigits: 1 });

export function createSlides(dialog, { toast, onDone }) {
  // slides: [{ canvas, name, ms }]
  let slides = [], busy = false, narration = 0, recording = null;
  const o = { ms: 2500, transition: 'fade', transMs: 500, ...JSON.parse(localStorage.getItem(PREFS) || '{}') };
  const savePrefs = () => localStorage.setItem(PREFS, JSON.stringify({ ms: o.ms, transition: o.transition, transMs: o.transMs }));
  const total = () => slides.reduce((n, s) => n + s.ms, 0);

  function render() {
    dialog.innerHTML = `<form method="dialog" class="combine slides">
      <header><h2>${t('slides.title')}</h2><span class="hint">${t('slides.total', { n: slides.length, s: secs(total()) })}</span></header>
      <div class="combine-body">
        <div class="combine-stage"><canvas class="combine-preview slides-preview"></canvas></div>
        <div class="props">
          <h4>${t('slides.order')}</h4>
          <ol class="combine-order slides-order">${slides.map((s, i) => `<li data-i="${i}">
            <img src="${s.thumb}" alt=""><span title="${esc(s.name)}">${esc(s.name)}</span>
            <input type="number" min="0.5" max="600" step="0.5" value="${s.ms / 1000}" data-ms="${i}" aria-label="${t('slides.duration')}" title="${t('slides.duration')}">
            <button type="button" data-up="${i}" ${i ? '' : 'disabled'} title="${t('slides.up')}">↑</button>
            <button type="button" data-del="${i}" ${slides.length > 1 ? '' : 'disabled'} title="${t('slides.remove')}">✕</button></li>`).join('')}</ol>
          <label>${t('slides.defaultDuration')} <input type="number" min="0.5" max="600" step="0.5" value="${o.ms / 1000}" data-all> s</label>
          <button type="button" data-apply>${t('slides.applyAll')}</button>
          <h4>${t('slides.transition')}</h4>
          <div class="seg wrap">${[['cut', t('slides.trans.cut')], ['fade', t('slides.trans.fade')], ['push', t('slides.trans.push')]].map(([k, l]) =>
            `<button type="button" data-trans="${k}" class="${o.transition === k ? 'on' : ''}">${l}</button>`).join('')}</div>
          <label ${o.transition === 'cut' ? 'hidden' : ''}>${t('slides.transDuration')} <input type="number" min="0.1" max="3" step="0.1" value="${o.transMs / 1000}" data-trans-ms> s</label>
          <h4>${t('slides.narration')}</h4>
          <p class="hint">${t('slides.narration.hint')}</p>
          <div class="slides-narr">${recording
            ? `<button type="button" class="danger" data-narr="stop">■ ${t('slides.narration.stop')}</button><span data-clock></span>`
            : `<button type="button" data-narr="start">● ${t(narration ? 'slides.narration.again' : 'slides.narration.record')}</button>${narration ? `<span>${t('slides.narration.done', { s: secs(narration * 1000) })}</span><button type="button" data-narr="discard" title="${t('slides.narration.discard')}">✕</button>` : ''}`}</div>
        </div>
      </div>
      <footer><span class="grow"></span><button value="close">${t('common.cancel')}</button>
        <button type="button" class="primary" data-create ${recording ? 'disabled' : ''}>${t('slides.create')}</button></footer>
    </form>`;
    show(0);
  }

  // Pré-visualização: o diapositivo indicado (ou o que corresponde ao tempo da narração).
  function show(i) {
    const c = dialog.querySelector('.slides-preview'); const s = slides[i]; if (!c || !s) return;
    const k = Math.min(1, 1280 / s.canvas.width, 720 / s.canvas.height);
    c.width = Math.max(1, Math.round(s.canvas.width * k)); c.height = Math.max(1, Math.round(s.canvas.height * k));
    c.getContext('2d').drawImage(s.canvas, 0, 0, c.width, c.height);
  }
  const at = (ms) => { let acc = 0; for (const [i, s] of slides.entries()) { acc += s.ms; if (ms < acc) return i; } return slides.length - 1; };

  async function narrate(action) {
    try {
      if (action === 'start') {
        await invoke('slides_narration', { action: 'start' });
        const started = performance.now();
        recording = { started, timer: 0 };
        render();
        // Os diapositivos passam ao ritmo do vídeo; pára sozinho no fim.
        const tick = () => {
          if (!recording) return;
          const el = performance.now() - started;
          show(at(el));
          const clock = dialog.querySelector('[data-clock]'); if (clock) clock.textContent = `${secs(el)} / ${secs(total())} s`;
          if (el >= total()) return narrate('stop');
          recording.timer = setTimeout(tick, 100);
        };
        tick();
      } else if (action === 'stop') {
        if (!recording) return;
        clearTimeout(recording.timer); recording = null;
        narration = await invoke('slides_narration', { action: 'stop' });
        render();
      } else {
        await invoke('slides_narration', { action: 'discard' });
        narration = 0; render();
      }
    } catch (x) { recording = null; toast(t('slides.error', { error: x.message || x }), 'err'); render(); }
  }

  dialog.addEventListener('click', async (e) => {
    const b = e.target.closest('button'); if (!b) return;
    if (b.dataset.up) { const i = +b.dataset.up; [slides[i - 1], slides[i]] = [slides[i], slides[i - 1]]; render(); show(i - 1); }
    if (b.dataset.del) { slides.splice(+b.dataset.del, 1); render(); }
    if (b.dataset.trans) { o.transition = b.dataset.trans; savePrefs(); render(); }
    if (b.dataset.apply !== undefined) { slides.forEach((s) => { s.ms = o.ms; }); render(); }
    if (b.dataset.narr) narrate(b.dataset.narr);
    if (b.dataset.create !== undefined) create(b);
  });
  dialog.addEventListener('focusin', (e) => { const li = e.target.closest('li[data-i]'); if (li) show(+li.dataset.i); });
  dialog.addEventListener('change', (e) => {
    const el = e.target;
    const v = Math.round(Math.min(600, Math.max(0.5, Number(el.value) || 0.5)) * 1000);
    if (el.dataset.ms) { slides[+el.dataset.ms].ms = v; dialog.querySelector('.slides .hint').textContent = t('slides.total', { n: slides.length, s: secs(total()) }); }
    if (el.dataset.all !== undefined) { o.ms = v; savePrefs(); }
    if (el.dataset.transMs !== undefined) { o.transMs = Math.round(Math.min(3, Math.max(0.1, Number(el.value) || 0.5)) * 1000); savePrefs(); }
  });
  dialog.addEventListener('close', () => {
    if (recording) { clearTimeout(recording.timer); recording = null; }
    // Ao fechar, o microfone desliga-se sempre e a narração é apagada.
    invoke('slides_narration', { action: 'discard' }).catch(() => {});
    slides = []; narration = 0;
  });

  async function create(btn) {
    if (busy || !slides.length) return;
    busy = true; btn.disabled = true; btn.textContent = t('slides.creating');
    try {
      const blobs = await Promise.all(slides.map((s) => new Promise((ok) => s.canvas.toBlob(ok, 'image/png'))));
      const id = await invokeRaw('slides_make', await packBlobs(blobs), {
        'x-durations': slides.map((s) => s.ms).join(','), 'x-transition': o.transition, 'x-trans-ms': String(o.transMs), 'x-narration': narration ? '1' : '0',
      });
      dialog.close();
      toast(t('slides.done'));
      onDone?.(id);
    } catch (x) {
      toast(t('slides.error', { error: x.message || x }), 'err');
      btn.disabled = false; btn.textContent = t('slides.create');
    } finally { busy = false; }
  }

  const thumbOf = (c) => { const k = Math.min(1, 88 / c.width, 60 / c.height); const tc = document.createElement('canvas'); tc.width = Math.max(1, Math.round(c.width * k)); tc.height = Math.max(1, Math.round(c.height * k)); tc.getContext('2d').drawImage(c, 0, 0, tc.width, tc.height); return tc.toDataURL(); };
  async function start(load) {
    dialog.innerHTML = `<form method="dialog" class="combine"><p class="hint" style="padding:24px">${t('slides.loading')}</p></form>`;
    dialog.showModal();
    try {
      slides = (await load()).map((s) => ({ ...s, ms: o.ms, thumb: thumbOf(s.canvas) }));
      narration = 0;
      render();
    } catch (x) { dialog.close(); toast(t('slides.error', { error: x.message || x }), 'err'); }
  }

  return {
    /** A partir de capturas da biblioteca (pela ordem da seleção). */
    openItems(ids) {
      return start(async () => {
        const out = [];
        for (const id of ids) {
          const [item] = await invoke('items_load', { ids: [id] });
          out.push({ canvas: (await renderItem(item)).canvas, name: item.name });
        }
        return out;
      });
    },
    /** A partir das páginas do documento aberto (PNG); `names` dá o nome de cada diapositivo (guia). */
    openBlobs(blobs, name, names = null) {
      return start(async () => Promise.all(blobs.map(async (b, i) => {
        const bmp = await createImageBitmap(b);
        const c = document.createElement('canvas'); c.width = bmp.width; c.height = bmp.height; c.getContext('2d').drawImage(bmp, 0, 0);
        return { canvas: c, name: names?.[i] || t('editor.page', { n: i + 1 }) + (name ? ` · ${name}` : '') };
      })));
    },
  };
}
