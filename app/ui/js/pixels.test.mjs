// Testes do processamento de píxeis (correr com `node app/ui/js/pixels.test.mjs`).
import assert from 'node:assert/strict';
import { processPixels, isNeutral } from './pixels.js';

const img = (w, h, f) => { const d = new Uint8ClampedArray(w * h * 4); for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) d.set(f(x, y), (y * w + x) * 4); return d; };
const px = (d, w, x, y) => [...d.slice((y * w + x) * 4, (y * w + x) * 4 + 4)];
let n = 0; const ok = (c, m) => { assert.ok(c, m); n++; };

ok(isNeutral(undefined) && isNeutral({ brightness: 100, replace: [] }), 'neutro');
ok(!isNeutral({ sepia: 10 }) && !isNeutral({ replace: [{ from: '#000000', to: '#FFFFFFFF', tol: 5 }] }), 'não neutro');

// Neutro não altera nada.
let d = img(4, 4, (x, y) => [x * 40, y * 40, 100, 255]); const orig = new Uint8ClampedArray(d);
processPixels(d, 4, 4, {}); assert.deepEqual(d, orig); n++;

// FX-05: substituir vermelho por azul; o verde (longe) não muda; transparência no destino.
d = img(3, 1, (x) => [[220, 30, 30, 255], [30, 200, 30, 255], [225, 35, 28, 255]][x]);
processPixels(d, 3, 1, { replace: [{ from: '#DC1E1E', to: '#1E1EDC80', tol: 10 }] });
ok(px(d, 3, 0, 0)[2] > 200 && px(d, 3, 0, 0)[0] < 60, 'vermelho → azul: ' + px(d, 3, 0, 0));
ok(px(d, 3, 0, 0)[3] === 128, 'alfa do destino: ' + px(d, 3, 0, 0)[3]);
assert.deepEqual(px(d, 3, 1, 0), [30, 200, 30, 255]); n++;
ok(px(d, 3, 2, 0)[2] > 180, 'tom parecido também é substituído');

// FX-06: sépia a 100 % deixa R ≥ G ≥ B num cinzento.
d = img(1, 1, () => [128, 128, 128, 255]); processPixels(d, 1, 1, { sepia: 100 });
const [r, g, b] = px(d, 1, 0, 0); ok(r >= g && g >= b && r - b > 30, 'sépia: ' + [r, g, b]);

// Desfoque: um ponto branco espalha-se e conserva aproximadamente a energia.
d = img(21, 21, (x, y) => (x === 10 && y === 10 ? [255, 255, 255, 255] : [0, 0, 0, 255]));
processPixels(d, 21, 21, { blur: 100 });
ok(px(d, 21, 10, 10)[0] < 255 && px(d, 21, 9, 10)[0] > 0, 'desfoque espalha');
let total = 0; for (let i = 0; i < d.length; i += 4) total += d[i]; ok(Math.abs(total - 255) < 60, 'energia ≈ conservada: ' + total);

// Nitidez: aumenta o contraste de uma aresta (o lado escuro fica mais escuro junto à aresta).
d = img(8, 1, (x) => (x < 4 ? [100, 100, 100, 255] : [160, 160, 160, 255]));
processPixels(d, 8, 1, { sharpen: 100 });
ok(px(d, 8, 3, 0)[0] < 100 && px(d, 8, 4, 0)[0] > 160, 'nitidez acentua a aresta: ' + px(d, 8, 3, 0)[0] + '/' + px(d, 8, 4, 0)[0]);

console.log(`pixels: ${n} verificações OK`);

// RS-05: preenchimento reconstrói fundos lisos e gradientes, apagando o «texto» do meio.
{
  const { inpaintRect } = await import('./pixels.js');
  const W = 40, H = 20;
  // Gradiente horizontal com um bloco escuro («texto») no meio.
  const grad = (x) => [Math.round(x * 6), 120, 200, 255];
  const d2 = img(W, H, (x, y) => (x >= 15 && x < 25 && y >= 6 && y < 14 ? [10, 10, 10, 255] : grad(x)));
  inpaintRect(d2, W, H, { x: 14, y: 5, w: 12, h: 10 });
  let worst = 0;
  for (let y = 5; y < 15; y++) for (let x = 14; x < 26; x++) worst = Math.max(worst, Math.abs(px(d2, W, x, y)[0] - grad(x)[0]));
  assert.ok(worst <= 2, 'gradiente reconstruído (erro máx. ' + worst + ')');
  // Encostado à margem da imagem: usa só as orlas que existem.
  const d3 = img(10, 10, (x, y) => (x < 4 && y < 4 ? [0, 0, 0, 255] : [200, 200, 200, 255]));
  inpaintRect(d3, 10, 10, { x: 0, y: 0, w: 4, h: 4 });
  assert.deepEqual(px(d3, 10, 0, 0), [200, 200, 200, 255]);
  console.log('preenchimento: 2 verificações OK');
}
