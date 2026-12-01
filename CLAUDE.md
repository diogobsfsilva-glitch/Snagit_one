# Recorte — regras do projeto

App de captura de ecrã (Rust + Tauri 2, interface em ES modules sem framework) para **Windows e macOS**.
A especificação está em `docs/03`. O estado de cada versão está em `docs/06` (MVP), `docs/08` (v1),
`docs/09` (v2) e `docs/10` (v3).

## Como trabalhar

- **Língua.** Responder sempre em **pt-PT**, com a acentuação correta. Os identificadores ficam como no
  código. Os comentários e os textos da interface também são em pt-PT; o inglês vai só em
  `ui/locales/en-US.js`.
- **Privacidade.** Nunca pôr no repositório, nem em pedidos externos, nomes, e-mails ou outros dados
  pessoais. Antes de cada commit, procurar no `git diff --cached` o nome de utilizador, o e-mail e os
  nomes de pessoas ou empresas. Os dados de ensaio são sempre fictícios.
- **Clean-room.** Reimplementar o comportamento descrito na especificação; não copiar código
  descompilado. Não reutilizar ícones, imagens, textos, nome nem marca da aplicação original.
- **Ensaios.** Nunca interagir com as aplicações da pessoa nem capturar o seu microfone, o áudio do
  sistema ou a câmara. Os testes e o autoteste usam só janelas da própria app. O banco de ensaio da
  interface está em `app/harness/` (simulador do núcleo em `mock-tauri.js`).
- **Dependências.** Perguntar antes de acrescentar dependências ou descarregar ferramentas. Sem
  modelos de IA locais.
- **Claude pela API (decisão do titular, 30/11/2026).** A única IA é o Claude pela API da Anthropic
  (`src/claude.rs`, modelo `claude-opus-5-5`): opcional e desligado por omissão, só a pedido (botões ✨,
  com confirmação que diz o que é enviado), chave no cofre do sistema (`upload::secret`), pedidos pelo
  `curl` do sistema com a chave pela entrada, desligável pela organização (`disableAi`). Funções: texto
  dos passos, título e etiquetas, anotar por frase (`ai_annotate`, alvos nas linhas do OCR), traduzir a captura (`ai_translate`). Os ensaios e o autoteste nunca fazem pedidos reais (o simulador
  responde com dados inventados; `#ia` liga os botões). Já aprovados para a paridade macOS: os bindings `objc2` (incluindo `objc2-vision` e
  `objc2-pdf-kit`) e o ImageIO.
- **Adiados por decisão do titular:**
  - nuvem (OUT-07);
  - pesquisa do Windows (PLT-07);
  - fundo da webcam (VID-10);
  - partilha por link (SHR-01).
- **GitHub.** Repositório **público** (desde 1/12/2026), no remoto `github` (o `origin` é o antigo
  `Recorte.bundle` local). Envia-se diretamente para o `main`, a partir de uma só máquina, para os
  históricos não divergirem; antes de enviar, `git fetch github` e confirmar que é avanço direto. Os
  commits usam o endereço anónimo do GitHub (`user.email` local do repositório); os anteriores a 1/12 têm o
  e-mail pessoal. Sendo público, a verificação de dados pessoais antes de cada commit é obrigatória. O CI
  (`.github/workflows/app.yml`) corre em cada envio, no Windows e no macOS.

## Verificações (as mesmas do CI, em `.github/workflows/app.yml`)

Correr a partir de `app/`:

```
cargo test --manifest-path src-tauri/Cargo.toml --lib
for f in ui/js/*.js harness/*.js; do node --check "$f"; done
node ui/js/layout.test.mjs && node ui/js/pixels.test.mjs && node ui/js/batch.test.mjs && node ui/js/templatecore.test.mjs && node ui/js/simplify.test.mjs && node ui/js/annotate.test.mjs
node ui/locales/check.mjs
```

Para o autoteste, corre-se a app compilada com `--selftest` (no macOS, a partir de um terminal com a
permissão de Gravação do ecrã); o relatório fica em
`$TMPDIR/recorte-selftest.json`. Vários testes com o motor real estão marcados `#[ignore]` (impressora,
OCR, deteção de dados pessoais) e correm-se à parte, com `-- --ignored`.

## Banco de ensaio e editor: cuidados

- `app/harness/harness.html` tem uma **cópia própria** do HTML do Estúdio: um botão ou `<dialog>` novo no
  `ui/studio.html` também tem de ir para lá, senão o `studio.js` falha a meio e o resto não carrega.
- Servir com `python3 -m http.server <porta> --bind 127.0.0.1 --directory app` numa **porta nova** depois de
  mudar módulos JS: o navegador guarda-os em cache e mostra a versão antiga.
- O `mock-tauri.js` guarda em memória os recursos de `doc_put_asset` (nome próprio, servidos pelo
  `convertFileSrc`); `#politica`, `#biblioteca` e `?presets=default` mudam o cenário simulado.
- No Chromium, o `detail` do `pointerdown` não conta cliques: para duplo clique, usar o evento `dblclick`.
- Zonas que só mexem no fundo (`clear`, `fill`, `patch` da seleção, borracha) entram no **início** de
  `page.objects`; «Para trás» põe as anotações por cima delas (`leadingBg`).
- Os textos usados com `t()` têm de ter chaves estáticas (o `locales/check.mjs` não segue chaves compostas).
- Cada opção nova de um objeto desenha-se em dois sítios: `render.js` (ecrã) e `svg.js` (exportação). A
  geometria comum vai para o `model.js` (p. ex. `arrowGeom`).
- A barra de gravação (`ui/rec.html`) tem largura fixa em dois sítios: `show_rec_windows` no `lib.rs` e
  `harness/rec-harness.html`. Ao acrescentar controlos, medir no `rec-harness` com a câmara e o desenho
  abertos ao mesmo tempo (`scrollWidth` da `.row2` ≤ `clientWidth`).
- Com imagens grandes (p. ex. um guia de 2400 × 4800 px), a gravação simulada demora vários segundos: esperar
  4–6 s antes de ler `window.__savedPage`, senão a leitura está desatualizada. O `doc_create_from_png` do
  simulador abre o documento criado (como o núcleo) e emite `studio:open`.
- Trocar o fundo da página (`page.background.asset`) não limpa os ajustes que se aplicam por cima
  (`page.background.adjust`, p. ex. o remover fundo por cor): ver se continuam a fazer sentido com o fundo novo.
- Para ver a interface da app instalada (problemas que só o WebKit do macOS mostra), fotografar só a janela do
  Recorte: número da janela por `CGWindowListCopyWindowInfo` e `screencapture -x -o -l<número>`. Nunca
  outras janelas.

## macOS: o que falta (M6-B, ver `docs/08` §9)

- ~~Captura com ScreenCaptureKit e cursor~~ (feitos: `src/sck.rs`, `src/cursor.rs`; sRGB, mínimo macOS 14;
  ver `docs/08` §9). O cursor usa o `NSCursor.currentSystemCursor`, obsoleto; se passar a devolver
  `nil`, recorre à seta (alternativa: duas capturas SCK, com e sem `showsCursor`).
- ~~OCR com o Vision~~ (feito, também os rostos e o recorte do motivo para remover o fundo de fotografias;
  `src/ocr.rs`, `VNGenerateForegroundInstanceMaskRequest`).
- ~~Rolagem pela Acessibilidade~~ (feita: `src/scroll.rs`, AX e, em recurso, a roda em píxeis).
- ~~Vídeo com o AVFoundation~~ (feito: `src/mf.rs` tem as duas implementações, com a mesma API).
- ~~Áudio da gravação~~ (feito: `src/wasapi.rs` com `SCStream`; microfone só no macOS 15+). **Falta o
  ensaio à mão** pelo titular: os ensaios automáticos não podem captar som real.
- ~~Elementos de interface na seleção e URL~~ (feitos: `src/uia.rs` pela Acessibilidade, `src/ax.rs`).
- ~~Impressora virtual~~ (feita: serviço de PDF «Enviar para o Recorte» e `CGPDFDocument`; `src/printer.rs`).
  Falta o ensaio à mão de uma impressão real.
- ~~HDR~~ (feito: capturas de imagem em HDR com `hdr::tonemap` quando há EDR; `src/sck.rs`, `src/hdr.rs`).
- ~~Miniaturas no Finder~~ (feitas: extensão de Quick Look em `app/thumbs-mac/`, compilada pelo
  `tauri.macos.conf.json`).
- ~~Modo passos e menus em cascata~~ (feitos: `src/steps.rs` com `CGEventTap`, `src/menus.rs` com a camada
  dos menus do ScreenCaptureKit).
- **Instalar no macOS:** apagar a app antiga antes de copiar a nova (copiar por cima invalida a assinatura
  dos executáveis): `rm -rf /Applications/Recorte.app && cp -R src-tauri/target/release/bundle/macos/Recorte.app /Applications/`.
- **Permissões e recompilações:** com a assinatura local («-»), o macOS associa as permissões (Gravação do
  ecrã, Acessibilidade, Microfone) ao `cdhash` de cada compilação; depois de reinstalar, a app parece outra
  e diz que não tem autorização. Remédio: fechar o Recorte, `tccutil reset ScreenCapture pt.recorte.app`
  (e `Accessibility`, `Microphone` se for o caso), abrir, voltar a dar a permissão e reiniciar a app.
  Se o interruptor aparecer ligado e o aviso continuar: fechar as Definições do Sistema (⌘Q), reabrir a
  lista, desligar e voltar a ligar o Recorte e escolher «Sair e reabrir» (o botão «−» não o retira).
  Solução definitiva: assinar sempre com o mesmo certificado (próprio ou «Apple Development»).
- **Por ensaiar à mão (titular):** áudio da gravação, uma impressão real, o e-mail pelo Mail, menus em cascata de outras apps, a seleção
  de elementos em apps nativas e navegadores, o Cmd+Q a meio de uma gravação e a biblioteca numa pasta do
  OneDrive ou do iCloud. (Já ensaiados e a funcionar no macOS: a partilha do sistema e «Abrir com → Recorte».)
- **Permissões a pedir:** Gravação do ecrã, Acessibilidade, Câmara e Microfone.
