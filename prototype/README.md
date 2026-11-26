# Protótipo técnico — Recorte

Passo 0 do roteiro (`docs/03-especificacao-funcional.md` §12): validar a pilha **Rust + Tauri 2** em
**Windows e macOS** para o caminho crítico da app. Os resultados estão em
[`docs/05-prototipo-tecnico.md`](../docs/05-prototipo-tecnico.md).

O que faz:

* **Barra de captura (HUD)** sempre visível (Região · Janela · Ecrã), **excluída das capturas**
  (`contentProtected` → `WDA_EXCLUDEFROMCAPTURE` no Windows, `NSWindow.sharingType = none` no macOS).
* **Atalhos globais**: `Ctrl+Shift+2` / `⌘⇧2` (região) e `Ctrl+Shift+1` / `⌘⇧1` (janela). Menu na bandeja
  ou na barra de menus.
* **Camada de seleção** sobre o ecrã congelado: escurecimento, mira, lupa ×8, realce da janela sob o
  cursor (um clique simples seleciona-a), arrastar para selecionar, setas (1 px; Shift = 10 px), Espaço/Enter,
  `F` ecrã inteiro, `M` lupa, `Esc` cancelar.
* **Autosave** da captura em `Documentos/Recorte/AAAA-MM-DD_hh-mm-ss.png` + `.json` (metadados mínimos).
* **Editor mínimo** em canvas: seta, retângulo, realce, texto, desfazer/refazer, exportar PNG, copiar.
  Mostra o tempo de render e as latências de cada captura.
* **Autoteste** (`--selftest`): verifica a exclusão do HUD (com uma janela de controlo sem proteção) e
  corre 3 ciclos completos de captura → seleção → editor, a medir cada fase. Apaga os ficheiros que criou.

## Requisitos

* Rust estável (MSVC no Windows), Node 20+ (só para a CLI do Tauri).
* Windows 10/11 com WebView2; macOS 13+ (Xcode Command Line Tools).

## Comandos

```bash
cd prototype
npm ci                                   # CLI do Tauri
npm run dev                              # modo de desenvolvimento
npm run selftest                         # autoteste; relatório em %TEMP%/recorte-selftest.json ($TMPDIR no macOS)
npx tauri build --bundles nsis           # instalador Windows
npx tauri build --target universal-apple-darwin --bundles app,dmg   # macOS (universal)
cargo test --manifest-path src-tauri/Cargo.toml --lib               # testes unitários
```

> **Windows — caminhos longos:** se a pasta do projeto tiver um caminho muito comprido, o `link.exe` falha
> com `LNK1104` (limite de 260 caracteres). Define `CARGO_TARGET_DIR` para um caminho curto
> (por exemplo `C:\t\recorte`).

> **macOS:** na primeira captura o sistema pede a permissão **Gravação do ecrã**
> (Definições do Sistema → Privacidade e segurança). Sem ela, a captura mostra só o fundo.

## Estrutura

```text
prototype/
├── package.json            CLI do Tauri
├── ui/                     páginas (sem bundler): hud.html, overlay.html, editor.html
└── src-tauri/
    ├── tauri.conf.json     janelas (hud protegida, overlay e editor pré-criados e ocultos)
    ├── capabilities/       permissões das páginas
    └── src/
        ├── lib.rs          pipeline, comandos, protocolo frame://, atalhos, bandeja, autoteste
        └── capture.rs      captura (xcap), normalização de coordenadas, recorte, testes
```

Ícone original (marcas de recorte), gerado para este projeto.
