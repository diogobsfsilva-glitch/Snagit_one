// Testes da simplificação (correr com `node app/ui/js/simplify.test.mjs`).
import assert from 'node:assert/strict';
import { palette, simplify, toEditorObjects, toHex, fromHex } from './simplify.js';

// «Interface» sintética 400×300: fundo claro, barra superior escura cheia, um cartão com contorno
// azul e, lá dentro, duas linhas de «texto» (traços finos em grupos), e um botão verde cheio.
const W = 400, H = 300, d = new Uint8ClampedArray(W * H * 4);
const put = (x, y, c) => { const i = (y * W + x) * 4; d[i] = c[0]; d[i + 1] = c[1]; d[i + 2] = c[2]; d[i + 3] = 255; };
const BG = [246, 247, 248], DARK = [30, 36, 42], BLUE = [0, 112, 243], GREEN = [48, 164, 108];
for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) put(x, y, BG);
for (let y = 0; y < 40; y++) for (let x = 0; x < W; x++) put(x, y, DARK);                      // barra
for (let y = 70; y < 230; y++) for (let x = 40; x < 300; x++) if (y < 72 || y > 227 || x < 42 || x > 297) put(x, y, BLUE); // cartão
for (const ty of [100, 140]) for (let ch = 0; ch < 18; ch++) {                                  // «letras»
  const cx = 60 + ch * 11;
  for (let y = ty; y < ty + 14; y++) { put(cx, y, DARK); put(cx + 1, y, DARK); if ((y - ty) % 6 === 0) for (let k = 2; k < 7; k++) put(cx + k, y, DARK); }
}
for (let y = 250; y < 280; y++) for (let x = 320; x < 390; x++) put(x, y, GREEN);               // botão
const img = { width: W, height: H, data: d };

// Paleta: o fundo primeiro, as outras cores presentes.
const pal = palette(img, 4);
assert.ok(pal[0].every((v, i) => Math.abs(v - BG[i]) < 6), 'fundo primeiro: ' + pal[0]);
for (const c of [DARK, BLUE, GREEN]) assert.ok(pal.some((p) => p.every((v, i) => Math.abs(v - c[i]) < 30)), 'cor presente ' + c);

// Esquema: a barra e o botão são blocos cheios, o cartão é uma caixa, o texto são 2 barras.
const s = simplify(img, { detail: 3 });
const by = (role) => s.objects.filter((o) => o.role === role);
const near = (o, x, y, w, h, tol = 4) => Math.abs(o.x - x) <= tol && Math.abs(o.y - y) <= tol && Math.abs(o.w - w) <= tol && Math.abs(o.h - h) <= tol;
assert.ok(by('block').some((o) => near(o, 0, 0, W, 40)), 'barra');
assert.ok(by('block').some((o) => near(o, 320, 250, 70, 30)), 'botão');
assert.ok(by('box').some((o) => near(o, 40, 70, 260, 160)), 'cartão');
const bars = by('text');
assert.equal(bars.length, 2, 'duas linhas de texto: ' + JSON.stringify(bars));
assert.ok(bars.every((b) => b.h >= 6 && b.h <= 10 && b.x >= 55 && b.w > 150), 'barras com ~60 % da altura da linha');
assert.ok(bars[0].y < bars[1].y);
// Cores: a barra escura com a cor escura da paleta, o botão com a verde.
const colorOf = (o) => s.palette[o.pi];
assert.ok(dist(colorOf(by('block').find((o) => o.y === 0)), DARK) < 30 * 30);
assert.ok(dist(colorOf(by('block').find((o) => o.x >= 300)), GREEN) < 30 * 30);
function dist(a, b) { return (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2; }

// Detalhe: mais detalhe nunca dá menos blocos de texto do que menos detalhe.
assert.ok(simplify(img, { detail: 5 }).objects.length >= simplify(img, { detail: 1 }).objects.length);

// Objetos do editor: tapa o original com a cor de fundo; trocar a paleta muda as cores pelo índice.
const objs = toEditorObjects(s, { size: [W, H] });
assert.equal(objs[0].simplify, 'cover');
assert.equal(objs[0].fill, toHex(s.palette[0]));
const other = [[0, 0, 0], [255, 0, 0], [0, 255, 0], [0, 0, 255]];
const recol = toEditorObjects(s, { palette: other, opacity: 0.5, showOriginal: true });
assert.ok(recol.every((o) => o.simplify !== 'cover' && o.opacity === 0.5));
assert.ok(recol.every((o) => (o.fill || o.stroke.color).startsWith(toHex(other[o.pi]).slice(0, 7))));
assert.deepEqual(fromHex('#0070F3FF'), [0, 112, 243]);

console.log('simplificar: 16 verificações OK');
