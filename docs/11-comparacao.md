# 11 — Comparação com o site público da ferramenta original (novembro de 2026)

Objetivo: confrontar o que o fabricante da ferramenta original anuncia hoje no seu site com a
especificação (`03`), com o levantamento da versão instalada (`01`) e com o que o Recorte faz, para
propor melhorias e correções. Descrições por palavras nossas (clean-room): não se copiam textos,
imagens nem nomes de funcionalidades; o nome do produto só aparece nas fontes.

## 0. Fontes e método

Páginas públicas consultadas a 28/11/2026, sem iniciar sessão:

| Página | Conteúdo usado |
|---|---|
| `techsmith.com/snagit/` | posicionamento, destaques, formatos, perguntas frequentes |
| `techsmith.com/snagit/features/` | lista completa de funcionalidades por área, com as exclusivas de cada sistema |
| `techsmith.com/snagit/whats-new/` (páginas 1–2) | novidades e correções de 2024.1 a 2026.1 |
| `techsmith.com/snagit/system-requirements/` | requisitos de Windows e macOS |
| `techsmith.com/learn/tutorials/snagit/` | índice dos tutoriais em vídeo (títulos, temas, durações) |
| tutoriais «step-capture-outputs», «scrolling-capture», «speed-up-snagit-workflow» | saídas do guia de passos, modos de rolagem, personalização |
| páginas de funcionalidade «step-recorder» e «smart-redact» | resumo do comportamento |

**Limite:** os vídeos dos tutoriais não foram vistos (só os títulos, as durações e o texto das páginas).
O que se afirma sobre a original vem do texto público; nada foi ensaiado nela para este documento.

## 1. Resumo

- **A lista pública já está quase toda coberta.** A tabela de funcionalidades da especificação (`03`
  §13) foi construída a partir desta mesma lista, e o Recorte implementa a grande maioria em Windows e
  macOS, tudo local, sem conta nem IA.
- **Onde o Recorte vai além do anunciado:** a impressora virtual, o destaque e a seleção de elementos de
  interface funcionam nos dois sistemas (a original anuncia-os só num); deteção de dados pessoais
  portugueses (NIF, NISS, IBAN com dígito de controlo); formato de documento aberto e igual nos dois
  sistemas.
- **Correções ao nosso próprio estado (§2):** o modo passos e a captura de menus em cascata **não
  existem no macOS** (o M6-B ficou incompleto nestes dois pontos), e três requisitos da v1 nunca foram
  feitos nem registados como em falta (intervalo, dimensões exatas, cortar fora).
- **A direção da original em 2025–2026** é o guia de passos como produto central: exportação editável
  para processadores de texto e apresentações, anotações presas aos passos, cursor editável no guia.
  É onde estão as melhorias com mais valor (§5).
- **O resto das novidades** depende de nuvem, IA ou do ecossistema de vídeo do fabricante e fica fora,
  coerente com as decisões já tomadas (nuvem, partilha por link, fundo da webcam).

## 2. Correções ao estado do Recorte

| Ponto | O que estava registado | Real | Proposta |
|---|---|---|---|
| Modo passos (STP-01) no macOS | M6-B «feito» | `steps.rs` só tinha Windows (gancho de rato `WH_MOUSE_LL`); no macOS devolvia «ainda não disponível» | **resolvido (P1)**: `CGEventTap`, ensaiado no autoteste |
| Menus em cascata (CAP-06) no macOS | M6-B «feito» | `menus.rs` só tinha Windows; no macOS a lista de menus vinha vazia | **resolvido (P1)**: camada dos menus pelo ScreenCaptureKit |
| CAP-05 intervalo (captura periódica) | requisito v1 | as predefinições só tinham atraso (`delay_sec`) | **resolvido (P5)**: repetir a cada N s, K vezes (`docs/08` §10) |
| CAP-13 dimensões exatas | requisito v1 | só proporções 16:9 e 4:3 com teclas | **resolvido (P5)**: tamanho fixo na predefinição |
| RS-03 cortar fora | requisito v1 | não havia ferramenta para tirar uma faixa e juntar as partes | **resolvido (P5)**: ferramenta «Cortar fora» com junção sem marca, ondulada ou rasgada |
| Imagem da webcam e várias áreas / panorâmica no macOS | não referidos | o código é comum, mas o autoteste só os ensaia no Windows | ensaio à mão |

## 3. Comparação por área

Legenda: ✅ igual ou melhor · 🟡 parcial · ⬜ em falta · ⛔ fora de âmbito por decisão.

### Captura

| Funcionalidade (descrição nossa) | Original | Recorte |
|---|---|---|
| Região, janela, ecrã, todos os ecrãs | ambos | ✅ |
| Atraso | ambos | ✅ |
| Captura periódica | só Windows | ✅ nos dois (P5) |
| Dimensões exatas / tamanho fixo | ambos | ✅ (P5) |
| Rolagem automática e manual | ambos | ✅ automática (UIA/AX e roda) e panorâmica manual |
| Menus e elementos de interface | menus nos dois; elementos só Windows | ✅ nos dois |
| Várias áreas numa captura | só Windows | ✅ Windows; macOS por ensaiar |
| Imagem da webcam | só macOS | ✅ Windows; macOS por ensaiar |
| Impressora virtual | só Windows (e não em Windows ARM) | ✅ Windows e macOS |
| Cursor como objeto editável | ambos | ✅ |
| Predefinições com atalhos | ambos | ✅ |
| Guia de passos a partir dos cliques | ambos | ✅ nos dois |

### Guia de passos (a área que mais evoluiu na original)

| Funcionalidade | Original | Recorte |
|---|---|---|
| Um passo por clique, numerado | ✅ | ✅ |
| Texto do passo preenchido automaticamente | sim (o modelo aceita textos longos) | ✅ (P3) a partir do elemento clicado; editável |
| Cursor editável dentro do guia | sim (2025.3) | ✅ com «Cursor» ligado no preset, o ponteiro entra em cada passo como objeto editável (o número afasta-se da ponta); desligado, os passos ficam sem cursor |
| Anotações presas à secção, acompanham reordenar/apagar | sim (2025.2, Windows) | ✅ no documento de passos cada passo é uma página; o guia criado a partir dele guarda a estrutura e «Editar guia…» reabre-o (textos, imagens, ↑ ↓, apagar): as anotações feitas sobre o guia seguem a secção onde estão e as de uma secção apagada saem |
| Exportar PDF | sim | ✅ (também pesquisável) |
| Exportar HTML | sim | ✅ autónomo, imagens embutidas |
| Exportar Markdown | sim | ✅ (P2) |
| Exportar Word / Pages editável | sim | ✅ Word (P2); o Pages abre o mesmo ficheiro (não ensaiado) |
| Exportar PowerPoint / Keynote, um diapositivo por passo | sim (2026.1) | ✅ PowerPoint (P2); o Keynote abre o mesmo ficheiro (não ensaiado) |
| Guia → vídeo | sim (editor de vídeo do fabricante) | ✅ «Vídeo do guia» corta o guia criado numa abertura e num diapositivo por passo (16:9 no mínimo, com as anotações) e abre o «vídeo a partir de imagens» (durações, transição, narração) |

### Edição e anotação

| Funcionalidade | Original | Recorte |
|---|---|---|
| Setas, balões, formas, passos, carimbos, lupa, desfocar | ✅ | ✅ |
| Destaque (escurecer/desfocar o resto) | só macOS | ✅ nos dois |
| Informações da captura (app, data) | ✅ | ✅ legenda pré-preenchida |
| Modelos | ✅ (biblioteca online) | ✅ locais, importar/exportar |
| Estilos rápidos e temas da equipa | ✅ | ✅ temas (importar/exportar JSON) e favoritos |
| Ocultação automática de dados | endereços, cartões, datas, emails, rostos, IP, telefones, números de segurança social, URL; escolher ocultar/desfocar/pixelizar; procurar o mesmo noutras capturas (2026.0, macOS) | ✅ (P4) cartões, datas, emails, rostos, IP, telefones, URL, **NIF, NISS, IBAN, moradas**; estilo à escolha; várias capturas de uma vez na biblioteca |
| Reconhecer, copiar e editar texto | ✅ | ✅ |
| Mover elementos de interface | ✅ | ✅ «mover inteligente» |
| Simplificar | ✅ | ✅ |
| Cortar fora com junção | ✅ | ✅ (P5) |
| Bordas e arestas | ✅ | ✅ |
| Remover fundo | ✅ (com IA no macOS) | ✅ no macOS, «Recortar o motivo» pelo Vision no dispositivo (macOS 14+, nada é enviado); no Windows só o de interfaces (cor ligada às margens) |
| Lote | ✅ | ✅ |

### Vídeo

| Funcionalidade | Original | Recorte |
|---|---|---|
| Ecrã, microfone, som do sistema | ✅ | ✅ (macOS: microfone 15+, som por ensaiar à mão) |
| Webcam em picture-in-picture, forma, trocar ecrã/câmara | ✅ | ✅ |
| Moldura da webcam personalizável | macOS (2025.4) | ✅ cor e espessura (0 a 12 px) na barra de gravação; também na multipista (P9) |
| Desfocar / substituir o fundo da webcam | macOS, com IA | ⛔ adiado (VID-10) |
| Realce do cursor, cliques animados, desenhar a gravar | ✅ | ✅ |
| Redução de ruído | ✅ (IA, em tempo real) | ✅ processamento de sinal clássico |
| Multipista e editar o cursor depois | ✅ (no editor de vídeo do fabricante) | ✅ dentro da própria app |
| Cortar, juntar, GIF, fotograma, vídeo de imagens | ✅ | ✅ |

### Biblioteca, formatos e partilha

| Funcionalidade | Original | Recorte |
|---|---|---|
| Biblioteca, pesquisa, filtros (data, app, site), etiquetas | ✅ | ✅ |
| Mesmo ficheiro nos dois sistemas | ✅ | ✅ |
| PNG, JPG, HEIF, TIFF, GIF, BMP, WebP, PDF, MP4 | ✅ | ✅ (e SVG) |
| ICO, PSD, TGA e formatos antigos do Windows | ✅ (Windows) | ⬜ baixo valor |
| Office, Teams, Slack, Dropbox, Google Drive, OneDrive | ✅ | 🟡 e-mail, FTP/SFTP e pasta; nuvem ⛔ (OUT-07) |
| Link de partilha, comentários, coleções, legendas e capítulos com IA | ✅ (serviço do fabricante) | ⛔ (SHR-01) |
| Biblioteca numa pasta sincronizada (OneDrive, Dropbox) | corrigido em 2025.3 | ✅ escrita atómica que repete a troca se o cliente tiver o ficheiro aberto, temporários órfãos apagados, ficheiros meio descarregados ignorados até ficarem completos (P6); falta o ensaio numa pasta real |

### Plataforma e empresa

| Ponto | Original | Recorte |
|---|---|---|
| Windows | 10 22H2+, 11 (também ARM), Server 2016–2025; requer .NET e WebView2 | 10/11 x64 (WebView2); ARM64 previsto na especificação, mas o CI só compila x64 |
| macOS | 15 Sequoia ou posterior | **14 Sonoma ou posterior** (mais largo) |
| Ferramenta de implementação (desligar vídeo, partilhas, opções de instalação) | ✅ | ✅ `policy.json` (P7, `docs/08` §11); sem MDM nem GPO |
| Acessibilidade (nomes para leitores de ecrã) e ajuda sem internet | melhorados em 2025.3 | ✅ nomes e estados em todas as janelas (`ui/js/a11y.js`), ajuda local em pt-PT e en-US (`ui/help.html`, F1) (P8) |

## 4. Novidades da original desde a versão analisada

| Quando | Novidade (descrição nossa) | Avaliação |
|---|---|---|
| 2025.0 | guia de passos; ocultação automática; redução de ruído com IA; fundo virtual da webcam; remover fundo de fotografias | passos e ocultação feitos; o resto depende de IA ⛔ |
| 2025.0 | partilha com um clique para OneDrive empresarial e Google Drive, configurável pela empresa | nuvem ⛔ |
| 2025.2 | anotações presas às secções do guia | P1/P2 |
| 2025.3 | cursor editável no guia; guia para Word; vários ficheiros de uma vez para o editor de vídeo | P2; o envio para o editor de vídeo não se aplica |
| 2025.4 | moldura da webcam; recursos (carimbos, modelos, temas) dentro da app; imagens para o editor de vídeo online | P9; recursos online ⛔ |
| 2026.0 | ocultação: procurar o mesmo conteúdo noutras capturas | P4 |
| 2026.1 | guia para PowerPoint, um diapositivo editável por passo; gravações abertas no editor de vídeo | P2; o editor de vídeo não se aplica |

As correções publicadas também apontam para riscos a ensaiar aqui: gravar a biblioteca numa pasta
sincronizada, sair a meio de uma gravação automática, o cursor a aparecer nos passos com «capturar
cursor» desligado, falhas com monitores HDR e o cursor capturado com um bocado do fundo.

Feito na P6: a pasta sincronizada (acima); sair a meio (o «Sair», o Cmd+Q e o fim da sessão param e
guardam a gravação, os passos e a captura periódica antes de fechar; ensaio `quit_while_recording` no
autoteste); HDR (infinito, NaN e negativos no FP16 sem píxeis pretos; teste `valores_extremos`). Os passos
não têm este risco: a imagem do passo é capturada sem cursor (o ScreenCaptureKit captura sem ele) e o
ponteiro só entra como objeto à parte quando o preset tem «Cursor» ligado.

### Anotações (página de funcionalidades da original, novembro de 2026)

Setas, balões, passos, carimbos, lupa, modelos, estilos favoritos e temas já existiam. Completados:
formas com triângulo, estrela e polígono desenhado ponto a ponto (`pts` em frações da caixa do
retângulo); destaque com «Desfocar à volta» (sozinho ou com o escurecer); informações da captura com o
título da janela, o URL (só se as definições de privacidade os guardaram) e o sistema (`source.os`,
com a versão no macOS e só o nome no Windows).

### Restantes secções (mesma página)

Tudo o resto existe, salvo o que está adiado por decisão (fundo da webcam VID-10, nuvem OUT-07, link de
partilha SHR-01, IA). Completado: a biblioteca filtra por período (hoje, 7 dias, este mês, mais antigas)
e por site (anfitrião do URL guardado), e ordena por data ou por nome. Não se exporta `.snagx` (só se
importa): o `.rcx` já serve os dois sistemas.

### Tutoriais «Capture, Edit & Share an Image» e «Capture Your Screen»

Completados: preset **Tudo-em-um** (seleciona-se a área e só depois se escolhe Imagem, Vídeo ou
Rolagem, teclas I/V/R; sem Vídeo quando a política o desliga); **valor do passo escrito à mão** (duplo
clique ou campo «Valor»; os passos seguintes continuam a partir dele); **«Apagar»** em retângulo, oval,
polígono ou mão livre. Corrigido de caminho: as zonas apagadas desapareciam na exportação SVG.

Feitas depois (P11–P13): destino automático por preset (cópia PNG/JPG/MP4 numa pasta, com o nome a partir
de {data}, {hora} e {app}, e/ou envio FTP/SFTP; a imagem vai sem os efeitos do preset, como a cópia para a
área de transferência); opções rápidas na barra de captura (cursor, copiar, Estúdio, 5 s) para o botão
principal, que passa a ser o Tudo-em-um; atalho do Tudo-em-um por omissão (Print Screen / ⌃⇧C), que fica sem
atalho se esse já estiver noutro preset.

### Análise da app instalada (versão 2027.0.1, macOS, novembro de 2026)

Só estrutura e metadados do pacote, sem a abrir nem descompilar código: `Info.plist`, `Frameworks/`,
`PlugIns/`, os nomes dos painéis em `Resources/Base.lproj/` e as dicas por ferramenta em
`Resources/VideoTooltipHTML/`. Nada foi copiado. O que **falta** no Recorte (o resto já existe):

| Na original (onde se vê) | Recorte |
|---|---|
| Ferramenta **Seleção** em retângulo, oval, polígono ou mão livre: mover, copiar ou apagar píxeis, imagem redonda (`ShapeSelectionToolProperties`, `selection-tool`) | ✅ ferramenta «Seleção» (Q): retângulo, oval, polígono, mão livre; mover, duplicar, copiar, apagar (preencher ou transparente), recortar à seleção (P14) |
| **Varinha mágica**: selecionar por cor (`WandSelectionToolProperties`, `magic-wand-tool`) | ✅ na «Seleção», com tolerância (P14) |
| **Balde de tinta**: preencher uma zona contígua (`FillToolProperties`, `fill-tool`) | ✅ ferramenta «Balde» (F), com tolerância (P15) |
| **Borracha** de píxeis, até à transparência (`EraserToolProperties`, `eraser-tool`) | ✅ ferramenta «Borracha» (W), com espessura (P15) |
| Filtros numa zona (`FilterToolProperties`) | 🟡 só ocultar numa zona; os ajustes são para a imagem toda |
| Efeito **reflexo** (`ReflectionProperties`) | ✅ com altura e opacidade (P16) |
| **Cor e tamanho da tela** à volta da imagem (`CanvasColorDialog`) | ✅ cor da tela e «Acrescentar margem» (P16) |
| **Rodar por qualquer ângulo** e redimensionar em píxeis (`RotateDialog`, `ResizeDialog`) | ✅ rodar por qualquer ângulo (as anotações acompanham, direitas) e tamanho de saída em píxeis (P16) |
| **Imagem nova em branco** (`NewImagePrompt`) | ✅ «Imagem nova…» no menu Capturar (P17) |
| **Carimbos próprios** com palavras-chave e arquivos de carimbos (`StampKeywordEditor`, `.snagitstamps`) | ✅ «Os meus carimbos»: importar imagem ou «Guardar como carimbo» (seleção ou imagem), com nome e palavras-chave (P17); sem arquivos `.snagitstamps` |
| **Editor de temas** (`ThemeEditorV2`) | ✅ «Editar…»: nome, 8 cores e fonte; temas próprios apagam-se (P17) |
| **Mudar o nome** de uma captura na biblioteca (`RenameViewController`) | ✅ ✎ no cartão (P18) |
| **Abrir imagens a partir do Finder/Explorador** (PNG, JPG, HEIF, TIFF, GIF, BMP, WebP, MP4, MOV em `CFBundleDocumentTypes`) | ✅ no macOS: «Abrir com» o Recorte (imagens) e os `.rcx` (P18), ensaiado à mão; no Windows, só pela linha de comandos até haver instância única |
| **Enviar para Fotografias** (`NSPhotoLibraryUsageDescription`) | ✅ pela partilha do sistema no macOS (P20) |
| Barra de ferramentas personalizável (`ToolbarCustomizeHeaderView`) | ⬜ pouco valor |
| Atualizações automáticas (Sparkle) | ⬜ depois de haver versões publicadas e assinadas |
| Nuvem, contas, link de partilha, iCloud, câmara virtual e fundo da webcam por IA (`TSCAccount`, `TSCSharing`, `GTL`, `NSUbiquitousContainers`, `VirtualDeviceKit`, `TSCAIEngine`) | ⛔ adiados (OUT-07, SHR-01, VID-10; sem modelos de IA) |

Ensaiadas à mão pelo titular no macOS (28 de novembro de 2026): P14 a P21 a funcionar, incluindo a
partilha do sistema e «Abrir com → Recorte». Por fazer no Windows: partilha do sistema (P20) e «Abrir com»
com a app aberta (P18, precisa de instância única).

### Com a app aberta (menus e janela do editor, novembro de 2026)

Abri o editor sem iniciar sessão nem mexer em nada, li os menus pela Acessibilidade do macOS e
fotografei só a janela dele. Os menus confirmam a lista acima (Seleção, Varinha mágica, Preenchimento,
Borracha, Reflexo, Redimensionar tela, Girar imagem, Alterar a cor da tela, Nova imagem, Salvar como
carimbo, Importar carimbos, Renomear, Personalizar barra de ferramentas) e mostram mais isto, que falta no
Recorte:

| Na original (menu) | Recorte |
|---|---|
| Objetos: agrupar e desagrupar, bloquear, alinhar entre si, «achatar» (fundir as anotações na imagem) e desfazer o achatamento (Imagem) | ✅ seleção de vários (Shift+clique, arrastar no vazio, Ctrl/⌘+A), agrupar, bloquear, alinhar entre si, achatar e desachatar (P19) |
| Colar no mesmo lugar, colar com o mesmo estilo, selecionar todos os objetos, inverter a seleção (Editar) | ✅ copiar/colar objetos, colar no mesmo lugar, selecionar todos (P19); sem «colar com o mesmo estilo» nem inverter |
| Reverter para o guardado e para a captura original (Editar) | ✅ reverter para o original (P19); o guardado é o próprio desfazer |
| Duplicar uma captura (Arquivo) | ✅ ⧉ no cartão (P18) |
| Partilha do sistema: AirDrop, Mail, Mensagens, Notas, Fotografias, Lembretes… (Compartilhar) | ✅ «Partilhar com o sistema…» no macOS (`NSSharingServicePicker`), ensaiada à mão; no Windows falta, por compilar e ensaiar no CI (P20) |
| Vídeo: velocidade de reprodução, silenciar e «criar cópia sem som» (Vídeo) | ✅ velocidade e silêncio na pré-visualização, «Cópia sem som» (P21) |
| Texto sublinhado e rasurado, alinhamento vertical (Texto) | ✅ sublinhado e rasurado no texto e no balão; alinhamento vertical no balão (P21) |
| Slack, Teams, YouTube, Box, Google Drive, Dropbox, Screencast, Camtasia (Compartilhar); «Assets» online; ligar um telemóvel | ⛔ serviços externos e nuvem, adiados |

### Barra de menus (novembro de 2026)

Lidos pela Acessibilidade os menus da original (Arquivo, Editar, Imagem, Vídeo, Texto, Compartilhar,
Exibir, Janela, Ajuda, com os atalhos) e os do Recorte. **No macOS, a barra de menus do Recorte é a que o
Tauri põe por omissão**: em inglês e sem nenhuma função da app (só Fechar janela, Desfazer, Copiar,
Ecrã inteiro, Janela). Tudo o que a original tem nos menus existe no Recorte, mas só nos botões, painéis,
menus próprios do Estúdio e na bandeja. Falta por isso (P22) uma barra de menus nativa em pt-PT/en-US que
dê acesso às funções e aos atalhos do Estúdio, com a organização habitual do macOS e textos do Recorte (não
os da original). **Feita (P22, macOS):** Recorte, Ficheiro, Editar, Imagem (com as ferramentas), Vídeo, Texto,
Partilhar, Ver, Janela e Ajuda; os itens do sistema também em português (`CFBundleLocalizations`). No
Windows fica por fazer (um menu da app apareceria em todas as janelas; precisa de ensaio no CI). Diferenças de função que os menus mostram, além das já listadas: escolher a **fonte de um
texto** (só a do tema), **inverter a seleção**, **colar com o mesmo estilo**, abrir **capturas recentes**
por menu e atalhos de vista (biblioteca/editor), procura (⌘F) e revelar na biblioteca (P23).

## 5. Propostas, por valor e esforço

| # | Proposta | Valor | Esforço | Notas |
|---|---|---|---|---|
| **P1** | **Modo passos e menus em cascata no macOS** | alto | médio | Cliques globais por `CGEventTap` (pede Acessibilidade, já tratada); janela sob o clique pelo `ax.rs`/xcap; captura pelo ScreenCaptureKit. Menus: janelas de menu na camada de menus do ScreenCaptureKit. Fecha o M6-B de verdade |
| **P2** ✅ | **Saídas editáveis do guia**: Markdown, Word (`.docx`) e PowerPoint (`.pptx`), um diapositivo por passo — **feito** (`office.rs`; validado com o `textutil` e o Quick Look do macOS) | alto | médio | Os três são ZIP + XML ou texto: dá com o `zip` que já existe, sem dependências novas. O Keynote e o Pages abrem `.pptx`/`.docx` |
| **P3** ✅ | **Texto automático do passo** a partir do elemento clicado (p. ex. «Clicar em "Guardar"») — **feito** (`uia::element_at` + `step_text`, campo `note` da página) | alto | médio | O nome e o papel do elemento já vêm da UI Automation / Acessibilidade (`uia.rs`, `ax.rs`); texto em pt-PT e en-US |
| P4 ✅ | Ocultação (**feito**, `docs/09` RED-02): escolher **ocultar a preto, desfocar ou pixelizar**; **moradas** (códigos postais portugueses, «Rua», «Av.», números de porta); **aplicar a várias capturas** escolhidas na biblioteca | médio | baixo–médio | Tudo local, sem IA |
| P5 ✅ | Requisitos v1 em falta (**feitos**, `docs/08` §10): **intervalo** (CAP-05), **dimensões exatas** (CAP-13: campos L×A e tamanhos guardados) e **cortar fora** (RS-03, com as arestas que já existem) | médio | baixo cada | Fecham a v1 |
| ✅ P6 | **Ensaios de robustez** sugeridos pelas correções da original: biblioteca em pasta sincronizada (OneDrive, Dropbox, iCloud), sair durante a gravação automática, passos sem cursor, monitores HDR | médio | baixo | Acrescentar ao autoteste onde der |
| ✅ P7 | **Definições geridas para empresas**: um ficheiro de política (desligar vídeo, partilhas, OCR automático; fixar a pasta da biblioteca) lido no arranque | médio | médio | Útil antes de distribuir numa organização |
| ✅ P8 | **Acessibilidade e ajuda local**: nomes acessíveis em todos os botões e separadores, navegação por teclado e uma ajuda em HTML local | médio | baixo–médio | |
| ✅ P9 | **Moldura da webcam** (cor e espessura) na gravação e na multipista | baixo | baixo | |
| P10 | Formatos ICO e PSD (uma camada) | baixo | baixo | só se alguém pedir |
| ✅ P11 | **Destino automático por preset**: além de abrir no Estúdio e copiar, gravar logo num ficheiro (pasta, padrão do nome com data/app, formato PNG/JPG/MP4) ou enviar para um destino FTP/SFTP | médio | médio | respeita `disableSharing` |
| ✅ P12 | **Opções rápidas na barra de captura**: cursor, copiar, abrir no Estúdio e atraso de 5 s alteráveis antes de capturar, sem abrir as definições | médio | baixo | aplicam-se ao preset escolhido |
| ✅ P13 | **Atalho global por omissão** para o Tudo-em-um (Print Screen no Windows; ⌃⇧C no macOS), com aviso se estiver ocupado | baixo | baixo | |
| ✅ P14 | **Seleção de píxeis**: retângulo, oval, polígono, mão livre e varinha mágica; mover, copiar, apagar (com preenchimento ou transparência), recortar à seleção | alto | médio–alto | a ferramenta mais usada que falta |
| ✅ P15 | **Balde de tinta** (preenchimento contíguo com tolerância) e **borracha** de píxeis | médio | baixo–médio | reaproveita o `pixels.js` |
| ✅ P16 | **Tela e geometria**: cor e margem da tela, rodar por ângulo, redimensionar em píxeis, efeito reflexo | médio | baixo–médio | |
| ✅ P17 | **Conteúdos próprios**: imagem nova em branco, carimbos próprios com palavras-chave, editor de temas | médio | médio | |
| ✅ P18 (macOS) | **Integração no sistema**: mudar o nome e duplicar na biblioteca, abrir imagens a partir do Finder/Explorador | médio | baixo–médio | as associações mexem na configuração do Tauri |
| ✅ P19 | **Objetos**: agrupar, bloquear, alinhar entre si, achatar/desachatar, colar no mesmo lugar, selecionar todos, reverter para a captura original | médio | médio | |
| ✅ P20 (macOS) | **Partilha do sistema** (macOS: AirDrop, Mensagens, Notas, Fotografias…; Windows: Partilhar) | médio | baixo–médio | `NSSharingServicePicker` / `DataTransferManager` |
| ✅ P21 | **Pormenores**: velocidade e silêncio no vídeo, cópia sem som; texto sublinhado e rasurado, alinhamento vertical | baixo | baixo | |
| ✅ P22 (macOS) | **Barra de menus nativa** (macOS; no Windows, menu da janela): Recorte, Ficheiro, Editar, Imagem, Vídeo, Texto, Partilhar, Ver, Janela, Ajuda, em pt-PT/en-US, com os atalhos do Estúdio | alto | médio | hoje é a barra por omissão, em inglês |
| ✅ P23 | **Pequenas faltas vistas nos menus**: fonte por texto, inverter a seleção de píxeis, colar com o mesmo estilo, atalhos de vista (⌘1/⌘2), procurar (⌘F), revelar na biblioteca | baixo–médio | baixo | |
| ✅ P24 | **Opções das ferramentas** como as da original (painéis lidos pela Acessibilidade, com ícones e textos próprios): seleção com ícones de forma, fundo transparente ou preenchido e mesma cor em toda a imagem; balde com opacidade e conta-gotas; pontas da seta por tipo e tamanho; contorno do texto; cores e bico do balão; passo quadrado e «recomeçar em 1»; cor à volta do foco; borracha quadrada; desfocar oval; realce à mão livre; caneta suavizada; foco em polígono; «ajustar ao objeto» na seleção (encolhe até ao objeto) e «aplicar só ao texto» no realce e no ocultar (um retângulo por linha, pelo OCR no dispositivo) | médio | médio | |

**Fora de âmbito (decisões em vigor):** link de partilha com comentários e coleções (SHR-01), serviços
na nuvem (OUT-07), legendas e capítulos com IA, fundo da webcam (VID-10), recursos online e a ligação
ao editor de vídeo do fabricante.

**Ordem sugerida:** P1 → P2 → P3 (o guia de passos completo nos dois sistemas), depois P5 e P4, e P6
antes de cada versão.

### Revisão de 30 de novembro de 2026

As páginas de funcionalidades e de novidades não mudaram desde 28/11 (a novidade mais recente continua a
ser a 2026.1). Feitos nesta revisão: moldura da webcam (P9) e cursor editável nos passos do guia. Ensaiados
à mão pelo titular no macOS e a funcionar: a moldura na gravação e na multipista e o cursor nos passos
(com «Cursor» ligado e desligado).
Depois: anotações presas às secções do guia (guia editável, `templatecore.remapShifts`), ensaiadas à mão e a funcionar.
Depois: atalho do guia para vídeo (`templatecore.guideBands`), ensaiado à mão e a funcionar.
Depois, por decisão do titular: **Claude pela API** (`src/claude.rs`), opcional e desligado por omissão,
com a chave no cofre do sistema e desligável pela organização (`disableAi`). Usado no texto dos passos
(«✨ Textos», a partir das imagens e do texto automático) e no título e etiquetas de uma captura (✨ ao
lado das etiquetas). Remover o fundo de fotografias: no macOS pelo Vision do sistema («Recortar o motivo»,
`ocr::subject_cutout`, ensaio `remover_fundo_real` com `-- --ignored`); no Windows fica para um serviço
externo de imagem (proposta: Stability AI — apagar objeto, preencher, remover fundo, aumentar resolução).
Depois: **anotar por frase** («✨ Anotar…», `ai_annotate` + `ui/js/annotate.js`): o Claude escolhe os alvos
entre as linhas do OCR (posição exata) ou dá uma caixa aproximada; o Recorte desenha setas, balões, passos,
realces, retângulos e desfocados com o estilo atual, num só passo de desfazer.
Depois: **traduzir a captura** («✨ Traduzir…», `ai_translate` + `fitSize`): o Claude traduz só as linhas do OCR
que mudam; cada uma é tapada com o fundo à volta e a tradução escrita por cima, com a cor original e a letra
reduzida para caber. Fica limpo em fundos lisos; sobre fotografias nota-se o tapa.
Ensaiados à mão pelo titular no macOS e a funcionar: o Claude pela API (texto dos passos, título e
etiquetas) e «Recortar o motivo» (depois de corrigido: desliga o remover fundo por cor).
Continuam parciais: remover fundo de
fotografias (sem IA, por decisão) e partilha para Outlook/Teams/OneDrive; ICO e PSD (P10) por fazer.
