// Vista da biblioteca (LIB-01…05) e faixa de recentes (LIB-06).
import { invoke, frameUrl, modKey } from './api.js';
import { t, lang } from './i18n.js';

const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

function dayLabel(iso) {
  const d = new Date(iso), today = new Date();
  const day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(today) - day(d)) / 86400000);
  if (diff === 0) return t('library.today');
  if (diff === 1) return t('library.yesterday');
  return d.toLocaleDateString(lang, { weekday: 'long', day: 'numeric', month: 'long', year: d.getFullYear() !== today.getFullYear() ? 'numeric' : undefined });
}
const dur = (ms) => { const s = Math.round((ms || 0) / 1000); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`; };
// Períodos da biblioteca em datas locais «AAAA-MM-DD» (o núcleo compara-as com `created_at`).
const ymd = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
function periodRange(p) {
  const now = new Date(), month = ymd(new Date(now.getFullYear(), now.getMonth(), 1));
  return { today: { since: ymd(now) }, week: { since: ymd(new Date(now.getFullYear(), now.getMonth(), now.getDate() - 6)) }, month: { since: month }, older: { before: month } }[p] || {};
}
const PERIODS = [['today', t('library.period.today')], ['week', t('library.period.week')], ['month', t('library.period.month')], ['older', t('library.period.older')]];
const SORTS = [['newest', t('library.sort.newest')], ['oldest', t('library.sort.oldest')], ['name', t('library.sort.name')]];
const timeLabel = (iso) => new Date(iso).toLocaleTimeString(lang, { hour: '2-digit', minute: '2-digit' });

export function createLibrary(root, { onOpen, ask, onCombine, onJoin, onBatch, onSlides, onRedact }) {
  root.innerHTML = `
    <aside class="lib-side">
      <input type="search" class="lib-search" placeholder="${t('library.search.placeholder')}" aria-label="${t('library.search')}">
      <label class="lib-sort">${t('library.sort')} <select data-sort>${SORTS.map(([v, l]) => `<option value="${v}">${l}</option>`).join('')}</select></label>
      <h4>${t('library.show')}</h4><ul class="lib-filter" data-k="all"></ul>
      <h4>${t('library.period')}</h4><ul class="lib-filter" data-k="period"></ul>
      <h4>${t('library.apps')}</h4><ul class="lib-filter" data-k="app"></ul>
      <h4 data-sites-h>${t('library.sites')}</h4><ul class="lib-filter" data-k="site"></ul>
      <h4>${t('library.tags')}</h4><ul class="lib-filter" data-k="tag"></ul>
    </aside>
    <section class="lib-main">
      <div class="lib-selbar" hidden><span data-count></span><button type="button" class="primary" data-combine>${t('library.combine')}</button><button type="button" class="primary" data-join>${t('library.join')}</button><button type="button" data-batch>${t('library.batch')}</button><button type="button" data-slides>${t('library.slides')}</button><button type="button" data-redact title="${t('library.redact.title')}">${t('library.redact')}</button><span class="hint" data-mixed>${t('library.mixed')}</span><button type="button" data-clear>${t('library.clearSelection')}</button><span class="grow"></span><span class="hint">${t('library.selectHint')}</span></div>
      <div class="lib-grid" tabindex="0"></div></section>`;
  const $ = (s) => root.querySelector(s);
  const grid = $('.lib-grid'), search = $('.lib-search');
  // Período e site combinam com a app ou a etiqueta; «Todas» limpa tudo.
  const q = { text: '', app: null, tag: null, period: null, site: null, sort: 'newest' };
  let items = [], selectedId = null, bust = Date.now();
  const selection = new Set();
  const selbar = $('.lib-selbar');
  function syncSelection() {
    for (const id of [...selection]) if (!items.some((i) => i.id === id)) selection.delete(id);
    grid.querySelectorAll('.card').forEach((c) => c.classList.toggle('on', selection.has(c.dataset.id)));
    selbar.hidden = selection.size < 2;
    selbar.querySelector('[data-count]').textContent = t('library.selected', { n: selection.size });
    const kinds = new Set(items.filter((i) => selection.has(i.id)).map((i) => i.kind === 'video' ? 'video' : 'image'));
    selbar.querySelector('[data-combine]').hidden = !(kinds.size === 1 && kinds.has('image'));
    selbar.querySelector('[data-join]').hidden = !(kinds.size === 1 && kinds.has('video'));
    selbar.querySelector('[data-batch]').hidden = !(kinds.size === 1 && kinds.has('image'));
    selbar.querySelector('[data-slides]').hidden = !(kinds.size === 1 && kinds.has('image'));
    selbar.querySelector('[data-redact]').hidden = !(kinds.size === 1 && kinds.has('image'));
    selbar.querySelector('[data-mixed]').hidden = kinds.size < 2;
  }

  async function refresh() {
    bust = Date.now();
    const [list, facets] = await Promise.all([
      invoke('library_query', { query: { text: q.text, app: q.app, tag: q.tag, site: q.site, sort: q.sort, ...periodRange(q.period), limit: 1000 } }),
      invoke('library_facets'),
    ]);
    items = list;
    renderFacets(facets);
    renderGrid();
  }

  function renderFacets(f) {
    const li = (k, v, label, n, on) => `<li><button data-k="${k}" data-v="${esc(v)}" class="${on ? 'on' : ''}">${esc(label)}<span>${n}</span></button></li>`;
    root.querySelector('[data-k="all"]').innerHTML = li('all', '', t('library.all'), f.total, !q.app && !q.tag && !q.period && !q.site);
    root.querySelector('ul[data-k="period"]').innerHTML = PERIODS.map(([p, l]) => li('period', p, l, '', q.period === p)).join('');
    const sites = f.sites || [];
    root.querySelector('[data-sites-h]').hidden = root.querySelector('ul[data-k="site"]').hidden = !sites.length; // só há sites se o URL for guardado
    root.querySelector('ul[data-k="site"]').innerHTML = sites.map(([s, n]) => li('site', s, s, n, q.site === s)).join('');
    root.querySelector('ul[data-k="app"]').innerHTML = f.apps.map(([a, n]) => li('app', a, a, n, q.app === a)).join('') || '<li class="muted">—</li>';
    root.querySelector('ul[data-k="tag"]').innerHTML = f.tags.map(([t, n]) => li('tag', t, '#' + t, n, q.tag === t)).join('') || '<li class="muted">—</li>';
  }

  function renderGrid() {
    if (!items.length) {
      grid.innerHTML = `<p class="muted big">${q.text || q.app || q.tag || q.period || q.site ? t('library.noResults') : t('library.empty')}</p>`;
      return;
    }
    let html = '', lastDay = '';
    for (const it of items) {
      const day = q.sort === 'name' ? t('library.sort.name') : dayLabel(it.createdAt); // por nome: um só grupo
      if (day !== lastDay) { html += `${lastDay ? '</div>' : ''}<h3 class="day">${esc(day)}</h3><div class="cards">`; lastDay = day; }
      html += `<figure class="card${selection.has(it.id) ? ' on' : ''}" data-id="${it.id}" tabindex="-1" title="${esc(it.name)}">
        <div class="thumb"><img loading="lazy" src="${frameUrl('thumb/' + it.id, bust)}" alt="">${it.kind === 'video' ? `<span class="badge">▶ ${dur(it.durationMs)}</span>` : ''}</div>
        <figcaption><b>${esc(it.app || it.name)}</b><span>${timeLabel(it.createdAt)} · ${it.width}×${it.height}</span>
        ${it.tags.length ? `<span class="tags">${it.tags.map((tag) => '#' + esc(tag)).join(' ')}</span>` : ''}</figcaption>
        <span class="card-acts"><button data-rename="${it.id}" title="${t('library.rename')}">✎</button><button data-dup="${it.id}" title="${t('library.duplicate')}">⧉</button></span>
        <button class="trash" data-trash="${it.id}" title="${t('library.trash.title')}" aria-label="${t('library.trash')}">✕</button>
      </figure>`;
    }
    grid.innerHTML = html + '</div>';
    syncSelection();
  }

  root.querySelector('[data-sort]').addEventListener('change', (e) => { q.sort = e.target.value; refresh(); });
  let searchTimer = 0;
  search.addEventListener('input', () => { clearTimeout(searchTimer); searchTimer = setTimeout(() => { q.text = search.value; refresh(); }, 180); });
  root.querySelector('.lib-side').addEventListener('click', (e) => {
    const b = e.target.closest('button[data-k]'); if (!b) return;
    const { k, v } = b.dataset;
    if (k === 'all') { q.app = null; q.tag = null; q.period = null; q.site = null; }
    if (k === 'period') q.period = q.period === v ? null : v;
    if (k === 'site') q.site = q.site === v ? null : v;
    if (k === 'app') { q.app = q.app === v ? null : v; q.tag = null; }
    if (k === 'tag') { q.tag = q.tag === v ? null : v; q.app = null; }
    refresh();
  });
  grid.addEventListener('click', async (e) => {
    // Mudar o nome (P18): o título do cartão passa a um campo; Enter grava, Esc desiste.
    const ren = e.target.closest('[data-rename]');
    if (ren) {
      e.stopPropagation();
      const it = items.find((i) => i.id === ren.dataset.rename), cap = ren.closest('.card').querySelector('figcaption b');
      const input = document.createElement('input'); input.value = it.name; input.className = 'rename';
      input.setAttribute('aria-label', t('library.rename'));
      cap.replaceWith(input); input.focus(); input.select();
      let done = false;
      const finish = async (save) => {
        if (done) return; done = true;
        if (save && input.value.trim() && input.value.trim() !== it.name) {
          try { await invoke('library_rename', { id: it.id, name: input.value.trim() }); } catch (x) { window.alert?.(String(x)); }
        }
        refresh();
      };
      input.addEventListener('keydown', (k) => { k.stopPropagation(); if (k.key === 'Enter') finish(true); if (k.key === 'Escape') finish(false); });
      input.addEventListener('click', (k) => k.stopPropagation());
      input.addEventListener('blur', () => finish(true));
      return;
    }
    const dup = e.target.closest('[data-dup]');
    if (dup) { e.stopPropagation(); await invoke('library_duplicate', { id: dup.dataset.dup }); return refresh(); }
    const trash = e.target.closest('[data-trash]');
    if (trash) {
      e.stopPropagation();
      if (await ask(t('library.trash.confirm'), t('library.trash.detail'))) {
        await invoke('library_trash', { id: trash.dataset.trash }); refresh();
      }
      return;
    }
    const card = e.target.closest('.card'); if (!card) return;
    const id = card.dataset.id;
    if (e.shiftKey && selectedId) {
      const a = items.findIndex((i) => i.id === selectedId), b = items.findIndex((i) => i.id === id);
      if (!modKey(e)) selection.clear();
      items.slice(Math.min(a, b), Math.max(a, b) + 1).forEach((i) => selection.add(i.id));
    } else if (modKey(e)) {
      selection.has(id) ? selection.delete(id) : selection.add(id);
      selectedId = id;
    } else {
      selection.clear(); selection.add(id); selectedId = id;
    }
    syncSelection();
  });
  selbar.addEventListener('click', (e) => {
    if (e.target.closest('[data-clear]')) { selection.clear(); syncSelection(); }
    if (e.target.closest('[data-combine]')) onCombine?.(items.filter((i) => selection.has(i.id)).map((i) => i.id).slice(0, 30));
    if (e.target.closest('[data-join]')) onJoin?.(items.filter((i) => selection.has(i.id)).map((i) => i.id).slice(0, 30));
    if (e.target.closest('[data-batch]')) onBatch?.(items.filter((i) => selection.has(i.id)).map((i) => i.id).slice(0, 200));
    if (e.target.closest('[data-slides]')) onSlides?.(items.filter((i) => selection.has(i.id)).map((i) => i.id).slice(0, 200));
    if (e.target.closest('[data-redact]')) onRedact?.(items.filter((i) => selection.has(i.id)).map((i) => i.id).slice(0, 200));
  });
  const kindOf = (id) => items.find((i) => i.id === id)?.kind;
  grid.addEventListener('dblclick', (e) => { const c = e.target.closest('.card'); if (c) onOpen(c.dataset.id, kindOf(c.dataset.id)); });
  grid.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && selectedId) onOpen(selectedId, kindOf(selectedId));
    if (e.key === 'Escape') { selection.clear(); syncSelection(); }
    if (modKey(e) && e.key.toLowerCase() === 'a') { e.preventDefault(); items.forEach((i) => selection.add(i.id)); syncSelection(); }
  });

  /** Mostrar na biblioteca (P23): seleciona o cartão do caminho dado e trá-lo à vista. */
  async function reveal(path) {
    if (!items.some((i) => i.path === path)) { q.text = ''; search.value = ''; await refresh(); }
    const it = items.find((i) => i.path === path); if (!it) return;
    selection.clear(); selection.add(it.id); selectedId = it.id; syncSelection();
    grid.querySelector(`.card[data-id="${it.id}"]`)?.scrollIntoView({ block: 'center' });
  }
  const focusSearch = () => { search.focus(); search.select(); };
  return { refresh, reveal, focusSearch };
}

/** Faixa de recentes no fundo do editor. */
export function createTray(root, { onOpen, max = 25 }) {
  let bust = Date.now(), lastKey = '', kinds = new Map();
  async function refresh(currentPath) {
    const items = await invoke('library_query', { query: { limit: max } });
    // Só reconstruir quando a lista ou o item atual mudam (evita piscar a cada autosave).
    const key = currentPath + '|' + items.map((i) => i.id + ':' + i.modifiedAt).join(',');
    if (key === lastKey) return;
    lastKey = key;
    bust = Date.now();
    kinds = new Map(items.map((i) => [i.id, i.kind]));
    root.innerHTML = items.map((it) => `<button class="tray-item${it.path === currentPath ? ' on' : ''}${it.kind === 'video' ? ' video' : ''}" data-id="${it.id}" draggable="${it.kind !== 'video'}" title="${esc(it.app || it.name)} · ${timeLabel(it.createdAt)}">
      <img src="${frameUrl('thumb/' + it.id, bust)}" alt=""></button>`).join('') || `<span class="muted">${t('library.tray.empty')}</span>`;
  }
  root.addEventListener('click', (e) => { const b = e.target.closest('[data-id]'); if (b) onOpen(b.dataset.id, kinds.get(b.dataset.id)); });
  // Arrastar uma captura para uma zona de imagem de um modelo (TPL-02).
  root.addEventListener('dragstart', (e) => {
    const b = e.target.closest('[data-id]'); if (!b || kinds.get(b.dataset.id) === 'video') return e.preventDefault();
    e.dataTransfer.setData('application/x-recorte-item', b.dataset.id); e.dataTransfer.effectAllowed = 'copy';
  });
  return { refresh, setMax(n) { max = n; } };
}
