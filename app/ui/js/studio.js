// Estúdio: liga biblioteca, editor, recentes, presets e exportação.
import { invoke, invokeRaw, listen, hotkeyLabel, forgetAssets, modKey } from './api.js';
import { createEditor } from './editor.js';
import { createLibrary, createTray } from './library.js';
import { openSettings } from './settings.js';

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
}

const status = { left: $('#status-left'), right: $('#status-right') };
const editor = createEditor($('#editor'), {
  onStatus(s) {
    if (s.error) return toast(s.error, 'err');
    status.right.textContent = `${s.size[0]} × ${s.size[1]} px${s.outputScale !== 1 ? ` → ${Math.round(s.size[0] * s.outputScale)} × ${Math.round(s.size[1] * s.outputScale)}` : ''} · ${Math.round(s.zoom * 100)}% · render ${s.renderMs.toFixed(1)} ms`;
  },
  onSaved() { tray.refresh(currentPath); },
});
const library = createLibrary($('#library'), { onOpen: openItem, ask });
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

async function openItem(id) {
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
document.addEventListener('click', () => { $('#capture-menu').classList.remove('open'); $('#export-menu').classList.remove('open'); });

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
