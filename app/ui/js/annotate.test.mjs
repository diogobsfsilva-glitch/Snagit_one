// Testes da anotação por frase (correr com `node app/ui/js/annotate.test.mjs`).
import assert from 'node:assert/strict';
import { toObjects, freeSide } from './annotate.js';

let n = 0;
const make = (tool) => ({ type: tool === 'box' ? 'rect' : tool, ...(tool === 'step' ? { r: 18 } : {}), ...(tool === 'callout' ? { font: { size: 20 } } : {}) });
const uid = () => 'o' + ++n;
const size = [1000, 600];

assert.equal(freeSide({ x: 900, y: 280, w: 60, h: 40 }, 1000, 600), 'left');
assert.equal(freeSide({ x: 400, y: 20, w: 200, h: 30 }, 1000, 600), 'bottom');

const anns = [
  { kind: 'highlight', rect: [100, 100, 200, 30], text: '' },
  { kind: 'arrow', rect: [900, 280, 60, 40], text: '' },
  { kind: 'callout', rect: [400, 20, 200, 30], text: 'Guarda o documento' },
  { kind: 'step', rect: [5, 300, 100, 20], text: '' },
  { kind: 'callout', rect: [0, 0, 10, 10], text: '' },
  { kind: 'blur', rect: [10, 500, 100, 20], text: '' },
];
const objs = toObjects(anns, { size, at: [0, 0], make, uid });
assert.deepEqual(objs.map((o) => o.type), ['highlight', 'arrow', 'callout', 'step', 'blur'], 'balão sem texto sai');
const [hl, ar, co, st, bl] = objs;
assert.deepEqual([hl.x, hl.y, hl.w, hl.h], [96, 96, 208, 38]);
assert.deepEqual(ar.b, [894, 300], 'ponta encostada ao alvo, do lado livre (esquerda)');
assert.ok(ar.a[0] < ar.b[0], 'a seta vem da esquerda');
assert.ok(co.y > 50 && co.tail[1] === 54, 'balão por baixo, com o bico no alvo');
assert.ok(co.x >= 4 && co.x + co.w <= 996, 'balão dentro da imagem');
assert.ok(st.x > 105, 'sem espaço à esquerda, o passo fica à direita do alvo');
assert.deepEqual([bl.x, bl.w], [8, 104]);
assert.equal(new Set(objs.map((o) => o.id)).size, objs.length);

// Fundo deslocado na página (recorte, margem): os alvos acompanham.
const [moved] = toObjects([{ kind: 'highlight', rect: [100, 100, 200, 30], text: '' }], { size, at: [-50, 20], make, uid });
assert.deepEqual([moved.x, moved.y], [46, 116]);

console.log('anotar: ok');
