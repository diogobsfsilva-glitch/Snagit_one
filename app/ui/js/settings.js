// Diálogo de presets de captura (PRE-01/02) e definições gerais (biblioteca, privacidade).
import { invoke, hotkeyLabel, isMac } from './api.js';
import { t, lang, resolveLang } from './i18n.js';

const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const MODES = {
  region: t('settings.mode.region'), window: t('settings.mode.window'), fullscreen: t('settings.mode.fullscreen'),
  allscreens: t('settings.mode.allscreens'), scrolling: t('settings.mode.scrolling'), video: t('settings.mode.video'), steps: t('settings.mode.steps'), menu: t('settings.mode.menu'), multi: t('settings.mode.multi'), panorama: t('settings.mode.panorama'), allinone: t('settings.mode.allinone'),
};
// Idiomas da interface (NF-06); os nomes das línguas aparecem sempre na própria língua.
const LANG_OPTIONS = [['auto', t('settings.lang.auto')], ['pt-PT', t('settings.lang.ptPT')], ['en-US', t('settings.lang.enUS')]];
// Efeitos que um preset pode aplicar logo na captura (PRE-01), no mesmo esquema que `page.effects`.
const FX = {
  border: { type: 'border', color: '#1C2024FF', width: 4 },
  shadow: { type: 'shadow', color: 'rgba(0,0,0,0.45)', blur: 16, dx: 0, dy: 6 },
};
const hasFx = (p, t) => (p.effects || []).some((e) => e.type === t);

/** Converte um evento de teclado num atalho no formato do Tauri (ex.: "CommandOrControl+Shift+2"). */
export function shortcutFromEvent(e) {
  const parts = [];
  if (isMac ? e.metaKey : e.ctrlKey) parts.push('CommandOrControl');
  if (e.altKey) parts.push('Alt');
  if (e.shiftKey) parts.push('Shift');
  let key = e.code;
  if (/^Key[A-Z]$/.test(key)) key = key.slice(3);
  else if (/^Digit\d$/.test(key)) key = key.slice(5);
  else if (!/^F\d{1,2}$|^(PrintScreen|Insert|Home|End|PageUp|PageDown)$/.test(key)) return null;
  if (!parts.length && !/^F\d{1,2}$|^PrintScreen$/.test(key)) return null; // exige modificador, salvo F-teclas
  return [...parts, key].join('+');
}

export function openSettings(dialog, { onSaved, ask = async (title, detail) => window.confirm(`${title}\n\n${detail}`) }) {
  let presets = [], settings = null, info = null, policy = {}, ai = { managed: true };

  async function load() {
    [presets, settings, info, policy, ai] = await Promise.all([invoke('presets_get'), invoke('settings_get'), invoke('app_info'), invoke('policy_get').catch(() => ({})), invoke('ai_status').catch(() => ({ managed: true }))]);
    render();
    dialog.showModal();
  }

  function render() {
    // Regras da organização (P7): opções fixadas desativadas, com a nota; o núcleo impõe-nas na mesma.
    const managed = `<small class="hint">${t('settings.managed')}</small>`;
    const modes = Object.entries(MODES).filter(([k]) => !(policy.disableVideo && k === 'video'));
    dialog.innerHTML = `<form method="dialog" class="settings">
      <header><h2>${t('settings.title')}</h2><button value="cancel" class="icon" aria-label="${t('common.close')}">✕</button></header>
      <div class="tabs" role="tablist"><button type="button" role="tab" data-tab="presets" class="on">${t('settings.tab.presets')}</button><button type="button" role="tab" data-tab="geral">${t('settings.tab.general')}</button><button type="button" role="tab" data-tab="partilha">${t('settings.tab.sharing')}</button></div>
      <section data-pane="presets">
        <table class="presets"><thead><tr><th>${t('settings.col.name')}</th><th>${t('settings.col.mode')}</th><th>${t('settings.col.delay')}</th><th>${t('settings.col.cursor')}</th><th>${t('settings.col.copy')}</th><th>${t('settings.col.openInStudio')}</th><th>${t('settings.col.effects')}</th><th>${t('settings.col.options')}</th><th>${t('settings.col.hotkey')}</th><th></th></tr></thead>
        <tbody>${presets.map((p, i) => `<tr data-i="${i}">
          <td><input data-f="name" value="${esc(p.name)}" required maxlength="40"></td>
          <td><select data-f="mode">${modes.map(([k, v]) => `<option value="${k}" ${p.mode === k ? 'selected' : ''}>${v}</option>`).join('')}</select></td>
          <td><input data-f="delaySec" type="number" min="0" max="60" value="${p.delaySec}" style="width:4.5em"> s</td>
          <td><input data-f="captureCursor" type="checkbox" ${p.captureCursor ? 'checked' : ''}></td>
          <td><input data-f="copyToClipboard" type="checkbox" ${p.copyToClipboard ? 'checked' : ''}></td>
          <td><input data-f="openInStudio" type="checkbox" ${p.openInStudio ? 'checked' : ''}></td>
          <td class="fx"><label title="${t('settings.fx.border')}"><input data-fx="border" type="checkbox" ${hasFx(p, 'border') ? 'checked' : ''}> ${t('settings.fx.border')}</label>
              <label title="${t('settings.fx.shadow.title')}"><input data-fx="shadow" type="checkbox" ${hasFx(p, 'shadow') ? 'checked' : ''}> ${t('settings.fx.shadow')}</label></td>
          <td class="fx"><label title="${t('settings.preset.size.title')}">${t('settings.preset.size')} <input data-f="fixedW" type="number" min="0" max="10000" value="${p.fixedSize?.[0] || ''}" placeholder="—" style="width:4.5em"> × <input data-f="fixedH" type="number" min="0" max="10000" value="${p.fixedSize?.[1] || ''}" placeholder="—" style="width:4.5em"> px</label>
              <label title="${t('settings.preset.save.title')}">${t('settings.preset.save')} <input data-f="saveDir" value="${esc(p.saveDir || '')}" placeholder="—" style="width:9em"><button type="button" data-savepick="${i}" class="icon" title="${t('settings.libraryDir.pick')}">…</button>
                <select data-f="saveFormat"><option value="png">PNG</option><option value="jpg" ${p.saveFormat === 'jpg' ? 'selected' : ''}>JPG</option></select>
                <input data-f="saveName" value="${esc(p.saveName || '')}" placeholder="Recorte {data} {hora}" maxlength="80" style="width:11em" aria-label="${t('settings.preset.saveName')}"></label>
              ${policy.disableSharing || !(settings.destinations || []).length ? '' : `<label>${t('settings.preset.send')} <select data-f="sendTo"><option value="">—</option>${settings.destinations.map((d) => `<option value="${esc(d.id)}" ${p.sendTo === d.id ? 'selected' : ''}>${esc(d.name)}</option>`).join('')}</select></label>`}
              <label title="${t('settings.preset.repeat.title')}">${t('settings.preset.repeat')} <input data-f="repeatSec" type="number" min="0" max="3600" value="${p.repeatSec || ''}" placeholder="—" style="width:4.5em"> s, <input data-f="repeatCount" type="number" min="0" max="100" value="${p.repeatSec ? p.repeatCount || 10 : ''}" placeholder="—" style="width:3.5em"> ${t('settings.preset.repeat.times')}</label></td>
          <td><input data-f="hotkey" class="hotkey" readonly placeholder="${t('settings.hotkey.placeholder')}" value="${esc(hotkeyLabel(p.hotkey))}" data-raw="${esc(p.hotkey || '')}">
              <button type="button" data-clear="${i}" class="icon" title="${t('settings.hotkey.clear')}">⌫</button></td>
          <td><button type="button" data-del="${i}" class="icon" title="${t('settings.preset.delete')}">🗑</button></td></tr>`).join('')}</tbody></table>
        <div class="row"><button type="button" data-add>${t('settings.preset.add')}</button><span class="grow"></span><button type="button" data-export>${t('settings.presets.export')}</button><button type="button" data-import>${t('settings.presets.import')}</button></div>
        <p class="hint">${t('settings.hotkey.hint', { mod: isMac ? '⌘' : 'Ctrl', status: info.hotkeys.map(([n, ok]) => `${esc(hotkeyLabel(n))} ${ok ? '✓' : `<b class="err">${t('settings.hotkey.busy')}</b>`}`).join(' · ') || '—' })}</p>
      </section>
      <section data-pane="geral" hidden>
        <label>${t('settings.lang')}</label>
        <select data-s="lang">${LANG_OPTIONS.map(([v, l]) => `<option value="${v}" ${(settings.lang || 'auto') === v ? 'selected' : ''}>${l}</option>`).join('')}</select>
        <label>${t('settings.libraryDir')}</label>
        <div class="row"><input data-s="libraryDir" value="${esc(settings.libraryDir)}" readonly><button type="button" data-pick ${policy.libraryDir ? 'disabled' : ''}>${t('settings.libraryDir.pick')}</button></div>${policy.libraryDir ? managed : ''}
        <div class="row"><button type="button" data-archive>${t('settings.library.archive')}</button><button type="button" data-restore>${t('settings.library.restore')}</button></div>
        <small data-archive-msg class="hint"></small>
        <label>${t('settings.trayMax')}</label><input data-s="trayMaxItems" type="number" min="5" max="100" value="${settings.trayMaxItems}">
        <label class="check"><input data-s="showCaptureBar" type="checkbox" ${settings.showCaptureBar ? 'checked' : ''}> ${t('settings.showCaptureBar')}</label>
        <label class="check"><input data-s="autoOcr" type="checkbox" ${settings.autoOcr ? 'checked' : ''} ${['windows', 'macos'].includes(info.platform) && policy.autoOcr == null ? '' : 'disabled'}> ${t('settings.autoOcr')}${policy.autoOcr != null ? ' ' + managed : ''} <small>${t('settings.autoOcr.detail', { engine: t({ windows: 'settings.autoOcr.windows', macos: 'settings.autoOcr.macos' }[info.platform] || 'settings.autoOcr.unavailable') })}</small></label>
        <label>${t('settings.programs')} <small>${t('settings.programs.detail')}</small></label>
        <textarea data-s="programs" rows="3" placeholder="${isMac ? t('settings.programs.placeholderMac') : 'Paint = mspaint.exe'}">${esc((settings.programs || []).map((p) => `${p.name} = ${p.path}`).join('\n'))}</textarea>
        <h3>${t('settings.metadata')}</h3>
        <label class="check"><input data-m="app" type="checkbox" ${settings.captureMetadata.app ? 'checked' : ''}> ${t('settings.metadata.app')}</label>
        <label class="check"><input data-m="windowTitle" type="checkbox" ${settings.captureMetadata.windowTitle ? 'checked' : ''}> ${t('settings.metadata.windowTitle')} <small>${t('settings.metadata.windowTitle.detail')}</small></label>
        <label class="check"><input data-m="url" type="checkbox" ${settings.captureMetadata.url ? 'checked' : ''} ${['windows', 'macos'].includes(info.platform) ? '' : 'disabled'}> ${t('settings.metadata.url')} <small>${t('settings.metadata.url.detail')}</small></label>
        <h3>${t('settings.ai')}</h3>
        ${ai.managed ? `<p class="hint">${t('settings.ai.managed')}</p>` : `
        <label class="check"><input data-s="aiEnabled" type="checkbox" ${settings.aiEnabled ? 'checked' : ''}> ${t('settings.ai.on')}</label>
        <p class="hint">${t('settings.ai.hint', { model: esc(ai.model) })}</p>
        <label>${t('settings.ai.key')}</label>
        <div class="row"><input type="password" data-ai-key autocomplete="off" spellcheck="false" placeholder="${ai.hasKey ? t('settings.ai.keySaved') : 'sk-ant-…'}"><button type="button" data-ai-save>${t('settings.ai.keySave')}</button><button type="button" data-ai-del ${ai.hasKey ? '' : 'hidden'}>${t('settings.ai.keyDelete')}</button></div>
        <div class="row"><button type="button" data-ai-test>${t('settings.ai.test')}</button><small class="hint" data-ai-msg></small></div>`}
        <h3>${t('settings.tutorials')}</h3>
        <button type="button" data-tutorials>${t('settings.tutorials.reset')}</button> <small data-tutorials-msg></small>
        <p class="hint">${t('settings.about', { version: esc(info.version), platform: esc(info.platform), dir: esc(info.configDir) })}</p>
      </section>
      <section data-pane="partilha" hidden>
        <h3>${t('settings.dest')}</h3>
        ${policy.disableSharing ? `<p class="hint">${t('settings.dest.managed')}</p>` : `<p class="hint">${t('settings.dest.hint')}</p>
        <ul class="dest-list">${(settings.destinations || []).map((d) => `<li data-id="${esc(d.id)}"><b>${esc(d.name)}</b> <small>${d.kind.toUpperCase()} · ${esc(d.user)}@${esc(d.host)}${d.dir ? '/' + esc(d.dir) : ''}</small>
          <span class="grow"></span><button type="button" data-dtest="${esc(d.id)}">${t('settings.dest.test')}</button><button type="button" data-dedit="${esc(d.id)}">${t('settings.dest.edit')}</button><button type="button" data-ddel="${esc(d.id)}" class="danger">✕</button></li>`).join('') || `<li class="hint">${t('settings.dest.none')}</li>`}</ul>
        <button type="button" data-dnew>${t('settings.dest.add')}</button>
        <div class="dest-form" hidden>
          <label>${t('settings.dest.name')}</label><input data-d="name">
          <div class="row"><label class="check"><input type="radio" name="dkind" value="sftp" data-d="kind"> SFTP</label><label class="check"><input type="radio" name="dkind" value="ftp" data-d="kind"> FTP</label></div>
          <p class="hint" data-dhelp></p>
          <div class="row"><input data-d="host" placeholder="${t('settings.dest.host')}"><input data-d="port" type="number" min="0" max="65535" placeholder="${t('settings.dest.port')}" style="width:90px"></div>
          <input data-d="user" placeholder="${t('settings.dest.user')}">
          <input data-d="password" type="password" placeholder="${t('settings.dest.password')}" autocomplete="new-password">
          <input data-d="dir" placeholder="${t('settings.dest.dir')}">
          <input data-d="urlBase" placeholder="${t('settings.dest.urlBase')}">
          <div class="row"><button type="button" class="primary" data-dsave>${t('settings.dest.save')}</button><button type="button" data-dcancel>${t('common.cancel')}</button></div>
        </div>
        <small class="hint" data-dmsg></small>`}
        ${['windows', 'macos'].includes(info.platform) ? `<h3>${t('settings.printer')}</h3><p class="hint">${t(info.platform === 'macos' ? 'settings.printer.hintMac' : 'settings.printer.hint')}</p>
          <div class="row"><span data-printer-state>…</span><span class="grow"></span><button type="button" data-printer>…</button></div>` : ''}
        ${info.platform === 'windows' ? `<h3>${t('settings.thumbs')}</h3>
          <label class="check"><input type="checkbox" data-thumbs disabled> ${t('settings.thumbs.on')}</label><small class="hint" data-thumbs-msg></small>` : info.platform === 'macos' ? `<h3>${t('settings.thumbs.macTitle')}</h3><p class="hint">${t('settings.thumbs.mac')}</p>` : ''}
      </section>
      <p class="err" data-err></p>
      <footer><button value="cancel">${t('common.cancel')}</button><button type="button" class="primary" data-save>${t('common.save')}</button></footer>
    </form>`;
  }

  // ---------- destinos (OUT-06), impressora (OUT-09) e miniaturas (LIB-08) ----------
  let editing = null;
  const q = (s) => dialog.querySelector(s);
  const dmsg = (m, err = false) => { const el = q('[data-dmsg]'); el.textContent = m; el.className = err ? 'err' : 'hint'; };
  function destForm(d) {
    editing = d;
    const f = q('.dest-form'); f.hidden = false;
    for (const k of ['name', 'host', 'user', 'dir', 'urlBase']) f.querySelector(`[data-d="${k}"]`).value = d[k] || '';
    f.querySelector('[data-d="port"]').value = d.port || '';
    f.querySelector('[data-d="password"]').value = '';
    f.querySelector('[data-d="password"]').placeholder = d.id ? t('settings.dest.passwordKeep') : t('settings.dest.password');
    f.querySelectorAll('[data-d="kind"]').forEach((r) => { r.checked = r.value === (d.kind || 'sftp'); });
    syncKind();
  }
  function syncKind() {
    const kind = q('[data-d="kind"]:checked')?.value || 'sftp';
    q('[data-d="password"]').hidden = kind !== 'ftp';
    q('[data-dhelp]').textContent = kind === 'ftp' ? t('settings.dest.ftpWarn') : t('settings.dest.sftpHelp');
  }
  async function refreshSystem() {
    if (!['windows', 'macos'].includes(info.platform)) return;
    const [printer, thumbs] = await Promise.all([invoke('printer_status').catch(() => false), invoke('thumbs_status').catch(() => ({ available: false, enabled: false }))]);
    if (q('[data-printer-state]')) {
      q('[data-printer-state]').textContent = printer ? t('settings.printer.installed') : t('settings.printer.notInstalled');
      q('[data-printer]').textContent = printer ? t('settings.printer.remove') : t('settings.printer.install');
      q('[data-printer]').dataset.installed = printer ? '1' : '';
    }
    const cb = q('[data-thumbs]');
    if (cb) { cb.disabled = !thumbs.available; cb.checked = thumbs.enabled; q('[data-thumbs-msg]').textContent = thumbs.available ? '' : t('settings.thumbs.unavailable'); }
  }
  dialog.addEventListener('change', async (e) => {
    if (e.target.matches('[data-d="kind"]')) syncKind();
    if (e.target.matches('[data-thumbs]')) {
      try { e.target.checked = await invoke('thumbs_setup', { enable: e.target.checked }); q('[data-thumbs-msg]').textContent = t(e.target.checked ? 'settings.thumbs.enabled' : 'settings.thumbs.disabled'); }
      catch (x) { q('[data-thumbs-msg]').textContent = String(x); }
    }
  });

  dialog.addEventListener('click', async (e) => {
    const b = e.target.closest('button'); if (!b) return;
    if (b.dataset.tab) {
      dialog.querySelectorAll('[data-tab]').forEach((x) => x.classList.toggle('on', x === b));
      dialog.querySelectorAll('[data-pane]').forEach((p) => { p.hidden = p.dataset.pane !== b.dataset.tab; });
      if (b.dataset.tab === 'partilha') refreshSystem();
    }
    if (b.dataset.dnew !== undefined) destForm({ kind: 'sftp' });
    if (b.dataset.dcancel !== undefined) { q('.dest-form').hidden = true; editing = null; }
    if (b.dataset.dedit) destForm((settings.destinations || []).find((d) => d.id === b.dataset.dedit));
    if (b.dataset.dsave !== undefined) {
      const f = q('.dest-form'), v = (k) => f.querySelector(`[data-d="${k}"]`).value.trim();
      const dest = { id: editing?.id || '', name: v('name') || v('host'), kind: q('[data-d="kind"]:checked')?.value || 'sftp', host: v('host'), port: Number(v('port')) || 0, user: v('user'), dir: v('dir'), urlBase: v('urlBase') };
      try {
        const saved = await invoke('dest_save', { dest, password: f.querySelector('[data-d="password"]').value || null });
        const list = (settings.destinations || []).filter((d) => d.id !== saved.id); list.push(saved);
        settings.destinations = list; editing = null;
        collect(); render(); dialog.querySelector('[data-tab="partilha"]').click(); dmsg(t('settings.dest.saved', { name: saved.name }));
      } catch (x) { dmsg(String(x), true); }
    }
    if (b.dataset.ddel) {
      if (!await ask(t('settings.dest.deleteTitle'), t('settings.dest.deleteDetail'))) return;
      await invoke('dest_delete', { id: b.dataset.ddel });
      settings.destinations = (settings.destinations || []).filter((d) => d.id !== b.dataset.ddel);
      collect(); render(); dialog.querySelector('[data-tab="partilha"]').click();
    }
    if (b.dataset.dtest) {
      dmsg(t('settings.dest.testing'));
      try { await invoke('dest_test', { id: b.dataset.dtest }); dmsg(t('settings.dest.testOk')); } catch (x) { dmsg(String(x), true); }
    }
    if (b.dataset.printer !== undefined) {
      const install = !b.dataset.installed;
      q('[data-printer-state]').textContent = t('settings.printer.waiting');
      try { await invoke('printer_setup', { install }); } catch (x) { dmsg(String(x), true); }
      refreshSystem();
    }
    if (b.dataset.add !== undefined) { collect(); presets.push({ id: 'p' + Date.now().toString(36), name: t('settings.preset.newName'), mode: 'region', delaySec: 0, captureCursor: true, copyToClipboard: false, openInStudio: true, hotkey: null, effects: [] }); render(); dialog.querySelector('[data-tab="presets"]').click(); }
    if (b.dataset.del !== undefined) { collect(); presets.splice(+b.dataset.del, 1); render(); }
    if (b.dataset.clear !== undefined) { const i = dialog.querySelector(`tr[data-i="${b.dataset.clear}"] .hotkey`); i.value = ''; i.dataset.raw = ''; }
    if (b.dataset.export !== undefined) {
      collect();
      const content = JSON.stringify({ format: 'recorte-presets', version: 1, presets }, null, 2);
      const p = await invoke('save_text_file', { name: t('settings.presets.fileName'), content, filter: t('settings.presets.filter'), ext: 'json' }).catch((x) => { dialog.querySelector('[data-err]').textContent = String(x); });
      if (p) dialog.querySelector('[data-err]').textContent = t('settings.presets.exported', { path: p });
    }
    if (b.dataset.import !== undefined) {
      collect();
      const err = dialog.querySelector('[data-err]');
      try {
        const text = await invoke('open_text_file', { filter: t('settings.presets.filter'), ext: 'json' });
        if (!text) return;
        const added = parsePresets(text, presets);
        presets.push(...added); render(); dialog.querySelector('[data-tab="presets"]').click();
        dialog.querySelector('[data-err]').textContent = t('settings.presets.imported', { n: added.length });
      } catch (x) { err.textContent = t('settings.presets.invalidFile', { error: x.message || x }); }
    }
    // Claude (API): a chave vai logo para o cofre do sistema; nunca fica no formulário nem nas definições.
    if (b.dataset.aiSave !== undefined || b.dataset.aiDel !== undefined || b.dataset.aiTest !== undefined) {
      const msg = dialog.querySelector('[data-ai-msg]'), input = dialog.querySelector('[data-ai-key]');
      msg.textContent = t('common.working');
      try {
        if (b.dataset.aiTest !== undefined) msg.textContent = t('settings.ai.testOk', { model: await invoke('ai_test') });
        else {
          await invoke('ai_set_key', { key: b.dataset.aiSave !== undefined ? input.value : '' });
          input.value = '';
          ai = await invoke('ai_status');
          input.placeholder = ai.hasKey ? t('settings.ai.keySaved') : 'sk-ant-…';
          dialog.querySelector('[data-ai-del]').hidden = !ai.hasKey;
          msg.textContent = ai.hasKey ? t('settings.ai.keyStored') : t('settings.ai.keyRemoved');
        }
      } catch (x) { msg.textContent = String(x); }
      return;
    }
    if (b.dataset.tutorials !== undefined) {
      // CAP-01b: voltar a mostrar os tutoriais de cada modo de captura.
      Object.keys(localStorage).filter((k) => k.startsWith('recorte.tutorial.')).forEach((k) => localStorage.removeItem(k));
      dialog.querySelector('[data-tutorials-msg]').textContent = t('settings.tutorials.done');
    }
    if (b.dataset.archive !== undefined || b.dataset.restore !== undefined) {
      // LIB-07: arquivar a biblioteca num ZIP ou acrescentar o conteúdo de um arquivo.
      const msg = dialog.querySelector('[data-archive-msg]');
      msg.textContent = t('common.working');
      try {
        if (b.dataset.archive !== undefined) {
          const r = await invoke('library_archive');
          msg.textContent = r ? t('settings.library.archived', { n: r.split('|')[1], path: r.split('|')[0] }) : '';
        } else {
          const r = await invoke('library_restore');
          msg.textContent = r ? t('settings.library.restored', { added: r[0], skipped: r[1] }) : '';
        }
      } catch (x) { msg.textContent = String(x); }
    }
    if (b.dataset.savepick !== undefined) { const f = await invoke('pick_folder'); if (f) dialog.querySelector(`tr[data-i="${b.dataset.savepick}"] [data-f="saveDir"]`).value = f; return; }
    if (b.dataset.pick !== undefined) { const p = await invoke('pick_folder'); if (p) dialog.querySelector('[data-s="libraryDir"]').value = p; }
    if (b.dataset.save !== undefined) {
      collect();
      const err = dialog.querySelector('[data-err]');
      try {
        const report = await invoke('presets_set', { presets });
        await invoke('settings_set', { settings });
        const busy = report.filter(([, ok]) => !ok).map(([n]) => n);
        if (busy.length) { err.textContent = t('settings.hotkey.busySaved', { list: busy.join(', ') }); return; }
        dialog.close(); await onSaved?.();
        // A língua só muda ao reiniciar (NF-06): propor reiniciar quando a língua efetiva muda.
        if (resolveLang(settings.lang) !== lang && await ask(t('settings.restart.title'), t('settings.restart.detail'))) invoke('restart_app');
      } catch (x) { err.textContent = String(x); }
    }
  });
  dialog.addEventListener('keydown', (e) => {
    const i = e.target.closest?.('.hotkey'); if (!i) return;
    if (e.key === 'Tab') return;
    e.preventDefault();
    const k = shortcutFromEvent(e);
    if (k) { i.dataset.raw = k; i.value = hotkeyLabel(k); }
  });

  function collect() {
    dialog.querySelectorAll('tr[data-i]').forEach((tr) => {
      const p = presets[+tr.dataset.i];
      const keep = (p.effects || []).filter((e) => !(e.type in FX));
      p.effects = [...keep, ...[...tr.querySelectorAll('[data-fx]')].filter((c) => c.checked).map((c) => ({ ...FX[c.dataset.fx] }))];
      tr.querySelectorAll('[data-f]').forEach((el) => {
        const f = el.dataset.f;
        if (f === 'hotkey') p.hotkey = el.dataset.raw || null;
        else if (el.type === 'checkbox') p[f] = el.checked;
        else if (el.type === 'number') p[f] = Math.max(0, Math.min(Number(el.max) || 60, Number(el.value) || 0));
        else p[f] = el.value.trim();
      });
      // Tamanho fixo (CAP-13) e repetição (CAP-05): campos vazios = desligado.
      p.fixedSize = p.fixedW >= 8 && p.fixedH >= 8 ? [p.fixedW, p.fixedH] : null;
      delete p.fixedW; delete p.fixedH;
      p.sendTo = p.sendTo || null; // P11: «—» = não enviar
      if (p.repeatSec > 0) p.repeatCount = Math.max(1, p.repeatCount || 10); else { p.repeatSec = 0; p.repeatCount = 0; }
    });
    const s = (k) => dialog.querySelector(`[data-s="${k}"]`);
    if (s('libraryDir')) {
      settings.lang = s('lang').value;
      settings.libraryDir = s('libraryDir').value;
      settings.trayMaxItems = Math.max(5, Math.min(100, Number(s('trayMaxItems').value) || 25));
      settings.showCaptureBar = s('showCaptureBar').checked;
      settings.autoOcr = s('autoOcr').checked;
      if (s('aiEnabled')) settings.aiEnabled = s('aiEnabled').checked;
      settings.programs = s('programs').value.split('\n').map((l) => l.split('=')).filter((p) => p.length >= 2)
        .map(([n, ...r]) => ({ name: n.trim(), path: r.join('=').trim() })).filter((p) => p.name && p.path);
      settings.captureMetadata.app = dialog.querySelector('[data-m="app"]').checked;
      settings.captureMetadata.windowTitle = dialog.querySelector('[data-m="windowTitle"]').checked;
      settings.captureMetadata.url = dialog.querySelector('[data-m="url"]').checked;
    }
  }

  return { open: load };
}

/** Lê um ficheiro de presets exportado; ids e atalhos repetidos não substituem os existentes. */
export function parsePresets(text, existing) {
  const j = JSON.parse(text);
  if (j.format !== 'recorte-presets' || !Array.isArray(j.presets)) throw new Error(t('settings.presets.notPresets'));
  const ids = new Set(existing.map((p) => p.id)), keys = new Set(existing.map((p) => p.hotkey).filter(Boolean));
  return j.presets.slice(0, 50).map((p) => {
    if (typeof p.name !== 'string' || !(p.mode in MODES)) throw new Error(t('settings.presets.invalidPreset'));
    let id = String(p.id || 'p').replace(/[^\w-]/g, '').slice(0, 40) || 'p';
    while (ids.has(id)) id = id + '-' + Math.random().toString(36).slice(2, 5);
    ids.add(id);
    const hotkey = p.hotkey && !keys.has(p.hotkey) ? String(p.hotkey) : null;
    if (hotkey) keys.add(hotkey);
    return {
      id, name: p.name.slice(0, 40), mode: p.mode, delaySec: Math.max(0, Math.min(60, Number(p.delaySec) || 0)),
      captureCursor: !!p.captureCursor, copyToClipboard: !!p.copyToClipboard, openInStudio: p.openInStudio !== false,
      hotkey, effects: Array.isArray(p.effects) ? p.effects.filter((e) => e && typeof e.type === 'string').slice(0, 10) : [],
      fixedSize: Array.isArray(p.fixedSize) && p.fixedSize.length === 2 && p.fixedSize.every((v) => Number.isInteger(v) && v >= 8 && v <= 10000) ? p.fixedSize : null,
      repeatSec: Math.max(0, Math.min(3600, Number(p.repeatSec) || 0)),
      repeatCount: Number(p.repeatSec) > 0 ? Math.max(1, Math.min(100, Number(p.repeatCount) || 10)) : 0,
    };
  });
}
