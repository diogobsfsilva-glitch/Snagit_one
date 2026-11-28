# 06 — MVP

Código: [`app/`](../app/) (ramo `feat/mvp`). Âmbito: roteiro do MVP em `03` §12.
Estado: **funcional em Windows** (compilado, testes unitários, autoteste nativo e banco de ensaio da
interface). **macOS: compila e empacota no CI**, sem verificação de comportamento num Mac real.

> **Atualização (M6-B, [docs/08](08-v1.md) §9):** a paridade macOS foi feita e verificada num Mac
> (Apple Silicon, macOS 27, ecrã XDR): captura, cursor, OCR, rolagem, vídeo, áudio, elementos de UI,
> impressora virtual, HDR e miniaturas no Finder. As linhas abaixo marcadas com «→ M6-B» foram fechadas
> aí; o resto deste documento descreve o estado no fim do MVP.

## 1. Cobertura dos requisitos do MVP

✅ feito · 🟡 parcial · ⬜ por fazer

| Req. | Estado | Notas |
|---|---|---|
| PLT-01 núcleo comum + adaptadores | ✅ | só `cursor.rs` e as permissões têm código por SO |
| PLT-02 instaladores | 🟡 | NSIS/MSI e `.app`/`.dmg` universal gerados no CI. **Assinatura e notarização prontas no CI** e ativadas assim que existirem os segredos ([docs/07](07-assinatura.md)); **faltam os certificados** (decisão e custo do titular) |
| PLT-03 permissões macOS | ✅ | pedido no arranque + aviso no Estúdio com «Abrir definições» (painel Gravação do ecrã), «Verificar de novo» e «Reiniciar o Recorte»; *não testado num Mac* no MVP → testado no M6-B |
| PLT-04 convenções | ✅ | bandeja / barra de menus (`Accessory`), `Ctrl` vs `⌘`, atalhos sem colidir com ⌘⇧3/4/5 |
| PLT-05 escala | ✅ | captura em píxeis físicos; `pixelScale` e `dpi` guardados na página |
| PLT-06 formato idêntico | ✅ | `.rcx` sem caminhos absolutos nem dados do SO |
| CAP-01 região | ✅ | escurecimento, mira, lupa ×8, setas, Espaço/Enter, `F`, `M`, `Esc`, **Ctrl/⌘ = 16:9 e Shift = 4:3** durante o arrasto |
| CAP-02 janela | ✅ | janela de topo sob o cursor; no MVP **faltavam** os elementos de UI → feitos no v1 (Windows, M6-A) e no M6-B (macOS) |
| CAP-03 ecrã inteiro | ✅ | monitor sob o cursor e preset **«Todos os ecrãs»** (junta os monitores; com escalas diferentes amplia para a maior). Junção verificada por teste unitário; *a captura real só foi feita com um monitor ligado* |
| CAP-04 / 04b cursor | ✅ | **Windows**: cursor capturado à parte (alfa correto) e **editável**. **macOS → M6-B** (`NSCursor` com a captura pelo ScreenCaptureKit). No MVP estava adiado para o backend ScreenCaptureKit, porque a API clássica (`NSCursor.currentSystemCursor`) está obsoleta e a Apple avisa que vai passar a devolver sempre `nil` |
| CAP-08 atalhos globais | ✅ | definidos por preset, com deteção de atalho ocupado |
| CAP-09 área de transferência | ✅ | preset «→ área de transferência»; colar imagens no editor; **«Nova a partir da área de transferência»** (menu Capturar e bandeja) |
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
| RS-01 recortar/redimensionar/rodar | ✅ | recorte, rotação 90°, tamanho de saída e **espelhar na horizontal e na vertical** (só o fundo; as anotações mantêm-se legíveis), tudo não destrutivo |
| ST-01 estilos rápidos | ✅ | paleta, cor personalizada, até 8 estilos favoritos |
| FX-01/02 borda, sombra | ✅ | WYSIWYG no editor e na exportação |
| LIB-01/02/06 biblioteca | ✅ | pasta configurável, índice SQLite reconstruível, miniaturas, pesquisa, filtros, etiquetas, lixo recuperável, faixa de recentes |
| OUT-01 exportar | 🟡 | PNG, JPEG, WebP, PDF, TIFF, BMP, GIF; **SVG fica para v1** |
| OUT-02 copiar | ✅ | imagem composta para a área de transferência |
| PRE-01/03 presets | ✅ | modo (região, janela, ecrã, todos os ecrãs), atraso com contagem no HUD, cursor, copiar, abrir no Estúdio, **efeitos (borda, sombra)**, atalho |
| NF-03 privacidade | ✅ | sem telemetria; só o nome da app por omissão; título da janela opcional |
| NF-07 robustez | ✅ | gravação atómica + escritor único; autosave 0,7 s após cada alteração e também ao esconder, ao perder o foco e ao sair («Sair» espera pela gravação). Numa falha perde-se no máximo o último 0,7 s, e o ficheiro anterior fica sempre íntegro |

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
  interface foi recusado) e qualquer comportamento em macOS (este verificado depois, no M6-B).

## 4. Defeitos encontrados e corrigidos durante o MVP
1. Pânico no arranque: as janelas da configuração chamavam comandos antes de o estado ser registado → o
   estado passa a ser criado antes do `Builder`.
2. Recursos não encontrados: `convertFileSrc` codifica `/` como `%2F` → o protocolo descodifica o caminho (com teste).
3. Zoom «−6 %» ao abrir: o ajuste era calculado com a vista oculta → mostrar primeiro e recalcular ao redimensionar.
4. Amostra de cor selecionada sem cor (especificidade CSS), datas com maiúsculas a mais, faixa de recentes a piscar a cada autosave.
5. Teste do PDF com offsets errados (texto em vez de bytes).
6. **Na seleção, o retângulo não aparecia durante o arrasto** (defeito herdado do protótipo; só a lupa mostrava as dimensões). Corrigido ao implementar as proporções fixas e verificado no banco de ensaio.

## 5. Fecho das lacunas (2.ª iteração)

Fechadas: CAP-01 (16:9/4:3), CAP-03 (todos os ecrãs), CAP-09 (nova a partir da área de transferência),
RS-01 (espelhar), PRE-01 (efeitos por preset), PLT-03 (guia de permissões), NF-07 (gravação ao
esconder/sair), PLT-02 preparado (assinatura condicionada aos segredos). Testes do núcleo: **14**.
Autoteste nativo: 3 ciclos de região + 1 de todos os ecrãs, 4 `.rcx` gravados, indexados e reabertos.

## 6. O que fica em aberto (e porquê)

| Item | Porquê | Próximo passo |
|---|---|---|
| Testar num Mac | não há Mac neste ambiente | **feito no M6-B** (autoteste completo num Mac Apple Silicon) |
| Certificados de assinatura | exigem contas pagas (Apple Developer; certificado de código ou Azure Trusted Signing) | criar os segredos de [docs/07](07-assinatura.md) |
| Cursor no macOS + backends nativos | o caminho suportado é o ScreenCaptureKit (`showsCursor`); no Windows, WGC/DXGI | **macOS feito no M6-B** (`sck.rs` atrás de `capture.rs`); no Windows continua o xcap |
| CAP-02 elementos de UI | exige enumerar UI Automation/Accessibility antes de congelar o ecrã | **feito** (v1 M6-A no Windows, M6-B no macOS) |
| TL-04 texto com vários estilos na mesma caixa | requer um editor de texto rico na tela | v1 |
| OUT-01 SVG | previsto para v1 na especificação | **feito** (v1 M6-A) |
