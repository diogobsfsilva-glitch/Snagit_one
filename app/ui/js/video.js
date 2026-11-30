// Vista de vídeo do Estúdio (VID-08): reproduzir, marcar uma seleção, manter/remover segmentos,
// guardar fotograma, exportar GIF/MP4. As edições criam um vídeo novo; o original não muda.
// Gravações multipista (VID-11): o painel «Pistas» ajusta o cursor, a câmara e o áudio e compõe
// um vídeo novo a partir das pistas guardadas (as pistas ficam, para voltar a editar).
import { invoke, frameUrl, listen } from './api.js';
import { t } from './i18n.js';

const fmt = (ms) => {
  const t = Math.max(0, ms) / 1000, m = Math.floor(t / 60), s = t - m * 60;
  return `${String(m).padStart(2, '0')}:${s.toFixed(1).padStart(4, '0')}`;
};
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

export function createVideoView(root, { toast, openById }) {
  root.innerHTML = `
    <div class="vid-main">
      <div class="vid-stage"><video preload="auto" playsinline></video><img class="vid-mt-prev" alt="" hidden><p class="vid-empty hint">${t('video.empty')}</p></div>
      <aside class="vid-mt" hidden></aside>
    </div>
    <div class="vid-bar">
      <button data-v="play" class="icon" title="${t('video.play.title')}" aria-label="${t('video.play')}">▶</button>
      <span class="vid-time">00:00.0 / 00:00.0</span>
      <button data-v="mute" class="icon" title="${t('video.mute.title')}" aria-label="${t('video.mute')}">🔊</button>
      <select data-v="speed" title="${t('video.speed.title')}" aria-label="${t('video.speed')}">${[0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2].map((r) => `<option value="${r}" ${r === 1 ? 'selected' : ''}>${String(r).replace('.', ',')}×</option>`).join('')}</select>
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
        <button data-v="silent" title="${t('video.silent.title')}">${t('video.silent')}</button>
        <button data-v="reveal">${t('common.reveal')}</button></span>
    </div>
    <dialog class="vid-gif ask"></dialog>`;
  const $ = (s) => root.querySelector(s);
  const video = $('video'), pos = $('.vid-pos'), sel = $('.vid-sel');
  let item = null, dur = 0, a = null, b = null, busy = false;
  const mt = createTracksPanel($('.vid-mt'), $('.vid-mt-prev'), {
    toast, openById, now: () => Math.round(video.currentTime * 1000), pause: () => video.pause(),
  });
  video.addEventListener('play', () => mt.hidePreview());
  video.addEventListener('seeked', () => mt.refresh());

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

  // Velocidade de reprodução (P21): só na pré-visualização, o ficheiro não muda.
  root.querySelector('[data-v="speed"]').addEventListener('change', (e) => { video.playbackRate = Number(e.target.value); });
  root.addEventListener('click', async (e) => {
    const btn = e.target.closest('[data-v]'); if (!btn || !item) return;
    const now = Math.round(video.currentTime * 1000);
    switch (btn.dataset.v) {
      case 'play': return video.paused ? video.play() : video.pause();
      case 'in': a = now; if (b !== null && b <= a) b = null; return syncSel();
      case 'out': b = now; if (a === null || a >= b) a = 0; return syncSel();
      case 'clear': a = b = null; return syncSel();
      case 'mute': video.muted = !video.muted; btn.textContent = video.muted ? '🔇' : '🔊'; btn.setAttribute('aria-pressed', String(video.muted)); return;
      case 'silent': return run(t('video.silent.busy'), async () => { const id = await invoke('video_silent', { id: item.id }); toast(t('video.silent.done')); openById(id); });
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
      mt.open(it);
      root.focus();
    },
    close() { video.pause(); video.removeAttribute('src'); video.load(); item = null; mt.close(); },
  };
}

/** Painel «Pistas»: controlos da edição multipista, pré-visualização e composição. */
function createTracksPanel(el, prevImg, { toast, openById, now, pause }) {
  let item = null, project = null, edit = null, timer = 0, seq = 0, busy = false, lastPct = -1;
  const on = (k) => (edit[k] ? 'checked' : '');
  const range = (k, min, max, step, dis = false) =>
    `<input type="range" data-m="${k}" min="${min}" max="${max}" step="${step}" value="${edit[k]}" ${dis ? 'disabled' : ''}><output data-o="${k}"></output>`;
  const pct = (v) => Math.round(v * 100) + ' %';
  const OUT = { cursorScale: (v) => v.toFixed(1) + '×', smooth: pct, micVolume: pct, systemVolume: pct, camX: pct, camY: pct, camW: pct, cameraBorderWidth: (v) => v + ' px' };

  // Composição em curso (também a do fim da gravação): progresso no aviso, de 5 em 5 %.
  listen('video:composing', ({ payload }) => {
    const p = Math.round((payload?.progress || 0) * 100);
    if (p < 100 && p > lastPct && p - lastPct < 5) return;
    lastPct = p >= 100 ? -1 : p;
    toast(t('video.mt.composing', { pct: p }));
  }).catch(() => {});

  function render() {
    const cam = !!project.camera;
    el.innerHTML = `<h3>${t('video.mt.title')}</h3>
      <p class="hint">${t('video.mt.hint')}</p>
      <fieldset><legend>${t('video.mt.cursor')}</legend>
        <label class="chk"><input type="checkbox" data-m="cursorVisible" ${on('cursorVisible')}> ${t('video.mt.cursorVisible')}</label>
        <label>${t('video.mt.cursorScale')}</label>${range('cursorScale', 0.5, 4, 0.1)}
        <label title="${t('video.mt.smooth.title')}">${t('video.mt.smooth')}</label>${range('smooth', 0, 1, 0.05)}
        <label title="${t('video.mt.offset.title')}">${t('video.mt.offset')}</label>
        <span class="xy"><input type="number" data-m="dx" step="1" value="${edit.dx}" aria-label="x"><input type="number" data-m="dy" step="1" value="${edit.dy}" aria-label="y"></span>
        <label class="chk"><input type="checkbox" data-m="hideIdle" ${on('hideIdle')}> ${t('video.mt.hideIdle')}</label>
        <label class="chk"><input type="checkbox" data-m="highlight" ${on('highlight')}> ${t('video.mt.highlight')}</label>
        <label class="chk"><input type="checkbox" data-m="clicks" ${on('clicks')}> ${t('video.mt.clicks')}</label>
      </fieldset>
      <fieldset><legend>${t('video.mt.audio')}</legend>
        <label>${t('video.mt.mic')}${project.mic ? '' : ' — ' + t('video.mt.none')}</label>${range('micVolume', 0, 2, 0.05, !project.mic)}
        <label>${t('video.mt.system')}${project.system ? '' : ' — ' + t('video.mt.none')}</label>${range('systemVolume', 0, 2, 0.05, !project.system)}
      </fieldset>
      <fieldset ${cam ? '' : 'disabled'}><legend>${t('video.mt.camera')}${cam ? '' : ' — ' + t('video.mt.none')}</legend>
        <label class="chk"><input type="checkbox" data-m="cameraVisible" ${on('cameraVisible')}> ${t('video.mt.cameraVisible')}</label>
        <label>${t('video.mt.camX')}</label><input type="range" data-c="0" min="0" max="1" step="0.01" value="${edit.camera[0]}"><output data-o="camX"></output>
        <label>${t('video.mt.camY')}</label><input type="range" data-c="1" min="0" max="1" step="0.01" value="${edit.camera[1]}"><output data-o="camY"></output>
        <label>${t('video.mt.camW')}</label><input type="range" data-c="2" min="0.08" max="1" step="0.01" value="${edit.camera[2]}"><output data-o="camW"></output>
        <label>${t('video.mt.shape')}</label><select data-m="cameraShape">
          <option value="rect" ${edit.cameraShape === 'rect' ? 'selected' : ''}>${t('video.mt.rect')}</option>
          <option value="circle" ${edit.cameraShape === 'circle' ? 'selected' : ''}>${t('video.mt.circle')}</option></select>
        <label>${t('video.mt.borderColor')}</label><input type="color" data-m="cameraBorderColor" value="${edit.cameraBorderColor}">
        <label>${t('video.mt.borderWidth')}</label>${range('cameraBorderWidth', 0, 20, 1)}
      </fieldset>
      <footer>
        <button data-mt="reset" title="${t('video.mt.reset.title')}">${t('video.mt.reset')}</button>
        <button data-mt="render" class="primary" title="${t('video.mt.render.title')}">${t('video.mt.render')}</button>
      </footer>`;
    outputs();
  }
  function outputs() {
    const vals = { ...edit, camX: edit.camera[0], camY: edit.camera[1], camW: edit.camera[2] };
    el.querySelectorAll('output[data-o]').forEach((o) => { const k = o.dataset.o; o.textContent = (OUT[k] || String)(Number(vals[k])); });
  }
  el.addEventListener('input', (e) => {
    const x = e.target;
    if (x.dataset.m) {
      const k = x.dataset.m;
      edit[k] = x.type === 'checkbox' ? x.checked : x.type === 'range' || x.type === 'number' ? Number(x.value) || 0 : x.value;
    } else if (x.dataset.c) {
      edit.camera = edit.camera.map((v, i) => (i === Number(x.dataset.c) ? Number(x.value) : v));
    } else return;
    outputs();
    pause();
    refresh();
  });
  el.addEventListener('click', async (e) => {
    const b = e.target.closest('[data-mt]'); if (!b || !item || busy) return;
    if (b.dataset.mt === 'reset') { edit = structuredClone(project.edit); render(); refresh(); return; }
    busy = true; b.disabled = true;
    try {
      const id = await invoke('mt_render', { id: item.id, edit });
      project.edit = structuredClone(edit);
      toast(t('video.mt.done'));
      openById(id);
    } catch (x) { toast(String(x), 'err'); } finally { busy = false; b.disabled = false; }
  });

  // Pré-visualização: um fotograma composto com a edição atual, por cima do vídeo (até carregar em ▶).
  function refresh() {
    if (!item || !project || el.hidden) return;
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const my = ++seq, ms = now();
      try {
        const png = await invoke('mt_preview', { id: item.id, edit, ms });
        if (my !== seq) return;
        const url = URL.createObjectURL(new Blob([png], { type: 'image/png' }));
        if (prevImg.src.startsWith('blob:')) URL.revokeObjectURL(prevImg.src);
        prevImg.src = url; prevImg.hidden = false;
      } catch (x) { if (my === seq) toast(String(x), 'err'); }
    }, 160);
  }

  return {
    async open(it) {
      item = it; project = null; prevImg.hidden = true;
      el.hidden = true;
      const p = await invoke('mt_info', { id: it.id }).catch(() => null);
      if (!p || item !== it) return;
      project = p; edit = structuredClone(p.edit);
      el.hidden = false;
      render();
    },
    close() { item = project = null; el.hidden = true; prevImg.hidden = true; seq++; },
    hidePreview() { prevImg.hidden = true; seq++; },
    refresh() { if (!prevImg.hidden) refresh(); },
  };
}

export { esc as escVideo };
