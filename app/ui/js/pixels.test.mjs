// Testes do processamento de píxeis (correr com `node app/ui/js/pixels.test.mjs`).
import assert from 'node:assert/strict';
import { removeBackground, processPixels, isNeutral, floodMask, colorMask } from './pixels.js';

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
  // Texto real atravessa a orla (o retângulo raramente fica só sobre fundo): «letras» curtas (traços de
  // 1×5 e 4×1 px, como hastes e barras) espalhadas por toda a imagem, também sobre a orla, não podem virar
  // riscas dentro da área — o fundo branco tem de ficar limpo.
  const T = 60, hash = (a, b) => ((a * 73856093) ^ (b * 19349663)) >>> 0;
  const glyph = (x, y) => {
    const gx = Math.floor(x / 6), gy = Math.floor(y / 8), h = hash(gx, gy), lx = x - gx * 6, ly = y - gy * 8;
    if (h % 3 === 0) return false; // espaço entre palavras
    return h % 2 ? lx === 2 && ly >= 1 && ly < 6 : ly === 4 && lx >= 1 && lx < 5;
  };
  const d4 = img(T, T, (x, y) => (glyph(x, y) ? [20, 20, 20, 255] : [250, 250, 250, 255]));
  inpaintRect(d4, T, T, { x: 12, y: 12, w: 36, h: 36 });
  let dark = 0, sum = 0;
  for (let y = 12; y < 48; y++) for (let x = 12; x < 48; x++) { const v = 250 - px(d4, T, x, y)[0]; dark = Math.max(dark, v); sum += v; }
  assert.ok(dark <= 40 && sum / (36 * 36) <= 4, `sem riscas do texto da orla (desvio máx. ${dark}, médio ${(sum / 1296).toFixed(1)})`);
  console.log('preenchimento: 3 verificações OK');
}

// Remover fundo (RS-07): fundo branco, quadrado vermelho com um «buraco» branco fechado lá dentro.
{
  const W = 40, H = 30, d = new Uint8ClampedArray(W * H * 4);
  for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
    const i = (y * W + x) * 4, inSq = x >= 10 && x < 30 && y >= 5 && y < 25, hole = x >= 17 && x < 23 && y >= 12 && y < 18;
    const c = inSq && !hole ? [220, 30, 40] : [250, 250, 250];
    d[i] = c[0]; d[i + 1] = c[1]; d[i + 2] = c[2]; d[i + 3] = 255;
  }
  const a = (x, y, arr = d) => arr[(y * W + x) * 4 + 3];
  const copy = new Uint8ClampedArray(d);
  const n = removeBackground(copy, W, H, { tol: 10, feather: 0 });
  assert.equal(n, W * H - 20 * 20, 'só o fundo ligado à orla');
  assert.equal(a(0, 0, copy), 0); assert.equal(a(5, 15, copy), 0);
  assert.equal(a(12, 8, copy), 255, 'primeiro plano fica');
  assert.equal(a(20, 15, copy), 255, 'branco fechado dentro do primeiro plano fica');
  // Orla suave: o vermelho encostado ao fundo fica parcialmente transparente, o interior não.
  const soft = new Uint8ClampedArray(d);
  removeBackground(soft, W, H, { tol: 10, feather: 2 });
  assert.ok(a(10, 15, soft) > 0 && a(10, 15, soft) < 255, 'orla suave');
  assert.equal(a(14, 15, soft), 255);
  // Fundo sólido em vez de transparente.
  const solid = new Uint8ClampedArray(d);
  removeBackground(solid, W, H, { tol: 10, feather: 0, fill: '#0090FF' });
  assert.deepEqual([...solid.slice(0, 4)], [0, 144, 255, 255]);
  // Integrado nos ajustes: processPixels aplica-o e isNeutral deixa de o considerar neutro.
  assert.equal(isNeutral({ removeBg: { tol: 10 } }), false);
  const viaAdj = processPixels(new Uint8ClampedArray(d), W, H, { removeBg: { tol: 10, feather: 0 } });
  assert.equal(viaAdj[3], 0);
  // Varinha mágica (P14): um quadrado vermelho 4×4 em (2,2) num fundo branco 10×8, mais um píxel vermelho solto
// em (9,7), que não está ligado ao quadrado.
{
  const d = img(10, 8, (x, y) => (x >= 2 && x < 6 && y >= 2 && y < 6) || (x === 9 && y === 7) ? [200, 30, 30, 255] : [255, 255, 255, 255]);
  const m = floodMask(d, 10, 8, 3, 3, 10);
  ok(m && m.x === 2 && m.y === 2 && m.w === 4 && m.h === 4 && m.mask.every((v) => v === 1), 'varinha: só o quadrado ligado');
  const bg = floodMask(d, 10, 8, 0, 0, 10);
  ok(bg.w === 10 && bg.h === 8 && bg.mask[2 * 10 + 2] === 0 && bg.mask[0] === 1 && bg.mask[7 * 10 + 9] === 0, 'varinha: o fundo à volta, sem o quadrado nem o píxel solto');
  ok(floodMask(d, 10, 8, 3, 3, 255).w === 10, 'tolerância máxima: tudo');
  ok(floodMask(d, 10, 8, 12, 1) === null, 'fora da imagem');
  const all = colorMask(d, 10, 8, 3, 3, 10);
  ok(all.x === 2 && all.y === 2 && all.w === 8 && all.h === 6 && all.mask[5 * 8 + 7] === 1 && all.mask[0] === 1 && all.mask[1 * 8 + 4] === 0, 'mesma cor em toda a imagem: o quadrado e o píxel solto');
}
console.log('varinha mágica: 5 verificações OK');
console.log('remover fundo: 9 verificações OK');
}
