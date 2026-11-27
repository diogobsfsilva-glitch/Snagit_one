// Imagem da webcam como captura (CAP-14). A câmara só é ligada enquanto este diálogo está aberto e
// desliga-se ao fechar; a imagem fica na biblioteca como qualquer outra captura.
import { invokeRaw } from './api.js';
import { t } from './i18n.js';

const PREFS = 'recorte.webcam';
const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

export function createWebcam(dialog, { toast }) {
  let stream = null, devices = [], timer = 0, busy = false;
  const o = { mirror: true, delay: 0, device: '', ...JSON.parse(localStorage.getItem(PREFS) || '{}') };
  const save = () => localStorage.setItem(PREFS, JSON.stringify(o));

  function stop() {
    stream?.getTracks().forEach((tr) => tr.stop());
    stream = null;
  }

  function render(state = '') {
    dialog.innerHTML = `<form method="dialog" class="combine webcam">
      <header><h2>${t('webcam.title')}</h2>
        ${devices.length > 1 ? `<select data-device aria-label="${t('webcam.device')}">${devices.map((d, i) => `<option value="${esc(d.deviceId)}" ${d.deviceId === o.device ? 'selected' : ''}>${esc(d.label || t('webcam.camera', { n: i + 1 }))}</option>`).join('')}</select>` : ''}
      </header>
      <div class="webcam-stage">${state ? `<p class="hint">${esc(state)}</p>` : ''}<video class="webcam-video${o.mirror ? ' mirror' : ''}" autoplay muted playsinline ${state ? 'hidden' : ''}></video><span class="webcam-count" hidden></span></div>
      <footer>
        <label><input type="checkbox" data-mirror ${o.mirror ? 'checked' : ''}> ${t('webcam.mirror')}</label>
        <label>${t('webcam.delay')} <select data-delay>${[0, 3, 5, 10].map((s) => `<option value="${s}" ${o.delay === s ? 'selected' : ''}>${s ? t('webcam.delay.s', { s }) : t('webcam.delay.none')}</option>`).join('')}</select></label>
        <span class="grow"></span>
        <button value="close">${t('common.cancel')}</button>
        <button type="button" class="primary" data-shoot ${stream ? '' : 'disabled'}>${t('webcam.shoot')}</button>
      </footer>
    </form>`;
    const v = dialog.querySelector('video');
    if (stream && v) v.srcObject = stream;
  }

  async function start() {
    stop();
    render(t('webcam.starting'));
    if (!navigator.mediaDevices?.getUserMedia) { render(t('webcam.unsupported')); return; }
    try {
      stream = await navigator.mediaDevices.getUserMedia({ video: { deviceId: o.device ? { exact: o.device } : undefined, width: { ideal: 1920 }, height: { ideal: 1080 } }, audio: false });
      devices = (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === 'videoinput');
      if (!dialog.open) { stop(); return; } // fechado entretanto: desligar logo
      render();
    } catch (x) {
      stream = null;
      render(x?.name === 'NotAllowedError' ? t('webcam.denied') : x?.name === 'NotFoundError' || x?.name === 'OverconstrainedError' ? t('webcam.none') : t('webcam.error', { error: x?.message || x }));
    }
  }

  async function shoot() {
    const v = dialog.querySelector('video');
    if (!stream || !v || busy) return;
    busy = true;
    try {
      for (let s = o.delay; s > 0; s--) {
        const c = dialog.querySelector('.webcam-count'); c.hidden = false; c.textContent = s;
        await new Promise((r) => { timer = setTimeout(r, 1000); });
        if (!dialog.open) return;
      }
      const c = document.createElement('canvas');
      c.width = v.videoWidth; c.height = v.videoHeight;
      if (!c.width || !c.height) throw new Error(t('webcam.noFrame'));
      const x = c.getContext('2d');
      if (o.mirror) { x.translate(c.width, 0); x.scale(-1, 1); }
      x.drawImage(v, 0, 0, c.width, c.height);
      const blob = await new Promise((ok) => c.toBlob(ok, 'image/png'));
      await invokeRaw('doc_create_from_png', new Uint8Array(await blob.arrayBuffer()), { 'x-app': encodeURIComponent(t('webcam.appName')), 'x-scale': '1' });
      dialog.close();
      toast(t('webcam.done'));
    } catch (x) {
      toast(t('webcam.error', { error: x?.message || x }), 'err');
    } finally {
      busy = false;
      const c = dialog.querySelector('.webcam-count'); if (c) c.hidden = true;
    }
  }

  dialog.addEventListener('click', (e) => { if (e.target.closest('[data-shoot]')) shoot(); });
  dialog.addEventListener('change', (e) => {
    const el = e.target;
    if (el.matches('[data-mirror]')) { o.mirror = el.checked; save(); dialog.querySelector('video')?.classList.toggle('mirror', o.mirror); }
    if (el.matches('[data-delay]')) { o.delay = Number(el.value); save(); }
    if (el.matches('[data-device]')) { o.device = el.value; save(); start(); }
  });
  dialog.addEventListener('close', () => { clearTimeout(timer); stop(); });

  return { open() { dialog.showModal(); start(); }, get active() { return !!stream; } };
}
