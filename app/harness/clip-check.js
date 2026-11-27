// Banco de ensaio: procura texto cortado ou fora do ecrã (botões, rótulos, títulos, menus) no estado
// atual da página. Uso na consola do harness: `await import('/harness/clip-check.js').then((m) => m.scan())`
// ou `m.sweep()` para percorrer o Estúdio, os menus, as definições e os modelos.

const SEL = 'button, label, summary, h2, h3, legend, a, kbd, small, option, th';
const visible = (el) => (el.offsetParent !== null || getComputedStyle(el).position === 'fixed') && el.getClientRects().length > 0;

/** Problemas no estado atual: texto cortado, fora do contentor que o recorta, ou fora da janela. */
export function scan() {
  const out = [];
  for (const el of document.querySelectorAll(SEL)) {
    if (!visible(el)) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    const txt = el.textContent.trim().replace(/\s+/g, ' ').slice(0, 40);
    if (!txt) continue;
    if (el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).overflow !== 'visible') { out.push(`cortado: «${txt}»`); continue; }
    for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
      const cs = getComputedStyle(p);
      if (cs.overflowX === 'visible') continue;
      // Contentores com deslocamento horizontal próprio (ex.: tabela) não contam como corte.
      if (cs.overflowX === 'auto' || cs.overflowX === 'scroll') break;
      const pr = p.getBoundingClientRect();
      if (r.right > pr.left + p.clientWidth + 1 || r.left < pr.left - 1) out.push(`fora do contentor: «${txt}»`);
      break;
    }
    if (r.right > innerWidth + 1) out.push(`fora da janela: «${txt}»`);
  }
  if (document.documentElement.scrollWidth > innerWidth + 1) out.push(`a página é mais larga do que a janela (${document.documentElement.scrollWidth} > ${innerWidth})`);
  for (const c of document.querySelectorAll('.props, .tools, .menu.open')) if (visible(c) && c.scrollWidth > c.clientWidth + 2) out.push(`deslocamento horizontal em .${c.classList[0]}`);
  return [...new Set(out)];
}

const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/** Percorre os ecrãs principais e devolve os problemas por ecrã (vazio = tudo legível). */
export async function sweep() {
  const q = (s) => document.querySelector(s);
  const res = {};
  const note = (k) => { const v = scan(); if (v.length) res[k] = v; };
  q('[data-view="library"]').click(); await wait(400); note('biblioteca');
  q('[data-view="editor"]').click(); await wait(800); note('editor');
  for (const [btn, name] of [['#capture-more', 'menu Capturar'], ['#share-btn', 'menu Partilhar'], ['#export-btn', 'menu Exportar']]) {
    q(btn).click(); await wait(150); note(name); document.body.click(); await wait(100);
  }
  q('#settings-btn').click(); await wait(600);
  for (const tab of ['presets', 'geral', 'partilha']) { q(`#settings [data-tab="${tab}"]`).click(); await wait(300); note(`definições: ${tab}`); }
  q('#settings').close();
  q('#templates-btn').click(); await wait(500); note('modelos');
  q('#templates [data-tpl="bug"]').click(); await wait(500); note('modelo: preencher'); q('#templates').close();
  return res;
}
