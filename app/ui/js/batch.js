// Processamento em lote (OUT-11): os mesmos efeitos, redimensionamento e formato aplicados a várias
// capturas, gravadas de uma vez numa pasta. Cada captura é renderizada como na exportação; as originais
// não mudam. Processa uma de cada vez (memória limitada) e pode ser cancelado.
import { invoke, invokeRaw, frameUrl } from './api.js';
import { compose, ensureDerived } from './render.js';
import { renderSvg } from './svg.js';
import { t, lang } from './i18n.js';
import { outName, batchEffects, resizeFactor } from './batchcore.js';

export { outName, batchEffects, resizeFactor };

const FORMATS = ['png', 'jpg', 'webp', 'pdf', 'svg', 'tiff', 'bmp', 'gif'];
const PREFS = 'recorte.batch';
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));




async function loadImages(item, page) {
  const names = new Set([page.background.asset, ...page.objects.filter((x) => x.asset).map((x) => x.asset)]);
  const images = new Map();
  await Promise.all([...names].map(async (n) => {
    const res = await fetch(frameUrl(`item/${item.id}/${n.replace(/^assets\//, '')}`));
    if (!res.ok) throw new Error(t('batch.missing', { name: item.name }));
    images.set(n, await createImageBitmap(await res.blob()));
  }));
  await ensureDerived(page, images);
  return images;
}

export function createBatch(dialog, { toast }) {
  const o = { border: false, borderWidth: 4, shadow: true, edge: 'none', watermark: '', curl: false, perspective: 'none',
    resize: 'none', width: 1200, percent: 50, format: 'png', quality: 90, name: lang === 'en-US' ? '{name}' : '{nome}', ...JSON.parse(localStorage.getItem(PREFS) || '{}') };
  let ids = [], cancelled = false, running = false;

  function render() {
    const seg = (key, opts) => `<div class="seg">${opts.map(([v, l]) => `<button type="button" data-set="${key}" data-v="${v}" class="${String(o[key]) === v ? 'on' : ''}">${l}</button>`).join('')}</div>`;
    dialog.innerHTML = `<form method="dialog" class="batch">
      <header><h2>${t('batch.title', { n: ids.length })}</h2><button value="cancel" class="icon" aria-label="${t('common.close')}">✕</button></header>
      <div class="batch-body props">
        <h3>${t('batch.effects')}</h3>
        <label class="check"><input type="checkbox" data-b="border" ${o.border ? 'checked' : ''}> ${t('editor.effects.border')}</label>
        <label class="check"><input type="checkbox" data-b="shadow" ${o.shadow ? 'checked' : ''}> ${t('editor.effects.shadow')}</label>
        <label class="check"><input type="checkbox" data-b="curl" ${o.curl ? 'checked' : ''}> ${t('editor.effects.curl')}</label>
        <label>${t('editor.effects.edges')}</label>${seg('edge', [['none', t('editor.edge.none')], ['torn', t('editor.edge.torn')], ['wave', t('editor.edge.wave')], ['fade', t('editor.edge.fade')]])}
        <label>${t('editor.effects.perspective')}</label>${seg('perspective', [['none', t('editor.perspective.none')], ['perspective', t('editor.perspective.perspective')], ['skew', t('editor.perspective.skew')]])}
        <label>${t('editor.effects.watermark')}</label><input data-s="watermark" value="${esc(o.watermark)}" placeholder="${t('batch.watermark.placeholder')}" style="width:100%">
        <h3>${t('batch.size')}</h3>
        ${seg('resize', [['none', t('batch.size.original')], ['width', t('batch.size.width')], ['percent', t('batch.size.percent')]])}
        ${o.resize === 'width' ? `<label>${t('batch.size.width')} (px)</label><input type="number" min="16" max="16000" data-n="width" value="${o.width}">` : ''}
        ${o.resize === 'percent' ? `<label>${t('batch.size.percent')} <output>${o.percent}%</output></label><input type="range" min="10" max="200" step="5" data-n="percent" value="${o.percent}">` : ''}
        <h3>${t('batch.output')}</h3>
        <div class="seg wrap">${FORMATS.map((f) => `<button type="button" data-set="format" data-v="${f}" class="${o.format === f ? 'on' : ''}">${f.toUpperCase()}</button>`).join('')}</div>
        ${['jpg', 'webp', 'pdf'].includes(o.format) ? `<label>${t('batch.quality')} <output>${o.quality}</output></label><input type="range" min="40" max="100" data-n="quality" value="${o.quality}">` : ''}
        <label>${t('batch.name')}</label><input data-s="name" value="${esc(o.name)}" style="width:100%"><p class="hint">${t('batch.name.hint', lang === 'en-US' ? { a: '{name}', b: '{n}', c: '{date}' } : { a: '{nome}', b: '{n}', c: '{data}' })}</p>
        <div class="batch-progress" hidden><progress max="${ids.length}" value="0"></progress><span data-progress></span></div>
      </div>
      <footer><span class="grow"></span><button value="cancel" data-close>${t('common.cancel')}</button><button type="button" class="primary" data-run>${t('batch.run')}</button></footer>
    </form>`;
  }
  const save = () => localStorage.setItem(PREFS, JSON.stringify(o));
  dialog.addEventListener('click', (e) => {
    const b = e.target.closest('button'); if (!b) return;
    if (b.dataset.set && !running) { o[b.dataset.set] = b.dataset.v; save(); render(); }
    if (b.dataset.run !== undefined) run();
    if (b.dataset.close !== undefined && running) { e.preventDefault(); cancelled = true; }
  });
  dialog.addEventListener('change', (e) => {
    const el = e.target;
    if (el.dataset.b) o[el.dataset.b] = el.checked;
    if (el.dataset.s) o[el.dataset.s] = el.value;
    if (el.dataset.n) o[el.dataset.n] = Number(el.value);
    save();
  });
  dialog.addEventListener('input', (e) => {
    const el = e.target;
    if (el.dataset.n === 'percent') el.previousElementSibling.querySelector('output').textContent = el.value + '%';
    if (el.dataset.n === 'quality') el.previousElementSibling.querySelector('output').textContent = el.value;
  });

  async function run() {
    if (running) return;
    const folder = await invoke('pick_folder');
    if (!folder) return;
    running = true; cancelled = false;
    const bar = dialog.querySelector('.batch-progress'), prog = bar.querySelector('progress'), txt = bar.querySelector('[data-progress]');
    bar.hidden = false;
    dialog.querySelector('[data-run]').disabled = true;
    const extra = batchEffects(o), types = new Set(extra.map((e) => e.type));
    let done = 0, failed = 0;
    for (const [i, id] of ids.entries()) {
      if (cancelled) break;
      txt.textContent = t('batch.progress', { done: i, total: ids.length });
      try {
        const [item] = await invoke('items_load', { ids: [id] });
        const page = item.page;
        page.background = { at: [0, 0], ...page.background };
        page.objects ??= []; page.rotation ??= 0; page.outputScale ??= 1;
        page.effects = [...(page.effects || []).filter((e) => !types.has(e.type)), ...extra];
        const images = await loadImages(item, page);
        const name = encodeURIComponent(outName(o.name, item, i + 1));
        let bytes;
        if (o.format === 'svg') {
          page.outputScale = resizeFactor(o, page.size[0]);
          bytes = new TextEncoder().encode(renderSvg(page, images, { title: item.name }));
        } else {
          const { canvas } = compose(page, images);
          const k = resizeFactor(o, canvas.width) * page.outputScale;
          const out = document.createElement('canvas');
          out.width = Math.max(1, Math.round(canvas.width * k)); out.height = Math.max(1, Math.round(canvas.height * k));
          const x = out.getContext('2d'); x.imageSmoothingQuality = 'high'; x.drawImage(canvas, 0, 0, out.width, out.height);
          bytes = new Uint8Array(await (await new Promise((ok) => out.toBlob(ok, 'image/png'))).arrayBuffer());
        }
        await invokeRaw('batch_write', bytes, { 'x-folder': encodeURIComponent(folder), 'x-name': name, 'x-format': o.format, 'x-quality': String(o.quality) });
        done++;
      } catch (err) {
        failed++;
        console.warn('lote', id, err);
      }
      prog.value = i + 1;
    }
    invoke('combine_release').catch(() => {});
    running = false;
    dialog.close();
    toast(cancelled ? t('batch.cancelled', { done }) : failed ? t('batch.doneWithErrors', { done, failed, folder }) : t('batch.done', { done, folder }), failed ? 'err' : '');
  }

  return {
    open(list) { ids = list; cancelled = false; running = false; render(); dialog.showModal(); },
  };
}
