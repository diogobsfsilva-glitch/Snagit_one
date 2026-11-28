// Acessibilidade (P8): nomes e estados para leitores de ecrã onde os modelos HTML não os dão, por um só
// caminho para todas as janelas (é carregado pelo i18n.js, que todas as páginas usam). Observa a página
// e, a cada alteração:
//  - campo sem nome → o texto do <label> imediatamente antes, o cabeçalho da coluna da tabela, a dica
//    (`title`) ou o texto de exemplo (`placeholder`);
//  - botão cujo texto é só um símbolo («✕», «⇄», «P») → o nome passa a ser a dica;
//  - botões de grupo (`.seg`), ferramentas e opções rápidas → `aria-pressed` conforme a classe `on`;
//  - separadores (`role="tab"`) → `aria-selected` conforme a classe `on`.

// Um texto com duas letras ou algarismos seguidos já serve de nome; menos do que isso é um símbolo.
const WORDY = /[\p{L}\p{N}]{2,}/u;

function labelText(label) {
  const c = label.cloneNode(true);
  c.querySelectorAll('output, input, select, textarea, small').forEach((x) => x.remove());
  return c.textContent.replace(/\s+/g, ' ').trim();
}

function hasName(el) {
  if (el.getAttribute('aria-label') || el.getAttribute('aria-labelledby')) return true;
  return [...(el.labels || [])].some((l) => labelText(l));
}

// Rótulo ou título solto (não ligado a outro campo; o `<output>` com o valor não conta como campo).
const isCaption = (n) => /^(LABEL|H3|H4)$/.test(n?.tagName) && (!n.control || n.control.tagName === 'OUTPUT');

// O rótulo logo antes do campo; num grupo em linha (`.row`), o que vem antes da linha.
function nearbyCaption(el) {
  const prev = el.previousElementSibling;
  if (isCaption(prev)) return prev;
  const row = el.parentElement;
  if (!row?.classList.contains('row') && !row?.classList.contains('rng')) return null;
  for (let n = prev; n; n = n.previousElementSibling) if (!n.matches('input, select, button, output, span')) return null;
  return isCaption(row.previousElementSibling) ? row.previousElementSibling : null;
}

function nameControl(el) {
  if (hasName(el)) return;
  const cap = nearbyCaption(el);
  let name = cap ? labelText(cap) : '';
  if (!name) {
    const td = el.closest('td');
    const th = td && td.closest('table')?.querySelectorAll('thead th')[td.cellIndex];
    name = th?.textContent.trim() || '';
  }
  name ||= el.title || el.placeholder || '';
  if (name) el.setAttribute('aria-label', name);
}

export function fixA11y(root = document) {
  root.querySelectorAll('input:not([type="hidden"]), select, textarea').forEach(nameControl);
  for (const b of root.querySelectorAll('button')) {
    if (!b.hasAttribute('aria-label') && b.title && !WORDY.test(b.textContent)) b.setAttribute('aria-label', b.title);
    if (b.getAttribute('role') === 'tab') b.setAttribute('aria-selected', String(b.classList.contains('on')));
    else if (b.matches('.seg > button, .tools > button[data-tool], #quick > button')) b.setAttribute('aria-pressed', String(b.classList.contains('on')));
  }
}

if (typeof document !== 'undefined' && typeof MutationObserver !== 'undefined') {
  let queued = false;
  const run = () => { queued = false; fixA11y(); };
  const schedule = () => { if (!queued) { queued = true; queueMicrotask(run); } };
  const start = () => {
    new MutationObserver(schedule).observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['class', 'title'] });
    run();
  };
  if (document.body) start(); else document.addEventListener('DOMContentLoaded', start, { once: true });
}
