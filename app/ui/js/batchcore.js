// Partes puras do processamento em lote (OUT-11), sem DOM, testadas em `batch.test.mjs`.

/** Nome de saída a partir do modelo ({nome}, {n}, {data}). */
export function outName(tpl, item, n, date = new Date()) {
  const d = date.toISOString().slice(0, 10);
  return (tpl || '{nome}').replaceAll('{nome}', item.name).replaceAll('{name}', item.name).replaceAll('{n}', String(n).padStart(3, '0')).replaceAll('{data}', d).replaceAll('{date}', d);
}

/** Efeitos do lote no formato de `page.effects` (substituem os do mesmo tipo que a captura já tenha). */
export function batchEffects(o) {
  const fx = [];
  if (o.border) fx.push({ type: 'border', color: o.borderColor || '#1C2024FF', width: o.borderWidth || 4 });
  if (o.shadow) fx.push({ type: 'shadow', color: 'rgba(0,0,0,0.45)', blur: 16, dx: 0, dy: 6 });
  if (o.edge && o.edge !== 'none') fx.push({ type: 'edge', style: o.edge, size: 14, sides: ['top', 'right', 'bottom', 'left'] });
  if (o.watermark) fx.push({ type: 'watermark', text: o.watermark, position: 'corner', opacity: 0.3 });
  if (o.curl) fx.push({ type: 'curl', corner: 'br', size: 18 });
  if (o.perspective && o.perspective !== 'none') fx.push({ type: 'perspective', style: o.perspective, axis: 'y', amount: 25 });
  return fx;
}

/** Fator de escala para o redimensionamento escolhido. */
export function resizeFactor(o, w) {
  if (o.resize === 'width' && o.width > 0) return o.width / w;
  if (o.resize === 'percent' && o.percent > 0) return o.percent / 100;
  return 1;
}
