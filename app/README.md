# Recorte — app (MVP)

Captura, anotação e partilha de ecrã para **Windows e macOS** (Rust + Tauri 2). Âmbito e estado do MVP em
[`docs/06-mvp.md`](../docs/06-mvp.md). Especificação completa em [`docs/03`](../docs/03-especificacao-funcional.md).

## Como se usa

| Ação | Windows | macOS |
|---|---|---|
| Capturar região (preset «Região») | `Ctrl+Shift+2` | `⌘⇧2` |
| Capturar janela | `Ctrl+Shift+1` | `⌘⇧1` |
| Capturar ecrã inteiro | `Ctrl+Shift+9` | `⌘⇧9` |
| Região → só para a área de transferência | `Ctrl+Shift+8` | `⌘⇧8` |
| Todos os ecrãs · Nova a partir da área de transferência | menu Capturar / bandeja | menu Capturar / barra de menus |
| Passos (guia): cada clique noutra janela gera um passo | menu Capturar | — (M6-B) |
| Menu em cascata (3 s) · Várias áreas · Panorâmica manual · Imagem da webcam | menu Capturar | só a webcam (por ensaiar) |

Os atalhos e os presets editam-se em **Estúdio → ⚙ Definições**. Durante a seleção: arrastar = região,
clique = janela sob o cursor, Ctrl/⌘ = 16:9 e Shift = 4:3 durante o arrasto, setas = 1 px (Shift = 10),
Espaço/Enter, `F` ecrã inteiro, `M` lupa, `Esc`.

Cada captura é gravada logo na biblioteca (`Documentos/Recorte/AAAA-MM-DD_hh-mm-ss.rcx`) e abre no
**Estúdio**, que tem:
* **Editor**: seta, linha, retângulo/elipse (cantos, preenchimento, tracejado), texto (fundo, contorno,
  alinhamento, quebra por largura), realce, ocultar (pixelizar, desfocar, sólido), passos numerados
  (1 2 3 / A B C / a b c, renumerados ao apagar), imagem (inserir ou colar), cursor editável; seleção,
  mover, redimensionar, duplicar, ordem; desfazer/refazer; recortar, rodar, espelhar e tamanho de saída
  **não destrutivos**; efeitos de borda e sombra; cores rápidas e estilos favoritos; gravação automática.
* **Biblioteca**: grelha por dia, pesquisa, filtros por aplicação e etiqueta, etiquetas, lixo recuperável (`.lixo`).
* **Exportar** para PNG, JPEG, WebP, PDF, TIFF, BMP e GIF; **Copiar** para a área de transferência.
* **Documentos de várias páginas** (modo passos): faixa de páginas no editor; PDF com várias páginas e documento HTML.
* **Modelos**: galeria com categorias e pesquisa; secções de título, texto, imagens e passos; arrastar da bandeja; modelos próprios em JSON.
* **Vídeo a partir de imagens**: ordem, duração, transições e narração opcional pelo microfone.

Sem telemetria. Por omissão guarda-se só o nome da app de origem (o título da janela é opcional).

## Desenvolvimento

```bash
cd app
npm ci                        # CLI do Tauri
npm run dev                   # app em modo de desenvolvimento
npm run selftest              # autoteste (exclusão do HUD, 3 ciclos, .rcx gravados/indexados/reabertos)
cargo test --manifest-path src-tauri/Cargo.toml --lib   # testes do núcleo
node ui/js/simplify.test.mjs                            # (e layout/pixels/batch/templatecore .test.mjs) testes da interface
npm run build:thumbs                                     # DLL das miniaturas no Explorador (Windows)
npx tauri build --bundles nsis,msi --config '{"bundle":{"resources":{"../thumbs/target/release/recorte_thumbs.dll":"recorte_thumbs.dll"}}}'   # instaladores Windows
npx tauri build --target universal-apple-darwin --bundles app,dmg   # macOS universal (como no CI)
npx tauri build --bundles app                                        # macOS, só esta arquitetura (inclui a extensão das miniaturas)
rm -rf /Applications/Recorte.app && cp -R src-tauri/target/release/bundle/macos/Recorte.app /Applications/   # instalar no macOS
```

**Banco de ensaio da interface** (sem a app nativa): servir a pasta `app` e abrir
`/harness/harness.html`, por exemplo `python -m http.server 5178 --directory app`. A API do núcleo é
simulada em `harness/mock-tauri.js` e as imagens de exemplo são próprias.

> **Windows, caminhos longos:** se a pasta do projeto for muito funda, o `link.exe` falha com `LNK1104`.
> Use um `CARGO_TARGET_DIR` curto (por exemplo `C:\t\recorte`).
>
> **macOS:** o Rust vem do `rustup` do Homebrew (`/opt/homebrew/opt/rustup/bin` no `PATH`). Na primeira
> captura o sistema pede a permissão **Gravação do ecrã**; a rolagem e a seleção de elementos pedem a
> **Acessibilidade** e a gravação com som o **Microfone**. Instalar sempre **apagando a app antiga primeiro**:
> copiar por cima invalida a assinatura e o macOS mata os executáveis. Com a assinatura local, cada
> recompilação perde as permissões: `tccutil reset ScreenCapture pt.recorte.app` e voltar a dá-las.

## Teste manual num Mac (checklist)

1. Instalar o `.dmg` do CI (ou a compilação local, ver acima); abrir o Recorte (ícone na barra de menus, sem ícone na Dock).
2. Aceitar a permissão **Gravação do ecrã**; confirmar que o aviso do Estúdio desaparece depois de «Reiniciar o Recorte».
3. `⌘⇧2`: a seleção cobre o ecrã todo, **incluindo a barra de menus**; a lupa mostra píxeis nítidos (Retina).
4. Arrastar com `⌘` (16:9) e `⇧` (4:3); clique simples = janela.
5. A barra de captura **não aparece** nas capturas (sobrepor a barra à zona capturada).
6. Editor: desenhar, recortar, rodar, espelhar, exportar PNG/PDF, copiar e colar noutra app.
7. Biblioteca: a captura aparece com o nome da app; pesquisar; mover para o lixo.
8. Com dois monitores (de escalas diferentes, se possível): «Todos os ecrãs».
9. Captura com rolagem numa página longa do Safari e numa app nativa (dá a permissão **Acessibilidade**).
10. Seleção: passar o rato sobre botões e painéis de uma app nativa (realce do controlo; a roda sobe de nível).
11. Vídeo com **microfone** e **áudio do sistema** (macOS 15+ para o microfone); ouvir o MP4. Repetir em multipista.
12. Definições → Partilha → instalar a impressora; numa app, ⌘P → PDF → **Enviar para o Recorte**.
13. No Finder, um `.rcx` da biblioteca mostra a miniatura (e na barra de espaço do Quick Look).
14. Partilhar → Enviar por e-mail: abre uma mensagem no Mail com a imagem em anexo (não envia).

## Estrutura

```text
app/
├── ui/                       interface (módulos ES, sem bundler)
│   ├── studio.html           Estúdio (biblioteca + editor)
│   ├── hud.html              barra de captura (excluída das capturas)
│   ├── overlay.html          camada de seleção
│   ├── css/studio.css
│   └── js/ api.js · model.js · render.js · editor.js · library.js · settings.js · studio.js
├── harness/                  banco de ensaio da interface (não é empacotado)
└── src-tauri/src/
    ├── lib.rs                fluxo de captura, comandos, protocolo frame://, escritor único, autoteste
    ├── capture.rs            captura (xcap no Windows; ScreenCaptureKit no macOS), coordenadas, recorte, PNG rápido
    ├── sck.rs                macOS: ScreenCaptureKit (sRGB, HDR, janelas protegidas), thread principal
    ├── ax.rs                 macOS: Acessibilidade partilhada pela rolagem e pelos elementos da seleção
    ├── cursor.rs             cursor como imagem (Windows: GDI; macOS: NSCursor)
    ├── mf.rs                 MP4 H.264 + AAC (Windows: Media Foundation; macOS: AVFoundation)
    ├── document.rs           formato .rcx (ZIP + JSON + PNG), gravação atómica
    ├── library.rs            índice SQLite reconstruível, miniaturas, pesquisa, etiquetas
    ├── presets.rs            presets e definições (JSON)
    ├── export.rs             PNG/JPEG/WebP/BMP/TIFF/GIF/PDF (uma ou várias páginas, pesquisável)
    ├── steps.rs              modo passos: gancho de rato e janela sob o clique
    ├── slides.rs             vídeo a partir de imagens: linha temporal, transições, codificação
    ├── pan.rs                panorâmica manual (deslocamento nos dois eixos) e várias áreas
    ├── menus.rs              menus abertos no ecrã (menu em cascata)
    ├── fx.rs                 efeitos da gravação (cursor, cliques) e redução de ruído
    ├── upload.rs             FTP, SFTP, cofre de palavras-passe e histórico de partilhas
    ├── snagx.rs              importar .snagx (leitor clean-room)
    ├── printer.rs            impressora virtual (Windows: porta de ficheiro; macOS: serviço de PDF) e PDF → imagens
    └── thumbs.rs             registo das miniaturas no Explorador (DLL em app/thumbs)
app/thumbs-mac/               extensão de Quick Look das miniaturas no Finder (Swift; build.sh)
```
