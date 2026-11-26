// Vista de vídeo do Estúdio (VID-08): reproduzir, marcar uma seleção, manter/remover segmentos,
// guardar fotograma, exportar GIF/MP4. As edições criam um vídeo novo; o original não muda.
import { invoke, frameUrl } from './api.js';
import { t } from './i18n.js';

const fmt = (ms) => {
  const t = Math.max(0, ms) / 1000, m = Math.floor(t / 60), s = t - m * 60;
  return `${String(m).padStart(2, '0')}:${s.toFixed(1).padStart(4, '0')}`;
};
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

export function createVideoView(root, { toast, openById }) {
  root.innerHTML = `
    <div class="vid-stage"><video preload="auto" playsinline></video><p class="vid-empty hint">${t('video.empty')}</p></div>
    <div class="vid-bar">
      <button data-v="play" class="icon" title="${t('video.play.title')}" aria-label="${t('video.play')}">▶</button>
      <span class="vid-time">00:00.0 / 00:00.0</span>
      <div class="vid-track"><div class="vid-sel"></div><input type="range" class="vid-pos" min="0" max="1000" step="10" value="0" aria-label="${t('video.position')}"></div>
    </div>
    <div class="vid-actions">
      <span class="vid-group"><b>${t('video.selection')}</b>
        <button data-v="in" title="${t('video.in.title')}">${t('video.in')}</button>
        <button data-v="out" title="${t('video.out.title')}">${t('video.out')}</button>
        <span class="vid-seltxt hint">—</span>
        <button data-v="clear" title="${t('video.clear.title')}">${t('video.clear')}</button></span>
      <span class="vid-group">
        <button data-v="keep" title="${t('video.keep.title')}">${t('video.keep')}</button>
        <button data-v="remove" title="${t('video.remove.title')}">${t('video.remove')}</button></span>
      <span class="vid-group">
        <button data-v="frame" title="${t('video.frame.title')}">${t('video.frame')}</button>
        <button data-v="gif">${t('video.gif')}</button>
        <button data-v="mp4">${t('video.mp4')}</button>
        <button data-v="reveal">${t('common.reveal')}</button></span>
    </div>
    <dialog class="vid-gif ask"></dialog>`;
  const $ = (s) => root.querySelector(s);
  const video = $('video'), pos = $('.vid-pos'), sel = $('.vid-sel');
  let item = null, dur = 0, a = null, b = null, busy = false;

  function syncSel() {
    const has = a !== null && b !== null && b > a;
    sel.style.display = has ? 'block' : 'none';
    if (has) { sel.style.left = (a / dur * 100) + '%'; sel.style.width = ((b - a) / dur * 100) + '%'; }
    $('.vid-seltxt').textContent = has ? `${fmt(a)} – ${fmt(b)} (${fmt(b - a)})` : (a !== null ? t('video.startAt', { time: fmt(a) }) : '—');
    for (const k of ['keep', 'remove']) root.querySelector(`[data-v="${k}"]`).disabled = !has || busy;
  }
  function syncTime() {
    const t = video.currentTime * 1000;
    pos.value = String(Math.round(t));
    $('.vid-time').textContent = `${fmt(t)} / ${fmt(dur)}`;
    $('[data-v="play"]').textContent = video.paused ? '▶' : '❚❚';
  }
  video.addEventListener('timeupdate', syncTime);
  video.addEventListener('play', syncTime);
  video.addEventListener('pause', syncTime);
  video.addEventListener('loadedmetadata', () => {
    if (!dur && Number.isFinite(video.duration)) { dur = video.duration * 1000; pos.max = String(Math.round(dur)); syncTime(); }
  });
  video.addEventListener('error', () => toast(t('video.playError'), 'err'));
  pos.addEventListener('input', () => { video.currentTime = Number(pos.value) / 1000; syncTime(); });

  async function run(label, fn) {
    if (busy) return;
    busy = true; syncSel();
    toast(label + '…');
    try { await fn(); } catch (x) { toast(String(x), 'err'); } finally { busy = false; syncSel(); }
  }

  root.addEventListener('click', async (e) => {
    const btn = e.target.closest('[data-v]'); if (!btn || !item) return;
    const now = Math.round(video.currentTime * 1000);
    switch (btn.dataset.v) {
      case 'play': return video.paused ? video.play() : video.pause();
      case 'in': a = now; if (b !== null && b <= a) b = null; return syncSel();
      case 'out': b = now; if (a === null || a >= b) a = 0; return syncSel();
      case 'clear': a = b = null; return syncSel();
      case 'keep': return run(t('video.keep.busy'), async () => { const id = await invoke('video_keep', { id: item.id, ranges: [[a, b]] }); toast(t('video.keep.done')); openById(id); });
      case 'remove': return run(t('video.remove.busy'), async () => {
        const ranges = [[0, a], [b, Math.round(dur)]].filter(([x, y]) => y - x > 30);
        if (!ranges.length) throw new Error(t('video.remove.all'));
        const id = await invoke('video_keep', { id: item.id, ranges }); toast(t('video.remove.done')); openById(id);
      });
      case 'frame': return run(t('video.frame.busy'), () => invoke('video_frame', { id: item.id, ms: now }));
      case 'mp4': { const p = await invoke('video_export', { id: item.id }).catch((x) => toast(String(x), 'err')); if (p) toast(t('common.exported', { path: p })); return; }
      case 'reveal': return invoke('reveal_in_folder', { id: item.id }).catch((x) => toast(String(x), 'err'));
      case 'gif': return gifDialog();
    }
  });

  function gifDialog() {
    const d = $('.vid-gif');
    const range = a !== null && b !== null && b > a ? [a, b] : [0, Math.round(dur)];
    const w0 = Math.min(800, item.width || 800);
    d.innerHTML = `<form method="dialog"><h3>${t('video.gif.title')}</h3>
      <p class="hint">${a !== null && b > a ? t('video.selection') : t('video.gif.whole')}: ${fmt(range[0])} – ${fmt(range[1])}</p>
      <label>${t('video.gif.fps')}</label><select data-g="fps">${[5, 10, 15, 20].map((f) => `<option ${f === 10 ? 'selected' : ''}>${f}</option>`).join('')}</select>
      <label>${t('video.gif.width')}</label><input data-g="width" type="number" min="64" max="${item.width || 1920}" value="${w0}">
      <label>${t('video.gif.palette')}</label><select data-g="speed"><option value="4">${t('video.gif.best')}</option><option value="10" selected>${t('video.gif.balanced')}</option><option value="20">${t('video.gif.fast')}</option></select>
      <footer><button value="cancel">${t('common.cancel')}</button><button value="ok" class="primary">${t('video.gif.export')}</button></footer></form>`;
    d.showModal();
    d.addEventListener('close', () => {
      if (d.returnValue !== 'ok') return;
      const g = (k) => Number(d.querySelector(`[data-g="${k}"]`).value);
      run(t('video.gif.busy'), async () => {
        const p = await invoke('video_gif', { req: { id: item.id, startMs: range[0], endMs: range[1], fps: g('fps'), width: g('width'), speed: g('speed') } });
        if (p) toast(t('video.gif.done', { path: p }));
      });
    }, { once: true });
  }

  root.addEventListener('keydown', (e) => {
    if (!item || e.target.closest('input, select, textarea, dialog')) return;
    const k = e.key.toLowerCase();
    if (k === ' ') { e.preventDefault(); video.paused ? video.play() : video.pause(); }
    if (k === 'i') root.querySelector('[data-v="in"]').click();
    if (k === 'o') root.querySelector('[data-v="out"]').click();
    if (k === 'arrowleft') video.currentTime = Math.max(0, video.currentTime - (e.shiftKey ? 1 : 0.1));
    if (k === 'arrowright') video.currentTime = Math.min(dur / 1000, video.currentTime + (e.shiftKey ? 1 : 0.1));
  });

  return {
    get item() { return item; },
    open(it) {
      item = it; dur = it.durationMs || 0; a = b = null;
      root.tabIndex = 0;
      $('.vid-empty').hidden = true;
      video.src = frameUrl('video/' + it.id, String(it.modifiedAt || ''));
      pos.max = String(Math.max(1, Math.round(dur)));
      syncSel(); syncTime();
      root.focus();
    },
    close() { video.pause(); video.removeAttribute('src'); video.load(); item = null; },
  };
}

export { esc as escVideo };
