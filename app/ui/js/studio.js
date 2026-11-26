// Estúdio: liga biblioteca, editor, recentes, presets e exportação.
import { invoke, invokeRaw, listen, hotkeyLabel, forgetAssets, modKey } from './api.js';
import { createEditor } from './editor.js';
import { createLibrary, createTray } from './library.js';
import { openSettings } from './settings.js';
import { createCombine } from './combine.js';
import { createVideoView } from './video.js';

const $ = (s) => document.querySelector(s);
const FORMATS = [['png', 'PNG'], ['jpg', 'JPEG'], ['webp', 'WebP'], ['pdf', 'PDF'], ['tiff', 'TIFF'], ['bmp', 'BMP'], ['gif', 'GIF']];

let view = 'library', currentPath = null, settings = null;

function toast(msg, kind = '') {
  const t = $('#toast');
  t.textContent = msg; t.className = 'toast show ' + kind;
  clearTimeout(toast.t); toast.t = setTimeout(() => { t.className = 'toast'; }, 3200);
}

function ask(title, detail = '') {
  const d = $('#ask');
  d.innerHTML = `<form method="dialog"><h3>${title}</h3><p>${detail}</p><footer><button value="no">Cancelar</button><button value="yes" class="primary">Confirmar</button></footer></form>`;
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
  onStatus(s) {
    if (s.error) return toast(s.error, 'err');
    status.right.textContent = `${s.size[0]} × ${s.size[1]} px${s.outputScale !== 1 ? ` → ${Math.round(s.size[0] * s.outputScale)} × ${Math.round(s.size[1] * s.outputScale)}` : ''} · ${Math.round(s.zoom * 100)}% · render ${s.renderMs.toFixed(1)} ms`;
  },
  onSaved() { tray.refresh(currentPath); },
});
const combine = createCombine($('#combine'), { toast: (m, k) => toast(m, k) });
const videoView = createVideoView($('#video'), { toast: (m, k) => toast(m, k), openById: (id) => openItem(id, 'video') });
const library = createLibrary($('#library'), {
  onOpen: openItem, ask, onCombine: (ids) => combine.open(ids),
  onJoin: async (ids) => {
    toast('A juntar ' + ids.length + ' vídeos…');
    try { openItem(await invoke('video_join', { ids }), 'video'); toast('Vídeos juntos num vídeo novo'); } catch (e) { toast('Não foi possível juntar: ' + e, 'err'); }
  },
});
const tray = createTray($('#tray'), { onOpen: openItem });

async function openDoc(docView, { quiet = false } = {}) {
  forgetAssets();
  currentPath = docView.path;
  setView('editor'); // primeiro mostrar, para o «ajustar ao ecrã» medir a vista visível
  await editor.load(docView);
  $('#doc-name').textContent = docView.name;
  $('#tags').value = (docView.meta.tags || []).join(', ');
  tray.refresh(currentPath);
  if (!quiet) status.left.textContent = docView.meta.source?.app ? `Origem: ${docView.meta.source.app}` : '';
}

async function openItem(id, kind) {
  if (kind === 'video') {
    const it = (await invoke('library_query', { query: { limit: 1000 } })).find((i) => i.id === id);
    if (!it) return toast('Vídeo não encontrado na biblioteca', 'err');
    setView('video');
    $('#doc-name').textContent = it.name;
    videoView.open(it);
    return;
  }
  try { await openDoc(await invoke('doc_open', { id })); } catch (e) { toast('Não foi possível abrir: ' + e, 'err'); }
}

// ---------- barra superior ----------
document.querySelectorAll('[data-view]').forEach((b) => b.addEventListener('click', () => setView(b.dataset.view)));
$('#settings-btn').addEventListener('click', () => settingsDialog.open());
const settingsDialog = openSettings($('#settings'), { onSaved: async () => { await loadPresets(); settings = await invoke('settings_get'); tray.setMax(settings.trayMaxItems); library.refresh(); toast('Definições guardadas'); } });

async function loadPresets() {
  const presets = await invoke('presets_get');
  $('#capture-menu').innerHTML = presets.map((p) => `<button data-preset="${p.id}"><span>${p.name}</span><kbd>${hotkeyLabel(p.hotkey)}</kbd></button>`).join('')
    + '<hr><button data-clipboard>Nova a partir da área de transferência</button><button data-open-settings>Gerir presets…</button>';
}
$('#capture-btn').addEventListener('click', () => invoke('start_capture', { presetId: 'regiao' }));
$('#capture-more').addEventListener('click', (e) => { e.stopPropagation(); $('#capture-menu').classList.toggle('open'); });
$('#capture-menu').addEventListener('click', (e) => {
  const b = e.target.closest('button'); if (!b) return;
  $('#capture-menu').classList.remove('open');
  if (b.dataset.preset) invoke('start_capture', { presetId: b.dataset.preset });
  if (b.dataset.openSettings !== undefined) settingsDialog.open();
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
async function exportAs(format) {
  try {
    const blob = await editor.exportPng();
    const path = await invokeRaw('export_image', new Uint8Array(await blob.arrayBuffer()), { 'x-format': format, 'x-quality': '90', 'x-name': editor.name || 'recorte' });
    if (path) toast('Exportado: ' + path);
  } catch (e) { toast('Falha na exportação: ' + e, 'err'); }
}
$('#copy-btn').addEventListener('click', copyImage);
async function copyImage() {
  if (!editor.page) return;
  try {
    const blob = await editor.renderBlob();
    await invokeRaw('clipboard_copy', new Uint8Array(await blob.arrayBuffer()));
    toast('Imagem copiada para a área de transferência');
  } catch (e) { toast('Falha ao copiar: ' + e, 'err'); }
}
// ---------- partilha local (OUT-03, OUT-05) ----------
$('#share-btn').addEventListener('click', (e) => {
  e.stopPropagation();
  if (!editor.page) return;
  const progs = settings?.programs || [];
  $('#share-menu').innerHTML = `<button data-share="print"><span>Imprimir…</span><kbd>${hotkeyLabel('CmdOrCtrl+P')}</kbd></button>
    <button data-share="openwith">Abrir com…</button>
    ${progs.map((p, i) => `<button data-share="prog" data-i="${i}">Abrir em ${escHtml(p.name)}</button>`).join('')}
    <hr><button data-share="reveal">Mostrar na pasta</button>
    <button data-share="ocr">Copiar o texto da imagem…</button>`;
  $('#share-menu').classList.toggle('open');
});
$('#share-menu').addEventListener('click', async (e) => {
  const b = e.target.closest('[data-share]'); if (!b) return;
  $('#share-menu').classList.remove('open');
  const kind = b.dataset.share;
  try {
    if (kind === 'reveal') { await editor.save(); return await invoke('reveal_in_folder', { id: null }); }
    if (kind === 'ocr') return showText();
    if (kind === 'print') return printImage();
    const blob = await editor.renderBlob();
    const program = kind === 'prog' ? settings.programs[+b.dataset.i].path : '';
    await invokeRaw('share_open_with', new Uint8Array(await blob.arrayBuffer()), { 'x-name': encodeURIComponent(editor.name || 'recorte'), 'x-program': encodeURIComponent(program) });
  } catch (x) { toast('Não foi possível partilhar: ' + x, 'err'); }
});
async function printImage() {
  if (!editor.page) return;
  try {
    const blob = await editor.renderBlob();
    await invokeRaw('print_image', new Uint8Array(await blob.arrayBuffer()));
  } catch (x) { toast('Falha ao preparar a impressão: ' + x, 'err'); }
}

// ---------- texto da imagem (OCR-01) ----------
$('#ocr-btn').addEventListener('click', () => showText());
async function showText(force = false) {
  if (!editor.page) return;
  const d = $('#ocr');
  const draw = (body, text = '') => {
    d.innerHTML = `<form method="dialog"><h3>Texto da imagem</h3>${body}
      <footer><button value="close">Fechar</button><button type="button" data-ocr="again">Reconhecer de novo</button><button type="button" class="primary" data-ocr="copy" ${text ? '' : 'disabled'}>Copiar texto</button></footer></form>`;
  };
  if (!d.open) d.showModal();
  let text = !force && editor.meta?.ocrText;
  if (!text) {
    draw('<p class="hint">A reconhecer o texto…</p>');
    try { text = await invoke('ocr_current'); if (editor.meta) editor.meta.ocrText = text; }
    catch (x) { return draw(`<p class="err">${escHtml(String(x))}</p>`); }
  }
  draw(text ? `<textarea class="ocr" spellcheck="false">${escHtml(text)}</textarea><p class="hint">O texto fica guardado com a captura e entra na pesquisa da biblioteca.</p>`
            : '<p class="hint">Não foi encontrado texto nesta imagem.</p>', text);
}
$('#ocr').addEventListener('click', async (e) => {
  const b = e.target.closest('[data-ocr]'); if (!b) return;
  if (b.dataset.ocr === 'again') return showText(true);
  const ta = $('#ocr textarea');
  const sel = ta && ta.selectionStart !== ta.selectionEnd ? ta.value.slice(ta.selectionStart, ta.selectionEnd) : ta?.value;
  try { await invoke('clipboard_text', { text: sel || '' }); toast('Texto copiado'); $('#ocr').close(); } catch (x) { toast(String(x), 'err'); }
});
listen('doc:ocr', ({ payload }) => {
  if (payload.path === currentPath && editor.meta) editor.meta.ocrText = payload.text;
  if (view === 'library') library.refresh();
});

// ---------- temas: importar/exportar (ST-03) ----------
editor.setThemeIO(async (mode, theme) => {
  try {
    if (mode === 'export') {
      const content = JSON.stringify({ format: 'recorte-theme', version: 1, theme: { name: theme.name, font: theme.font, colors: theme.colors } }, null, 2);
      const p = await invoke('save_text_file', { name: 'tema-' + theme.name, content, filter: 'Tema do Recorte', ext: 'json' });
      if (p) toast('Tema exportado: ' + p);
      return;
    }
    const text = await invoke('open_text_file', { filter: 'Tema do Recorte', ext: 'json' });
    if (!text) return;
    const t = parseTheme(text);
    const custom = JSON.parse(localStorage.getItem('recorte.customThemes') || '[]').filter((x) => x.id !== t.id);
    localStorage.setItem('recorte.customThemes', JSON.stringify([...custom, t]));
    localStorage.setItem('recorte.theme', t.id);
    editor.refreshProps();
    toast(`Tema «${t.name}» importado`);
  } catch (x) { toast('Tema inválido: ' + (x.message || x), 'err'); }
});
function parseTheme(text) {
  const j = JSON.parse(text), t = j.theme;
  if (j.format !== 'recorte-theme' || !t || !Array.isArray(t.colors)) throw new Error('não é um tema do Recorte');
  const colors = t.colors.slice(0, 12).map((c) => String(c).toUpperCase()).map((c) => /^#[0-9A-F]{6}$/.test(c) ? c + 'FF' : c);
  if (colors.length < 2 || !colors.every((c) => /^#[0-9A-F]{8}$/.test(c))) throw new Error('cores inválidas');
  const name = String(t.name || 'Importado').slice(0, 40);
  return { id: 'custom-' + name.toLowerCase().normalize('NFD').replace(/[^\w]+/g, '-').slice(0, 30), name, font: String(t.font || 'system-ui').replace(/[^\w\s,-]/g, '').slice(0, 60), colors };
}
function escHtml(t) { return String(t).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c])); }

$('#undo-btn').addEventListener('click', () => editor.undo());
$('#redo-btn').addEventListener('click', () => editor.redo());
$('#zoom-fit').addEventListener('click', () => editor.setZoom('fit'));
$('#zoom-100').addEventListener('click', () => editor.setZoom(1));
$('#zoom-in').addEventListener('click', () => editor.zoomBy(1.25));
$('#zoom-out').addEventListener('click', () => editor.zoomBy(0.8));
$('#tags').addEventListener('change', () => editor.setTags($('#tags').value.split(',').map((t) => t.trim()).filter(Boolean)));

document.addEventListener('keydown', (e) => {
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
  const t = await invoke('studio_shown');
  status.left.textContent = `Captura ${t.image[0]}×${t.image[1]} · seleção visível em ${t.overlayVisibleMs} ms · Estúdio em ${t.studioVisibleMs} ms${t.cursorCaptured ? ' · cursor editável' : ''}`;
  if (payload.selftest) setTimeout(() => invoke('selftest_next'), 300);
});
listen('studio:video', ({ payload }) => { openItem(payload.id, 'video'); if (payload.frames) status.left.textContent = `Vídeo gravado: ${Math.round(payload.durationMs / 100) / 10} s · ${payload.frames} fotogramas${payload.hasAudio ? ' · com som' : ''}`; });
listen('capture:cancelled', () => toast('Captura cancelada'));
listen('library:changed', () => { if (view === 'library') library.refresh(); tray.refresh(currentPath); });
listen('library:error', ({ payload }) => toast('Erro na biblioteca: ' + payload, 'err'));
listen('capture:done', ({ payload }) => { if (payload.copied) toast('Captura copiada para a área de transferência'); });
listen('capture:error', ({ payload }) => toast('Erro na captura: ' + payload, 'err'));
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
  bar.innerHTML = `<b>O Recorte precisa da permissão «Gravação do ecrã».</b>
    <span>Abra Definições do Sistema → Privacidade e segurança → Gravação do ecrã, ative o Recorte e reinicie a app.</span>
    <button data-p="open">Abrir definições</button><button data-p="check">Verificar de novo</button><button data-p="restart" class="primary">Reiniciar o Recorte</button>`;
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
  tray.setMax(settings.trayMaxItems);
  await loadPresets();
  checkPermission();
  const doc = await invoke('doc_current');
  if (doc) await openDoc(doc); else setView('library');
  tray.refresh(currentPath);
})();
