// Idioma da interface (NF-06): pt-PT (língua de origem) e en-US, com chaves estáveis em `ui/locales/`.
//
// A língua resolve-se uma vez, ao carregar o módulo (top-level await): a preferência `settings.lang`
// do núcleo ('auto' | 'pt-PT' | 'en-US'); 'auto' ou ausente → a língua do sistema (navigator.language).
// Mudar de língua exige reiniciar a app (as janelas não são retraduzidas em tempo real).
import ptPT from '../locales/pt-PT.js';
import enUS from '../locales/en-US.js';
// Nomes e estados para leitores de ecrã (P8), em todas as páginas que usam as traduções.
import './a11y.js';

export const LANGS = ['pt-PT', 'en-US'];
const DICTS = { 'pt-PT': ptPT, 'en-US': enUS };

/** Língua efetiva para uma preferência ('auto' | 'pt-PT' | 'en-US'). */
export function resolveLang(pref) {
  if (LANGS.includes(pref)) return pref;
  return String(navigator.language || '').toLowerCase().startsWith('pt') ? 'pt-PT' : 'en-US';
}

const T = window.__TAURI__;
let pref = 'auto';
if (T) {
  try { pref = (await T.core.invoke('settings_get'))?.lang || 'auto'; } catch { /* sem núcleo: língua do sistema */ }
}
export const lang = resolveLang(pref);
if (T) {
  // O núcleo usa a língua nos textos que produz (menus, diálogos nativos, notificações).
  try { Promise.resolve(T.core.invoke('set_ui_lang', { lang })).catch(() => {}); } catch { /* núcleo antigo */ }
}
document.documentElement.lang = lang;

const dict = DICTS[lang];

/** Texto da chave na língua atual (→ pt-PT → a própria chave), com `{nome}` substituído por `params.nome`. */
export function t(key, params) {
  const s = dict[key] ?? ptPT[key] ?? key;
  return params ? s.replace(/\{(\w+)\}/g, (m, k) => (k in params ? String(params[k]) : m)) : s;
}

/** Troca o texto mantendo os espaços à volta; num elemento com filhos troca só o primeiro nó de texto. */
function setText(el, s) {
  const node = el.children.length ? [...el.childNodes].find((n) => n.nodeType === 3 && n.textContent.trim()) : el;
  if (!node) { el.prepend(s); return; }
  const cur = node.textContent;
  node.textContent = cur.trim() ? cur.match(/^\s*/)[0] + s + cur.match(/\s*$/)[0] : s;
}

/** Preenche os atributos data-i18n* de `root` (documento, elemento ou shadow root). */
export function applyI18n(root = document) {
  const each = (attr, fn) => root.querySelectorAll(`[${attr}]`).forEach((el) => fn(el, t(el.getAttribute(attr))));
  each('data-i18n', setText);
  each('data-i18n-html', (el, s) => { el.innerHTML = s; }); // só para textos nossos com <b>/<kbd>
  each('data-i18n-title', (el, s) => { el.title = s; });
  each('data-i18n-placeholder', (el, s) => { el.placeholder = s; });
  each('data-i18n-aria', (el, s) => { el.setAttribute('aria-label', s); });
  each('data-i18n-alt', (el, s) => { el.alt = s; });
  document.documentElement.lang = lang;
}
