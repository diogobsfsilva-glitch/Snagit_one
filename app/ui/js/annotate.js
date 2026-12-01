// Anotar por frase e traduzir a captura (Claude): as anotações devolvidas pelo núcleo — tipo, alvo em píxeis do fundo e texto —
// passam a objetos normais do editor. Função pura (testada em `annotate.test.mjs`): `make(tool)` dá as
// predefinições do estilo atual (`defaultsFor`), `uid()` os ids.

/** Lado com mais espaço livre à volta do alvo `t` numa imagem `W`×`H`. */
export function freeSide(t, W, H) {
  const space = { left: t.x, right: W - (t.x + t.w), top: t.y, bottom: H - (t.y + t.h) };
  return Object.entries(space).sort((a, b) => b[1] - a[1])[0][0];
}

/** Ponto do contorno do alvo virado para `side`, afastado `gap` px. */
function edgePoint(t, side, gap) {
  if (side === 'left') return [t.x - gap, t.y + t.h / 2];
  if (side === 'right') return [t.x + t.w + gap, t.y + t.h / 2];
  if (side === 'top') return [t.x + t.w / 2, t.y - gap];
  return [t.x + t.w / 2, t.y + t.h + gap];
}
const clamp = (v, a, b) => Math.max(a, Math.min(b, v));

/**
 * `anns`: [{ kind, rect: [x,y,w,h] em píxeis do fundo, text }]; `at`: deslocamento do fundo na página;
 * `size`: [W, H] da página. Devolve os objetos, pela ordem (os passos numeram-se depois com `renumberSteps`).
 */
export function toObjects(anns, { size: [W, H], at = [0, 0], make, uid }) {
  const out = [];
  const reach = clamp(Math.min(W, H) * 0.12, 60, 200);
  for (const a of anns) {
    const t = { x: a.rect[0] + at[0], y: a.rect[1] + at[1], w: a.rect[2], h: a.rect[3] };
    const side = freeSide(t, W, H);
    const base = (tool) => ({ ...make(tool), id: uid() });
    if (a.kind === 'highlight') out.push({ ...base('highlight'), x: t.x - 4, y: t.y - 4, w: t.w + 8, h: t.h + 8 });
    else if (a.kind === 'box') out.push({ ...base('rect'), x: t.x - 6, y: t.y - 6, w: t.w + 12, h: t.h + 12 });
    else if (a.kind === 'blur') out.push({ ...base('blur'), x: t.x - 2, y: t.y - 2, w: t.w + 4, h: t.h + 4 });
    else if (a.kind === 'step') {
      const o = base('step'), r = o.r;
      const x = t.x - r - 6 >= r ? t.x - r - 6 : Math.min(W - r, t.x + t.w + r + 6);
      out.push({ ...o, x, y: clamp(t.y + t.h / 2, r, H - r), label: '' });
    } else if (a.kind === 'arrow') {
      const tip = edgePoint(t, side, 6);
      const dir = { left: [-1, 0], right: [1, 0], top: [0, -1], bottom: [0, 1] }[side];
      const tail = [clamp(tip[0] + dir[0] * reach + dir[1] * reach * 0.4, 0, W), clamp(tip[1] + dir[1] * reach + dir[0] * reach * 0.4, 0, H)];
      out.push({ ...base('arrow'), a: tail, b: tip });
    } else if (a.kind === 'callout' && a.text) {
      const o = base('callout'), fs = o.font.size;
      const w = clamp(a.text.length * fs * 0.55, fs * 6, Math.min(420, W * 0.45));
      const lines = Math.max(1, Math.ceil((a.text.length * fs * 0.55) / w));
      const h = lines * fs * 1.35 + fs * 1.2;
      const gap = reach * 0.6;
      let x, y;
      if (side === 'left') { x = t.x - gap - w; y = t.y + t.h / 2 - h / 2; }
      else if (side === 'right') { x = t.x + t.w + gap; y = t.y + t.h / 2 - h / 2; }
      else if (side === 'top') { x = t.x + t.w / 2 - w / 2; y = t.y - gap - h; }
      else { x = t.x + t.w / 2 - w / 2; y = t.y + t.h + gap; }
      x = clamp(x, 4, Math.max(4, W - w - 4)); y = clamp(y, 4, Math.max(4, H - h - 4));
      out.push({ ...o, x, y, w, h, text: a.text, tail: edgePoint(t, side, 4) });
    }
  }
  return out;
}

/**
 * Traduzir a captura: tamanho da letra da tradução numa linha de altura `h` e largura `w`. Começa na altura
 * da linha e reduz até caber (com 5 % de folga), sem descer abaixo de 60 % (aí a linha passa um pouco).
 * `measure(text, size)` → largura em píxeis.
 */
export function fitSize(text, w, h, measure) {
  let size = Math.max(8, Math.round(h * 1.05));
  const min = Math.max(8, Math.round(size * 0.6));
  while (size > min && measure(text, size) > w * 1.05) size--;
  return size;
}
