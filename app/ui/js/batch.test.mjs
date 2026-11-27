// Testes das partes puras do lote (correr com `node app/ui/js/batch.test.mjs`).
import assert from 'node:assert/strict';
import * as mod from './batchcore.js';

const it = { name: 'captura' }, d = new Date('2026-11-27T10:00:00Z');
assert.equal(mod.outName('{nome}', it, 1, d), 'captura');
assert.equal(mod.outName('{nome}-{n}', it, 7, d), 'captura-007');
assert.equal(mod.outName('{data}_{name}', it, 1, d), '2026-11-27_captura');

const fx = mod.batchEffects({ border: true, shadow: true, edge: 'torn', watermark: '© X', curl: false, perspective: 'skew' });
assert.deepEqual(fx.map((e) => e.type), ['border', 'shadow', 'edge', 'watermark', 'perspective']);
assert.equal(mod.batchEffects({ edge: 'none', perspective: 'none' }).length, 0);

assert.equal(mod.resizeFactor({ resize: 'width', width: 600 }, 1200), 0.5);
assert.equal(mod.resizeFactor({ resize: 'percent', percent: 25 }, 1200), 0.25);
assert.equal(mod.resizeFactor({ resize: 'none' }, 1200), 1);
console.log('lote: 9 verificações OK');
