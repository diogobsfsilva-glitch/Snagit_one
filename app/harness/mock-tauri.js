// Banco de ensaio: simula a API do núcleo para ver e testar a interface num browser normal.
// Uso: servir a pasta `app` (ex.: `python -m http.server`) e abrir /harness/harness.html.
(() => {
  const listeners = {};
  const SAMPLE = 'assets/' + 'a'.repeat(64) + '.png';
  const putAssets = new Map(); let putCount = 0;
  const page = {
    id: 'p-demo', size: [1400, 860], pixelScale: 1, dpi: 96,
    background: { asset: SAMPLE, size: [1400, 860], at: [0, 0] }, crop: null,
    objects: [
      { id: 'o1', type: 'arrow', a: [700, 420], b: [560, 300], stroke: { color: '#E5484DFF', width: 8, dash: 'solid' }, heads: { start: 'none', end: 'arrow' }, shadow: true, opacity: 1 },
      { id: 'o2', type: 'step', x: 300, y: 130, r: 22, label: '1', seq: 'numeric', color: '#0090FFFF', textColor: '#FFFFFFFF', shadow: true },
      { id: 'o3', type: 'text', x: 720, y: 400, w: 0, text: 'Receita a subir', font: { family: 'system-ui', size: 30, bold: true, italic: false }, color: '#FFFFFFFF', background: '#1C2024E6', outline: false, align: 'left', opacity: 1 },
      { id: 'o4', type: 'blur', x: 420, y: 615, w: 380, h: 190, mode: 'pixelate', strength: 12, color: '#1C2024FF' },
      { id: 'o5', type: 'highlight', x: 270, y: 95, w: 240, h: 110, color: '#FFE629FF', opacity: 0.5 },
    ],
    effects: [{ type: 'border', color: '#1C2024FF', width: 4 }], counters: { 'step.numeric': 2, 'step.lower': 1, 'step.upper': 1 },
  };
  let presets = [
    { id: 'regiao', name: 'Região', mode: 'region', delaySec: 0, captureCursor: true, copyToClipboard: false, openInStudio: true, hotkey: 'CommandOrControl+Shift+2', effects: [] },
    { id: 'janela', name: 'Janela', mode: 'window', delaySec: 0, captureCursor: true, copyToClipboard: false, openInStudio: true, hotkey: 'CommandOrControl+Shift+1', effects: [] },
  ];
  // `?presets=default`: as predefinições de origem da app (para ensaiar a barra de captura).
  if (new URLSearchParams(location.search).get('presets') === 'default') {
    const p = (id, name, mode, hotkey, copy) => ({ id, name, mode, delaySec: 0, captureCursor: true, copyToClipboard: copy, openInStudio: !copy, hotkey, effects: [] });
    presets = [p('regiao', 'Região', 'region', 'CommandOrControl+Shift+2', false), p('janela', 'Janela', 'window', 'CommandOrControl+Shift+1', false),
      p('ecra', 'Ecrã inteiro', 'fullscreen', 'CommandOrControl+Shift+9', false), p('rapida', 'Região → área de transferência', 'region', 'CommandOrControl+Shift+8', true),
      p('tudo', 'Tudo-em-um', 'allinone', 'PrintScreen', false)];
  }
  let settings = { libraryDir: 'C:\\Users\\exemplo\\Documents\\Recorte', captureMetadata: { app: true, windowTitle: false, url: false }, trayMaxItems: 25, showCaptureBar: true, autoOcr: true, programs: [{ name: 'Editor de imagem', path: 'C:\\Programas\\editor.exe' }], lang: 'auto' };
  // Idioma (NF-06): `?lang=en-US` ou `#lang=en-US` (também pt-PT/auto) define settings.lang antes de os módulos carregarem.
  const forcedLang = new URLSearchParams(location.search).get('lang') || (location.hash.match(/lang=([\w-]+)/) || [])[1];
  if (forcedLang) settings.lang = forcedLang;
  const now = Date.now();
  const items = [0, 1, 2, 30, 31, 90].map((h, i) => ({
    id: 'id' + i, path: 'C:\\exemplo\\' + i + '.rcx', name: 'captura-' + i, kind: 'image',
    createdAt: new Date(now - h * 3600e3).toISOString(), modifiedAt: 0, width: 1400, height: 860,
    app: ['Navegador', 'Folha de cálculo', 'Navegador', 'Editor de texto', 'Navegador', 'Correio'][i], tags: i % 2 ? ['fatura'] : [],
    durationMs: 0,
  }));
  // Dois vídeos (VID-08): reproduzem o MP4 de amostra do banco de ensaio.
  items.splice(1, 0, ...[0, 1].map((i) => ({ id: 'vid' + i, path: 'C:\exemplo\v' + i + '.mp4', name: 'gravação-' + i, kind: 'video',
    createdAt: new Date(now - (i + 0.5) * 3600e3).toISOString(), modifiedAt: 0, width: 640, height: 360, app: 'Navegador', tags: [], durationMs: 4000 })));
  // Documento de várias páginas (STP-02): `#paginas` abre um guia de três passos.
  const stepPage = (n) => ({ ...JSON.parse(JSON.stringify(page)), id: 'p-' + n, effects: [],
    objects: [{ id: 's' + n, type: 'step', x: 200 + n * 250, y: 200 + n * 120, r: 18, label: String(n), seq: 'numeric', color: '#E5484DFF', textColor: '#FFFFFFFF', shadow: true }] });
  let pages = location.hash.includes('paginas') ? [stepPage(1), stepPage(2), stepPage(3)] : [page];
  const doc = { path: 'C:\\exemplo\\demo.rcx', id: 'doc0', name: 'demo', page: pages[0], pages, meta: { kind: 'image', createdAt: new Date().toISOString(), source: { app: 'Navegador' }, tags: ['demo'] } };
  const log = (...a) => console.log('[mock]', ...a);
  // Câmara falsa (CAP-14): uma tela animada em vez da webcam; o ensaio nunca liga a câmara real.
  if (navigator.mediaDevices) {
    navigator.mediaDevices.getUserMedia = async () => {
      const c = document.createElement('canvas'); c.width = 640; c.height = 360;
      const x = c.getContext('2d'); let k = 0;
      setInterval(() => { x.fillStyle = '#107a6e'; x.fillRect(0, 0, 640, 360); x.fillStyle = '#ffc43d'; x.fillRect(40 + (k++ % 40) * 10, 120, 120, 120); x.fillStyle = '#fff'; x.font = '28px sans-serif'; x.fillText('câmara de ensaio', 20, 40); }, 50);
      window.__fakeCam = (window.__fakeCam || 0) + 1;
      return c.captureStream(20);
    };
    navigator.mediaDevices.enumerateDevices = async () => [{ kind: 'videoinput', deviceId: 'fake', label: 'Câmara de ensaio' }];
  }
  const commands = {
    settings_get: () => settings, settings_set: (a) => { settings = a.settings; },
    // Regras da organização (P7): `#politica` no endereço simula um policy.json com tudo fixado.
    policy_get: () => (location.hash.includes('politica') ? { disableVideo: true, disableSharing: true, autoOcr: false, libraryDir: 'C:\\Capturas' } : {}),
    presets_get: () => presets.filter((p) => !(location.hash.includes('politica') && p.mode === 'video')), presets_set: (a) => { presets = a.presets; return presets.filter((p) => p.hotkey).map((p) => [`${p.name}: ${p.hotkey}`, true]); },
    app_info: () => ({ version: '0.2.0', platform: 'windows', selftest: false, screenPermission: !location.hash.includes('sem-permissao'), hotkeys: [['Região: CommandOrControl+Shift+2', true]], configDir: 'C:\\exemplo\\config' }),
    doc_current: () => (location.hash.includes('biblioteca') ? null : doc), doc_open: () => doc,
    doc_put_asset: (b) => {
      // Recursos novos (imagens levantadas, máscaras) ficam em memória, com nome próprio, como no núcleo.
      window.__putBytes = b;
      const id = (++putCount).toString(16).padStart(64, '0');
      putAssets.set(id + '.png', URL.createObjectURL(new Blob([b], { type: 'image/png' })));
      return 'assets/' + id + '.png';
    }, doc_set_thumbnail: () => null, doc_save: (a) => { window.__savedPage = a.page; window.__savedIndex = a.index; if (a.index != null && pages[a.index]) pages[a.index] = a.page; log('doc_save', a.page.objects.length, 'objetos'); },
    library_query: (a) => {
      window.__lastQuery = a.query;
      const list = items.filter((i) => !a.query.app || i.app === a.query.app).filter((i) => !a.query.tag || i.tags.includes(a.query.tag))
        .filter((i) => (!a.query.since || i.createdAt >= a.query.since) && (!a.query.before || i.createdAt < a.query.before));
      if (a.query.sort === 'name') list.sort((x, y) => x.name.localeCompare(y.name)); else if (a.query.sort === 'oldest') list.reverse();
      return list.slice(0, a.query.limit || 999);
    },
    library_rename: (a) => { const it = items.find((i) => i.id === a.id); if (it) it.name = a.name; window.__renamed = a; if (a.id === doc.id) { doc.name = a.name; doc.path = 'C:\\exemplo\\' + a.name + '.rcx'; } return a.id; },
    // Claude (API): `#ia` simula a opção ligada com chave; nunca há pedidos reais no banco de ensaio.
    ai_status: () => ({ enabled: location.hash.includes('ia'), hasKey: location.hash.includes('ia'), managed: location.hash.includes('politica'), model: 'claude-opus-5-5' }),
    ai_set_key: (a) => { window.__aiKey = a.key ? 'definida' : 'apagada'; },
    ai_test: () => 'claude-opus-5-5',
    ai_translate: (a) => { window.__aiTranslate = a; return [
      { rect: [300, 100, 160, 30], text: 'Revenue this quarter' },
      { rect: [40, 60, 120, 22], text: 'Home' },
    ]; },
    ai_annotate: (a) => { window.__aiAnnotate = a; return [
      { kind: 'highlight', rect: [270, 95, 240, 40], text: '' },
      { kind: 'arrow', rect: [1200, 60, 120, 40], text: '' },
      { kind: 'callout', rect: [420, 615, 380, 60], text: 'Valores do trimestre' },
      { kind: 'step', rect: [300, 300, 200, 30], text: '' },
      { kind: 'step', rect: [300, 500, 200, 30], text: '' },
    ]; },
    ai_step_texts: (b, o) => { const notes = JSON.parse(decodeURIComponent(o.headers['x-notes'])); window.__aiSteps = { bytes: b.length, notes }; return notes.map((_, i) => (i === 1 ? '' : `Passo ensaiado ${i + 1}`)); },
    ai_describe: (b, o) => { window.__aiDescribe = { bytes: b.length, app: decodeURIComponent(o.headers['x-app']) }; return { title: 'Relatório <b>de</b> vendas', tags: ['vendas', 'demo'] }; },
    library_duplicate: (a) => { const it = items.find((i) => i.id === a.id); const c = { ...it, id: it.id + '-c', name: it.name + ' (cópia)' }; items.splice(items.indexOf(it) + 1, 0, c); return c.id; },
    library_facets: () => ({ apps: [['Navegador', 3], ['Folha de cálculo', 1], ['Editor de texto', 1], ['Correio', 1]], tags: [['fatura', 3]], sites: [['exemplo.pt', 2], ['outro.test', 1]], total: items.length }),
    library_scan: () => 0, library_trash: () => null, export_image: (b, o) => { window.__lastExport = { bytes: b, headers: o?.headers }; return 'C:\\exemplo\\export.' + (o?.headers?.['x-format'] || 'png'); }, clipboard_copy: () => null,
    share_email: (b, o) => { window.__email = { size: b.length, headers: o?.headers }; return 'opened'; },
    share_system: (b, o) => { window.__systemShare = { size: b.length, headers: o?.headers }; return null; },
    start_capture: (a) => log('captura', a), pick_folder: () => window.__pickFolder ?? null, log_js: (a) => console.warn('[js]', a.message),
    overlay_ready: () => log('overlay pronta'), finish_selection: (a) => { window.__lastSelection = a; log('seleção', JSON.stringify(a)); }, finish_areas: (a) => { window.__lastAreas = a.rects; log('áreas', JSON.stringify(a.rects)); }, cancel_selection: () => log('cancelada'),
    ocr_current: () => new Promise((ok) => setTimeout(() => ok('Painel de vendas\nReceita a subir\nT1  T2  T3  T4'), 300)),
    clipboard_text: (a) => { window.__lastClipboardText = a.text; log('texto copiado', a.text.length); },
    doc_pages: (a) => { pages = a.order.map((id) => pages.find((p) => p.id === id)).filter(Boolean); window.__pageOrder = pages.map((p) => p.id); return JSON.parse(JSON.stringify(pages)); },
    export_pages: (b, o) => { window.__lastPages = { bytes: b, headers: o?.headers }; return 'C:\\exemplo\\guia.pdf'; },
    export_document: (b, o) => { window.__lastDocument = { bytes: b, headers: o?.headers }; return 'C:\\exemplo\\guia.' + (o?.headers?.['x-kind'] || 'docx'); },
    steps_count: () => 0, steps_stop: () => null,
    show_studio: () => { window.__studioShown = (window.__studioShown || 0) + 1; },
    hud_fit: (a) => { window.__hudFit = a.width; document.documentElement.style.setProperty('--w', Math.min(a.width, 1600) + 'px'); },
    // v2 M7: destinos, histórico, importação, impressora e miniaturas.
    dest_save: (a) => { const d = { ...a.dest, id: a.dest.id || 'd' + Date.now() }; settings.destinations = [...(settings.destinations || []).filter((x) => x.id !== d.id), d]; window.__destPass = a.password; return d; },
    dest_delete: (a) => { settings.destinations = (settings.destinations || []).filter((x) => x.id !== a.id); },
    dest_test: () => null,
    share_upload: (b, o) => { window.__upload = { bytes: b.length, headers: o?.headers }; (window.__hist ||= []).unshift({ when: new Date().toISOString(), what: 'demo.png', kind: 'sftp', target: 'sftp://ana@exemplo.pt/capturas', link: 'https://exemplo.pt/c/demo.png' }); return 'https://exemplo.pt/c/demo.png'; },
    share_history: () => window.__hist || [{ when: new Date(Date.now() - 3600e3).toISOString(), what: 'captura-1', kind: 'png', target: 'C:\exemplo\captura-1.png', link: null }],
    share_history_clear: () => { window.__hist = []; },
    import_snagx: () => ({ path: 'C:\exemplo\importado.rcx', pages: 1, skipped: 2 }),
    printer_status: () => !!window.__printer, printer_setup: (a) => { window.__printer = a.install; return a.install; },
    thumbs_status: () => ({ available: true, enabled: !!window.__thumbs }), thumbs_setup: (a) => { window.__thumbs = a.enable; return a.enable; },
    slides_narration: (a) => { window.__narr = (window.__narr || []).concat(a.action); return a.action === 'stop' ? 3.2 : 0; },
    slides_make: (b, o) => { window.__slides = { bytes: b.length, headers: o?.headers }; return 'vid0'; },
    save_text_file: (a) => { window.__lastSaved = a; return 'C:\\exemplo\\' + a.name + '.' + a.ext; },
    open_text_file: () => window.__nextOpenText ?? null,
    combine_load: (a) => a.ids.map((id, i) => {
      const p = structuredClone(page);
      p.objects = p.objects.slice(i % 3, (i % 3) + 2);
      if (i % 2) { p.size = [700, 860]; p.background = { ...p.background, at: [350, 0] }; }
      return { id, name: 'captura-' + id.slice(2), page: p };
    }),
    combine_release: () => log('combinar: libertado'),
    // Como no núcleo: o documento novo passa a ser o aberto e o Estúdio recebe `studio:open`.
    doc_create_from_png: async (b, o) => {
      window.__combined = { bytes: b.length, headers: o?.headers }; log('combinação criada', b.length, 'bytes');
      const bmp = await createImageBitmap(new Blob([b], { type: 'image/png' }));
      const id = (++putCount).toString(16).padStart(64, '0');
      putAssets.set(id + '.png', URL.createObjectURL(new Blob([b], { type: 'image/png' })));
      const k = Number(o?.headers?.['x-scale']) || 1;
      const p = { id: 'p-novo' + putCount, size: [bmp.width, bmp.height], pixelScale: k, dpi: 96 * k, background: { asset: 'assets/' + id + '.png', size: [bmp.width, bmp.height], at: [0, 0] },
        crop: null, objects: [], effects: [], counters: { 'step.numeric': 1, 'step.lower': 1, 'step.upper': 1 } };
      pages = [p]; Object.assign(doc, { path: 'C:\\exemplo\\combinada.rcx', name: 'combinada', page: p, pages });
      setTimeout(() => window.__mockEmit('studio:open', { path: doc.path, seq: putCount, fromCapture: false, selftest: false }), 0);
      return doc.path;
    },
    // Remover fundo (Vision): o simulador devolve a própria imagem de fundo, com a metade de cima transparente.
    subject_cutout_current: async () => {
      const bmp = await createImageBitmap(await (await fetch('/harness/assets/sample.png')).blob());
      const c = document.createElement('canvas'); c.width = bmp.width; c.height = bmp.height; const x = c.getContext('2d');
      x.drawImage(bmp, 0, 0); x.clearRect(0, 0, c.width, c.height / 2);
      const b = new Uint8Array(await (await new Promise((ok) => c.toBlob(ok, 'image/png'))).arrayBuffer());
      const id = (++putCount).toString(16).padStart(64, '0'); putAssets.set(id + '.png', URL.createObjectURL(new Blob([b], { type: 'image/png' })));
      window.__cutout = true; return 'assets/' + id + '.png';
    },
    studio_shown: () => ({ image: [0, 0], overlayVisibleMs: 0, studioVisibleMs: 0, cursorCaptured: false }),
    rec_info: () => ({ width: 1280, height: 720, mic: true, system: false, hotkey: 'CommandOrControl+Shift+6', platformOk: true, highlight: false, clicks: true, denoise: false, multitrack: false }),
    rec_cam: (a) => { window.__cam = (window.__cam || []).concat(a.action); window.__camFull = a.action === 'full' ? !window.__camFull : (a.action === 'show' ? false : window.__camFull); return !!window.__camFull; },
    rec_draw: (a) => { window.__draw = (window.__draw || []).concat(a.on); },
    rec_snapshot: () => { window.__snaps = (window.__snaps || 0) + 1; return 'C:\exemplo\fotograma.rcx'; },
    rec_start: (a) => { window.__recStart = a; window.__recT0 = Date.now(); },
    rec_pause: (a) => { window.__recPaused = a.paused; },
    rec_status: () => window.__recT0 && ({ elapsedMs: Date.now() - window.__recT0, paused: !!window.__recPaused, frames: 42, micLevel: 0.12, systemLevel: null, micSilent: false, warnings: window.__recWarn || [] }),
    rec_stop: (a) => { window.__recStop = a; },
    ocr_layout_current: () => new Promise((ok) => setTimeout(() => ok([
      { text: 'Receita a subir', rect: [720, 400, 220, 34], words: [] },
      { text: 'Cliente 01 fatura@exemplo.pt', rect: [175, 655, 230, 16], words: [] },
    ]), 200)),
    redact_items: (a) => { window.__lastRedactItems = a; return { docs: a.ids.length, found: a.ids.length * 3, skipped: 0 }; },
    redact_scan_current: () => new Promise((ok) => setTimeout(() => ok({ ms: 210, facesError: null, detections: [
      { category: 'email', text: 'fatura@exemplo.pt', rect: [255, 655, 150, 16] }, { category: 'email', text: 'fatura@exemplo.pt', rect: [255, 690, 150, 16] },
      { category: 'phone', text: '+351 900 000 001', rect: [420, 655, 130, 16] }, { category: 'face', text: '', rect: [300, 140, 80, 80] },
    ] }), 200)),
    ocr_table_current: () => ({ rows: [['Nome', 'Total'], ['Ana', '10,00'], ['Rui', '5,00']], csv: 'Nome,Total\r\nAna,"10,00"\r\nRui,"5,00"', tsv: 'Nome\tTotal\r\nAna\t10,00\r\nRui\t5,00' }),
    items_load: (a) => a.ids.map((id) => ({ id, name: 'captura-' + id.slice(2), page: structuredClone(page) })),
    batch_write: (b, o) => { (window.__batch ??= []).push({ size: b.length, headers: o?.headers }); return 'C:\\exemplo\\lote\\' + decodeURIComponent(o.headers['x-name']) + '.' + o.headers['x-format']; },
    library_archive: () => 'C:\\exemplo\\recorte-2026-11-27.zip|8',
    library_restore: () => [3, 5],
    video_keep: (a) => { window.__videoKeep = a; return 'vid1'; },
    video_join: (a) => { window.__videoJoin = a; return 'vid0'; },
    video_frame: (a) => { window.__videoFrame = a; return 'C:\exemplo\fotograma.rcx'; },
    video_gif: (a) => { window.__videoGif = a.req; return 'C:\exemplo\gravação.gif'; },
    video_export: () => 'C:\exemplo\gravação.mp4',
    // VID-11: «vid0» é uma gravação multipista (com câmara e microfone); «vid1» não tem pistas.
    mt_info: (a) => (a.id !== 'vid0' ? null : { version: 1, width: 640, height: 360, durationMs: 4000, mic: true, system: false,
      camera: { file: 'camara.mp4', startMs: 500 },
      edit: { cursorVisible: true, cursorScale: 1, smooth: 0, dx: 0, dy: 0, hideIdle: false, highlight: false, clicks: true,
        micVolume: 1, systemVolume: 1, cameraVisible: true, camera: [0.74, 0.7, 0.24], cameraShape: 'rect', cameraBorderColor: '#FFFFFF', cameraBorderWidth: 3 } }),
    mt_preview: async (a) => {
      window.__mtPreview = (window.__mtPreview || []).concat([a]);
      const c = new OffscreenCanvas(640, 360), g = c.getContext('2d');
      g.fillStyle = '#556'; g.fillRect(0, 0, 640, 360);
      const e = a.edit;
      if (e.cameraVisible) { g.fillStyle = '#2a5bd7'; const w = e.camera[2] * 640; g.fillRect(e.camera[0] * 640, e.camera[1] * 360, w, e.cameraShape === 'circle' ? w : w * 0.75); if (e.cameraBorderWidth) { g.strokeStyle = e.cameraBorderColor; g.lineWidth = e.cameraBorderWidth; g.strokeRect(e.camera[0] * 640, e.camera[1] * 360, w, e.cameraShape === 'circle' ? w : w * 0.75); } }
      if (e.cursorVisible) { g.fillStyle = '#e33'; g.fillRect(200 + e.dx, 150 + e.dy, 12 * e.cursorScale, 12 * e.cursorScale); }
      return new Uint8Array(await (await c.convertToBlob({ type: 'image/png' })).arrayBuffer()).buffer;
    },
    mt_render: (a) => { window.__mtRender = a; return 'vid1'; },
    rec_cam_should_record: () => false,
    rec_cam_begin: (a) => { window.__camBegin = a; return true; },
    rec_cam_chunk: () => null,
    rec_cam_end: () => null,
    share_open_with: (_b, o) => log('abrir com', o), reveal_in_folder: (a) => log('mostrar na pasta', a), print_image: () => log('imprimir'),
    import_clipboard: () => { throw 'A área de transferência não tem nenhuma imagem.'; }, new_blank_image: (a) => { window.__newImage = a; log('imagem nova', JSON.stringify(a)); return 'nova.rcx'; }, open_privacy_settings: () => log('abrir definições'), restart_app: () => log('reiniciar'),
    set_ui_lang: (a) => { window.__lang = a.lang; },
  };
  window.__TAURI__ = {
    core: {
      invoke: async (cmd, args, opts) => { if (!(cmd in commands)) throw new Error('mock: comando desconhecido ' + cmd); window.__calls = [...(window.__calls || []), cmd]; return commands[cmd](args || {}, opts); },
      convertFileSrc: (path) => (path.startsWith('asset/') && putAssets.has(path.slice(6)) ? putAssets.get(path.slice(6)) : path.startsWith('thumb') ? '/harness/assets/thumb.png' : path.startsWith('video') ? '/harness/assets/sample.mp4' : '/harness/assets/sample.png'),
    },
    event: {
      listen: async (name, cb) => { (listeners[name] ??= []).push(cb); return () => {}; },
      emitTo: async (target, name, payload) => { window.__emitted = (window.__emitted || []).concat([[target, name, payload]]); },
    },
    window: { getCurrentWindow: () => ({ hide() {} }) },
  };
  window.__mockEmit = (name, payload) => (listeners[name] || []).forEach((cb) => cb({ payload }));
})();
