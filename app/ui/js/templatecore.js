// Modelos (TPL-02/03): definição, disposição e JSON. Funções puras, sem DOM, testadas em
// `templatecore.test.mjs`. Os modelos de origem são próprios desta app.

export const TEMPLATE_VERSION = 1;
const KINDS = new Set(['title', 'text', 'image', 'step', 'pair']);
const MAX_BLOCKS = 120;
const MAX_TEXT = 4000;

/**
 * Modelos de origem. `name`/`category` são chaves de tradução (prefixo `tpl.`). Cada bloco:
 * - title: título do documento; text: parágrafo; image: uma zona de imagem;
 * - step: passo numerado (texto + imagem), repetível; pair: duas imagens lado a lado com legendas.
 */
export const BUILTIN = [
  { id: 'guide', category: 'tpl.cat.howto', accent: '#E5484D', blocks: [
    { kind: 'title' }, { kind: 'text' }, { kind: 'step' }, { kind: 'step' }, { kind: 'step' }] },
  { id: 'quickref', category: 'tpl.cat.howto', accent: '#0090FF', blocks: [
    { kind: 'title' }, { kind: 'image' }, { kind: 'text' }, { kind: 'text' }] },
  { id: 'beforeafter', category: 'tpl.cat.compare', accent: '#12A594', blocks: [
    { kind: 'title' }, { kind: 'pair' }, { kind: 'text' }] },
  { id: 'bug', category: 'tpl.cat.support', accent: '#F76B15', blocks: [
    { kind: 'title' }, { kind: 'text' }, { kind: 'step' }, { kind: 'step' }, { kind: 'image' }, { kind: 'text' }] },
  { id: 'feature', category: 'tpl.cat.present', accent: '#8E4EC6', blocks: [
    { kind: 'title' }, { kind: 'image' }, { kind: 'pair' }, { kind: 'text' }] },
  { id: 'gallery', category: 'tpl.cat.present', accent: '#3E63DD', blocks: [
    { kind: 'title' }, { kind: 'pair' }, { kind: 'pair' }] },
];

export const CATEGORIES = [...new Set(BUILTIN.map((t) => t.category))];

/** Chave fixa de cada bloco: as anotações do guia ficam presas à secção pela chave, não pela posição. */
export const blockKey = () => Math.random().toString(36).slice(2, 10);
const newBlock = (b) => ({ kind: b.kind, key: blockKey(), text: '', ...(b.kind === 'pair' ? { slots: [null, null], captions: ['', ''] } : b.kind === 'title' || b.kind === 'text' ? {} : { slot: null }) });

/** Documento novo a partir de um modelo: blocos vazios, prontos a preencher. */
export function instantiate(tpl, title = '') {
  const blocks = tpl.blocks.map(newBlock);
  const t = blocks.find((b) => b.kind === 'title');
  if (t) t.text = title;
  return { version: TEMPLATE_VERSION, template: tpl.id, accent: tpl.accent || '#E5484D', width: tpl.width || 1200, blocks };
}

/** Acrescenta um passo depois do último passo (ou no fim). */
export function addStep(doc) {
  let i = doc.blocks.map((b) => b.kind).lastIndexOf('step');
  i = i < 0 ? doc.blocks.length : i + 1;
  doc.blocks.splice(i, 0, newBlock({ kind: 'step' }));
  return i;
}

/** Guia a partir de um documento de passos (STP-02 → TPL-02): um passo por página. */
export function fromSteps(n, title = '', notes = []) {
  const doc = instantiate({ id: 'guide', accent: '#E5484D', blocks: [{ kind: 'title' }, { kind: 'text' }] }, title);
  for (let i = 0; i < n; i++) doc.blocks.push({ kind: 'step', key: blockKey(), text: notes[i] || '', slot: `page:${i}` });
  return doc;
}

/** Troca o passo `i` com o passo anterior (`dir` = -1) ou seguinte (+1). Devolve o novo índice, ou `i`. */
export function moveStep(doc, i, dir) {
  let j = i + dir;
  while (j >= 0 && j < doc.blocks.length && doc.blocks[j].kind !== 'step') j += dir;
  if (j < 0 || j >= doc.blocks.length) return i;
  [doc.blocks[i], doc.blocks[j]] = [doc.blocks[j], doc.blocks[i]];
  return j;
}

/** Secções do guia na imagem final (escala `k`): chave do bloco e faixa vertical [y0, y1). */
export function sectionsOf(layout, k = 1) {
  return layout.items.map((it) => ({ key: it.block.key, y0: Math.round(it.rect.y * k), y1: Math.round((it.rect.y + it.rect.h) * k) }));
}

/**
 * Anotações presas às secções (guia editável): para cada `y` (centro de uma anotação na imagem antiga)
 * devolve o deslocamento vertical na imagem nova, ou `null` se a secção dela desapareceu. A secção de
 * um `y` é a que o contém ou, nos intervalos e margens, a mais próxima.
 */
export function remapShifts(oldSecs, newSecs, ys) {
  const byKey = new Map(newSecs.map((s) => [s.key, s]));
  return ys.map((y) => {
    let best = null, dist = Infinity;
    for (const s of oldSecs) {
      const d = y < s.y0 ? s.y0 - y : y >= s.y1 ? y - s.y1 + 1 : 0;
      if (d < dist) { dist = d; best = s; }
    }
    const n = best && byKey.get(best.key);
    return n ? n.y0 - best.y0 : null;
  });
}

/**
 * Guia → vídeo: faixas da imagem do guia, uma por passo e uma por cada grupo seguido de outros blocos
 * (título e texto de abertura, notas finais). `step` é o número do passo (0 nos outros); `text` é o
 * texto do passo ou o primeiro texto do grupo. `pad` alarga cada faixa sem passar o meio do intervalo.
 */
export function guideBands(guide, pad = 24) {
  const byKey = new Map(guide.doc.blocks.map((b) => [b.key, b]));
  const nums = stepNumbers(guide.doc.blocks);
  const stepOf = new Map(guide.doc.blocks.map((b, i) => [b.key, nums[i]]));
  const out = [];
  for (const s of guide.sections) {
    const b = byKey.get(s.key); if (!b) continue;
    const last = out[out.length - 1];
    if (b.kind !== 'step' && last && !last.step) { last.y1 = s.y1; if (!last.text) last.text = b.text || ''; continue; }
    out.push({ y0: s.y0, y1: s.y1, step: stepOf.get(s.key) || 0, text: b.text || '' });
  }
  return out.map((r, i) => ({
    ...r,
    y0: Math.max(0, i ? Math.max(r.y0 - pad, Math.round((out[i - 1].y1 + r.y0) / 2)) : r.y0 - pad),
    y1: i < out.length - 1 ? Math.min(r.y1 + pad, Math.round((r.y1 + out[i + 1].y0) / 2)) : r.y1 + pad,
  }));
}

/** Número de cada passo (1, 2, 3…), pela ordem em que aparecem. */
export function stepNumbers(blocks) {
  let n = 0;
  return blocks.map((b) => (b.kind === 'step' ? ++n : 0));
}

/**
 * Disposição vertical dos blocos. `measure(text, size, maxWidth) → linhas` (injetado: canvas no
 * browser, aproximação nos testes); `imageSize(slot) → [w,h] | null`.
 * Devolve { width, height, items: [{ block, n, rect, text?: {x,y,w,lines,size}, images: [{slot,x,y,w,h,caption?}] }] }.
 */
export function layoutBlocks(doc, { measure, imageSize, margin = 48, gap = 28 } = {}) {
  const W = doc.width, inner = W - margin * 2;
  const nums = stepNumbers(doc.blocks);
  const fit = (slot, maxW, maxH) => {
    const s = imageSize(slot) || [16, 9];
    const k = Math.min(maxW / s[0], maxH / s[1]);
    return [Math.round(s[0] * k), Math.round(s[1] * k)];
  };
  const textBox = (text, size, x, y, w) => {
    const lines = text ? measure(text, size, w) : [];
    return { x, y, w, size, lines, h: Math.round(lines.length * size * 1.35) };
  };
  let y = margin;
  const items = [];
  for (const [i, b] of doc.blocks.entries()) {
    const item = { block: b, index: i, n: nums[i], images: [] };
    if (b.kind === 'title') {
      item.text = textBox(b.text, 40, margin, y, inner);
      const h = Math.max(item.text.h, 54);
      item.rect = { x: margin, y, w: inner, h: h + 14 }; // + filete de cor
    } else if (b.kind === 'text') {
      item.text = textBox(b.text, 20, margin, y, inner);
      item.rect = { x: margin, y, w: inner, h: Math.max(item.text.h, 27) };
    } else if (b.kind === 'image') {
      const [w, h] = fit(b.slot, inner, inner * 0.75);
      item.images.push({ slot: b.slot, x: margin + Math.round((inner - w) / 2), y, w, h });
      item.rect = { x: margin, y, w: inner, h };
    } else if (b.kind === 'step') {
      const badge = 44, tx = margin + badge + 16, tw = inner - badge - 16;
      item.text = textBox(b.text, 22, tx, y + 6, tw);
      const ty = y + Math.max(badge, item.text.h + 12) + 12;
      const [w, h] = fit(b.slot, tw, tw * 0.7);
      item.images.push({ slot: b.slot, x: tx, y: ty, w, h });
      item.badge = { x: margin + badge / 2, y: y + badge / 2, r: badge / 2 };
      item.rect = { x: margin, y, w: inner, h: ty - y + h };
    } else if (b.kind === 'pair') {
      const cw = Math.floor((inner - gap) / 2);
      const dims = b.slots.map((s) => fit(s, cw, cw * 0.8));
      const ih = Math.max(...dims.map((d) => d[1]));
      const caps = b.captions.map((c, k) => textBox(c, 18, margin + k * (cw + gap), y + ih + 10, cw));
      dims.forEach(([w, h], k) => item.images.push({ slot: b.slots[k], x: margin + k * (cw + gap) + Math.round((cw - w) / 2), y: y + Math.round((ih - h) / 2), w, h, caption: caps[k] }));
      item.rect = { x: margin, y, w: inner, h: ih + (caps.some((c) => c.h) ? 10 + Math.max(...caps.map((c) => c.h)) : 0) };
    }
    items.push(item);
    y += item.rect.h + gap;
  }
  return { width: W, height: Math.max(y - gap + margin, margin * 2), items };
}

/** Quebra de linhas por palavras, com uma função de largura (`width(text) → px`). */
export function wrapText(text, maxWidth, width) {
  const out = [];
  for (const para of String(text).split('\n')) {
    let line = '';
    for (const word of para.split(/\s+/).filter(Boolean)) {
      const next = line ? line + ' ' + word : word;
      if (line && width(next) > maxWidth) { out.push(line); line = word; } else line = next;
    }
    out.push(line);
  }
  return out;
}

/** Modelo personalizado (blocos sem conteúdo) a partir de um documento — para «Guardar como modelo». */
export function toTemplate(doc, name) {
  return { id: 'u-' + Date.now().toString(36), name: String(name).slice(0, 80), category: 'tpl.cat.mine', accent: doc.accent, width: doc.width, blocks: doc.blocks.map((b) => ({ kind: b.kind })) };
}

/** JSON partilhável de um modelo personalizado. */
export function exportTemplate(tpl) {
  return JSON.stringify({ recorteTemplate: TEMPLATE_VERSION, name: tpl.name, accent: tpl.accent, width: tpl.width, blocks: tpl.blocks.map((b) => ({ kind: b.kind })) }, null, 2);
}

/** Lê e valida um modelo importado; lança um erro legível se for inválido. */
export function importTemplate(text) {
  let j;
  try { j = JSON.parse(text); } catch { throw new Error('json'); }
  if (!j || j.recorteTemplate !== TEMPLATE_VERSION || !Array.isArray(j.blocks)) throw new Error('format');
  if (!j.blocks.length || j.blocks.length > MAX_BLOCKS || j.blocks.some((b) => !KINDS.has(b?.kind))) throw new Error('blocks');
  const accent = /^#[0-9a-f]{6}$/i.test(j.accent) ? j.accent : '#E5484D';
  const width = Number.isFinite(j.width) ? Math.min(2400, Math.max(600, Math.round(j.width))) : 1200;
  return { id: 'u-' + Date.now().toString(36), name: String(j.name || '').slice(0, 80) || 'Modelo', category: 'tpl.cat.mine', accent, width, blocks: j.blocks.map((b) => ({ kind: b.kind })) };
}

/** Filtra a galeria por categoria e texto (nome traduzido, sem acentos). */
export function filterTemplates(list, { category = '', query = '' } = {}, nameOf = (t) => t.name) {
  const norm = (s) => String(s).normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
  const q = norm(query.trim());
  return list.filter((t) => (!category || t.category === category) && (!q || norm(nameOf(t)).includes(q)));
}

/** Limita o texto dos blocos (proteção ao importar ou colar). */
export function clampText(s) { return String(s ?? '').slice(0, MAX_TEXT); }
