# 05 — Protótipo técnico (Fase 2, passo 0)

Código original no ramo `feat/prototipo-tecnico` (pasta `prototype/`); evoluiu para [`app/`](../app/) no MVP (`docs/06-mvp.md`).
Objetivo (`03` §12, passo 0): validar a pilha **Rust + Tauri 2** no caminho crítico da app, em
**Windows e macOS**, antes de construir o MVP.

## 1. O que foi construído

| Requisito da especificação | No protótipo |
|---|---|
| CAP-08 atalhos globais | `Ctrl/⌘+Shift+2` (região), `Ctrl/⌘+Shift+1` (janela), via `tauri-plugin-global-shortcut` |
| CAP-01 seleção de região | camada por cima do ecrã congelado: escurecimento, mira, lupa ×8 com coordenadas, setas (1/10 px), Espaço/Enter, `F`, `M`, `Esc` |
| CAP-02 janela sob o cursor | realce da janela de topo (enumerada em ordem Z, sem as janelas da própria app); um clique seleciona-a |
| CAP-03 ecrã inteiro | menu da bandeja, botão do HUD e tecla `F` |
| CAP-10b exclusão do HUD | janela `hud` com `contentProtected` (Windows: `WDA_EXCLUDEFROMCAPTURE`; macOS: `sharingType = none`) |
| PLT-03 permissões macOS | `CGPreflightScreenCaptureAccess` / `CGRequestScreenCaptureAccess` no arranque e aviso no HUD |
| PLT-04 convenções | bandeja no Windows; barra de menus e `ActivationPolicy::Accessory` no macOS; `⌘` vs `Ctrl` |
| PLT-05 escala | coordenadas do `xcap` normalizadas para píxeis da imagem (`escala = largura da imagem ÷ largura do monitor`) |
| DOC-02b autosave | `Documentos/Recorte/AAAA-MM-DD_hh-mm-ss.png` + `.json`, gravado numa thread de fundo |
| Editor (subconjunto de TL/DOC) | canvas com seta, retângulo, realce, texto, desfazer/refazer, exportar PNG (diálogo nativo), copiar |
| NF-01 latência | medida em cada fase e mostrada no HUD e no editor; autoteste com relatório JSON |

Arquitetura: a `overlay` e o `editor` são **janelas pré-criadas e ocultas** (como a original pré-arranca o
editor, RT01). A captura corre numa thread própria. A imagem chega às páginas por um protocolo
personalizado `frame://` (sem base64 no IPC). O recorte final é feito em Rust, à resolução física.

## 2. Resultados medidos — Windows 11 (monitor 3840×2160, 125%)

Autoteste `--selftest` (relatório no ramo `feat/prototipo-tecnico`, `prototype/selftest-windows.json`):

| Verificação | Resultado |
|---|---|
| HUD protegido ausente da captura | **0 %** de píxeis magenta na zona do HUD (controlo sem proteção: **94 %**). **Passa.** |
| 3 ciclos atalho → seleção → editor | **Passa**; ficheiro gravado na biblioteca; limpeza no fim |
| Atalhos globais registados | Ctrl+Shift+2 e Ctrl+Shift+1: **sim** |
| Testes unitários (recorte, limites, deteção de magenta) | 3/3 |

Latências (ms, ciclos «a quente»; variam com o conteúdo do ecrã):

| Fase | 1.ª versão (RGBA em bruto) | Versão final (PNG rápido) |
|---|---|---|
| Captura do monitor 4K (`xcap`) | 117–138 | 45–110 |
| Transferência + descodificação na camada de seleção | 320–370 | 50–155 |
| **Gatilho → seleção visível** | **490–530** | **130–320** |
| Confirmação → editor visível | 130–170 | 40–80 |

### Descobertas
1. **O gargalo do Tauri/WebView2 é a transferência de imagens grandes**: um RGBA 4K (33 MB) pelo
   protocolo personalizado chega a ~100 MB/s. Codificar em **PNG rápido** no Rust (filtro *Sub*,
   compressão *Fast*) e descodificar no browser com `createImageBitmap` (fora da thread principal)
   reduziu a transferência ~6×, porque as capturas de ecrã comprimem muito. O tempo depende do conteúdo:
   uma fotografia em ecrã inteiro comprime menos.
2. **O NF-01 (< 150 ms até à seleção) é atingido só com ecrãs simples.** Com conteúdo denso fica em
   200–320 ms. Caminhos para o MVP, por ordem de custo:
   a. mostrar primeiro uma pré-visualização à resolução lógica e trocar pela imagem completa logo a seguir
      (a lupa e o recorte final continuam a usar a imagem completa em Rust);
   b. trocar o backend de captura do `xcap` (GDI/BitBlt no Windows) por **Windows.Graphics.Capture/DXGI**
      (moldura já na GPU) e por **ScreenCaptureKit** no macOS;
   c. desenhar a camada de seleção **nativamente** (janela própria com `wgpu`), deixando o WebView só para
      o editor. Elimina a transferência mas duplica a UI. Só se a) e b) não chegarem.
3. A **exclusão do HUD funciona com uma única opção do Tauri** (`contentProtected`) e já é visível ao
   `BitBlt` usado pelo `xcap`. Valida o CAP-10b sem código específico de plataforma.
4. **Caminhos longos no Windows**: com o projeto numa pasta muito funda, o `link.exe` falha (`LNK1104`,
   limite de 260 caracteres). O CI não é afetado. Em desenvolvimento local, usar `CARGO_TARGET_DIR` curto.
5. O `xcap` no macOS usa `CGWindowListCreateImage`, API **obsoleta** desde o macOS 14. Nas versões
   recentes, as apps que usam captura «legada» recebem avisos periódicos de confirmação do sistema. Serve para o protótipo, mas **não para o produto**:
   o MVP precisa de um adaptador ScreenCaptureKit próprio (ver `03` §0).

## 3. Resultado no CI (GitHub Actions, execução 45883682105)

| Job | Compilação | Pacotes | Autoteste |
|---|---|---|---|
| `windows-latest` | ✅ | ✅ instalador NSIS | ✅ HUD 0 % vs controlo 93 %; seleção visível 63–117 ms; editor 32–70 ms |
| `macos-latest` (universal arm64 + x86_64) | ✅ (inclui `CGPreflightScreenCaptureAccess` e `set_simple_fullscreen`) | ✅ `.app` e `.dmg` (6,4 MiB) | não corre (sem permissão de Gravação do ecrã no runner) |

Os dois jobs ficaram marcados como falhados **só** no passo de envio de artefactos: a quota de
armazenamento de artefactos da conta GitHub está cheia. No MVP, o envio passou a acontecer apenas em
execuções manuais, com retenção de 3 dias. No macOS fica assim validada a **compilação e o empacotamento**,
não o comportamento.

## 4. Decisão recomendada

**Manter Rust + Tauri 2** para o MVP. O caminho crítico (atalho → captura → seleção → editor) cabe em
~130–320 ms com o transporte PNG, a exclusão do HUD funciona nos dois sistemas com a mesma opção e o
código específico de plataforma ficou isolado. Condições para o MVP:
1. backend de captura próprio (WGC/DXGI no Windows; ScreenCaptureKit no macOS) atrás da interface de `capture.rs`;
2. pré-visualização progressiva na camada de seleção (descoberta 2a), com meta de < 150 ms;
3. validação manual no macOS (Apple Silicon) da seleção em ecrã Retina, da exclusão do HUD e do pedido de permissão;
4. testes de captura com monitores múltiplos e escalas diferentes.

## 5. Não coberto pelo protótipo (fora do âmbito do passo 0)
Gravação de vídeo, rolagem, OCR, efeitos, modelos, biblioteca com índice, formato `.rcx` completo,
instaladores assinados e notarizados.
