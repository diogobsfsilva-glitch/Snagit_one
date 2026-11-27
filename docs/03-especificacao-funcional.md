# 03 — Especificação funcional da app nova

**Nome de trabalho:** *Recorte* (provisório; a validar em termos de marca antes de publicar).
**Plataformas (obrigatórias desde a v1):** Windows 10 22H2+ / Windows 11 (x64 e ARM64) e
**macOS 14 Sonoma+** (subido de 13 no M6-B: o `SCScreenshotManager` do ScreenCaptureKit só existe a partir do 14) (Apple Silicon e Intel, *universal binary*). Instalação nativa em ambos (ver §0).
**Princípio:** reproduzir o *comportamento útil* descrito em `01-relatorio-funcionalidades.md`, com
identidade, textos, ícones, recursos gráficos, formatos e nomes próprios.

Cada requisito tem ID, prioridade (**MVP** = primeira versão utilizável; **v1** = versão completa;
**v2** = posterior) e a origem no relatório (§). As decisões de desenho que não vêm da análise estão
marcadas com **[decisão]**.

---

## 0. Plataformas, instalação e arquitetura multiplataforma

A original é só Windows (MFC + WPF), mas o seu formato de documento já é partilhado com uma versão macOS
(`ExportedFromPlatform: "win" | "mac"`, `02` §1.4). A app nova tem de correr nos dois sistemas a partir de um
**núcleo comum**, com **adaptadores por plataforma** só onde o sistema operativo obriga.

| ID | Requisito | Prio. |
|---|---|---|
| PLT-01 | Um único código-fonte para UI, editor, modelo de documento, biblioteca, exportação e partilha; o código específico de cada SO fica isolado em módulos `platform/windows` e `platform/macos`, atrás de interfaces (captura, gravação, atalhos globais, OCR, área de transferência, bandeja/menu, notificações, integração com o sistema de ficheiros). | MVP |
| PLT-02 | **Instaladores**: Windows em MSIX e/ou MSI assinado (Authenticode); macOS em `.dmg` com a app assinada (Developer ID), **notarizada** pela Apple, *hardened runtime* e *universal binary*. Atualização automática opcional e assinada nos dois. | MVP |
| PLT-03 | **Permissões macOS**: pedir e explicar *Screen Recording* (obrigatória para capturar), *Accessibility* (deteção de elementos, rolagem automática e atalhos), *Microphone* e *Camera* (vídeo); fluxo de *onboarding* que deteta permissões em falta e abre as Preferências do Sistema na secção certa. | MVP |
| PLT-04 | Convenções de cada SO: no Windows, ícone na bandeja e atalho por omissão `Print Screen`; no macOS, ícone na barra de menus e atalhos com ⌘⇧ sem colidir com os do sistema (⌘⇧3/4/5). Menus, atalhos de edição (⌘ vs Ctrl) e diálogos nativos de ficheiro. | MVP |
| PLT-05 | Escala: Per-Monitor DPI V2 no Windows; ecrãs Retina (*backing scale factor* 2×) no macOS; a captura guarda sempre píxeis físicos e o DPI/escala real (lição de RT03/RT05). | MVP |
| PLT-06 | O formato `.rcx` (§11) é idêntico nas duas plataformas, sem caminhos absolutos nem dados específicos do SO. | MVP |
| PLT-07 | Biblioteca com índice SQLite próprio (LIB-02) para funcionar igual nos dois sistemas (a original depende do Windows Search). Integração opcional: Spotlight (importador `mdimporter`) no macOS e *property handler* no Windows. | v2 |

**Correspondência de APIs por plataforma [decisão]:**

| Capacidade | Windows | macOS |
|---|---|---|
| Captura de ecrã/janela | Windows.Graphics.Capture + DXGI Desktop Duplication (recurso: GDI) | **ScreenCaptureKit** (`SCScreenshotManager`, `SCStream`) |
| Excluir as janelas da própria app da captura | `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` | `NSWindow.sharingType = .none` + `SCContentFilter` a excluir as janelas da app |
| Janela/elemento sob o cursor | `WindowFromPoint` + UI Automation | `CGWindowListCopyWindowInfo` + Accessibility API (`AXUIElement`) |
| Rolagem automática | UIA `ScrollPattern` / `WM_MOUSEWHEEL` | `AXUIElement` (scroll) / `CGEvent` de roda |
| Atalhos globais | `RegisterHotKey` | `RegisterEventHotKey` (Carbon) ou `CGEventTap` |
| Gravação de vídeo | Media Foundation (H.264/AAC), WASAPI (+ *loopback*) | AVFoundation (`AVAssetWriter`, VideoToolbox), ScreenCaptureKit (áudio do sistema) |
| Câmara | Media Foundation | AVCaptureSession |
| OCR | `Windows.Media.Ocr` | Vision (`VNRecognizeTextRequest`) |
| Deteção de rostos (ocultação) | OpenCV/ONNX (comum) | Vision (`VNDetectFaceRectanglesRequest`) ou o mesmo modelo comum |
| HDR | captura FP16 + *tone mapping* | `SCStreamConfiguration` com espaço de cor estendido + *tone mapping* |
| Impressora virtual | controlador de impressão | **PDF Services** (`~/Library/PDF Services`) no diálogo de impressão |
| Credenciais de *plugins* | Credential Manager | Keychain |

**Pilha recomendada [decisão, a validar com um protótipo]:** núcleo em **Rust** (captura, codificação,
imagem, índice SQLite, formato `.rcx`) com UI em **Tauri 2** (WebView2 no Windows, WKWebView no macOS) e um
editor de tela em Canvas2D/WebGL. Os adaptadores nativos ficam em Rust (crates `windows` e
`objc2`/ScreenCaptureKit). Alternativas viáveis: .NET 8 + **Avalonia** + SkiaSharp (mais próxima da
experiência WPF) ou **Qt 6** (C++). O protótipo tem de validar a latência de captura e a fluidez do editor
nos dois sistemas antes da escolha final.

---

## 1. Visão geral e processos

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| ARC-01 | Dois componentes: **Agente** (residente na bandeja: atalhos, captura, gravação) e **Estúdio** (biblioteca, edição, partilha). Podem viver num só executável com dois modos **[decisão]**. | MVP | §1 |
| ARC-02 | O Agente entrega a captura ao Estúdio por IPC local (*named pipe* com mensagens JSON) **[decisão]**. | MVP | §1 |
| ARC-03 | Instância única por utilizador; uma segunda invocação passa os argumentos à instância ativa. | MVP | §1 |
| ARC-04 | Arquitetura de *plugins* para destinos de partilha, com ID estável (GUID) por *plugin* e definições por instância. | v1 | §13 |

Tecnologia: ver §0 (pilha multiplataforma). Observado em runtime (RT01): a original pré-arranca o editor
oculto para abrir a captura depressa. A app nova deve ter a mesma latência percebida, mantendo o Estúdio
carregado em segundo plano ou num único processo.

---

## 2. Captura de imagem

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| CAP-01 | **Região**: congela e escurece o ecrã, mostra mira, lupa com dimensões em píxeis físicos e realce automático da janela ou monitor sob o cursor. Teclado: setas (1 px), Espaço/Enter (iniciar/terminar), Esc (cancelar), F (ecrã inteiro), M (lupa), proporções fixas 16:9/4:3 e ajuda contextual. As teclas são próprias e podem ser redefinidas. | MVP | §2, RT03 |
| CAP-01b | **Tutorial de primeira utilização** por modo de captura, que se pode dispensar. | v1 | RT03 |
| CAP-02 | **Janela/elemento**: realça a janela ou o controlo sob o cursor (hierarquia de janelas + UI Automation); clique captura. | MVP | §2 |
| CAP-03 | **Ecrã inteiro / monitor / todos os monitores**, com DPI correto por monitor (Per-Monitor V2). | MVP | §2 |
| CAP-04 | **Cursor** opcional na captura (bitmap do cursor atual, incluindo cursores personalizados). | MVP | §2 |
| CAP-05 | **Atraso** (N s com contagem visível) e **intervalo** (capturas repetidas a cada N s/min). | v1 | §2 |
| CAP-06 | **Menu em cascata**: captura um menu aberto e os submenus. | v2 | §2 |
| CAP-07 | **HDR**: em monitores HDR, captura em FP16 e aplica *tone mapping* para SDR (sRGB). | v1 | §2 |
| CAP-08 | **Atalhos globais** configuráveis por preset (`RegisterHotKey`); deteção de conflitos. | MVP | §2, §14 |
| CAP-09 | **Área de transferência**: a captura pode ir só para a área de transferência; importar a imagem da área de transferência como captura. | MVP | §2 |
| CAP-10 | **Restrições**: respeitar janelas protegidas por outras apps e avisar quando o conteúdo sai preto. | v1 | §2 |
| CAP-10b | **As janelas de controlo da própria app (HUD, barras, pré-visualizações) nunca aparecem nas capturas nem nas gravações** (exclusão de captura em cada SO, ver §0). | MVP | RT09 |
| CAP-04b | **Cursor como objeto editável**: o cursor capturado fica guardado à parte (imagem + *hotspot*) e pode ser removido, redimensionado ou movido no editor. | v1 | site |
| CAP-12 | **Áreas múltiplas** numa só captura (várias regiões, compostas num documento). | v2 | site, RT02 |
| CAP-13 | **Dimensões exatas**: tamanho fixo (px), proporções predefinidas e ajuste à janela. | v1 | site, RT07 |
| CAP-14 | **Imagem da webcam** como captura. | v2 | site |
| CAP-11 | Metadados automáticos: data, app e título da janela, URL se for um navegador (via UI Automation) **[decisão: opcional e com opção de desligar, por privacidade]**. | v1 | §12 |

### 2.1 Captura com deslocamento e panorâmica

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| SCR-01 | **Scrolling automático**: o utilizador escolhe uma janela/área com *scroll*; a app desloca-a (UI Automation `ScrollPattern`, com recurso a `WM_MOUSEWHEEL`), captura fotogramas e junta-os. | v1 | §3 |
| SCR-02 | **Junção**: estimar a translação vertical/horizontal entre fotogramas por correlação de fase (FFT); ignorar zonas fixas (cabeçalhos/rodapés detetados como linhas iguais entre fotogramas); compor numa imagem final. | v1 | §3 |
| SCR-03 | **Panorâmica manual**: o utilizador desloca o conteúdo à mão; HUD com pré-visualização ao vivo da imagem composta e botões Parar/Cancelar. | v2 | §3, RT10 |
| SCR-04 | Fotogramas intermédios guardados em disco temporário para limitar a memória. | v1 | §3 |
| SCR-05 | **Validação em tempo real** da sobreposição: se a rolagem for demasiado rápida (sobreposição abaixo do limiar), o HUD avisa logo («mais devagar») e descarta o fotograma, em vez de produzir uma imagem incoerente e avisar só no fim (o que a original faz, RT10). | v1 | RT10 |

---

## 3. Gravação de vídeo

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| VID-01 | Gravar região/janela/ecrã para **MP4 (H.264 High + AAC)**, com **frame rate variável** e teto de 30 fps (só se codificam fotogramas com alterações) e dimensões arredondadas a par. Painel «pronto para gravar» com resumo das fontes, contagem decrescente 3-2-1 e atalho global para parar. Sem pista de áudio quando todas as fontes de áudio estão desligadas **[decisão: a original grava uma pista silenciosa]**. | v1 | §4, RT08 |
| VID-02 | Fontes de áudio: microfone e/ou áudio do sistema (WASAPI loopback), cada uma com *mute* e medidor de nível. | v1 | §4 |
| VID-03 | **Webcam** em picture-in-picture (forma retangular/circular, posição e tamanho ajustáveis); alternar ecrã↔câmara. | v2 | §4 |
| VID-04 | HUD: contagem decrescente, pausa/retomar, parar, duração, aviso de microfone sem som. | v1 | §4 |
| VID-05 | **Desenho no ecrã durante a gravação**: seta, retângulo, passo numerado, realce do cursor e efeito de clique; histórico com desfazer. | v2 | §4 |
| VID-06 | Captura de imagem durante a gravação (fotograma atual). | v2 | §4 |
| VID-07 | **Supressão de ruído** do microfone (modelo ONNX de código aberto com licença compatível) **[decisão: opcional]**. | v2 | §4 |
| VID-08 | Editor de vídeo mínimo: cortar segmentos, juntar clips, extrair fotograma, exportar **GIF** otimizado (fps, escala e paleta). | v1 | §4 |
| VID-09 | Vídeo a partir de imagens: percorrer uma sequência de capturas e gravar a narração por cima. | v2 | §4 |
| VID-10 | **Fundo da webcam** desfocado ou virtual (segmentação de pessoa: Vision no macOS, modelo ONNX no Windows). | v2 | site |
| VID-11 | **Gravação multipista**: ecrã, câmara, microfone e áudio do sistema em pistas independentes, para editar depois (incluindo suavizar ou reposicionar o cursor). | v3 | site, RT07 (`MultiTrackMode`) |

---

## 4. Captura de passos

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| STP-01 | Modo «passos»: cada clique do utilizador gera uma captura da janela ativa, com marcador numerado na posição do clique; HUD com contador e Parar. | v2 | §5 |
| STP-02 | Resultado = **conjunto de passos** (documento com várias páginas) que se pode reordenar, apagar e anotar, e exportar para PDF, documento de texto ou modelo. | v2 | §5 |

---

## 5. Editor

### 5.1 Modelo de documento

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| DOC-01 | Documento = 1..N páginas; cada página tem **tela** (tamanho, cor/gradiente, cantos arredondados), **imagem de fundo** opcional e **lista ordenada de objetos vetoriais** editáveis. | MVP | §6 |
| DOC-02 | Edição **não destrutiva**: os objetos **e os efeitos** só se «achatam» ao exportar ou com o comando explícito «Fundir no fundo». **[decisão: melhor que a original, que aplica os efeitos aos píxeis e guarda só uma cópia `.backup` do original (RT06)]** | MVP | §6, §7, RT06 |
| DOC-02b | **Autosave**: cada captura é gravada de imediato na biblioteca com nome `AAAA-MM-DD_hh-mm-ss` e as edições gravam-se automaticamente; «Exportar…» é um comando separado. | MVP | RT04 |
| DOC-03 | Gestão de cor: guardar o perfil ICC da origem; trabalhar em sRGB. | v1 | `02` §1.4 |
| DOC-04 | A tela expande-se automaticamente quando um objeto sai da imagem (opção). | v1 | `02` §1.4 |
| DOC-05 | Desfazer/refazer ilimitado por documento (padrão *command*), incluindo operações raster. | MVP | §6 |

### 5.2 Ferramentas de anotação (objetos)

| ID | Ferramenta | Comportamento essencial | Prio. |
|---|---|---|---|
| TL-01 | Seta | 2 pontos ou curva Bézier; pontas configuráveis (plana, redonda, seta, seta afunilada, farpada) em cada extremo; espessura, cor, tracejado, sombra | MVP |
| TL-02 | Linha | Como a seta, sem pontas | MVP |
| TL-03 | Forma | Retângulo, retângulo arredondado (raio relativo), elipse; contorno interior/centrado/exterior; preenchimento | MVP |
| TL-04 | Texto | Caixa de texto rico (fonte, tamanho, cor, B/I/U/S, alinhamento H/V, contorno de texto, margem interior, quebra por largura); verificação ortográfica | MVP |
| TL-05 | Balão | Forma + texto + uma ou mais caudas com estilo (seta, triângulo, nenhuma) | v1 |
| TL-06 | Realce | Retângulo semitransparente em modo multiplicar | MVP |
| TL-07 | Desfocar/ocultar | Gaussiano, pixelização ou cor sólida; forma; intensidade | MVP |
| TL-08 | Lupa | Zona circular/retangular que mostra a imagem ampliada (escala %, desvio) | v1 |
| TL-09 | Passo | Marcador numerado automático (1, 2, 3… / a, b, c… / A, B, C…) com contadores por documento; renumera ao apagar | MVP |
| TL-10 | Carimbo | Insere um recurso vetorial (SVG próprio) da galeria, pesquisável por palavras-chave em vários idiomas | v1 |
| TL-11 | Imagem | Inserir uma imagem (ficheiro ou área de transferência) como objeto | MVP |
| TL-12 | Caneta | Traço livre com suavização | v1 |
| TL-13 | Preenchimento | Balde de tinta com tolerância (raster) | v1 |
| TL-14 | Cursor | Inserir/substituir o cursor capturado por outro, com *hotspot* | v2 |
| TL-15 | Zona de imagem (*drop zone*) | Área com forma que recebe uma imagem arrastada, recortada e escalada (preencher/ajustar) | v1 |

Todas as ferramentas: opacidade, rotação, bloqueio, sombra (cor, desfoque, opacidade, direção),
ordem Z, agrupar, alinhar/distribuir, copiar estilo.

### 5.3 Ferramentas raster e inteligentes

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| RS-01 | **Recortar** com proporções predefinidas; **redimensionar** imagem/tela (px, %, cm, pol.); **rodar**/espelhar. | MVP | §6 |
| RS-02 | **Seleção**: retângulo, elipse, laço livre e **varinha mágica** (local e global por cor), com tolerância e refinamento das bordas. | v1 | §6 |
| RS-03 | **Cortar fora** (*cut out*): remover uma faixa horizontal/vertical e juntar as partes. | v1 | §6 |
| RS-04 | **Mover inteligente**: um elemento selecionado passa a objeto móvel e o buraco é preenchido por *inpainting* (variante para UI: propagação de linhas/gradientes; variante para fotografia: preenchimento por exemplos). | v2 | §6 |
| RS-05 | **Apagar com preenchimento** (*remove*) usando o mesmo motor de *inpainting*. | v2 | §6 |
| RS-07 | **Remover fundo** da captura (separar o primeiro plano, com fundo transparente ou sólido). | v2 | site |
| RS-06 | **Recorte automático** sugerido (remover margens uniformes) **[decisão: heurística simples em vez de modelo ML]**. | v1 | §6 |

### 5.4 Estilos

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| ST-01 | **Estilos rápidos** por ferramenta (galeria) e **favoritos** que atravessam ferramentas. | MVP | §6 |
| ST-02 | **Temas**: conjunto de 4 cores + fonte + sombra que gera os estilos rápidos de todas as ferramentas; importar/exportar tema. | v1 | §6 |
| ST-03 | Conjunto inicial de temas e carimbos **criado de raiz** (nenhum recurso da original). | v1 | regras |

### 5.5 Efeitos (não destrutivos, lista ordenada por página)

| ID | Efeito | Prio. |
|---|---|---|
| FX-01 | Borda (cor, espessura) | MVP |
| FX-02 | Sombra projetada | MVP |
| FX-03 | Bordas especiais: rasgada, esbatida, ondulada (tipos de borda) | v1 |
| FX-04 | Ajuste de cor (brilho, contraste, saturação), tons de cinzento, inverter | v1 |
| FX-05 | Substituição de cor | v2 |
| FX-06 | Filtros (nitidez, desfoque, sépia, …) com intensidade | v2 |
| FX-07 | Perspetiva / inclinação | v2 |
| FX-08 | Dobra de página | v2 |
| FX-09 | Destaque + lupa (escurecer fora de uma zona) | v1 |
| FX-10 | Marca de água (imagem, posição, tamanho, opacidade) | v1 |
| FX-11 | Legenda e **informações da captura** (SO, data/hora, app, URL) acima ou abaixo da imagem | v1 |
| FX-13 | **Destaque** também como ferramenta de anotação: escurecer e/ou desfocar tudo fora de uma zona | v1 |
| FX-12 | Aparar margens, escala e resolução (DPI) | v1 |

Os efeitos podem ser predefinidos num preset de captura (aplicados ao capturar).

### 5.6 Simplificar

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| SIM-01 | Converter uma captura de interface num esquema: detetar blocos de texto e elementos (morfologia + largura de traço), extrair 4 cores dominantes e gerar objetos-forma editáveis (texto vira barras com a altura da linha). | v2 | §8 |
| SIM-02 | Nível de detalhe ajustável; paletas guardáveis; mostrar/ocultar o original; opacidade. | v2 | §8 |
| SIM-03 | Biblioteca de ícones genéricos próprios (avatar, imagem, vídeo, botões, cursores). | v2 | §8 |

### 5.7 Ocultação inteligente

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| RED-01 | Detetar e propor ocultar: rostos, endereços postais, telefones, URLs, endereços IP, emails, números de identificação (NIF/segurança social), cartões/IBAN e datas (via OCR + expressões regulares adaptadas a PT/UE), mais «outro» manual. | v2 | §9, RT05 |
| RED-02 | Cada deteção vira um objeto `Desfocar` editável; ligar/desligar por categoria. | v2 | §9 |

### 5.8 OCR

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| OCR-01 | **Extrair texto** de uma captura ou seleção (motor OCR do Windows); diálogo com texto editável e copiar. | v1 | §10 |
| OCR-02 | Deteção de **tabelas** com exportação CSV/TSV. | v2 | §10 |
| OCR-03 | Guardar o texto reconhecido nos metadados do documento para pesquisa na biblioteca. | v1 | §10, §12 |
| OCR-04 | Exportar **PDF pesquisável** (imagem + camada de texto invisível). | v2 | §10 |
| OCR-05 | **Editar texto na imagem**: um bloco reconhecido pode ser apagado (com *inpainting*) ou substituído por texto novo com tipo, tamanho e cor aproximados. | v2 | site |

---

## 6. Modelos e combinação

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| TPL-01 | **Combinar** N capturas: lado a lado, em coluna ou em grelha, com espaçamento, alinhamento e fundo. | v1 | §11 |
| TPL-02 | **Modelos** com secções (título, passos, *drop zones*); arrastar imagens da bandeja para as zonas; adicionar/remover secções repetíveis. | v2 | §11 |
| TPL-03 | Modelos em formato próprio (JSON); galeria com categorias e pesquisa; importar/exportar modelos. | v2 | §11 |

---

## 7. Biblioteca e bandeja

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| LIB-01 | Todas as capturas são guardadas automaticamente numa **pasta de biblioteca** configurável (por omissão `Documentos\Recorte`). | MVP | §12 |
| LIB-02 | **Índice próprio em SQLite** (caminho, tipo, datas, dimensões, duração, app, título da janela, URL, etiquetas, texto de OCR, miniatura), reconstruível a partir dos ficheiros **[decisão: em vez do Windows Search, por fiabilidade e portabilidade]**. | MVP | §12 |
| LIB-03 | Vigiar a pasta (`FileSystemWatcher`) e reindexar alterações feitas fora da app. | v1 | §12 |
| LIB-04 | Navegação por data (ano/mês/dia), tipo (imagem/vídeo/passos), aplicação, site e etiqueta; pesquisa em texto livre (inclui OCR). | v1 | §12 |
| LIB-05 | Etiquetas atribuídas pelo utilizador; mover a biblioteca com migração do índice; avisar se a pasta estiver num serviço de nuvem com sincronização. | v1 | §12 |
| LIB-06 | **Bandeja de recentes** (máximo configurável, 25 por omissão) com miniaturas, renomear, arrastar para outras apps e para modelos. | MVP | §12 |
| LIB-07 | Arquivar/restaurar a biblioteca num único ficheiro (ZIP). | v2 | §12 |
| LIB-08 | Miniaturas e pré-visualização no Explorador (*thumbnail handler* para o formato próprio). | v2 | §12 |

---

## 8. Partilha e exportação

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| OUT-01 | **Guardar como**: PNG, JPG, GIF, BMP, TIFF, WebP, PDF, SVG (**[decisão]**: SVG é novo e substitui EPS/WMF), MP4 e GIF animado; nome automático por modelo (`{data}_{app}_{n}`). | MVP | §16 |
| OUT-02 | **Área de transferência** (imagem, e também como ficheiro para colar em apps de chat). | MVP | §13 |
| OUT-03 | **Imprimir**. | v1 | §13 |
| OUT-04 | **Email** (cria a mensagem no cliente padrão com o anexo). | v1 | §13 |
| OUT-05 | **Abrir com programa** configurável (lista de programas do utilizador). | v1 | §13 |
| OUT-06 | **FTP/SFTP**. | v2 | §13 |
| OUT-07 | *Plugins* de nuvem (OneDrive, Google Drive, Dropbox, Slack, Teams, …) com OAuth 2.0 PKCE no navegador do sistema e tokens no Credential Manager (Windows) ou na Keychain (macOS). | v2 | §13 |
| OUT-08 | **Histórico de partilhas** (o quê, para onde, quando, link). | v2 | §13 |
| OUT-09 | **Impressora virtual** que «imprime» documentos para a biblioteca como imagem/PDF (Windows: controlador de impressão; macOS: entrada em PDF Services no diálogo de impressão). | v2 | §13 |
| OUT-11 | **Processamento em lote**: aplicar os mesmos efeitos, redimensionamento e formato a várias capturas e exportá-las de uma vez. | v2 | site |
| OUT-12 | Formato **HEIF/HEIC** na exportação (nativo no macOS; via codec no Windows). | v2 | site |
| SHR-01 | **Partilha por link** (com comentários e coleções) — exige um serviço *cloud* próprio; fora do âmbito da app local, a decidir como produto separado ou via integração (por exemplo, link de OneDrive, Google Drive ou Dropbox). | v3 | site |
| OUT-10 | **Importar** `.snagx` (leitor clean-room do esquema em `02` §1) para facilitar a migração **[decisão]**. | v2 | `02` |

---

## 9. Presets de captura

| ID | Requisito | Prio. | Origem |
|---|---|---|---|
| PRE-01 | Um **preset** define: tipo de seleção, captura de cursor, atraso/intervalo, efeitos a aplicar, destino(s) de partilha, abrir ou não no Estúdio, atalho global. | MVP | §14 |
| PRE-02 | Presets em JSON, importáveis e exportáveis. | v1 | §14 |
| PRE-03 | Janela de captura compacta com a lista de presets e um botão «Capturar». | MVP | §2 |

---

## 10. Requisitos não funcionais

| ID | Requisito |
|---|---|
| NF-01 | Do atalho até à seleção visível: < 150 ms; da captura até ao Estúdio: < 500 ms (1080p) **[decisão]**. |
| NF-02 | Per-Monitor DPI V2 (Windows) e Retina (macOS); configurações mistas de DPI e de HDR/SDR; vários monitores com coordenadas negativas. |
| NF-09 | Paridade funcional Windows/macOS: cada requisito MVP/v1 é aceite só quando passa nos dois sistemas (CI com *runners* Windows e macOS; testes de captura com ecrã virtual onde possível). |
| NF-03 | **Privacidade por omissão**: sem telemetria nem pedidos de rede sem consentimento explícito (a original liga-se a um servidor de telemetria logo no arranque, RT01); os metadados de captura (URL/título da janela) podem ser desligados; câmara e microfone **desligados** por omissão no vídeo (na original vêm ligados, RT02). |
| NF-04 | Os documentos **nunca** guardam caminhos absolutos da máquina (lição de §17). |
| NF-05 | Acessibilidade: navegação completa por teclado nas ferramentas e na biblioteca; nomes UIA em todos os controlos. |
| NF-06 | Localização: pt-PT e en-US na v1 (recursos externos, chaves estáveis). |
| NF-07 | Robustez: gravação automática do documento em edição; recuperação após falha; os ficheiros de captura escrevem-se de forma atómica. |
| NF-08 | Licenças de terceiros compatíveis (MIT/BSD/Apache/LGPL dinâmica); nenhuma dependência comercial obrigatória. |

---

## 11. Formato próprio de documento (`.rcx`) **[decisão]**

ZIP com extensão própria, sem nomes nem chaves da original:

```text
manifest.json         { "format": "recorte-doc", "schema": 1, "pages": ["p-<uuid>"], "app": "<versão>" }
meta.json             { "createdAt": ISO-8601 com fuso, "source": {app, window, url}, "tags": [], "ocrText": "" }
thumbnail.webp
pages/p-<uuid>.json   página (ver abaixo)
assets/<sha256>.png|.svg|.webp   recursos referenciados por hash (sem Base64 embebido no JSON)
```

Página:
```json
{
  "size": [1280, 720], "dpi": 96,
  "canvas": { "fill": {"type": "solid", "color": "#ffffffff"}, "cornerRadius": 0 },
  "background": { "asset": "assets/<sha256>.png", "at": [0, 0], "iccProfile": "assets/<sha256>.icc" },
  "objects": [
    { "id": "<uuid>", "type": "arrow", "points": [[81,23],[197,122]],
      "stroke": {"color": "#ff4b59ff", "width": 18.5, "dash": "solid"},
      "heads": {"start": "round", "end": "taper"}, "shadow": {"enabled": true, "dx": 0, "dy": 3, "blur": 2, "color": "#00000099"},
      "opacity": 1.0, "rotation": 0, "locked": false }
  ],
  "effects": [ { "type": "border", "color": "#000000ff", "width": 2 } ],
  "counters": { "step.numeric": 1, "step.lower": 1, "step.upper": 1 }
}
```

Diferenças deliberadas em relação ao formato observado: coordenadas numéricas (não strings), cores
`#RRGGBBAA`, texto num modelo estruturado de *runs* (não RTF), recursos por hash fora do JSON, datas
ISO-8601 com fuso, esquema versionado e documentado (JSON Schema no repositório).

---

## 12. Roteiro sugerido

0. **Protótipo técnico (antes do MVP)**: captura de região e janela + exclusão do HUD + atalho global +
   tela de edição mínima, **em Windows e macOS**, para escolher a pilha (§0).
1. **MVP** (Windows + macOS): PLT-01…06; Agente + Estúdio; CAP-01/02/03/04/08/09/10b; DOC-01/02/02b/05;
   TL-01/02/03/04/06/07/09/11; RS-01; ST-01; FX-01/02; LIB-01/02/06; OUT-01/02; PRE-01/03.
2. **v1**: vídeo base (VID-01/02/04/08), scrolling (SCR-01/02/04), OCR (OCR-01/03), restantes
   ferramentas, temas, efeitos v1, combinar, biblioteca completa e partilhas locais.
3. **v2**: inteligência (mover inteligente, simplificar, ocultação inteligente), passos, webcam e desenho
   no ecrã, modelos, *plugins* de nuvem, impressora virtual, importação `.snagx`.

## 13. Pontos em aberto

A observação em execução (`04-observacao-runtime.md`) já respondeu à UX da seleção, ao vídeo, ao
armazenamento dos efeitos e ao esquema dos presets. Continuam em aberto:
* Comportamento HDR, menus em cascata, áreas múltiplas e mão livre da original (não testados).
* Rolagem automática bem-sucedida num controlo compatível.
* Validação da pilha multiplataforma (protótipo técnico do roteiro, passo 0).

---

## Anexo A — Cobertura das funcionalidades anunciadas publicamente

Fonte: página pública de funcionalidades do fabricante, consultada a 26/11/2026 (resumo próprio, sem
reprodução de textos). Coluna «Req.»: requisito desta especificação que cobre a funcionalidade.
Entre parênteses, as indicações do site sobre o sistema operativo.

| Área | Funcionalidade anunciada | Req. | Prio. |
|---|---|---|---|
| Captura | Gravador de passos (guia a partir dos cliques) | STP-01/02 | v2 |
| Captura | Captura com rolagem (páginas e tabelas longas) | SCR-01…05 | v1 |
| Captura | Atraso de tempo | CAP-05 | v1 |
| Captura | Editar o cursor numa imagem estática | CAP-04b, TL-14 | v1 |
| Captura | Presets personalizados com atalhos próprios | PRE-01/02, CAP-08 | MVP |
| Captura | Imagem da webcam (só Mac) | CAP-14 | v2 |
| Captura | Captura de menus e de objetos (objeto só Windows) | CAP-02, CAP-06 | MVP / v2 |
| Captura | Dimensões exatas e ajuste à janela | CAP-13 | v1 |
| Captura | Captura periódica (*time-lapse*) (só Windows) | CAP-05 (intervalo) | v1 |
| Captura | Áreas múltiplas (só Windows) | CAP-12 | v2 |
| Captura | Captura por impressão (só Windows) | OUT-09 | v2 |
| Vídeo | Fundo da webcam desfocado ou virtual (só Mac) | VID-10 | v2 |
| Vídeo | Realce do cursor e animação de cliques | VID-05 | v2 |
| Vídeo | Desenhar no ecrã durante a gravação | VID-05 | v2 |
| Vídeo | Webcam, picture-in-picture, forma da câmara, alternar ecrã/câmara | VID-03 | v2 |
| Vídeo | Vídeo a partir de imagens | VID-09 | v2 |
| Vídeo | Juntar clips, cortar, criar GIF, extrair fotogramas | VID-08, VID-06 | v1 / v2 |
| Vídeo | Gravação de microfone e áudio do sistema | VID-02 | v1 |
| Vídeo | Remoção de ruído de fundo | VID-07 | v2 |
| Vídeo | Gravação multipista e edição do cursor após gravar | VID-11 | v3 |
| Anotação | Setas, balões, formas, passos, carimbos, lupa | TL-01…TL-10 | MVP / v1 |
| Anotação | Destaque (escurecer/desfocar o resto) (só Mac) | FX-09, FX-13 | v1 |
| Anotação | Informações da captura (SO, data, app) | FX-11 | v1 |
| Anotação | Modelos (guias, cronologias) | TPL-01…03 | v1 / v2 |
| Anotação | Estilos rápidos e temas | ST-01/02 | MVP / v1 |
| Edição | Ocultação inteligente | RED-01/02 | v2 |
| Edição | Reconhecimento e edição de texto na imagem | OCR-01…05 | v1 / v2 |
| Edição | Mover inteligente (elementos de UI) | RS-04 | v2 |
| Edição | Simplificar | SIM-01…03 | v2 |
| Edição | Recortar, redimensionar, rodar | RS-01 | MVP |
| Edição | Cortar fora com efeito de junção | RS-03, FX-03 | v1 |
| Edição | Bordas e arestas | FX-01, FX-03 | MVP / v1 |
| Edição | Remover fundo | RS-07 | v2 |
| Edição | Desfocar | TL-07 | MVP |
| Edição | Processamento em lote | OUT-11 | v2 |
| Ficheiros | Biblioteca, pesquisa, filtros (data, app, site), etiquetas | LIB-01…06 | MVP / v1 |
| Ficheiros | Edição do mesmo ficheiro em Windows e Mac | PLT-06 | MVP |
| Exportação | Office, Teams, Outlook, OneDrive, Dropbox, Google Drive | OUT-04, OUT-07 | v1 / v2 |
| Exportação | Formatos (formato próprio, PNG, JPG, HEIF, TIFF, GIF, BMP, WebP, PDF, MP4) | OUT-01, OUT-12 | MVP / v2 |
| Colaboração | Link de partilha, comentários, coleções, legendas e capítulos com IA | SHR-01 | v3 (fora do âmbito local) |
