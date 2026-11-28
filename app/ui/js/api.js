// Ponte para o núcleo Rust (comandos Tauri, eventos e protocolo frame://).
import { t } from './i18n.js';

const T = window.__TAURI__;
export const invoke = T.core.invoke;

// Erros não tratados vão para o stderr do núcleo (diagnóstico em desenvolvimento e no autoteste).
const report = (m) => invoke('log_js', { message: String(m) }).catch(() => {});
window.addEventListener('error', (e) => report(`${e.message} @ ${e.filename}:${e.lineno}`));
window.addEventListener('unhandledrejection', (e) => report('promessa rejeitada: ' + (e.reason?.stack || e.reason)));
export const listen = T.event.listen;
export const currentWindow = () => T.window.getCurrentWindow();

/** URL de um recurso servido pelo protocolo `frame://` (funciona em Windows e macOS). */
export const frameUrl = (path, bust = '') => T.core.convertFileSrc(path, 'frame') + (bust ? `?v=${bust}` : '');

/** Carrega um recurso do documento aberto (`assets/<sha>.png`) como ImageBitmap, com cache. */
const assetCache = new Map();
export async function loadAsset(name) {
  if (assetCache.has(name)) return assetCache.get(name);
  const p = (async () => {
    const res = await fetch(frameUrl('asset/' + name.replace(/^assets\//, '')));
    if (!res.ok) throw new Error(t('api.missingAsset', { name }));
    return createImageBitmap(await res.blob());
  })();
  assetCache.set(name, p);
  p.catch(() => assetCache.delete(name));
  return p;
}
export function forgetAssets() { assetCache.clear(); }

/** Envia bytes binários a um comando (corpo raw do IPC), com cabeçalhos opcionais. */
export const invokeRaw = (cmd, bytes, headers = {}) => invoke(cmd, bytes, { headers });

/** Vários PNG num só corpo: o tamanho em 4 bytes (big-endian) antes de cada um. */
export async function packBlobs(blobs) {
  const parts = await Promise.all(blobs.map(async (b) => new Uint8Array(await b.arrayBuffer())));
  const out = new Uint8Array(parts.reduce((n, p) => n + 4 + p.length, 0));
  let i = 0;
  for (const p of parts) { new DataView(out.buffer).setUint32(i, p.length); out.set(p, i + 4); i += 4 + p.length; }
  return out;
}

export const isMac = navigator.platform.toLowerCase().includes('mac') || navigator.userAgent.includes('Mac OS');
export const modKey = (e) => (isMac ? e.metaKey : e.ctrlKey);
export const hotkeyLabel = (k) => !k ? '' : k
  .replace(/CommandOrControl|CmdOrCtrl/g, isMac ? '⌘' : 'Ctrl').replace(/Control/g, isMac ? '⌃' : 'Ctrl').replace(/PrintScreen/g, 'Print Screen')
  .replace(/Shift/g, isMac ? '⇧' : 'Shift').replace(/Alt/g, isMac ? '⌥' : 'Alt')
  .replace(/\+/g, isMac ? '' : '+');
