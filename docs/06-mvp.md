# 06 — MVP

Código: [`app/`](../app/) (ramo `feat/mvp`). Âmbito: roteiro do MVP em `03` §12.
Estado: **funcional em Windows** (compilado, testes unitários, autoteste nativo e banco de ensaio da
interface). **macOS: compila e empacota no CI**, sem verificação de comportamento num Mac real.

## 1. Cobertura dos requisitos do MVP

✅ feito · 🟡 parcial · ⬜ por fazer

| Req. | Estado | Notas |
|---|---|---|
| PLT-01 núcleo comum + adaptadores | ✅ | só `cursor.rs` e as permissões têm código por SO |
| PLT-02 instaladores | 🟡 | NSIS/MSI (Windows) e `.app`/`.dmg` universal (macOS) gerados no CI; **sem assinatura nem notarização** (precisam de certificados) |
| PLT-03 permissões macOS | 🟡 | Gravação do ecrã verificada e pedida no arranque, com aviso no HUD; ainda sem *onboarding* guiado |
| PLT-04 convenções | ✅ | bandeja / barra de menus (`Accessory`), `Ctrl` vs `⌘`, atalhos sem colidir com ⌘⇧3/4/5 |
| PLT-05 escala | ✅ | captura em píxeis físicos; `pixelScale` e `dpi` guardados na página |
| PLT-06 formato idêntico | ✅ | `.rcx` sem caminhos absolutos nem dados do SO |
| CAP-01 região | 🟡 | escurecimento, mira, lupa ×8, setas, Espaço/Enter, `F`, `M`, `Esc`; **falta** fixar 16:9/4:3 |
| CAP-02 janela | 🟡 | janela de topo sob o cursor; **faltam** elementos de UI (UI Automation/Accessibility) |
| CAP-03 ecrã inteiro | 🟡 | monitor sob o cursor; **falta** «todos os monitores» |
| CAP-04 / 04b cursor | 🟡 | **Windows**: cursor capturado à parte (alfa correto) e **editável** no documento; **macOS: por fazer** |
| CAP-08 atalhos globais | ✅ | definidos por preset, com deteção de atalho ocupado |
| CAP-09 área de transferência | 🟡 | preset «→ área de transferência»; colar imagens no editor; **falta** «importar da área de transferência» como captura nova |
| CAP-10b HUD excluído | ✅ | verificado pelo autoteste (0 % vs 94–99 % no controlo), também no runner do CI |
| DOC-01 modelo | ✅ | uma página por documento (várias páginas: v1) |
| DOC-02 não destrutivo | ✅ | objetos, efeitos, recorte, rotação e tamanho de saída são parâmetros; o fundo original nunca é alterado |
| DOC-02b autosave | ✅ | captura gravada logo; edições gravadas 0,7 s depois da última alteração; escritor único e gravação atómica |
| DOC-05 desfazer/refazer | ✅ | 200 níveis por documento aberto |
| TL-01/02 seta, linha | ✅ | pontas →, ↔, sem; tracejado; Shift = 45° (sem curva Bézier) |
| TL-03 formas | ✅ | retângulo (cantos), elipse, preenchimento, Shift = quadrado/círculo |
| TL-04 texto | 🟡 | fundo, contorno, alinhamento, quebra por largura, verificação ortográfica do sistema; **um só estilo por caixa** |
| TL-06 realce | ✅ | |
| TL-07 ocultar | ✅ | pixelizar, desfocar (sem `ctx.filter`, compatível com WKWebView), sólido |
| TL-09 passos | ✅ | três sequências, renumeração automática |
| TL-11 imagem | ✅ | inserir ficheiro ou colar |
| RS-01 recortar/redimensionar/rodar | 🟡 | recorte, rotação 90° e tamanho de saída; **falta** espelhar |
| ST-01 estilos rápidos | ✅ | paleta, cor personalizada, até 8 estilos favoritos |
| FX-01/02 borda, sombra | ✅ | WYSIWYG no editor e na exportação |
| LIB-01/02/06 biblioteca | ✅ | pasta configurável, índice SQLite reconstruível, miniaturas, pesquisa, filtros, etiquetas, lixo recuperável, faixa de recentes |
| OUT-01 exportar | 🟡 | PNG, JPEG, WebP, PDF, TIFF, BMP, GIF; **SVG fica para v1** |
| OUT-02 copiar | ✅ | imagem composta para a área de transferência |
| PRE-01/03 presets | 🟡 | modo, atraso (com contagem no HUD), cursor, copiar, abrir no Estúdio, atalho; **o esquema aceita efeitos por preset, mas ainda não há UI para os editar** |
| NF-03 privacidade | ✅ | sem telemetria; só o nome da app por omissão; título da janela opcional |
| NF-07 robustez | 🟡 | gravação atómica e escritor único; **falta** recuperação após falha a meio de uma edição |

## 2. Medições (Windows 11, monitor 3840×2160 a 125 %, autoteste «a quente»)

| Fase | Tempo |
|---|---|
| Gatilho → imagem em memória (inclui cursor) | ~45–55 ms |
| Gatilho → seleção visível | **~90–100 ms** (alvo NF-01: < 150 ms ✅ com este conteúdo) |
| Confirmação → documento criado | ~15–25 ms (a gravação em disco corre em fundo) |
| Confirmação → Estúdio visível com a captura | **~30–40 ms** |

Relatório completo: [`app/selftest-windows.json`](../app/selftest-windows.json).

## 3. Verificação
* **Testes unitários (12)**: recorte e limites, deteção de magenta, documento `.rcx` (ida e volta, cursor,
  recolha de recursos sem uso, sem ficheiros temporários), nomes de recursos seguros, biblioteca
  (indexação, pesquisa, etiquetas, remoção), presets (valores por omissão, validação de atalhos),
  exportação (7 formatos, JPEG sem transparência, PDF com xref válida), descodificação de caminhos.
* **Autoteste nativo** (`--selftest`): exclusão do HUD, 3 ciclos completos com latências, 3 `.rcx`
  gravados, indexados e reabertos; usa pastas temporárias e apaga-as no fim.
* **Banco de ensaio da interface** (`app/harness/`): a mesma interface com a API simulada. Verificados
  visualmente: tela e renderização dos objetos, criação de retângulos, passos e texto, painel de
  propriedades, recorte não destrutivo, rotação, desfazer, biblioteca agrupada por dia com filtros,
  diálogo de presets e autosave com *debounce*, sem erros de consola.
* **Não verificado:** a interação completa na app nativa com o rato no ecrã real (o controlo da
  interface foi recusado) e qualquer comportamento em macOS.

## 4. Defeitos encontrados e corrigidos durante o MVP
1. Pânico no arranque: as janelas da configuração chamavam comandos antes de o estado ser registado → o
   estado passa a ser criado antes do `Builder`.
2. Recursos não encontrados: `convertFileSrc` codifica `/` como `%2F` → o protocolo descodifica o caminho (com teste).
3. Zoom «−6 %» ao abrir: o ajuste era calculado com a vista oculta → mostrar primeiro e recalcular ao redimensionar.
4. Amostra de cor selecionada sem cor (especificidade CSS), datas com maiúsculas a mais, faixa de recentes a piscar a cada autosave.
5. Teste do PDF com offsets errados (texto em vez de bytes).

## 5. Próximos passos (para fechar o MVP e passar a v1)
1. **Testar num Mac** (Apple Silicon): seleção em Retina, exclusão do HUD, permissão, atalhos, exportação.
2. Backends de captura nativos (Windows.Graphics.Capture/DXGI; ScreenCaptureKit) e cursor no macOS.
3. Assinatura (Authenticode) e notarização (Developer ID) dos instaladores.
4. Lacunas 🟡 acima, sobretudo: 16:9/4:3, todos os monitores, efeitos por preset na UI, espelhar, importar da área de transferência.
5. Depois, v1: vídeo, rolagem, OCR, modelos, temas.
