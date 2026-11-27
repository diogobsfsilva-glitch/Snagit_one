// Verificação dos dicionários da interface (NF-06). Uso, a partir da raiz do repositório:
//   node app/ui/locales/check.mjs
// Falha (código ≠ 0) se: os dicionários não tiverem as mesmas chaves; houver valores vazios; os
// marcadores {x} diferirem entre línguas; o código usar uma chave que não exista; um texto de reserva
// no HTML (data-i18n*) diferir do pt-PT; ou um data-i18n (textContent) apontar para um texto com HTML.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const ui = path.resolve(here, '..');
const app = path.resolve(ui, '..');
const rel = (f) => path.relative(process.cwd(), f).replaceAll('\\', '/');

// Os dicionários são módulos ES em .js: importar o texto (independente do "type" do package.json).
async function loadDict(file) {
  const src = fs.readFileSync(file, 'utf8');
  return (await import('data:text/javascript;base64,' + Buffer.from(src).toString('base64'))).default;
}
const dicts = { 'pt-PT': await loadDict(path.join(here, 'pt-PT.js')), 'en-US': await loadDict(path.join(here, 'en-US.js')) };
const pt = dicts['pt-PT'];

const errors = [], warnings = [];
const err = (m) => errors.push(m), warn = (m) => warnings.push(m);

// 1. Mesmas chaves, sem valores vazios, mesmos marcadores.
const keysOf = (d) => new Set(Object.keys(d));
const [ptKeys, enKeys] = [keysOf(dicts['pt-PT']), keysOf(dicts['en-US'])];
for (const k of ptKeys) if (!enKeys.has(k)) err(`en-US: falta a chave ${k}`);
for (const k of enKeys) if (!ptKeys.has(k)) err(`pt-PT: falta a chave ${k}`);
const placeholders = (s) => [...String(s).matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(',');
for (const [lang, d] of Object.entries(dicts)) {
  for (const [k, v] of Object.entries(d)) {
    if (typeof v !== 'string' || !v.trim()) err(`${lang}: valor vazio ou inválido em ${k}`);
    if (!/^[a-z][A-Za-z0-9]*(\.[A-Za-z0-9]+)+$/.test(k)) err(`${lang}: chave fora do formato (área.nome…): ${k}`);
  }
}
for (const k of ptKeys) {
  if (enKeys.has(k) && placeholders(pt[k]) !== placeholders(dicts['en-US'][k])) {
    err(`marcadores diferentes em ${k}: pt-PT {${placeholders(pt[k])}} · en-US {${placeholders(dicts['en-US'][k])}}`);
  }
}

// 2. Chaves usadas no código.
const files = [
  ...fs.readdirSync(path.join(ui, 'js')).filter((f) => f.endsWith('.js')).map((f) => path.join(ui, 'js', f)),
  ...fs.readdirSync(ui).filter((f) => f.endsWith('.html') && f !== 'scrolltest.html').map((f) => path.join(ui, f)),
  path.join(app, 'harness', 'harness.html'),
].filter((f) => fs.existsSync(f));
const areas = new Set([...ptKeys].map((k) => k.split('.')[0]));
const used = new Map(); // chave → [ficheiros]
const use = (k, f) => { if (!used.has(k)) used.set(k, new Set()); used.get(k).add(rel(f)); };

for (const f of files) {
  const src = fs.readFileSync(f, 'utf8').replace(/\r\n/g, '\n');
  // t('chave'…), t("chave"…), t(`chave`…) sem interpolação
  for (const m of src.matchAll(/\bt\(\s*(['"`])([^'"`$]+?)\1/g)) use(m[2], f);
  // atributos data-i18n, data-i18n-title, …
  for (const m of src.matchAll(/data-i18n(?:-[a-z]+)?="([^"]+)"/g)) use(m[1], f);
  // chaves escolhidas por expressão, ex.: t(cond ? 'scroll.frames.one' : 'scroll.frames.other')
  for (const m of src.matchAll(/'([a-z][A-Za-z0-9]*(?:\.[A-Za-z0-9]+)+)'/g)) if (areas.has(m[1].split('.')[0]) && !/\.(js|json|html|svg|png)$/.test(m[1])) use(m[1], f);
  // chaves dinâmicas: só os prefixos conhecidos (temas, carimbos e tutoriais por modo), verificados abaixo
  for (const m of src.matchAll(/\bt\(\s*`([^`]*\$\{[^`]*)`/g)) {
    if (!/^(theme|stamp|overlay\.tut|cursor|icon)\.\$\{/.test(m[1])) err(`${rel(f)}: chave dinâmica não verificável: t(\`${m[1]}\`)`);
  }
}
// Temas de origem (model.js THEMES) e carimbos (stamps/index.json).
const model = fs.readFileSync(path.join(ui, 'js', 'model.js'), 'utf8');
const themesBlock = model.slice(model.indexOf('export const THEMES'), model.indexOf('];', model.indexOf('export const THEMES')));
for (const m of themesBlock.matchAll(/\{\s*id:\s*'([\w-]+)'/g)) use('theme.' + m[1], path.join(ui, 'js', 'model.js'));
const stamps = JSON.parse(fs.readFileSync(path.join(ui, 'stamps', 'index.json'), 'utf8'));
for (const s of stamps) use('stamp.' + s.id, path.join(ui, 'stamps', 'index.json'));
// Cursores próprios (cursors/index.json).
for (const c of JSON.parse(fs.readFileSync(path.join(ui, 'cursors', 'index.json'), 'utf8'))) use('cursor.' + c.id, path.join(ui, 'cursors', 'index.json'));
// Ícones genéricos (icons/index.json).
for (const c of JSON.parse(fs.readFileSync(path.join(ui, 'icons', 'index.json'), 'utf8'))) use('icon.' + c.id, path.join(ui, 'icons', 'index.json'));
// Tutoriais por modo de captura (overlay.html).
for (const m of ['region', 'window', 'scrolling', 'video']) for (const part of ['title', 'steps']) use(`overlay.tut.${m}.${part}`, path.join(ui, 'overlay.html'));

for (const [k, where] of used) {
  for (const [lang, d] of Object.entries(dicts)) if (!(k in d)) err(`${lang}: chave usada mas inexistente ${k} (${[...where].join(', ')})`);
}
for (const k of ptKeys) if (!used.has(k)) warn(`chave sem uso encontrado: ${k}`);

// 3. HTML estático: o texto de reserva tem de ser o do pt-PT; data-i18n (textContent) sem marcação.
const decode = (s) => s.replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
for (const f of files.filter((x) => x.endsWith('.html'))) {
  const src = fs.readFileSync(f, 'utf8').replace(/\r\n/g, '\n');
  for (const m of src.matchAll(/<([a-z][\w-]*)\b([^>]*\bdata-i18n[^>]*)>([^<]*)/g)) {
    const [, , attrs, text] = m;
    const attr = (n) => attrs.match(new RegExp(`(?:^|\\s)${n}="([^"]*)"`))?.[1];
    const pairs = [['data-i18n-title', 'title'], ['data-i18n-placeholder', 'placeholder'], ['data-i18n-aria', 'aria-label'], ['data-i18n-alt', 'alt']];
    for (const [ka, va] of pairs) {
      const k = attr(ka), v = attr(va);
      if (k && pt[k] !== undefined && v !== undefined && decode(v) !== pt[k]) err(`${rel(f)}: ${va}="${v}" difere do pt-PT de ${k} («${pt[k]}»)`);
    }
    const k = attr('data-i18n');
    if (k && pt[k] !== undefined) {
      if (/<[a-z]/i.test(pt[k])) err(`${rel(f)}: data-i18n="${k}" aponta para texto com HTML (usar data-i18n-html)`);
      if (text.trim() && decode(text.trim()) !== pt[k].trim()) err(`${rel(f)}: texto «${text.trim()}» difere do pt-PT de ${k} («${pt[k]}»)`);
    }
  }
}

for (const w of warnings) console.warn('aviso: ' + w);
for (const e of errors) console.error('ERRO: ' + e);
console.log(`${ptKeys.size} chaves · ${used.size} usadas em ${files.length} ficheiros · ${errors.length} erro(s) · ${warnings.length} aviso(s)`);
process.exit(errors.length ? 1 : 0);
