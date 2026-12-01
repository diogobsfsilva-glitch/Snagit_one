// Estúdio: liga biblioteca, editor, recentes, presets e exportação.
import { invoke, invokeRaw, packBlobs, listen, hotkeyLabel, forgetAssets, modKey, isMac } from './api.js';
import { createEditor } from './editor.js';
import { createLibrary, createTray } from './library.js';
import { openSettings } from './settings.js';
import { createCombine } from './combine.js';
import { createBatch } from './batch.js';
import { createTemplates } from './templates.js';
import { createSlides } from './slides.js';
import { createWebcam } from './webcam.js';
import { createVideoView } from './video.js';
import { t, lang, applyI18n } from './i18n.js';
import { themeName } from './model.js';

applyI18n();
const $ = (s) => document.querySelector(s);
const FORMATS = [['png', 'PNG'], ['jpg', 'JPEG'], ['webp', 'WebP'], ['pdf', 'PDF'], ['pdfs', t('studio.export.searchablePdf')], ['html', t('studio.export.htmlDoc')], ['docx', 'Word (.docx)'], ['pptx', 'PowerPoint (.pptx)'], ['md', 'Markdown (.md)'], ['heif', 'HEIF'], ['svg', 'SVG'], ['tiff', 'TIFF'], ['bmp', 'BMP'], ['gif', 'GIF']];

let view = 'library', currentPath = null, currentId = null, settings = null, policy = {};

function toast(msg, kind = '') {
  const el = $('#toast');
  el.textContent = msg; el.className = 'toast show ' + kind;
  clearTimeout(toast.t); toast.t = setTimeout(() => { el.className = 'toast'; }, 3200);
}

function ask(title, detail = '') {
  const d = $('#ask');
  d.innerHTML = `<form method="dialog"><h3>${title}</h3><p>${detail}</p><footer><button value="no">${t('common.cancel')}</button><button value="yes" class="primary">${t('common.confirm')}</button></footer></form>`;
  d.showModal();
  return new Promise((ok) => d.addEventListener('close', () => ok(d.returnValue === 'yes'), { once: true }));
}

function setView(v) {
  view = v;
  document.body.dataset.view = v;
  document.querySelectorAll('[data-view]').forEach((b) => b.classList.toggle('on', b.dataset.view === v));
  if (v === 'library') library.refresh();
  if (v !== 'video') videoView.close();
}

const status = { left: $('#status-left'), right: $('#status-right') };
const editor = createEditor($('#editor'), {
  onGuide: () => templates.openFromSteps(),
  onEditGuide: (g) => templates.openGuide(g, (p) => editor.updateGuide(p)),
  onAiSteps: () => aiSteps(),
  onAiAnnotate: () => aiAnnotate(),
  onAiTranslate: () => aiTranslate(),
  onGuideVideo: async () => { const sl = await editor.guideSlides(); if (sl.length) slides.openBlobs(sl.map((x) => x.blob), editor.name, sl.map((x) => x.name)); },
  onVideo: async () => slides.openBlobs(await editor.renderAllPng(), editor.name),
  onStatus(s) {
    if (s.error) return toast(s.error, 'err');
    if (s.info) return toast(s.info);
    status.right.textContent = `${s.size[0]} × ${s.size[1]} px${s.outputScale !== 1 ? ` → ${Math.round(s.size[0] * s.outputScale)} × ${Math.round(s.size[1] * s.outputScale)}` : ''} · ${Math.round(s.zoom * 100)}% · ${t('studio.status.render', { ms: s.renderMs.toFixed(1) })}`;
  },
  onSaved() { tray.refresh(currentPath); },
});
const combine = createCombine($('#combine'), { toast: (m, k) => toast(m, k) });
const batch = createBatch($('#batch'), { toast: (m, k) => toast(m, k) });
const templates = createTemplates($('#templates'), {
  toast: (m, k) => toast(m, k),
  getSteps: () => (editor.page && editor.pageCount > 1 ? { n: editor.pageCount, name: editor.name, notes: editor.pageNotes, render: () => editor.renderAllPng() } : null),
  // O guia novo abre no Estúdio pelo `studio:open`; a estrutura junta-se quando ele estiver aberto.
  onCreated: (path, g) => { pendingGuide = { path, g }; applyPendingGuide(); },
});
let pendingGuide = null, opening = Promise.resolve();
async function applyPendingGuide() {
  await opening;
  const p = pendingGuide;
  if (!p || p.path !== currentPath) return;
  pendingGuide = null;
  try { await editor.attachGuide(p.g); } catch (e) { toast(String(e), 'err'); }
}
$('#templates-btn').addEventListener('click', () => templates.open());
const webcam = createWebcam($('#webcam'), { toast: (m, k) => toast(m, k) });
const slides = createSlides($('#slides'), { toast: (m, k) => toast(m, k), onDone: (id) => openItem(id, 'video') });
const videoView = createVideoView($('#video'), { toast: (m, k) => toast(m, k), openById: (id) => openItem(id, 'video') });
const library = createLibrary($('#library'), {
  onOpen: openItem, ask, onCombine: (ids) => combine.open(ids), onBatch: (ids) => batch.open(ids), onSlides: (ids) => slides.openItems(ids), onRedact: redactItems,
  onJoin: async (ids) => {
    toast(t('studio.join.busy', { n: ids.length }));
    try { openItem(await invoke('video_join', { ids }), 'video'); toast(t('studio.join.done')); } catch (e) { toast(t('studio.join.error', { error: e }), 'err'); }
  },
});
const tray = createTray($('#tray'), { onOpen: openItem });

async function openDoc(docView, opts = {}) {
  opening = openDocNow(docView, opts);
  await opening;
  applyPendingGuide();
}
async function openDocNow(docView, { quiet = false } = {}) {
  forgetAssets();
  currentPath = docView.path; currentId = docView.id;
  setView('editor'); // primeiro mostrar, para o «ajustar ao ecrã» medir a vista visível
  await editor.load(docView);
  $('#doc-name').textContent = docView.name;
  $('#tags').value = (docView.meta.tags || []).join(', ');
  tray.refresh(currentPath);
  if (!quiet) status.left.textContent = docView.meta.source?.app ? t('studio.status.source', { app: docView.meta.source.app }) : '';
}

async function openItem(id, kind) {
  if (kind === 'video') {
    const it = (await invoke('library_query', { query: { limit: 1000 } })).find((i) => i.id === id);
    if (!it) return toast(t('studio.video.notFound'), 'err');
    setView('video');
    $('#doc-name').textContent = it.name;
    videoView.open(it);
    return;
  }
  try { await openDoc(await invoke('doc_open', { id })); } catch (e) { toast(t('studio.open.error', { error: e }), 'err'); }
}

// ---------- barra superior ----------
document.querySelectorAll('[data-view]').forEach((b) => b.addEventListener('click', () => setView(b.dataset.view)));
$('#settings-btn').addEventListener('click', () => settingsDialog.open());
const settingsDialog = openSettings($('#settings'), { ask, onSaved: async () => { await loadPresets(); settings = await invoke('settings_get'); tray.setMax(settings.trayMaxItems); library.refresh(); refreshAi(); toast(t('studio.settings.saved')); } });

// ---------- Claude pela API (opcional): botões ✨ só com a opção ligada, chave e sem regra da organização ----------
async function refreshAi() {
  const a = await invoke('ai_status').catch(() => null);
  const ready = !!(a && a.enabled && a.hasKey && !a.managed);
  editor.setAi(ready); $('#ai-describe').hidden = !ready;
}
refreshAi();
/** Anotar por frase: a pessoa escreve o que quer, vê o que vai ser enviado e confirma. */
async function aiAnnotate() {
  const d = $('#ask');
  d.innerHTML = `<form method="dialog" class="ai-annotate"><h3>${t('studio.ai.annotate.ask')}</h3>
    <textarea rows="3" maxlength="500" placeholder="${escHtml(t('studio.ai.annotate.placeholder'))}" style="width:100%"></textarea>
    <p class="hint">${t('studio.ai.annotate.detail')}</p>
    <footer><button value="no">${t('common.cancel')}</button><button value="yes" class="primary">${t('studio.ai.annotate.go')}</button></footer></form>`;
  const ta = d.querySelector('textarea');
  ta.addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); d.close('yes'); } });
  d.showModal(); ta.focus();
  const ok = await new Promise((r) => d.addEventListener('close', () => r(d.returnValue === 'yes'), { once: true }));
  const text = ta.value.trim();
  if (!ok || !text) return;
  toast(t('studio.ai.working'));
  try {
    const n = await editor.aiAnnotate(text);
    toast(n ? t('studio.ai.annotate.done', { n }) : t('studio.ai.annotate.none'), n ? undefined : 'err');
  } catch (e) { toast(String(e), 'err'); }
}
// Línguas da tradução, cada uma escrita na própria língua (como na escolha do idioma da interface).
const AI_LANGS = ['Português (Portugal)', 'English', 'Español', 'Français', 'Deutsch', 'Italiano'];
/** Traduzir a captura: escolher a língua, ver o que vai ser enviado e confirmar. */
async function aiTranslate() {
  const d = $('#ask'), def = lang.startsWith('en') ? AI_LANGS[0] : AI_LANGS[1];
  d.innerHTML = `<form method="dialog"><h3>${t('studio.ai.translate.ask')}</h3>
    <select style="width:100%">${AI_LANGS.map((l) => `<option ${l === def ? 'selected' : ''}>${l}</option>`).join('')}<option value="">${t('studio.ai.translate.other')}</option></select>
    <input type="text" maxlength="60" hidden placeholder="${escHtml(t('studio.ai.translate.otherPlaceholder'))}" style="width:100%;margin-top:6px">
    <p class="hint">${t('studio.ai.translate.detail')}</p>
    <footer><button value="no">${t('common.cancel')}</button><button value="yes" class="primary">${t('studio.ai.translate.go')}</button></footer></form>`;
  const sel = d.querySelector('select'), other = d.querySelector('input');
  sel.addEventListener('change', () => { other.hidden = sel.value !== ''; if (!other.hidden) other.focus(); });
  d.showModal();
  const ok = await new Promise((r) => d.addEventListener('close', () => r(d.returnValue === 'yes'), { once: true }));
  const target = (sel.value || other.value).trim();
  if (!ok || !target) return;
  toast(t('studio.ai.working'));
  try {
    const n = await editor.aiTranslate(target);
    toast(n ? t('studio.ai.translate.done', { n }) : t('studio.ai.translate.none'), n ? undefined : 'err');
  } catch (e) { toast(String(e), 'err'); }
}
async function aiSteps() {
  const n = editor.pageCount;
  if (!(await ask(t('studio.ai.steps.ask', { n }), t('studio.ai.steps.detail', { n })))) return;
  toast(t('studio.ai.working'));
  try {
    const texts = await invokeRaw('ai_step_texts', await packBlobs(await editor.renderAllPng()), { 'x-notes': encodeURIComponent(JSON.stringify(editor.pageNotes)) });
    toast(t('studio.ai.steps.done', { n: await editor.setPageNotes(texts) }));
  } catch (e) { toast(String(e), 'err'); }
}
$('#ai-describe').addEventListener('click', async () => {
  if (!editor.page || !(await ask(t('studio.ai.describe.ask'), t('studio.ai.describe.detail')))) return;
  toast(t('studio.ai.working'));
  try {
    const png = new Uint8Array(await (await editor.renderBlob()).arrayBuffer());
    const r = await invokeRaw('ai_describe', png, { 'x-app': encodeURIComponent(editor.meta?.source?.app || '') });
    // O texto vem de um serviço externo: sempre escapado antes de ir para o HTML.
    const detail = `${t('studio.ai.describe.title')}: <b>${escHtml(r.title)}</b><br>${t('studio.tags')}: ${escHtml(r.tags.join(', '))}`;
    if (!(await ask(t('studio.ai.describe.apply'), detail))) return;
    const tags = [...new Set([...$('#tags').value.split(',').map((x) => x.trim()).filter(Boolean), ...r.tags])];
    $('#tags').value = tags.join(', '); editor.setTags(tags);
    if (r.title && r.title !== $('#doc-name').textContent) {
      await editor.save();
      await invoke('library_rename', { id: currentId, name: r.title });
      const v = await invoke('doc_current');
      currentPath = v.path; currentId = v.id; $('#doc-name').textContent = v.name; tray.refresh(currentPath);
    }
  } catch (e) { toast(String(e), 'err'); }
});

async function loadPresets() {
  const presets = await invoke('presets_get');
  // O modo passos (STP-01) aparece sempre, mesmo numa lista de predefinições gravada antes dele.
  const steps = presets.some((p) => p.mode === 'steps') ? '' : `<button data-preset="passos"><span>${t('studio.menu.steps')}</span><kbd></kbd></button>`;
  $('#capture-menu').innerHTML = presets.map((p) => `<button data-preset="${p.id}"><span>${p.name}</span><kbd>${hotkeyLabel(p.hotkey)}</kbd></button>`).join('') + steps
    + `<hr><button data-newimage>${t('studio.menu.newImage')}</button><button data-webcam>${t('studio.menu.webcam')}</button><button data-clipboard>${t('studio.menu.fromClipboard')}</button><button data-import-doc>${t('studio.menu.importDoc')}</button><button data-open-settings>${t('studio.menu.managePresets')}</button>`;
}
$('#capture-btn').addEventListener('click', () => invoke('start_capture', { presetId: 'regiao' }));
$('#capture-more').addEventListener('click', (e) => { e.stopPropagation(); $('#capture-menu').classList.toggle('open'); });
$('#capture-menu').addEventListener('click', (e) => {
  const b = e.target.closest('button'); if (!b) return;
  $('#capture-menu').classList.remove('open');
  if (b.dataset.preset) invoke('start_capture', { presetId: b.dataset.preset });
  if (b.dataset.openSettings !== undefined) settingsDialog.open();
  if (b.dataset.webcam !== undefined) webcam.open();
  if (b.dataset.newimage !== undefined) newImage();
  if (b.dataset.importDoc !== undefined) importDoc();
  if (b.dataset.clipboard !== undefined) invoke('import_clipboard').catch((err) => toast(String(err), 'err'));
});
document.addEventListener('click', () => { ['#capture-menu', '#export-menu', '#share-menu'].forEach((m) => $(m).classList.remove('open')); });

$('#export-menu').innerHTML = FORMATS.map(([f, l]) => `<button data-format="${f}">${l}</button>`).join('');
$('#export-btn').addEventListener('click', (e) => { e.stopPropagation(); if (editor.page) $('#export-menu').classList.toggle('open'); });
$('#export-menu').addEventListener('click', async (e) => {
  const b = e.target.closest('[data-format]'); if (!b) return;
  $('#export-menu').classList.remove('open');
  await exportAs(b.dataset.format);
});
const blobToDataUrl = (b) => new Promise((ok, err) => { const r = new FileReader(); r.onload = () => ok(r.result); r.onerror = err; r.readAsDataURL(b); });
/** Documento HTML autónomo: uma secção por página, com o título e as imagens embutidas. */
/** Título de cada página nas exportações: «1. Clicar em …» quando há texto do passo, senão «Página 1». */
export function pageHeadings(notes, n) {
  return Array.from({ length: n }, (_, i) => (notes[i] ? `${i + 1}. ${notes[i]}` : t('editor.page', { n: i + 1 })));
}
export async function htmlDocument(name, blobs, headings = pageHeadings([], blobs.length)) {
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const sections = [];
  for (let i = 0; i < blobs.length; i++) {
    const label = blobs.length > 1 || headings[i] !== t('editor.page', { n: i + 1 }) ? `<h2>${esc(headings[i])}</h2>` : '';
    sections.push(`<section>${label}<img src="${await blobToDataUrl(blobs[i])}" alt="${esc(headings[i])}"></section>`);
  }
  return `<!doctype html><html lang="${document.documentElement.lang || 'pt-PT'}"><head><meta charset="utf-8"><title>${esc(name)}</title>`
    + '<style>body{font-family:system-ui,sans-serif;max-width:1100px;margin:32px auto;padding:0 16px;color:#1d1d1f}h1{font-size:26px}h2{font-size:18px;margin:28px 0 10px}img{max-width:100%;border:1px solid #ddd;border-radius:6px}</style>'
    + `</head><body><h1>${esc(name)}</h1>${sections.join('\n')}</body></html>`;
}
async function exportAs(format) {
  try {
    if (format === 'html') {
      const blobs = await editor.renderAllPng();
      const path = await invoke('save_text_file', { name: editor.name || 'recorte', content: await htmlDocument(editor.name || 'recorte', blobs, pageHeadings(editor.pageNotes, blobs.length)), filter: 'HTML', ext: 'html' });
      if (path) toast(t('common.exported', { path }));
      return;
    }
    // Documentos editáveis (guia de passos): uma secção ou diapositivo por página, com título editável.
    if (format === 'docx' || format === 'pptx' || format === 'md') {
      const blobs = await editor.renderAllPng();
      const headings = pageHeadings(editor.pageNotes, blobs.length);
      const name = editor.name || 'recorte';
      const path = await invokeRaw('export_document', await packBlobs(blobs), {
        'x-kind': format, 'x-name': encodeURIComponent(name), 'x-title': encodeURIComponent(name), 'x-headings': encodeURIComponent(JSON.stringify(headings)),
      });
      if (path) toast(t('common.exported', { path }));
      return;
    }
    if ((format === 'pdf' || format === 'pdfs') && editor.pageCount > 1) {
      if (format === 'pdfs') toast(t('studio.export.searchableBusy'));
      const body = await packBlobs(await editor.renderAllPng());
      const path = await invokeRaw('export_pages', body, { 'x-searchable': format === 'pdfs' ? '1' : '0', 'x-name': encodeURIComponent(editor.name || 'recorte') });
      if (path) toast(t('common.exported', { path }));
      return;
    }
    // SVG: o documento vetorial é gerado aqui; o núcleo só o valida e grava.
    const blob = format === 'svg' ? new Blob([await editor.exportSvg()], { type: 'image/svg+xml' }) : await editor.exportPng();
    const searchable = format === 'pdfs';
    if (searchable) toast(t('studio.export.searchableBusy'));
    const path = await invokeRaw('export_image', new Uint8Array(await blob.arrayBuffer()), { 'x-searchable': searchable ? '1' : '0', 'x-format': searchable ? 'pdf' : format, 'x-quality': '90', 'x-name': editor.name || 'recorte' });
    if (path) toast(t('common.exported', { path }));
  } catch (e) { toast(t('studio.export.error', { error: e }), 'err'); }
}
/** Ocultar dados pessoais em várias capturas (P4), com o estilo escolhido no editor. */
async function redactItems(ids) {
  if (!(await ask(t('library.redact.confirm', { n: ids.length })))) return;
  let style = 'pixelate'; try { style = localStorage.getItem('recorte.redactStyle') || style; } catch { /* omissão */ }
  toast(t('library.redact.busy', { n: ids.length }));
  try {
    const r = await invoke('redact_items', { ids, style });
    toast(t('library.redact.done', { found: r.found, docs: r.docs }) + (r.skipped ? ' ' + t('library.redact.skipped', { n: r.skipped }) : ''));
    library.refresh();
  } catch (e) { toast(t('library.redact.error', { error: e }), 'err'); }
}
$('#copy-btn').addEventListener('click', copyImage);
async function copyImage() {
  if (!editor.page) return;
  try {
    const blob = await editor.renderBlob();
    await invokeRaw('clipboard_copy', new Uint8Array(await blob.arrayBuffer()));
    toast(t('studio.copy.done'));
  } catch (e) { toast(t('studio.copy.error', { error: e }), 'err'); }
}
// ---------- partilha local (OUT-03, OUT-05) ----------
$('#share-btn').addEventListener('click', (e) => {
  e.stopPropagation();
  if (!editor.page) return;
  const progs = settings?.programs || [];
  $('#share-menu').innerHTML = `<button data-share="print"><span>${t('studio.share.print')}</span><kbd>${hotkeyLabel('CmdOrCtrl+P')}</kbd></button>
    <button data-share="openwith">${t('studio.share.openWith')}</button>
    ${progs.map((p, i) => `<button data-share="prog" data-i="${i}">${t('studio.share.openIn', { name: escHtml(p.name) })}</button>`).join('')}
    ${policy.disableSharing ? '' : `<button data-share="email">${t('studio.share.email')}</button>`}
    ${policy.disableSharing || !isMac ? '' : `<button data-share="system" title="${t('studio.share.system.title')}">${t('studio.share.system')}</button>`}
    ${(policy.disableSharing ? [] : settings?.destinations || []).map((d) => `<button data-share="upload" data-dest="${escHtml(d.id)}">${t('studio.share.upload', { name: escHtml(d.name) })}</button>`).join('')}
    <hr><button data-share="reveal">${t('common.reveal')}</button>
    <button data-share="ocr">${t('studio.share.copyText')}</button>
    <hr><button data-share="history">${t('studio.share.history')}</button>`;
  $('#share-menu').classList.toggle('open');
});
$('#share-menu').addEventListener('click', async (e) => {
  const b = e.target.closest('[data-share]'); if (!b) return;
  $('#share-menu').classList.remove('open');
  const kind = b.dataset.share;
  try {
    if (kind === 'reveal') { await editor.save(); return await invoke('reveal_in_folder', { id: null }); }
    if (kind === 'email') {
      const blob = await editor.renderBlob();
      const r = await invokeRaw('share_email', new Uint8Array(await blob.arrayBuffer()), { 'x-name': encodeURIComponent(editor.name || 'recorte') });
      return toast(t(r === 'cancelled' ? 'studio.share.email.cancelled' : 'studio.share.email.opened'));
    }
    if (kind === 'system') {
      // Partilha do sistema (P20): o menu abre junto ao sítio do clique.
      const blob = await editor.renderBlob();
      return await invokeRaw('share_system', new Uint8Array(await blob.arrayBuffer()), { 'x-name': encodeURIComponent(editor.name || 'recorte'), 'x-x': String(Math.round(e.clientX)), 'x-y': String(Math.round(e.clientY)) });
    }
    if (kind === 'ocr') return showText();
    if (kind === 'history') return showHistory();
    if (kind === 'upload') {
      toast(t('studio.upload.busy'));
      const blob = await editor.renderBlob();
      const r = await invokeRaw('share_upload', new Uint8Array(await blob.arrayBuffer()), { 'x-dest': encodeURIComponent(b.dataset.dest), 'x-name': encodeURIComponent(editor.name || 'recorte'), 'x-format': 'png' });
      if (/^https?:/.test(r)) { await navigator.clipboard?.writeText(r).catch(() => {}); return toast(t('studio.upload.doneLink', { link: r })); }
      return toast(t('studio.upload.done', { target: r }));
    }
    if (kind === 'print') return printImage();
    const blob = await editor.renderBlob();
    const program = kind === 'prog' ? settings.programs[+b.dataset.i].path : '';
    await invokeRaw('share_open_with', new Uint8Array(await blob.arrayBuffer()), { 'x-name': encodeURIComponent(editor.name || 'recorte'), 'x-program': encodeURIComponent(program) });
  } catch (x) { toast(t('studio.share.error', { error: x }), 'err'); }
});
// ---------- histórico de partilhas (OUT-08) ----------
async function showHistory() {
  const d = $('#history');
  const kinds = { email: t('studio.history.kind.email'), open: t('studio.history.kind.open'), system: t('studio.history.kind.system'), ftp: 'FTP', sftp: 'SFTP' };
  const draw = async () => {
    const list = await invoke('share_history', { limit: 500 });
    d.innerHTML = `<form method="dialog" class="combine"><header><h2>${t('studio.history.title')}</h2></header>
      <div class="history-wrap">${list.length ? `<table class="history"><thead><tr><th>${t('studio.history.when')}</th><th>${t('studio.history.what')}</th><th>${t('studio.history.how')}</th><th>${t('studio.history.where')}</th></tr></thead><tbody>
        ${list.map((e) => `<tr><td>${escHtml(new Date(e.when).toLocaleString(lang, { dateStyle: 'short', timeStyle: 'short' }))}</td><td>${escHtml(e.what)}</td><td>${escHtml(kinds[e.kind] || e.kind.toUpperCase())}</td>
          <td class="target">${e.link ? `<a href="#" data-copy="${escHtml(e.link)}">${escHtml(e.link)}</a>` : escHtml(e.target)}</td></tr>`).join('')}</tbody></table>` : `<p class="hint">${t('studio.history.empty')}</p>`}</div>
      <footer><button type="button" data-hclear ${list.length ? '' : 'disabled'}>${t('studio.history.clear')}</button><span class="grow"></span><button value="close">${t('common.close')}</button></footer></form>`;
  };
  await draw();
  d.onclick = async (e) => {
    const a = e.target.closest('[data-copy]');
    if (a) { e.preventDefault(); await navigator.clipboard?.writeText(a.dataset.copy).catch(() => {}); return toast(t('studio.history.copied')); }
    if (e.target.closest('[data-hclear]') && await ask(t('studio.history.clearTitle'), t('studio.history.clearDetail'))) { await invoke('share_history_clear'); draw(); }
  };
  if (!d.open) d.showModal();
}
// ---------- importar documento .snagx (OUT-10) ----------
async function importDoc() {
  try {
    const r = await invoke('import_snagx');
    if (!r) return;
    toast(r.skipped ? t('studio.import.doneSkipped', { pages: r.pages, n: r.skipped }) : t('studio.import.done', { pages: r.pages }));
  } catch (x) { toast(t('studio.import.error', { error: x }), 'err'); }
}
async function printImage() {
  if (!editor.page) return;
  try {
    const blob = await editor.renderBlob();
    await invokeRaw('print_image', new Uint8Array(await blob.arrayBuffer()));
  } catch (x) { toast(t('studio.print.error', { error: x }), 'err'); }
}

// ---------- texto da imagem (OCR-01) ----------
$('#ocr-btn').addEventListener('click', () => showText());
async function showText(force = false) {
  if (!editor.page) return;
  const d = $('#ocr');
  const draw = (body, text = '') => {
    d.innerHTML = `<form method="dialog"><h3>${t('studio.ocr.dialogTitle')}</h3>${body}
      <footer><button value="close">${t('common.close')}</button><button type="button" data-ocr="again">${t('studio.ocr.again')}</button><button type="button" data-ocr="table">${t('studio.ocr.table')}</button><button type="button" data-ocr="csv">${t('studio.ocr.csv')}</button><button type="button" class="primary" data-ocr="copy" ${text ? '' : 'disabled'}>${t('studio.ocr.copy')}</button></footer></form>`;
  };
  if (!d.open) d.showModal();
  let text = !force && editor.meta?.ocrText;
  if (!text) {
    draw(`<p class="hint">${t('studio.ocr.busy')}</p>`);
    try { text = await invoke('ocr_current'); if (editor.meta) editor.meta.ocrText = text; }
    catch (x) { return draw(`<p class="err">${escHtml(String(x))}</p>`); }
  }
  draw(text ? `<textarea class="ocr" spellcheck="false">${escHtml(text)}</textarea><p class="hint">${t('studio.ocr.savedHint')}</p>`
            : `<p class="hint">${t('studio.ocr.none')}</p>`, text);
}
$('#ocr').addEventListener('click', async (e) => {
  const b = e.target.closest('[data-ocr]'); if (!b) return;
  if (b.dataset.ocr === 'again') return showText(true);
  if (b.dataset.ocr === 'table' || b.dataset.ocr === 'csv') {
    // OCR-02: tabela reconhecida → TSV na área de transferência (cola numa folha de cálculo) ou CSV.
    try {
      const tb = await invoke('ocr_table_current', { index: editor.pageIndex });
      if (!tb) return toast(t('studio.ocr.noTable'), 'err');
      if (b.dataset.ocr === 'table') { await invoke('clipboard_text', { text: tb.tsv }); return toast(t('studio.ocr.tableCopied', { rows: tb.rows.length, cols: tb.rows[0].length })); }
      const p = await invoke('save_text_file', { name: (editor.name || 'tabela') + '-tabela', content: '\ufeff' + tb.csv, filter: 'CSV', ext: 'csv' });
      if (p) toast(t('common.exported', { path: p }));
    } catch (x) { toast(String(x), 'err'); }
    return;
  }
  const ta = $('#ocr textarea');
  const sel = ta && ta.selectionStart !== ta.selectionEnd ? ta.value.slice(ta.selectionStart, ta.selectionEnd) : ta?.value;
  try { await invoke('clipboard_text', { text: sel || '' }); toast(t('studio.ocr.copied')); $('#ocr').close(); } catch (x) { toast(String(x), 'err'); }
});
listen('doc:ocr', ({ payload }) => {
  if (payload.path === currentPath && editor.meta) editor.meta.ocrText = payload.text;
  if (view === 'library') library.refresh();
});

// ---------- temas: importar/exportar (ST-03) ----------
editor.setThemeIO(async (mode, theme) => {
  try {
    if (mode === 'export') {
      const name = themeName(theme);
      const content = JSON.stringify({ format: 'recorte-theme', version: 1, theme: { name, font: theme.font, colors: theme.colors } }, null, 2);
      const p = await invoke('save_text_file', { name: t('studio.theme.filePrefix') + name, content, filter: t('studio.theme.filter'), ext: 'json' });
      if (p) toast(t('studio.theme.exported', { path: p }));
      return;
    }
    const text = await invoke('open_text_file', { filter: t('studio.theme.filter'), ext: 'json' });
    if (!text) return;
    const th = parseTheme(text);
    const custom = JSON.parse(localStorage.getItem('recorte.customThemes') || '[]').filter((x) => x.id !== th.id);
    localStorage.setItem('recorte.customThemes', JSON.stringify([...custom, th]));
    localStorage.setItem('recorte.theme', th.id);
    editor.refreshProps();
    toast(t('studio.theme.imported', { name: th.name }));
  } catch (x) { toast(t('studio.theme.invalid', { error: x.message || x }), 'err'); }
});
function parseTheme(text) {
  const j = JSON.parse(text), th = j.theme;
  if (j.format !== 'recorte-theme' || !th || !Array.isArray(th.colors)) throw new Error(t('studio.theme.notTheme'));
  const colors = th.colors.slice(0, 12).map((c) => String(c).toUpperCase()).map((c) => /^#[0-9A-F]{6}$/.test(c) ? c + 'FF' : c);
  if (colors.length < 2 || !colors.every((c) => /^#[0-9A-F]{8}$/.test(c))) throw new Error(t('studio.theme.badColors'));
  const name = String(th.name || t('studio.theme.importedName')).slice(0, 40);
  return { id: 'custom-' + name.toLowerCase().normalize('NFD').replace(/[^\w]+/g, '-').slice(0, 30), name, font: String(th.font || 'system-ui').replace(/[^\w\s,-]/g, '').slice(0, 60), colors };
}
function escHtml(t) { return String(t).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c])); }

$('#undo-btn').addEventListener('click', () => editor.undo());
$('#redo-btn').addEventListener('click', () => editor.redo());
$('#zoom-fit').addEventListener('click', () => editor.setZoom('fit'));
$('#zoom-100').addEventListener('click', () => editor.setZoom(1));
$('#zoom-in').addEventListener('click', () => editor.zoomBy(1.25));
$('#zoom-out').addEventListener('click', () => editor.zoomBy(0.8));
$('#tags').addEventListener('change', () => editor.setTags($('#tags').value.split(',').map((t) => t.trim()).filter(Boolean)));

// ---------- imagem nova em branco (P17) ----------
function newImage() {
  const d = $('#newimage');
  d.innerHTML = `<form method="dialog"><h2>${t('studio.newImage.title')}</h2>
    <div class="row"><label>${t('studio.newImage.width')} <input type="number" name="w" min="1" max="10000" value="1280" required style="width:6em"></label>
      <label>${t('studio.newImage.height')} <input type="number" name="h" min="1" max="10000" value="720" required style="width:6em"></label></div>
    <div class="row"><label>${t('studio.newImage.color')} <input type="color" name="c" value="#ffffff"></label>
      <label class="check"><input type="checkbox" name="tr"> ${t('studio.newImage.transparent')}</label></div>
    <footer><button value="cancel">${t('common.cancel')}</button><button value="ok" class="primary">${t('studio.newImage.create')}</button></footer></form>`;
  d.onclose = async () => {
    if (d.returnValue !== 'ok') return;
    const f = d.querySelector('form');
    const color = f.tr.checked ? '#00000000' : f.c.value.toUpperCase() + 'FF';
    try { await invoke('new_blank_image', { width: Number(f.w.value), height: Number(f.h.value), color }); } catch (e) { toast(String(e), 'err'); }
  };
  d.showModal();
}
function findCaptures() { setView('library'); library.focusSearch(); }
function revealInLibrary() { if (!currentPath) return toast(t('studio.menu.needDoc')); setView('library'); library.reveal(currentPath); }
// ---------- ajuda local (P8): F1 ou o botão «?», sem internet ----------
function openHelp() {
  const d = $('#help');
  d.innerHTML = `<form method="dialog" class="help-wrap"><header><h2>${t('studio.help')}</h2><button value="close" class="icon" aria-label="${t('common.close')}">✕</button></header>
    <iframe src="${new URL('../help.html', import.meta.url).href}?lang=${encodeURIComponent(lang)}" title="${t('studio.help')}"></iframe></form>`;
  d.showModal();
}
$('#help-btn').addEventListener('click', openHelp);
document.addEventListener('keydown', (e) => {
  if (e.key === 'F1') { e.preventDefault(); return openHelp(); }
  // Procurar capturas (⌘F) e mostrar a captura aberta na biblioteca (⌘L) (P23).
  if (modKey(e) && !e.shiftKey && e.key.toLowerCase() === 'f') { e.preventDefault(); return findCaptures(); }
  if (modKey(e) && !e.shiftKey && e.key.toLowerCase() === 'l') { e.preventDefault(); return revealInLibrary(); }
  if (e.target.closest('input, textarea, dialog')) return;
  const k = e.key.toLowerCase();
  if (modKey(e) && k === 's') { e.preventDefault(); return exportAs('png'); }
  if (modKey(e) && e.shiftKey && k === 'c' && view === 'editor') { e.preventDefault(); return copyImage(); }
  if (modKey(e) && e.shiftKey && k === 't' && view === 'editor') { e.preventDefault(); return showText(); }
  if (modKey(e) && !e.shiftKey && k === 'p' && view === 'editor') { e.preventDefault(); return printImage(); }
  if (modKey(e) && k === '0') { e.preventDefault(); return editor.setZoom('fit'); }
  if (modKey(e) && k === '1') { e.preventDefault(); return editor.setZoom(1); }
});

// ---------- eventos do núcleo ----------
listen('studio:open', async ({ payload }) => {
  const doc = await invoke('doc_current');
  if (!doc) return;
  await openDoc(doc, { quiet: true });
  const tm = await invoke('studio_shown');
  status.left.textContent = t('studio.status.captured', { w: tm.image[0], h: tm.image[1], overlay: tm.overlayVisibleMs, studio: tm.studioVisibleMs }) + (tm.cursorCaptured ? t('studio.status.cursor') : '');
  if (payload.selftest) setTimeout(() => invoke('selftest_next'), 300);
});
listen('studio:video', ({ payload }) => { openItem(payload.id, 'video'); if (payload.frames) status.left.textContent = t('studio.status.video', { s: Math.round(payload.durationMs / 100) / 10, frames: payload.frames }) + (payload.hasAudio ? t('studio.status.withSound') : ''); });
listen('capture:cancelled', () => toast(t('studio.capture.cancelled')));

// ---------- barra de menus nativa (P22) ----------
// Cada ação usa o caminho que o Estúdio já tem: o botão, o atalho do editor ou a função.
const clickIf = (sel) => { const b = document.querySelector(sel); if (b && !b.disabled) { b.click(); return true; } return false; };
const editorKey = (key, shift = false, alt = false) => document.querySelector('.viewport')?.dispatchEvent(new KeyboardEvent('keydown', { key, shiftKey: shift, altKey: alt, metaKey: true, ctrlKey: true, bubbles: true }));
function inEditor() {
  if (!editor.page) { toast(t('studio.menu.needDoc')); return false; }
  setView('editor'); return true;
}
function shareVia(kind) {
  if (!inEditor()) return;
  $('#share-btn').click();
  const b = document.querySelector(`#share-menu [data-share="${kind}"]`);
  if (!b) { $('#share-menu').classList.remove('open'); return; }
  b.dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: Math.round(innerWidth / 2), clientY: 60 }));
}
const MENU = {
  settings: () => settingsDialog.open(), help: openHelp, newimage: newImage, webcam: () => webcam.open(), importdoc: importDoc,
  templates: () => $('#templates-btn').click(), clipboard: () => invoke('import_clipboard').catch((err) => toast(String(err), 'err')),
  exportpng: () => inEditor() && exportAs('png'), exportmenu: () => { if (inEditor()) setTimeout(() => $('#export-btn').click()); },
  print: () => inEditor() && printImage(), copyimage: () => inEditor() && copyImage(), ocr: () => inEditor() && showText(),
  undo: () => inEditor() && editorKey('z'), redo: () => inEditor() && editorKey('z', true), pasteinplace: () => inEditor() && editorKey('v', true),
  group: () => inEditor() && editorKey('g'), ungroup: () => inEditor() && editorKey('g', true),
  'view:library': () => setView('library'), find: findCaptures, revealinlib: revealInLibrary,
  pastestyle: () => inEditor() && editorKey('v', true, true), selinvert: () => inEditor() && clickIf('.props [data-a="selinvert"]'), 'view:editor': () => inEditor(), studio: () => {},
  zoomfit: () => inEditor() && clickIf('#zoom-fit'), zoom100: () => inEditor() && clickIf('#zoom-100'), zoomin: () => inEditor() && clickIf('#zoom-in'), zoomout: () => inEditor() && clickIf('#zoom-out'),
  play: () => clickIf('[data-v="play"]'), frame: () => clickIf('[data-v="frame"]'), gif: () => clickIf('[data-v="gif"]'), silent: () => clickIf('[data-v="silent"]'),
  'share:system': () => shareVia('system'), 'share:email': () => shareVia('email'), 'share:openwith': () => shareVia('openwith'), 'share:history': () => showHistory(),
};
listen('menu:action', ({ payload: a }) => {
  if (MENU[a]) return MENU[a]();
  if (a.startsWith('tool:')) return inEditor() && clickIf(`[data-tool="${a.slice(5)}"]`);
  // Ações do painel do editor (rodar, espelhar, achatar, negrito…): o botão correspondente, se estiver visível.
  if (!inEditor()) return;
  const [k, v] = a.split(':');
  if (k === 'align') return clickIf(`.props [data-align="${v}"]`) || toast(t('studio.menu.needText'));
  if (!clickIf(`.props [data-a="${a}"]`)) toast(t(['bold', 'italic', 'underline', 'strike'].includes(a) ? 'studio.menu.needText' : 'studio.menu.notHere'));
});
listen('library:changed', () => { if (view === 'library') library.refresh(); tray.refresh(currentPath); });
listen('library:error', ({ payload }) => toast(t('studio.library.error', { error: payload }), 'err'));
listen('capture:done', ({ payload }) => { if (payload.copied) toast(t('studio.capture.copied')); });
listen('capture:error', ({ payload }) => toast(t('studio.capture.error', { error: payload }), 'err'));
listen('capture:saved', ({ payload }) => toast(t('studio.capture.saved', { path: payload })));
listen('capture:sent', ({ payload }) => toast(t('studio.capture.sent', { target: payload })));
listen('presets:changed', loadPresets);
// Gravar alterações pendentes ao esconder, ao perder o foco e antes de sair (NF-07).
listen('studio:flush', () => editor.save());
document.addEventListener('visibilitychange', () => { if (document.hidden) editor.save(); });
window.addEventListener('blur', () => editor.save());

// PLT-03: guia de permissão de Gravação do ecrã (macOS).
async function checkPermission() {
  const info = await invoke('app_info');
  const bar = $('#permission');
  if (info.screenPermission) { bar.hidden = true; return; }
  bar.hidden = false;
  bar.innerHTML = `<b>${t('studio.permission.title')}</b>
    <span>${t('studio.permission.detail')}</span>
    <button data-p="open">${t('studio.permission.open')}</button><button data-p="check">${t('studio.permission.check')}</button><button data-p="restart" class="primary">${t('studio.permission.restart')}</button>`;
}
$('#permission').addEventListener('click', (e) => {
  const b = e.target.closest('[data-p]'); if (!b) return;
  if (b.dataset.p === 'open') invoke('open_privacy_settings');
  if (b.dataset.p === 'check') checkPermission();
  if (b.dataset.p === 'restart') invoke('restart_app');
});

// ---------- arranque ----------
(async () => {
  settings = await invoke('settings_get');
  policy = await invoke('policy_get').catch(() => ({}));
  tray.setMax(settings.trayMaxItems);
  await loadPresets();
  checkPermission();
  const doc = await invoke('doc_current');
  if (doc) await openDoc(doc); else setView('library');
  tray.refresh(currentPath);
})();
