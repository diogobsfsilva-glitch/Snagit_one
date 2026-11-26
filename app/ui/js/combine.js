// Combinar capturas (TPL-01): lado a lado, em coluna ou em grelha, com espaçamento, alinhamento e fundo.
// Cada item é renderizado como na exportação (anotações e efeitos incluídos) e o resultado é uma
// captura nova; os originais não mudam.
import { invoke, invokeRaw, frameUrl } from './api.js';
import { compose, ensureDerived } from './render.js';
import { combineLayout, fitFactor } from './layout.js';

const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const PREFS = 'recorte.combine';

/** Renderiza um item carregado por `combine_load` → { canvas, logical:[w,h], scale }. */
async function renderItem(item) {
  const page = item.page;
  page.background = { at: [0, 0], ...page.background };
  page.objects ??= []; page.effects ??= []; page.rotation ??= 0; page.outputScale ??= 1;
  const names = new Set([page.background.asset, ...page.objects.filter((o) => o.asset).map((o) => o.asset)]);
  const images = new Map();
  await Promise.all([...names].map(async (n) => {
    const res = await fetch(frameUrl(`item/${item.id}/${n.replace(/^assets\//, '')}`));
    if (!res.ok) throw new Error('recurso em falta em ' + item.name);
    images.set(n, await createImageBitmap(await res.blob()));
  }));
  await ensureDerived(page, images);
  const { canvas } = compose(page, images);
  const scale = page.pixelScale || 1;
  return { canvas, scale, logical: [canvas.width * page.outputScale / scale, canvas.height * page.outputScale / scale] };
}

export function createCombine(dialog, { toast }) {
  let items = [], rendered = [], busy = false;
  const o = { mode: 'row', cols: 2, gap: 16, margin: 16, align: 'center', equal: false, background: '#FFFFFF', transparent: false,
    ...JSON.parse(localStorage.getItem(PREFS) || '{}') };

  function draw(target, k) {
    const { width, height, rects } = combineLayout(rendered.map((r) => r.logical), o);
    target.width = Math.max(1, Math.round(width * k)); target.height = Math.max(1, Math.round(height * k));
    const x = target.getContext('2d');
    x.clearRect(0, 0, target.width, target.height);
    if (!o.transparent) { x.fillStyle = o.background; x.fillRect(0, 0, target.width, target.height); }
    x.imageSmoothingQuality = 'high';
    rects.forEach((r, i) => x.drawImage(rendered[i].canvas, r.x * k, r.y * k, r.w * k, r.h * k));
    return { width, height };
  }

  function preview() {
    const c = dialog.querySelector('canvas.combine-preview'); if (!c) return;
    const box = dialog.querySelector('.combine-stage').getBoundingClientRect();
    const { width, height } = combineLayout(rendered.map((r) => r.logical), o);
    const k = Math.min((box.width - 24) / width, (box.height - 24) / height, 1);
    draw(c, k);
    const outScale = Math.max(...rendered.map((r) => r.scale)), f = fitFactor(width * outScale, height * outScale);
    dialog.querySelector('[data-size]').textContent = `${Math.round(width * outScale * f)} × ${Math.round(height * outScale * f)} px${f < 1 ? ' (reduzida para caber)' : ''}`;
  }

  function render() {
    const seg = (key, opts) => `<div class="seg">${opts.map(([v, l]) => `<button type="button" data-set="${key}" data-v="${v}" class="${String(o[key]) === v ? 'on' : ''}">${l}</button>`).join('')}</div>`;
    const alignLabels = o.mode === 'row' ? [['start', 'Cima'], ['center', 'Centro'], ['end', 'Baixo']] : o.mode === 'column' ? [['start', 'Esquerda'], ['center', 'Centro'], ['end', 'Direita']] : [['start', 'Início'], ['center', 'Centro'], ['end', 'Fim']];
    dialog.innerHTML = `<form method="dialog" class="combine">
      <header><h2>Combinar ${items.length} capturas</h2><button value="cancel" class="icon" aria-label="Fechar">✕</button></header>
      <div class="combine-body">
        <div class="combine-stage"><canvas class="combine-preview"></canvas></div>
        <aside class="props">
          <label>Disposição</label>${seg('mode', [['row', 'Lado a lado'], ['column', 'Coluna'], ['grid', 'Grelha']])}
          ${o.mode === 'grid' ? `<label>Colunas <output>${o.cols}</output></label><input type="range" min="1" max="${Math.max(2, items.length)}" value="${o.cols}" data-n="cols">` : ''}
          <label>Alinhamento</label>${seg('align', alignLabels)}
          <label class="check"><input type="checkbox" data-b="equal" ${o.equal ? 'checked' : ''}> ${o.mode === 'row' ? 'Mesma altura' : 'Mesma largura'}</label>
          <label>Espaçamento <output>${o.gap} px</output></label><input type="range" min="0" max="120" value="${o.gap}" data-n="gap">
          <label>Margem <output>${o.margin} px</output></label><input type="range" min="0" max="120" value="${o.margin}" data-n="margin">
          <label>Fundo</label>
          <div class="row"><input type="color" data-c="background" value="${o.background}" ${o.transparent ? 'disabled' : ''}><label class="check"><input type="checkbox" data-b="transparent" ${o.transparent ? 'checked' : ''}> Transparente</label></div>
          <label>Ordem</label>
          <ol class="combine-order">${items.map((it, i) => `<li><img src="${frameUrl('thumb/' + it.id)}" alt=""><span>${esc(it.name)}</span>
            <button type="button" data-move="${i}" data-d="-1" ${i ? '' : 'disabled'} title="Mover para cima" aria-label="Mover para cima">↑</button>
            <button type="button" data-move="${i}" data-d="1" ${i < items.length - 1 ? '' : 'disabled'} title="Mover para baixo" aria-label="Mover para baixo">↓</button></li>`).join('')}</ol>
        </aside>
      </div>
      <footer><span class="hint" data-size></span><span class="grow"></span><button value="cancel">Cancelar</button><button type="button" class="primary" data-create>Criar captura combinada</button></footer>
    </form>`;
    requestAnimationFrame(preview);
  }

  const save = () => localStorage.setItem(PREFS, JSON.stringify(o));
  dialog.addEventListener('click', (e) => {
    const b = e.target.closest('button'); if (!b) return;
    if (b.dataset.set) { o[b.dataset.set] = b.dataset.v; save(); return render(); }
    if (b.dataset.move !== undefined) {
      const i = +b.dataset.move, j = i + +b.dataset.d;
      [items[i], items[j]] = [items[j], items[i]]; [rendered[i], rendered[j]] = [rendered[j], rendered[i]];
      return render();
    }
    if (b.dataset.create !== undefined) create();
  });
  dialog.addEventListener('input', (e) => {
    const el = e.target;
    if (el.dataset.n) { o[el.dataset.n] = Number(el.value); el.previousElementSibling.querySelector('output').textContent = el.dataset.n === 'cols' ? el.value : el.value + ' px'; save(); preview(); }
    if (el.dataset.c) { o[el.dataset.c] = el.value; save(); preview(); }
  });
  dialog.addEventListener('change', (e) => {
    const el = e.target;
    if (el.dataset.b) { o[el.dataset.b] = el.checked; save(); render(); }
  });
  dialog.addEventListener('close', () => { invoke('combine_release').catch(() => {}); items = []; rendered = []; });

  async function create() {
    if (busy) return;
    busy = true;
    const btn = dialog.querySelector('[data-create]'); btn.disabled = true; btn.textContent = 'A criar…';
    try {
      const outScale = Math.max(...rendered.map((r) => r.scale));
      const { width, height } = combineLayout(rendered.map((r) => r.logical), o);
      const c = document.createElement('canvas');
      draw(c, outScale * fitFactor(width * outScale, height * outScale));
      const blob = await new Promise((ok) => c.toBlob(ok, 'image/png'));
      await invokeRaw('doc_create_from_png', new Uint8Array(await blob.arrayBuffer()), { 'x-app': encodeURIComponent('Combinação'), 'x-scale': String(outScale) });
      dialog.close();
      toast(`Captura combinada criada a partir de ${items.length} imagens`);
    } catch (x) {
      toast('Não foi possível combinar: ' + (x.message || x), 'err');
      btn.disabled = false; btn.textContent = 'Criar captura combinada';
    } finally { busy = false; }
  }

  return {
    async open(ids) {
      dialog.innerHTML = '<form method="dialog" class="combine"><p class="hint" style="padding:24px">A preparar as capturas…</p></form>';
      dialog.showModal();
      try {
        items = await invoke('combine_load', { ids });
        rendered = await Promise.all(items.map(renderItem));
        if (o.cols > items.length) o.cols = Math.min(items.length, 2);
        render();
      } catch (x) { dialog.close(); toast('Não foi possível combinar: ' + (x.message || x), 'err'); }
    },
  };
}
