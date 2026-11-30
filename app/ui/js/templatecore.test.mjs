// Testes dos modelos (correr com `node app/ui/js/templatecore.test.mjs`).
import assert from 'node:assert/strict';
import { BUILTIN, CATEGORIES, instantiate, addStep, fromSteps, stepNumbers, layoutBlocks, wrapText, toTemplate, exportTemplate, importTemplate, filterTemplates, moveStep, sectionsOf, remapShifts, guideBands } from './templatecore.js';

// Largura aproximada: 0,5 em por carácter.
const measure = (text, size, maxW) => wrapText(text, maxW, (s) => s.length * size * 0.5);

// Galeria: ids únicos, categorias conhecidas.
assert.equal(new Set(BUILTIN.map((t) => t.id)).size, BUILTIN.length);
assert.ok(CATEGORIES.length >= 3);

// Instanciar: título preenchido, passos numerados pela ordem.
const guide = BUILTIN.find((t) => t.id === 'guide');
const d = instantiate(guide, 'Como exportar');
assert.equal(d.blocks[0].text, 'Como exportar');
assert.deepEqual(stepNumbers(d.blocks), [0, 0, 1, 2, 3]);
// Acrescentar um passo fica depois do último passo.
d.blocks.push({ kind: 'text', text: 'fim' });
assert.equal(addStep(d), 5);
assert.deepEqual(stepNumbers(d.blocks), [0, 0, 1, 2, 3, 4, 0]);

// Quebra de linhas.
assert.deepEqual(wrapText('um dois três quatro', 40, (s) => s.length * 5), ['um dois', 'três', 'quatro']);
assert.deepEqual(wrapText('a\nb', 1000, (s) => s.length), ['a', 'b']);

// Disposição: blocos em coluna, sem sobreposição, imagens dentro da margem e na proporção.
const sizes = { a: [1600, 900], b: [400, 800] };
const doc = instantiate(BUILTIN.find((t) => t.id === 'beforeafter'), 'Antes e depois');
doc.blocks[1].slots = ['a', 'b'];
doc.blocks[1].captions = ['Antes', 'Depois'];
doc.blocks[2].text = 'Texto '.repeat(60);
const L = layoutBlocks(doc, { measure, imageSize: (s) => sizes[s] || null });
assert.equal(L.width, 1200);
for (let i = 1; i < L.items.length; i++) assert.ok(L.items[i].rect.y >= L.items[i - 1].rect.y + L.items[i - 1].rect.h, 'sem sobreposição');
const [ia, ib] = L.items[1].images;
assert.ok(ia.x >= 48 && ib.x + ib.w <= 1200 - 48, 'dentro das margens');
assert.ok(Math.abs(ia.w / ia.h - 16 / 9) < 0.02 && Math.abs(ib.w / ib.h - 0.5) < 0.02, 'proporção');
assert.ok(L.items[2].text.lines.length > 1, 'texto longo em várias linhas');
assert.equal(L.height, L.items.at(-1).rect.y + L.items.at(-1).rect.h + 48);

// Passos: a imagem fica abaixo do texto e o distintivo à esquerda.
const g = fromSteps(3, 'Guia');
const gn = fromSteps(2, 'Guia', ['Clicar em «Guardar».']);
assert.equal(gn.blocks.filter((b) => b.kind === 'step')[0].text, 'Clicar em «Guardar».');
assert.equal(gn.blocks.filter((b) => b.kind === 'step')[1].text, '');
assert.deepEqual(g.blocks.filter((b) => b.kind === 'step').map((b) => b.slot), ['page:0', 'page:1', 'page:2']);
g.blocks[2].text = 'Abra o menu';
const G = layoutBlocks(g, { measure, imageSize: () => [800, 600] });
const st = G.items[2];
assert.equal(st.n, 1);
assert.ok(st.images[0].y > st.text.y && st.badge.x < st.text.x);

// JSON: ida e volta; rejeita formatos inválidos.
const mine = toTemplate(d, 'O meu guia');
const back = importTemplate(exportTemplate(mine));
assert.deepEqual(back.blocks, mine.blocks);
assert.equal(back.name, 'O meu guia');
assert.throws(() => importTemplate('{'), /json/);
assert.throws(() => importTemplate('{"recorteTemplate":1,"blocks":[{"kind":"script"}]}'), /blocks/);
assert.throws(() => importTemplate('{"blocks":[]}'), /format/);
assert.equal(importTemplate('{"recorteTemplate":1,"width":99999,"accent":"red","blocks":[{"kind":"text"}]}').width, 2400);

// Pesquisa sem acentos e por categoria.
const names = { guide: 'Guia passo a passo', bug: 'Relatório de erro' };
assert.deepEqual(filterTemplates(BUILTIN, { query: 'relatorio' }, (t) => names[t.id] || t.id).map((t) => t.id), ['bug']);
assert.ok(filterTemplates(BUILTIN, { category: 'tpl.cat.compare' }).every((t) => t.category === 'tpl.cat.compare'));

// Guia editável: chaves únicas, mover passos, secções e anotações presas à secção.
const ge = fromSteps(3, 'Guia', ['um', 'dois', 'três']);
assert.equal(new Set(ge.blocks.map((b) => b.key)).size, ge.blocks.length);
const [k1, k2, k3] = ge.blocks.slice(2).map((b) => b.key);
assert.equal(moveStep(ge, 2, -1), 2, 'o primeiro passo não sobe acima do texto');
assert.equal(moveStep(ge, 2, 1), 3);
assert.deepEqual(ge.blocks.slice(2).map((b) => b.key), [k2, k1, k3]);
const lay = (dd) => layoutBlocks(dd, { measure, imageSize: () => [1600, 900] });
const before = fromSteps(3, 'Guia', ['um', 'dois', 'três']);
const old = sectionsOf(lay(before), 2);
assert.ok(old.every((s, i) => s.y1 > s.y0 && (i === 0 || s.y0 >= old[i - 1].y1)), 'faixas em coluna');
const after = structuredClone(before);
moveStep(after, 4, -1); // o passo 3 passa para antes do 2
after.blocks.splice(2, 1); // o passo 1 é apagado
const nw = sectionsOf(lay(after), 2);
const s1 = old[2], s2 = old[3], s3 = old[4];
const shifts = remapShifts(old, nw, [s1.y0 + 10, s2.y0 + 10, s3.y0 + 10, s3.y1 + 5, old[0].y0 + 1]);
assert.equal(shifts[0], null, 'secção apagada');
assert.equal(s2.y0 + shifts[1], nw.find((s) => s.key === s2.key).y0, 'passo 2 acompanha a secção');
assert.equal(s3.y0 + shifts[2], nw[2].y0, 'passo 3 sobe para o lugar do 1');
assert.equal(shifts[3], shifts[2], 'abaixo da última secção: fica com a mais próxima');
assert.equal(shifts[4], 0, 'título não mexe');

// Guia → vídeo: abertura (título + texto) e um diapositivo por passo, sem sobreposição.
const bands = guideBands({ doc: before, sections: old }, 24);
assert.deepEqual(bands.map((b) => [b.step, b.text]), [[0, 'Guia'], [1, 'um'], [2, 'dois'], [3, 'três']]);
assert.equal(bands[0].y0, old[0].y0 - 24);
assert.ok(bands.every((b, i) => b.y1 > b.y0 && (!i || b.y0 >= bands[i - 1].y1)), 'faixas seguidas sem sobreposição');
assert.ok(bands[1].y0 <= old[2].y0 && bands[1].y1 >= old[2].y1, 'o passo cabe inteiro');

console.log('templatecore: ok');
