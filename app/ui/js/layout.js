// Disposição das capturas combinadas (TPL-01). Puro: sem DOM, testado em `layout.test.mjs`.
//
// sizes: [[w,h]…] em píxeis lógicos
// o: { mode: 'row'|'column'|'grid', cols, gap, margin, align: 'start'|'center'|'end', equal: bool }
//   row     lado a lado; `align` é o alinhamento vertical; `equal` põe todas com a mesma altura
//   column  em coluna; `align` é o alinhamento horizontal; `equal` põe todas com a mesma largura
//   grid    grelha com `cols` colunas e células do tamanho da maior; `align` vale nos dois eixos;
//           `equal` põe todas com a mesma largura antes de calcular as células
// Devolve { width, height, rects:[{x,y,w,h}] } com números inteiros.

export const MAX_SIDE = 16000;

export function combineLayout(sizes, o) {
  const gap = Math.max(0, o.gap || 0), m = Math.max(0, o.margin || 0);
  const pos = (free) => (o.align === 'start' ? 0 : o.align === 'end' ? free : free / 2);
  let scaled = sizes.map(([w, h]) => [w, h]);
  if (o.equal && sizes.length) {
    if (o.mode === 'row') {
      const H = Math.min(...sizes.map((s) => s[1]));
      scaled = sizes.map(([w, h]) => [(w * H) / h, H]);
    } else {
      const W = Math.min(...sizes.map((s) => s[0]));
      scaled = sizes.map(([w, h]) => [W, (h * W) / w]);
    }
  }
  const rects = [];
  let width, height;
  if (o.mode === 'row') {
    const H = Math.max(...scaled.map((s) => s[1]));
    let x = m;
    for (const [w, h] of scaled) { rects.push({ x, y: m + pos(H - h), w, h }); x += w + gap; }
    width = x - gap + m; height = H + 2 * m;
  } else if (o.mode === 'column') {
    const W = Math.max(...scaled.map((s) => s[0]));
    let y = m;
    for (const [w, h] of scaled) { rects.push({ x: m + pos(W - w), y, w, h }); y += h + gap; }
    width = W + 2 * m; height = y - gap + m;
  } else {
    const cols = Math.max(1, Math.min(o.cols || Math.ceil(Math.sqrt(scaled.length)), scaled.length));
    const rows = Math.ceil(scaled.length / cols);
    const CW = Math.max(...scaled.map((s) => s[0])), CH = Math.max(...scaled.map((s) => s[1]));
    scaled.forEach(([w, h], i) => {
      const c = i % cols, r = Math.floor(i / cols);
      rects.push({ x: m + c * (CW + gap) + pos(CW - w), y: m + r * (CH + gap) + pos(CH - h), w, h });
    });
    width = cols * CW + (cols - 1) * gap + 2 * m; height = rows * CH + (rows - 1) * gap + 2 * m;
  }
  const r = (v) => Math.round(v);
  return { width: r(width), height: r(height), rects: rects.map((q) => ({ x: r(q.x), y: r(q.y), w: r(q.w), h: r(q.h) })) };
}

/** Fator para que o resultado caiba em MAX_SIDE (1 quando já cabe). */
export const fitFactor = (w, h) => Math.min(1, MAX_SIDE / Math.max(w, h, 1));
