// Vista de vídeo do Estúdio (VID-08): reproduzir, marcar uma seleção, manter/remover segmentos,
// guardar fotograma, exportar GIF/MP4. As edições criam um vídeo novo; o original não muda.
import { invoke, frameUrl } from './api.js';

const fmt = (ms) => {
  const t = Math.max(0, ms) / 1000, m = Math.floor(t / 60), s = t - m * 60;
  return `${String(m).padStart(2, '0')}:${s.toFixed(1).padStart(4, '0')}`;
};
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

export function createVideoView(root, { toast, openById }) {
  root.innerHTML = `
    <div class="vid-stage"><video preload="auto" playsinline></video><p class="vid-empty hint">Sem vídeo aberto.</p></div>
    <div class="vid-bar">
      <button data-v="play" class="icon" title="Reproduzir / pausar (espaço)" aria-label="Reproduzir">▶</button>
      <span class="vid-time">00:00.0 / 00:00.0</span>
      <div class="vid-track"><div class="vid-sel"></div><input type="range" class="vid-pos" min="0" max="1000" step="10" value="0" aria-label="Posição"></div>
    </div>
    <div class="vid-actions">
      <span class="vid-group"><b>Seleção</b>
        <button data-v="in" title="Início da seleção na posição atual (I)">⟦ Início</button>
        <button data-v="out" title="Fim da seleção na posição atual (O)">Fim ⟧</button>
        <span class="vid-seltxt hint">—</span>
        <button data-v="clear" title="Limpar a seleção">Limpar</button></span>
      <span class="vid-group">
        <button data-v="keep" title="Cria um vídeo novo só com a seleção">Manter só a seleção</button>
        <button data-v="remove" title="Cria um vídeo novo sem a seleção">Remover a seleção</button></span>
      <span class="vid-group">
        <button data-v="frame" title="Cria uma imagem com o fotograma atual">Guardar fotograma</button>
        <button data-v="gif">Exportar GIF…</button>
        <button data-v="mp4">Exportar MP4…</button>
        <button data-v="reveal">Mostrar na pasta</button></span>
    </div>
    <dialog class="vid-gif ask"></dialog>`;
  const $ = (s) => root.querySelector(s);
  const video = $('video'), pos = $('.vid-pos'), sel = $('.vid-sel');
  let item = null, dur = 0, a = null, b = null, busy = false;

  function syncSel() {
    const has = a !== null && b !== null && b > a;
    sel.style.display = has ? 'block' : 'none';
    if (has) { sel.style.left = (a / dur * 100) + '%'; sel.style.width = ((b - a) / dur * 100) + '%'; }
    $('.vid-seltxt').textContent = has ? `${fmt(a)} – ${fmt(b)} (${fmt(b - a)})` : (a !== null ? `início ${fmt(a)}` : '—');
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
  video.addEventListener('error', () => toast('Não foi possível reproduzir este vídeo.', 'err'));
  pos.addEventListener('input', () => { video.currentTime = Number(pos.value) / 1000; syncTime(); });

  async function run(label, fn) {
    if (busy) return;
    busy = true; syncSel();
    toast(label + '…');
    try { await fn(); } catch (x) { toast(String(x), 'err'); } finally { busy = false; syncSel(); }
  }

  root.addEventListener('click', async (e) => {
    const btn = e.target.closest('[data-v]'); if (!btn || !item) return;
    const t = Math.round(video.currentTime * 1000);
    switch (btn.dataset.v) {
      case 'play': return video.paused ? video.play() : video.pause();
      case 'in': a = t; if (b !== null && b <= a) b = null; return syncSel();
      case 'out': b = t; if (a === null || a >= b) a = 0; return syncSel();
      case 'clear': a = b = null; return syncSel();
      case 'keep': return run('A cortar', async () => { const id = await invoke('video_keep', { id: item.id, ranges: [[a, b]] }); toast('Vídeo novo criado com a seleção'); openById(id); });
      case 'remove': return run('A remover a seleção', async () => {
        const ranges = [[0, a], [b, Math.round(dur)]].filter(([x, y]) => y - x > 30);
        if (!ranges.length) throw new Error('a seleção ocupa o vídeo todo');
        const id = await invoke('video_keep', { id: item.id, ranges }); toast('Vídeo novo criado sem a seleção'); openById(id);
      });
      case 'frame': return run('A guardar o fotograma', () => invoke('video_frame', { id: item.id, ms: t }));
      case 'mp4': { const p = await invoke('video_export', { id: item.id }).catch((x) => toast(String(x), 'err')); if (p) toast('Exportado: ' + p); return; }
      case 'reveal': return invoke('reveal_in_folder', { id: item.id }).catch((x) => toast(String(x), 'err'));
      case 'gif': return gifDialog();
    }
  });

  function gifDialog() {
    const d = $('.vid-gif');
    const range = a !== null && b !== null && b > a ? [a, b] : [0, Math.round(dur)];
    const w0 = Math.min(800, item.width || 800);
    d.innerHTML = `<form method="dialog"><h3>Exportar GIF</h3>
      <p class="hint">${a !== null && b > a ? 'Seleção' : 'Vídeo inteiro'}: ${fmt(range[0])} – ${fmt(range[1])}</p>
      <label>Fotogramas por segundo</label><select data-g="fps">${[5, 10, 15, 20].map((f) => `<option ${f === 10 ? 'selected' : ''}>${f}</option>`).join('')}</select>
      <label>Largura (px)</label><input data-g="width" type="number" min="64" max="${item.width || 1920}" value="${w0}">
      <label>Paleta</label><select data-g="speed"><option value="4">Melhor qualidade (mais lento)</option><option value="10" selected>Equilibrada</option><option value="20">Mais rápida</option></select>
      <footer><button value="cancel">Cancelar</button><button value="ok" class="primary">Exportar…</button></footer></form>`;
    d.showModal();
    d.addEventListener('close', () => {
      if (d.returnValue !== 'ok') return;
      const g = (k) => Number(d.querySelector(`[data-g="${k}"]`).value);
      run('A criar o GIF', async () => {
        const p = await invoke('video_gif', { req: { id: item.id, startMs: range[0], endMs: range[1], fps: g('fps'), width: g('width'), speed: g('speed') } });
        if (p) toast('GIF exportado: ' + p);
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
