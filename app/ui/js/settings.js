// Diálogo de presets de captura (PRE-01/02) e definições gerais (biblioteca, privacidade).
import { invoke, hotkeyLabel, isMac } from './api.js';

const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const MODES = { region: 'Região', window: 'Janela', fullscreen: 'Ecrã inteiro', allscreens: 'Todos os ecrãs', scrolling: 'Rolagem', video: 'Vídeo' };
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

export function openSettings(dialog, { onSaved }) {
  let presets = [], settings = null, info = null;

  async function load() {
    [presets, settings, info] = await Promise.all([invoke('presets_get'), invoke('settings_get'), invoke('app_info')]);
    render();
    dialog.showModal();
  }

  function render() {
    dialog.innerHTML = `<form method="dialog" class="settings">
      <header><h2>Definições</h2><button value="cancel" class="icon" aria-label="Fechar">✕</button></header>
      <div class="tabs"><button type="button" data-tab="presets" class="on">Presets de captura</button><button type="button" data-tab="geral">Geral e privacidade</button></div>
      <section data-pane="presets">
        <table class="presets"><thead><tr><th>Nome</th><th>Seleção</th><th>Atraso</th><th>Cursor</th><th>Copiar</th><th>Abrir no Estúdio</th><th>Efeitos</th><th>Atalho</th><th></th></tr></thead>
        <tbody>${presets.map((p, i) => `<tr data-i="${i}">
          <td><input data-f="name" value="${esc(p.name)}" required maxlength="40"></td>
          <td><select data-f="mode">${Object.entries(MODES).map(([k, v]) => `<option value="${k}" ${p.mode === k ? 'selected' : ''}>${v}</option>`).join('')}</select></td>
          <td><input data-f="delaySec" type="number" min="0" max="60" value="${p.delaySec}" style="width:4.5em"> s</td>
          <td><input data-f="captureCursor" type="checkbox" ${p.captureCursor ? 'checked' : ''}></td>
          <td><input data-f="copyToClipboard" type="checkbox" ${p.copyToClipboard ? 'checked' : ''}></td>
          <td><input data-f="openInStudio" type="checkbox" ${p.openInStudio ? 'checked' : ''}></td>
          <td class="fx"><label title="Borda"><input data-fx="border" type="checkbox" ${hasFx(p, 'border') ? 'checked' : ''}> Borda</label>
              <label title="Sombra projetada"><input data-fx="shadow" type="checkbox" ${hasFx(p, 'shadow') ? 'checked' : ''}> Sombra</label></td>
          <td><input data-f="hotkey" class="hotkey" readonly placeholder="clique e prima…" value="${esc(hotkeyLabel(p.hotkey))}" data-raw="${esc(p.hotkey || '')}">
              <button type="button" data-clear="${i}" class="icon" title="Sem atalho">⌫</button></td>
          <td><button type="button" data-del="${i}" class="icon" title="Apagar preset">🗑</button></td></tr>`).join('')}</tbody></table>
        <div class="row"><button type="button" data-add>+ Novo preset</button><span class="grow"></span><button type="button" data-export>Exportar presets…</button><button type="button" data-import>Importar presets…</button></div>
        <p class="hint">Atalhos com ${isMac ? '⌘' : 'Ctrl'}/Alt/Shift + letra, número ou F-tecla. Estado atual: ${info.hotkeys.map(([n, ok]) => `${esc(hotkeyLabel(n))} ${ok ? '✓' : '<b class="err">ocupado</b>'}`).join(' · ') || '—'}</p>
      </section>
      <section data-pane="geral" hidden>
        <label>Pasta da biblioteca</label>
        <div class="row"><input data-s="libraryDir" value="${esc(settings.libraryDir)}" readonly><button type="button" data-pick>Escolher…</button></div>
        <label>Máximo de recentes na faixa inferior</label><input data-s="trayMaxItems" type="number" min="5" max="100" value="${settings.trayMaxItems}">
        <label class="check"><input data-s="showCaptureBar" type="checkbox" ${settings.showCaptureBar ? 'checked' : ''}> Mostrar a barra de captura</label>
        <label class="check"><input data-s="autoOcr" type="checkbox" ${settings.autoOcr ? 'checked' : ''} ${info.platform === 'windows' ? '' : 'disabled'}> Reconhecer o texto das capturas para a pesquisa <small>(no dispositivo; ${info.platform === 'windows' ? 'motor do Windows' : 'ainda não disponível neste sistema'})</small></label>
        <label>Programas para «Abrir com» <small>(um por linha: Nome = caminho do programa)</small></label>
        <textarea data-s="programs" rows="3" placeholder="${isMac ? 'Pré-visualização = Preview' : 'Paint = mspaint.exe'}">${esc((settings.programs || []).map((p) => `${p.name} = ${p.path}`).join('\n'))}</textarea>
        <h3>Metadados guardados com cada captura</h3>
        <label class="check"><input data-m="app" type="checkbox" ${settings.captureMetadata.app ? 'checked' : ''}> Nome da aplicação</label>
        <label class="check"><input data-m="windowTitle" type="checkbox" ${settings.captureMetadata.windowTitle ? 'checked' : ''}> Título da janela <small>(pode conter dados pessoais)</small></label>
        <p class="hint">Recorte ${esc(info.version)} · ${esc(info.platform)} · sem telemetria · configuração em ${esc(info.configDir)}</p>
      </section>
      <p class="err" data-err></p>
      <footer><button value="cancel">Cancelar</button><button type="button" class="primary" data-save>Guardar</button></footer>
    </form>`;
  }

  dialog.addEventListener('click', async (e) => {
    const b = e.target.closest('button'); if (!b) return;
    if (b.dataset.tab) {
      dialog.querySelectorAll('[data-tab]').forEach((x) => x.classList.toggle('on', x === b));
      dialog.querySelectorAll('[data-pane]').forEach((p) => { p.hidden = p.dataset.pane !== b.dataset.tab; });
    }
    if (b.dataset.add !== undefined) { collect(); presets.push({ id: 'p' + Date.now().toString(36), name: 'Novo preset', mode: 'region', delaySec: 0, captureCursor: true, copyToClipboard: false, openInStudio: true, hotkey: null, effects: [] }); render(); dialog.querySelector('[data-tab="presets"]').click(); }
    if (b.dataset.del !== undefined) { collect(); presets.splice(+b.dataset.del, 1); render(); }
    if (b.dataset.clear !== undefined) { const i = dialog.querySelector(`tr[data-i="${b.dataset.clear}"] .hotkey`); i.value = ''; i.dataset.raw = ''; }
    if (b.dataset.export !== undefined) {
      collect();
      const content = JSON.stringify({ format: 'recorte-presets', version: 1, presets }, null, 2);
      const p = await invoke('save_text_file', { name: 'presets-recorte', content, filter: 'Presets do Recorte', ext: 'json' }).catch((x) => { dialog.querySelector('[data-err]').textContent = String(x); });
      if (p) dialog.querySelector('[data-err]').textContent = 'Presets exportados para ' + p;
    }
    if (b.dataset.import !== undefined) {
      collect();
      const err = dialog.querySelector('[data-err]');
      try {
        const text = await invoke('open_text_file', { filter: 'Presets do Recorte', ext: 'json' });
        if (!text) return;
        const added = parsePresets(text, presets);
        presets.push(...added); render(); dialog.querySelector('[data-tab="presets"]').click();
        dialog.querySelector('[data-err]').textContent = `${added.length} preset(s) importado(s). Reveja os atalhos e carregue em Guardar.`;
      } catch (x) { err.textContent = 'Ficheiro inválido: ' + (x.message || x); }
    }
    if (b.dataset.pick !== undefined) { const p = await invoke('pick_folder'); if (p) dialog.querySelector('[data-s="libraryDir"]').value = p; }
    if (b.dataset.save !== undefined) {
      collect();
      const err = dialog.querySelector('[data-err]');
      try {
        const report = await invoke('presets_set', { presets });
        await invoke('settings_set', { settings });
        const busy = report.filter(([, ok]) => !ok).map(([n]) => n);
        if (busy.length) { err.textContent = 'Guardado, mas estes atalhos estão ocupados por outra app: ' + busy.join(', '); return; }
        dialog.close(); onSaved?.();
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
        else if (el.type === 'number') p[f] = Math.max(0, Math.min(60, Number(el.value) || 0));
        else p[f] = el.value.trim();
      });
    });
    const s = (k) => dialog.querySelector(`[data-s="${k}"]`);
    if (s('libraryDir')) {
      settings.libraryDir = s('libraryDir').value;
      settings.trayMaxItems = Math.max(5, Math.min(100, Number(s('trayMaxItems').value) || 25));
      settings.showCaptureBar = s('showCaptureBar').checked;
      settings.autoOcr = s('autoOcr').checked;
      settings.programs = s('programs').value.split('\n').map((l) => l.split('=')).filter((p) => p.length >= 2)
        .map(([n, ...r]) => ({ name: n.trim(), path: r.join('=').trim() })).filter((p) => p.name && p.path);
      settings.captureMetadata.app = dialog.querySelector('[data-m="app"]').checked;
      settings.captureMetadata.windowTitle = dialog.querySelector('[data-m="windowTitle"]').checked;
    }
  }

  return { open: load };
}

/** Lê um ficheiro de presets exportado; ids e atalhos repetidos não substituem os existentes. */
export function parsePresets(text, existing) {
  const j = JSON.parse(text);
  if (j.format !== 'recorte-presets' || !Array.isArray(j.presets)) throw new Error('não é um ficheiro de presets do Recorte');
  const ids = new Set(existing.map((p) => p.id)), keys = new Set(existing.map((p) => p.hotkey).filter(Boolean));
  return j.presets.slice(0, 50).map((p) => {
    if (typeof p.name !== 'string' || !(p.mode in MODES)) throw new Error('preset inválido');
    let id = String(p.id || 'p').replace(/[^\w-]/g, '').slice(0, 40) || 'p';
    while (ids.has(id)) id = id + '-' + Math.random().toString(36).slice(2, 5);
    ids.add(id);
    const hotkey = p.hotkey && !keys.has(p.hotkey) ? String(p.hotkey) : null;
    if (hotkey) keys.add(hotkey);
    return {
      id, name: p.name.slice(0, 40), mode: p.mode, delaySec: Math.max(0, Math.min(60, Number(p.delaySec) || 0)),
      captureCursor: !!p.captureCursor, copyToClipboard: !!p.copyToClipboard, openInStudio: p.openInStudio !== false,
      hotkey, effects: Array.isArray(p.effects) ? p.effects.filter((e) => e && typeof e.type === 'string').slice(0, 10) : [],
    };
  });
}
