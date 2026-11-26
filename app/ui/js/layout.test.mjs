// Testes da disposição (correr com `node app/ui/js/layout.test.mjs`).
import assert from 'node:assert/strict';
import { combineLayout, fitFactor } from './layout.js';

const A = [100, 50], B = [200, 100], C = [80, 80];

// Lado a lado, centrado, com espaçamento e margem.
let L = combineLayout([A, B], { mode: 'row', gap: 10, margin: 5, align: 'center' });
assert.deepEqual([L.width, L.height], [5 + 100 + 10 + 200 + 5, 100 + 10]);
assert.deepEqual(L.rects[0], { x: 5, y: 5 + 25, w: 100, h: 50 });
assert.deepEqual(L.rects[1], { x: 115, y: 5, w: 200, h: 100 });

// Lado a lado com a mesma altura: B reduz para a altura de A.
L = combineLayout([A, B], { mode: 'row', gap: 0, margin: 0, align: 'start', equal: true });
assert.deepEqual(L.rects.map((r) => [r.w, r.h]), [[100, 50], [100, 50]]);
assert.equal(L.width, 200);

// Coluna alinhada à direita.
L = combineLayout([A, B], { mode: 'column', gap: 4, margin: 0, align: 'end' });
assert.deepEqual([L.width, L.height], [200, 154]);
assert.deepEqual(L.rects[0], { x: 100, y: 0, w: 100, h: 50 });
assert.deepEqual(L.rects[1], { x: 0, y: 54, w: 200, h: 100 });

// Grelha 2×2 com 3 imagens: células do tamanho da maior.
L = combineLayout([A, B, C], { mode: 'grid', cols: 2, gap: 10, margin: 0, align: 'start' });
assert.deepEqual([L.width, L.height], [410, 210]);
assert.deepEqual(L.rects[2], { x: 0, y: 110, w: 80, h: 80 });

// Grelha sem colunas indicadas: raiz quadrada arredondada para cima.
L = combineLayout([A, A, A, A, A], { mode: 'grid', gap: 0, margin: 0 });
assert.equal(L.width, 300);

assert.equal(fitFactor(32000, 100), 0.5);
assert.equal(fitFactor(100, 100), 1);
console.log('layout: 9 verificações OK');
