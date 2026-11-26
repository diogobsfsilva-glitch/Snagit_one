# 01 — Relatório por funcionalidade

Alvo: instalação em `C:\Program Files\TechSmith\Snagit` (3 360 entradas, cerca de 1 GB), versão de produto
**27.0.1.13273**, Windows 11 x64. Este documento resulta da análise **estática**. A observação em execução,
feita depois com autorização, está em [`04-observacao-runtime.md`](04-observacao-runtime.md) (IDs `RT01…RT14`).
As secções abaixo indicam com **→ RT** onde a observação em runtime confirmou ou corrigiu uma inferência.

Convenções em cada funcionalidade:

* **Observado**: lido diretamente num artefacto (metadados, tabela de importações/exportações, ficheiro de dados).
* **Inferido**: conclusão plausível a partir do observado, mas não confirmada em execução.
* **Por saber**: o que esta análise não consegue responder.

---

## 0. Índice de evidências

### 0.1 Evidências REA (ID completo em `evidence-index.json`)

| Ref. | Evidence ID (prefixo) | Operação | Artefacto |
|---|---|---|---|
| R-DIR | `ev_225c71a772a145f3` | inspect_desktop_application | diretório de instalação (3 360 ficheiros; 155 PE com diretório CLI) |
| R-CAPEXE | `ev_cf33be36e4f452c2` | inspect_managed_artifact | `SnagitCapture.exe`: PE nativo, sem CLI |
| R-EDEXE | `ev_fa3272adc74c8992` | inspect_managed_artifact | `SnagitEditor.exe`: PE nativo, sem CLI |
| R-CAPIMP | `ev_74a0812da87d2cf9` | inspect_pe_imports | importações de `SnagitCapture.exe` |
| R-EDIMP | `ev_827debff00c841af` | inspect_pe_imports | importações de `SnagitEditor.exe` |
| R-SNAGX | `ev_ba28b4567d65aa01` (+ `ev_5155508c8d159d8a`) | inventory_artifact / inspect_artifact | `en-US/ScreenshotExample.snagx` (ZIP) |
| R-SEL | `ev_dce8580fa44cf69a` | inspect_native_exports | `TSCV.Selection.dll` (41 exportações) |
| R-STI | `ev_acd160a342a87747` | inspect_native_exports | `TSCV.Stitching.dll` (141) |
| R-INP | `ev_7d4ac8cc2957340e` | inspect_native_exports | `TSCV.Inpainting.dll` (62) |
| R-REC | `ev_eb8338aaec4959df` | inspect_native_exports | `TSCV.Recognition.dll` (91) |
| R-EDNET | `ev_dd21cbcf1629ba3f` | inspect_managed_members | `EditorDotNet.dll` (841 tipos) |
| R-CAPNET | `ev_c5265a9219fcb8cd` | inspect_managed_members | `CaptureDotNet.dll` (445 tipos) |
| R-COMNET | `ev_e8afab63a64202a7` | inspect_managed_members | `SnagitCommonDotNet.dll` (740 tipos) |
| R-LIB | `ev_99a9a602d2c75929` | inspect_managed_members | `Library.dll` (175 tipos) |
| R-PLUG | `ev_0bafc46faa28d239` | inspect_managed_members | `PluginCommon.dll` (82 tipos) |

### 0.2 Observações locais (leitura de ficheiros, registo e cadeias UTF-16)

| Ref. | O que foi lido | SHA-256 (ficheiro principal) |
|---|---|---|
| L01 | Inventário de pastas e extensões da instalação (Get-ChildItem) | n/a |
| L02 | Cabeçalhos (*magic bytes*) dos ficheiros de dados | n/a |
| L03 | Esquema agregado dos 18 `.snagx` fornecidos (6 idiomas × 3) | `89d567c0…e228` (ScreenshotExample), `e79971a9…147e` (EditorOverview), `f28f5ee1…b9db` (TemplateOnboarding) |
| L04 | `Themes/Basic.snagtheme`, `Palettes/*.snagpalette`, `Favorites.json` | `5d874e53…05f9`, `f63724ef…94ca`, `a1b5ecdf…b854` |
| L05 | `Stamps/*/packageinfo.json` (9 categorias, 2 301 ficheiros) | `13bea889…9e24` (Activity) |
| L06 | `Cursor/*.json` + `.pdf` (16 cursores vetoriais) | `ee8d800c…72e8` (arrow) |
| L07 | `DefaultProfiles.peps` (XML de perfis de exportação PDF do motor de OCR) | `954e737f…f9a6` |
| L08 | `SnagxProperties.propdesc` (esquema de propriedades do Windows) | `e2b1729e…e1b` |
| L09 | `%ProgramData%\TechSmith\Snagit\Templates\*.snagt` (22 modelos) | `0657d02a…d3d3` (Basic_2_Steps) |
| L10 | Pastas de dados do utilizador (`%LOCALAPPDATA%`, `%APPDATA%`, `%ProgramData%`): só nomes, tamanhos e ficheiros de configuração não sensíveis | `098ffb86…db09` (AppSettings.json) |
| L11 | Registo `HKCU\Software\TechSmith\Snagit` (só nomes e tipos de valores) | n/a |
| L12 | Cadeias UTF-16 de `SnagitRes.dll` / `SnagitEditorRes.dll` (filtros de abrir/guardar, nomes de efeitos) | `3e0db76d…077a`, `aa3539d6…18da` |
| L13 | Cadeias UTF-16 das DLLs .NET (nomes de ficheiros de configuração, SQL do Windows Search) | ver R-*NET / R-LIB |
| L14 | `%APPDATA%\TechSmith\features.json` (*feature switches*) | `8d259588…3f19` |
| L15 | `XP64/SNAGITP.INI`, `.GPD`, `.INF` (controlador de impressora virtual) | `571f5716…2d16` |

Os ficheiros de licença e de identidade do utilizador (`License\*`, `Identity\*`) **não foram lidos** (são
privados e irrelevantes para o comportamento).

---

## 1. Arquitetura geral

**Observado**
* Dois executáveis **nativos** x64 sem diretório CLI: `SnagitCapture.exe` (9,9 MB) e `SnagitEditor.exe`
  (11,7 MB) [R-CAPEXE, R-EDEXE].
* Ambos importam `mfc140u.dll` (1 258 e 1 373 funções), `d2d1`, `d3d11`, `dxgi`, `DWrite`, `gdiplus` e
  bibliotecas próprias por *delay-load* [R-CAPIMP, R-EDIMP]. O registo guarda o estado de barras de
  ferramentas `BCGControlBar` versão 22.0 [L11].
* 155 DLLs .NET Framework (metadados `v4.0.30319`) [R-DIR]. As camadas de ponte nativo↔.NET exportam
  classes C++ geradas (`CaptureInterop.dll`, `EditorInterop.dll`, `SnagitCommonInterop.dll`, com
  `CDependencyInjection`, `DependencyImpl<…>::RegisterInstance/CreateObject`) [R-CAPIMP, R-EDIMP].
* As DLLs .NET têm namespaces `XamlGeneratedNamespace` e tipos `*Window`, `*Vm`, `*Behavior` e
  `*Converter`, ou seja, UI em **WPF/MVVM** [R-EDNET, R-CAPNET, R-COMNET].
* Bibliotecas de terceiros presentes [L01]: LEADTOOLS (`Lt*`, `Lf*` = filtros de formato de imagem),
  OpenCV 4.8.0, NeoML, ONNX Runtime, motor ABBYY FineReader (`FREngine.dll` + modelos de língua),
  cairo/pango/harfbuzz/freetype, libhpdf/PDFLib, mp4v2, hunspell, zxing, WebView2, crashpad, Backtrace,
  `ruiSDK` (telemetria Revenera), DryIoc, Newtonsoft.Json, SDKs de Box/Dropbox/Google/Microsoft Graph.
* A comunicação entre processos usa *named pipes* e *mutexes* (`CreateNamedPipeW`, `TransactNamedPipe`,
  `CreateMutexW`) [R-CAPIMP] e tipos `IPCNotifyData` / `SendIPCNotifyParameters` [R-COMNET].

**Inferido**
* Processo **Capture**: residente na bandeja, gere atalhos globais, perfis/presets, captura e gravação.
* Processo **Editor**: biblioteca, edição e partilha. Recebe as capturas por IPC.
* Arquitetura híbrida: *shell* MFC nativo com motor de renderização Direct2D/D3D11 e painéis WPF alojados
  dentro das janelas MFC (`NonTopmostPopupInMfcWindow` [R-EDNET]).

**Por saber**
* Protocolo exato de IPC (nome do pipe, mensagens).
* Divisão precisa de responsabilidades entre código nativo e .NET em cada ferramenta.

---

## 2. Captura de imagem

**Observado**
* APIs de captura importadas por `SnagitCapture.exe` [R-CAPIMP]:
  * GDI: `BitBlt`, `StretchBlt`, `CreateDIBSection`.
  * DXGI/D3D11: `CreateDXGIFactory1`, `D3D11CreateDevice`.
  * HDR: `HdrCapture.dll!HdrCapture::CaptureHdrImage(HMONITOR)` devolve `D3D11_TEXTURE2D_DESC` /
    `D3D11_MAPPED_SUBRESOURCE`.
  * Seleção de janelas e objetos: `WindowFromPoint`, `ChildWindowFromPointEx`, `EnumWindows`, `MonitorFromRect`.
  * Cursor: `GetCursorInfo`, `DrawIconEx`, e em `GoTREC.dll` `CursorUtl::CursorAsBitmap`,
    `IsCustomCursor` e `GetRegistryCursorKeyNameForCursorTypeId`.
  * Atalhos globais: `RegisterHotKey` / `UnregisterHotKey`.
  * Área de transferência: `AddClipboardFormatListener`, `SetClipboardData`, `RegisterClipboardFormatW`.
* Modos de seleção modelados em .NET [R-CAPNET]: `SelectionSettingsRegion`, `SelectionSettingsWindow`,
  `SelectionSettingsMenu`, `SelectionSettingsScrollingWindow`, `SelectionSettingsClipboard`,
  `RegionSelectionType`, `WindowSelectionType`, `WindowSizeSelectionType`, `WindowCaptureTitlebarTransparency`,
  `TimedCaptureType`, `TimeDelayPopupControl`, `IntervalUnits`, `CaptureRestriction` (em R-COMNET).
* Existem `Interop.UIAutomationClient.dll` e `RecorderSDK.Win10ScreenCapture.dll` [L01].
* *Feature switches* `NewHdrCapture`, `NewMenuCapture` e `UniversalCaptureWindow`, todos `false` [L14].

**Inferido**
* Há três vias de captura: GDI (compatibilidade), DXGI/Windows.Graphics.Capture (moderna, com aceleração)
  e um caminho próprio para monitores HDR com conversão de profundidade de bits.
* A seleção de janelas e regiões faz-se sobre uma imagem congelada do ecrã, com deteção da janela ou
  controlo sob o cursor (hierarquia de janelas, e provavelmente UI Automation para os elementos).
* A captura de menus em cascata e a opção de transparência da barra de título são casos especiais.
* A captura temporizada tem dois tipos: atraso único ou intervalo repetido (`IntervalUnits`).

**Por saber**
* Que via é escolhida em cada caso e porquê.
* Comportamento exato com DPI misto entre monitores.
* Lógica de deteção de elementos de UI.

---

## 3. Captura com deslocamento (scrolling) e panorâmica

**Observado**
* `TSCV.Stitching.dll` exporta [R-STI]: `PhaseCorrelationTranslationDetector` (`PerformDFT`, `PerformIDFT`,
  `CalculateCorrelationMatrix`), `BasicStitcher::CalcResultImage`, `BasicBorderDetection` (`AddBorders`,
  `CalculateFinalImageSize`), `MemoryEfficientImageProvider` (`SaveMat`, `GetFolderPath`,
  `MINIMUM_LOADED_IMAGES`), `PreviewImage::AddCapture` e `Utilities::MakeRowTransparent` / `MakeColumnTransparent`.
* `SnagitCapture.exe` importa `ScrollWindowEx`, `GetScrollInfo`, `SetScrollPos` e `ScrollDC` [R-CAPIMP].
  `CaptureInterop` exporta `IScrollDetectorWrapper`, `IScrollDetectorController` e `ShowScrollError` [R-CAPIMP].
* UI de panorâmica: `PanoramicCaptureHUD`, `PanoramicPreviewHUD`, `PanoramicCapturingControls` [R-CAPNET].
  `VideoRecording.dll` exporta `CapturePanoramic` [R-CAPIMP].
* `Messages/Stitching.json`: 20 mensagens de espera por idioma (em 6 idiomas) [L05/L02].

**Inferido**
* **Scrolling**: a app desloca a janela-alvo de forma programática, tira várias capturas, calcula o
  deslocamento entre capturas consecutivas por **correlação de fase (FFT)**, remove as zonas fixas
  (cabeçalhos/rodapés, via deteção de bordas) e compõe uma imagem alta. Os fragmentos são guardados em
  disco para poupar memória.
* **Panorâmica**: o utilizador desloca o conteúdo à mão enquanto a app captura fotogramas; a junção é a mesma.

**Por saber**
* Mecanismo exato para deslocar cada tipo de janela (mensagens de scroll, roda do rato, UI Automation).
* Limiares de aceitação e critérios de falha (`ScrollingErrType`).

---

## 4. Gravação de vídeo

**Observado**
* `VideoRecording.dll` exporta `CVideoRecordingController` / `CVideoRecordingUIController`, com `CaptureToggle`,
  `MuteAudio`, `MuteSystemAudio`, `IncludeCursor`, `TogglePIP(rect, …)`, `CaptureImage` (fotograma durante a
  gravação), `SwitchToVideoCapture`, `OnCameraDeviceChanged` e `GetTempCaptureFilePath` [R-CAPIMP].
* `AVStreamEncoder.Controllers.dll`: `CHardwareDeviceProvider` (`GetAudioSourceDevices`,
  `GetVideoSourceDevices`, `GetResolutionRestrictions`) [R-CAPIMP]. Gravador `GOTREC::RecorderManager`
  (`setCaptureCamera`, `clearDeviceAudioSettings`) [R-CAPIMP].
* UI de gravação [R-CAPNET]: `RecordingHud`, `ReadyToRecordHud`, `CountdownState`, `RecordingState`,
  `PauseNotification`, `MicMutedAlert`, `WebcamSwapWindow`, `PipShapePopup`, `CursorSettingsPopup`,
  medidor de áudio WASAPI (`NativeWasapiCapture`, `IAudioCaptureClient`, `RippleBarsMeter`).
* **Desenho no ecrã durante a gravação** [R-CAPNET]: `ScreenDrawWindow`, `AnnotationArrow`,
  `AnnotationRectangle`, `AnnotationStep`, `ClickEffect`, `CursorHighlight`, `ScreenDrawAnnotationHistory`.
* Editor de vídeo [R-EDIMP, R-EDNET]: `VideoEditing.dll!CVidOpManager` (`CanUndo`, `CanRedo`,
  `GetUnissuedEdit`), `VideoCut`, `VideoClip`, `CombineVideosDialog`, `CreateGifDialog` (`GifOptimizeType`,
  `GifScaleUnitType`), `VideoFromImages` (vídeo a partir de imagens com gravação de narração),
  `FixVideoRotationInfoDialog`, `VideoPlaybackControls`.
* Codificação: `MFMP4Encoder.dll`, `MFPlat`, `MFReadWrite`, `mp4v2.dll`, `AnimatedGIFDecoder/Source.dll` [L01, R-EDIMP].
* `deepfilternet3_minimal.onnx` (12,4 MB) e `onnxruntime.dll` [L01].

**Inferido**
* Grava ecrã, webcam (picture-in-picture com forma configurável), microfone e áudio do sistema para MP4
  (H.264/AAC via Media Foundation), com pausa e contagem decrescente.
* O modelo DeepFilterNet3 serve para **supressão de ruído** do microfone.
* O editor de vídeo é simples: cortar segmentos, juntar clips, exportar GIF otimizado e extrair fotogramas.

**Por saber**
* fps, bitrate, codec e contentor exatos, e limites de resolução.
* Se a supressão de ruído é aplicada em tempo real ou depois.

---

## 5. Captura de passos (Step Capture)

**Observado**
* `IStepCaptureHud`, `StepCaptureHUD`, `StepCaptureViewModel`, `StepCapturedEventArgs` [R-CAPNET].
  `CStepCaptureItem` [R-CAPIMP]. `StepCaptureItem` em Outputs [R-COMNET]. `StepCaptureFileTypeItemViewModel`
  na biblioteca [R-LIB].
* Vídeos de ajuda `step-capture-large.mp4` e `step-capture-to-camtasia-editor.mp4` [L01].

**Inferido**
* Modo em que cada clique do utilizador gera uma captura com o passo numerado. O resultado é um conjunto
  de passos que se pode exportar (por exemplo, para documentação ou vídeo) e que aparece na biblioteca como
  tipo próprio.

**Por saber**
* Evento que dispara cada passo, formato do conjunto de passos em disco e anotações automáticas.

---

## 6. Editor: modelo de documento e ferramentas

**Observado**
* Documento = imagem de fundo + lista de **objetos vetoriais editáveis** (`CaptureObjects`), guardado em
  `.snagx` (ZIP com JSON) [R-SNAGX, L03]. Pormenor em `02-formatos-de-ficheiro.md`.
* `ToolMode` observados em documentos: `Arrow`, `Callout`, `Text`, `Shape`, `Line`, `Highlight`, `Stamp`,
  `Step`, `Blur`, `Magnify`, `Simplify`, `DropZone`, `Image` [L03]. Nos temas aparecem também `Pen`, `Fill`
  e `Cursor` [L04].
* Ferramentas e painéis em .NET [R-EDNET]: `ToolsManager.ToolMode`, `ToolsData`, `CropFloaty`, `CutOutType`,
  `TextFloaty`, `SelectAllVm`, `ShadowPropertiesControl`, `StampGalleryManager`, `StampSearcher`,
  `OrganizeStampsDialog`, `ResizeCanvasDialog`, `RotateImageDialog`, `DocumentSize` (px/%/cm/pol.),
  `CanvasColorDialog`, `NewImageDialog`, `ZoomVm`, `Tagging`.
* Seleção inteligente [R-SEL]: `WandSelector`, `GlobalWandSelector` (varinha mágica local e global) e
  `LassoSelector`. Todos têm `Select(Mat, Point|Mat, tolerância, IProgress, CancellationToken)` e `Refine(…)`.
* Preenchimento (*inpainting*) [R-INP]: `ExemplarInpainter` (com parâmetros `UI…` e `RealWorld…`),
  `NavierStokesInpainter`, `Lingo6Inpainter` (horizontal/vertical) e `Dingo7Inpainter`.
* Ortografia: `hunspell-1.7-0.dll` + dicionários de/en-gb/en-us/es/fr/pt [R-EDIMP, L01].
* Undo/redo: `CommandHistory`, `CommandStore` [R-COMNET]. `UndoStackWindow` no menu de depuração [R-EDNET].
* Estilos: **QuickStyles** por ferramenta, agrupados em **temas** (`.snagtheme`, 4 cores de tema, fonte,
  sombra) e **favoritos** (`Favorites.json`) [L04, R-EDNET `ToolThemeManager`, `FavoritesProvider`].
* Texto rico: os textos guardam-se como **RTF codificado em Base64** (`RTFEncodedText`, `PlaceholderText`) [L03].

**Inferido**
* «Mover inteligente» e «Recortar/Cut Out» removem uma zona e preenchem o fundo com *inpainting*: uma
  variante para interfaces (UI), outra para fotografia e outra para gradientes horizontais/verticais.
* Os passos (`Step`) numeram-se automaticamente, com contadores separados para números, letras minúsculas
  e letras maiúsculas (`StepToolSequence*` na página).
* A ferramenta `DropZone` serve os modelos: zona onde se larga uma imagem, recortada pela forma.

**Por saber**
* Algoritmos exatos e parâmetros por omissão de tolerância da varinha mágica.
* Comportamento da ferramenta de texto com OCR («editar texto capturado»).

---

## 7. Efeitos de imagem

**Observado**
* Tipos de efeito [R-COMNET]: `EffectSettingsBorder`, `Caption`, `ColorAdjustment`, `ColorReplacement`,
  `Edge` (`EdgeType`), `Filter` (`FilterType`), `ImageResolution`, `PageCurl`, `PerspectiveShear`
  (`PerspectiveType`), `Rotation`, `Scale`, `Shadow`, `SpotlightMagnify`, `Trim`, `Watermark`
  (`WatermarkPositionControl`), e `TimeStampOrder` (carimbo de data na legenda).
* Cadeias de recursos: «Torn Edge», «Fade Edge», «Grayscale», «Invert», «Watermark», «Border», «Shadow» [L12].
* *Shaders* compilados `HighlightEffect.cso` e `PixelateEffect.cso` [L01].
* `PersistentEffects.xml` [L13]. Na página, campo `Effects: []` (vazio em todos os exemplos) [L03].
* «Efeitos rápidos» (`QuickEffectGalleryItemVm`) [R-EDNET]. Efeitos aplicáveis já na captura (`EditEffectsViewModel` no perfil) [R-CAPNET].

**Inferido**
* ~~Os efeitos são guardados como lista parametrizada não destrutiva~~ **→ RT06 refuta**: os efeitos são
  aplicados aos píxeis do fundo, e o original fica em `{GUID}.backup.png/.json` dentro do `.snagx`. Podem
  ser predefinidos num perfil de captura (confirmado em RT02/RT07).
* O realce (*highlight*) e a pixelização correm na GPU.

**Por saber**
* Esquema JSON de cada efeito dentro de `Effects` (sem exemplos preenchidos).
* Lista completa de filtros e de tipos de borda.

---

## 8. Simplificar (Simplify)

**Observado**
* Objetos `Simplify` com `SimplifyShape` (`Rectangle`, `RoundedRectangle`, `TextVariable`),
  `SimplifyColorIndex`, `SimplifyTextHeight`, `SimplifyLineSpacing` e `SimplifyAutoGenerated`. A página tem
  `SimplifySettings` (paleta de 4 cores, opacidade, `SuiDetail`, `ShowOriginal`) [L03].
* `TSCV.Recognition.dll` [R-REC]: `SuiManager` (`FindDominantColors`, `SetColors`, `GetColor`),
  `SuiMorphologyBasedTextBlockDetector` (`DetailLevelToTechnicalSettings`), `StrokeWidthBasedTextDetector`,
  `TextColorDetector` (`Vibrancy`), `Algorithms::RemoveDuplicateRegions` / `RemoveEncapsulatedRegions`.
* Paletas guardáveis (`.snagpalette`), `AutoSimplifyControls` [R-EDNET, L04]. Ativos `Simplify/*.pdf`
  (avatar, imagem, vídeo, cursores, botões Win/Mac) [L01].

**Inferido**
* Converte uma captura de UI num esquema estilizado: deteta blocos de texto e elementos por morfologia e
  largura de traço, extrai as cores dominantes e cobre cada elemento com uma forma da paleta (texto vira
  barras com a altura da linha). O utilizador pode ainda colocar ícones genéricos.

**Por saber**
* Mapeamento exato entre o nível de detalhe e os parâmetros técnicos.

---

## 9. Ocultação (Blur / Smart Redact)

**Observado**
* Objeto `Blur` com `BlurType` (`Gaussian`, `SolidBlack`, …), `BlurIntensity` e `ToolShape` [L03].
* `SmartRedactProperties { SmartRedactEnabled }` na página [L03]. `SmartRedactCategory`,
  `SmartRedactCategoryItem` e `SmartRedactBlurTypeVm` [R-EDNET].
* `haarcascade_frontalface_alt.xml` e `haarcascade_profileface.xml`. `opencv_objdetect480` é importado pelo
  editor [L01, R-EDIMP].

**Inferido**
* Deteta automaticamente categorias sensíveis (rostos por Haar cascades; texto como emails ou números via
  OCR) e propõe ocultá-las com o tipo de desfocagem escolhido.

**Por saber**
* ~~Lista de categorias~~ **→ RT05**: PostalAddress, PhoneNumber, WebUrl, IPAddress, Email,
  SocialSecurityNumber, CreditCardNumber, Date, Face e Other. Continuam por saber as regras exatas de deteção.

---

## 10. OCR («Grab Text») e tabelas

**Observado**
* Dois motores [R-COMNET]: `AbbyyFreOcr` / `AbbyyRtfMemoryWriter` (ABBYY FineReader Engine, com modelos
  `English/French/German/Spanish/PortugueseBrazilian.*` e muitos `.clc`/`.pat`) e `MsOcr`,
  `MsOcrTextFinder`, `MsOcrToTable` (OCR do Windows). Também `OcrGranularity`, `OcrResultDialog` e `OcrTextMetadata`.
* `DefaultProfiles.peps`: XML de perfis de exportação PDF do motor de OCR (`MaxQuality`,
  `PEM_TextAndPictures`, fontes em *subset*, …) [L07].
* Propriedade do Windows `TechSmith.Snagit.OCRText` (propID 113) [L08]. *Switch* `OcrLibrarySearch` [L14].

**Inferido**
* «Grab Text» extrai o texto (e tabelas) de uma captura para um diálogo editável e para a área de
  transferência, em RTF. O texto de OCR é indexado pelo Windows Search para pesquisar na biblioteca.

**Por saber**
* Critério de escolha entre ABBYY e Windows OCR. Idiomas ativos por omissão.

---

## 11. Modelos e combinação de imagens

**Observado**
* 22 modelos `.snagt` (JSON) em `%ProgramData%` com `TemplateName`, `Category`, `Keywords`, `Languages`,
  `LayoutArray`, `Sections` (cada uma com `SectionGraphics`), `DropZoneCount` e `Thumbnail` [L09].
* `Templates/Translations.json` (traduções dos nomes dos modelos) e `Templates/*.pdf` (indicadores de UI) [L01].
* `EditorDotNet.CombineImages` (25 tipos): `CanvasLayout`, `CombineTemplateType`, `DropZoneImageScaleType`,
  `PlacementDirections`, `TemplateGalleryManager`, `TemplateSettings`, `ReorderImagesControl` [R-EDNET].
* Na página: `AddSectionCount`, `Sections`, `ShowSectionGuides` [L03].

**Inferido**
* Combina várias capturas num único documento, de duas formas: disposição simples (lado a lado ou em
  grelha, com espaçamento) ou modelo com secções, cabeçalhos, passos e *drop zones*. Arrastar uma imagem
  para uma *drop zone* recorta-a e escala-a.

**Por saber**
* Algoritmo de disposição clássica.

---

## 12. Biblioteca e bandeja de recentes

**Observado**
* `AppSettings.json`: `LibraryDirectory` (pasta da biblioteca em Documentos) e `TrayMaxItemCount: 25` [L10].
* `Library.WindowsSearch` [R-LIB]: `WindowsSearchDatabase`, `WindowsSearchCrawlScopeManager`,
  `WindowsSearchStatusWatcher` e `TagIconCache`. Consultas SQL ao índice do Windows [L13]:
  `SELECT SYSTEM.ITEMURL, SYSTEM.DATECREATED, SYSTEM.MEDIA.DATEENCODED, … FROM SYSTEMINDEX`,
  `GROUP ON SYSTEM.FILEEXTENSION`, `GROUP ON SYSTEM.KEYWORDS`.
* *Handler* de propriedades `SnagxPropertyHandler64.dll` + esquema `.propdesc` com `AppName`, `AppCompany`,
  `AppVersion`, `WindowName`, `WebURL`, `OperatingSystemVersion` e `OCRText` [L08]. Fornecedor de miniaturas
  `SnagThumbnailProvider.dll` [L01].
* Agrupamentos da UI [R-LIB]: `YearItemViewModel`/`MonthItemViewModel`/`DayItemViewModel`, `ApplicationItemViewModel`,
  `WebSiteItemViewModel`, `TagItemViewModel`, por tipo (imagem/vídeo/passos). `CloudLibraryDetector`
  (Dropbox `info.json`, OneDrive). `LibraryMover` (via `IFileOperation`). `LibraryRestore` e `.snagarchive` [L13].
* Bandeja (`EditorDotNet.BottomPanel.Tray`): arrastar e largar, renomear, miniaturas com sobreposição de
  duração/tipo [R-EDNET]. `Tray.bin` (12 bytes) [L10]. Cache de miniaturas `Thumbnails/*.64.thumb` [L10].

**Inferido**
* A biblioteca **não tem base de dados própria**. Os ficheiros ficam numa pasta normal e a app depende do
  **Windows Search** para listar, agrupar e pesquisar, usando metadados que o seu *property handler* expõe
  (a partir do `metadata.json` de cada `.snagx`). As etiquetas guardam-se como `System.Keywords`.
* Quando o índice não está disponível existe um modo de recurso (`LibraryStoreFallbackChangeNotifier`).

**Por saber**
* Formato de `Tray.bin` e dos `.thumb`. Formato `.snagarchive`.

---

## 13. Partilha (Outputs)

**Observado**
* Saídas integradas modeladas na captura [R-CAPNET]: `ShareSettingsFile`, `FileSave`, `Email`, `Ftp`,
  `Printer`, `Program` e `ShareAutoNameSettings`.
* DLLs de *plugins* [L01]: Box, Dropbox, Email (MimeKit), Evernote, Excel, Word, PowerPoint, OneNote,
  GoogleDrive, OneDrive, SharePoint, Slack, MicrosoftTeams, YouTube, Screencast, Camtasia, CamtasiaOnline
  e MobileConnect.
* Modelo de *plugins* [R-COMNET, R-PLUG]: `IOutputter`, `OutputManager`, `OutputIds`, `PluginIds`,
  `OutputMenuFactory`, `ShareHistory` (`ShareHistory.xml`), `ProgramOutputManager` (`ProgramOutputs.xml`).
  Autenticação com `PkceFactory`, `DefaultBrowserAuthenticator` e `CredentialManager` (Credential Manager do
  Windows).
* Definições por instância em `%APPDATA%\…\Preferences\Output\{GUID-plugin}\{GUID-instância}\*.xml`
  (por exemplo, `EvernoteOutputSettings.xml` e `YouTubeOutputSettingsV3.xml`) [L10].
* Impressora virtual: controlador `SnagitD.dll` + `SNAGITP.GPD/INI/INF` [L15].
  Filtro «Printer Files (*.prn)» [L12].

**Inferido**
* Cada destino é um *plugin* .NET identificado por GUID, com definições próprias em XML e autenticação
  OAuth (PKCE no navegador por omissão). Os tokens ficam no Credential Manager.
* A impressora virtual permite «imprimir» de qualquer app para a ferramenta (captura de documento).
* «Mobile Connect» recebe imagens/vídeos do telemóvel por um servidor HTTP local (`System.Web.Http.SelfHost`).

**Por saber**
* Contratos exatos de cada *plugin*. Parâmetros de upload.

---

## 14. Perfis/presets de captura

**Observado**
* `Presets{0}.xml`, `SavedPresets`, extensões `.snagpresets` e `.snagprof` (importação) [L13].
* `PresetSerializer`, `ModifiedPresetsHandler`, `PresetHotkeyControl`, `EditPresetWindow` e
  `PresetsProfilesImportFileNames` [R-CAPNET]. Registo `Profiles\<Untitled>` com `SnagKey` [L11].

**Inferido**
* Um preset agrupa o tipo de seleção, efeitos, partilha, atraso, cursor e atalho. Guarda-se em XML e pode
  ser importado de versões antigas (`.snagprof`).

**Por saber**
* ~~Esquema XML dos presets~~ **→ RT07**: `Presets9.xml` (UTF-16, `XmlSerializer`) com 8 presets por omissão.
  Continua por saber o formato `.snagpresets` exportado.

---

## 15. Carimbos, cursores e recursos gráficos

**Observado**
* 9 categorias de carimbos (2 301 ficheiros): cada carimbo é um **PDF vetorial**, com `packageinfo.json`
  (nome da categoria e palavras-chave em 6 idiomas) [L05].
* 16 cursores em PDF + JSON com `cursor_hotspot_x/y` e `cursor_pre_scale` [L06].
* Pacotes de carimbos `.snagitstamps` e descarga a partir de uma *asset store* (`AssetStoreDownloader`,
  `DeepLinkHandler`) [L12, R-EDNET].

**Inferido**
* Os recursos vetoriais (PDF) são rasterizados à escala pedida, o que garante nitidez a qualquer tamanho.
* Os carimbos e passos ficam embebidos no documento (`Image` em Base64 de PDF ou PNG) [L03].

---

## 16. Exportação e formatos de imagem

**Observado**
* Filtros de gravar/abrir [L12]: BMP, OS/2 BMP, TIF, JPG/JPEG/JPE, GIF, PNG, TGA, RAS, WMF, EMF, EPS
  (tons de cinzento), WFX, WPG, PSD, ICO, CUR, PDF, MHT (página web com imagem), `.snag` (v8–2021),
  `.snagx`, WebP, MP4 e GIF animado.
* Registo `FileAssociations\CreatedFileExts = .cur*.eps*.ras*.snag*.snagx*.tga*.wfx*.wpg` [L11].

**Inferido**
* Exportação raster pelos filtros LEADTOOLS (`LfBmpx`, `LfPngx`, `LfTifx`, `LfPsdx`, `LfGifx`, …) e PDF
  por PDFLib/libhpdf. O documento é «achatado» (objetos + efeitos) ao exportar para formatos sem camadas.

---

## 17. Infraestrutura (fora do âmbito funcional, só para contexto)

**Observado**
* Licenciamento e identidade (`TSCLicensing`, `OfflineActivation`, `IdentityIntegration`), atualizador
  (`TSCUpdater`), telemetria (`ruiSDK`, `Trackerbird`, `DataAndPrivacyPreference`), relatórios de falha
  (crashpad, Backtrace), mensagens e inquéritos na app (`InAppMessages.json`, `Surveys/JtbdSurvey.json`),
  *onboarding* (`LearningCenter`, `EnhancedTooltips/*/index.html + .mp4`), *feature switches*
  (`features.json`), localização em 6 idiomas (DEU, ENU, ESN, FRA, JPN, PTB) [R-COMNET, L01, L14].
* Integração com o Explorador: `SnagitShellExt64.dll`, miniaturas e propriedades [L01].

**Nota de clean-room:** um dos documentos de exemplo fornecidos tem embebido o caminho absoluto da
máquina de quem o criou (campo `StampFile`). Esse dado **não** é reproduzido aqui. A app nova deve evitar
gravar caminhos absolutos nos documentos.

---

## 18. Checklist final

| # | Pergunta | Estado |
|---|---|---|
| 1 | Arquitetura de processos e tecnologias | Respondida (estático) |
| 2 | Modos de captura de imagem | Parcial: modos e APIs observados; escolha da via em execução por saber |
| 3 | Scrolling/panorâmica | Parcial: algoritmo inferido (correlação de fase); mecanismo de deslocamento por saber |
| 4 | Gravação de vídeo/áudio | Parcial: capacidades observadas; parâmetros de codificação por saber |
| 5 | Captura de passos | Parcial |
| 6 | Modelo de documento e ferramentas | Respondida para os 13 tipos de objeto observados |
| 7 | Efeitos | Parcial: lista de efeitos observada; esquema JSON por saber |
| 8 | Simplificar | Parcial (algoritmo inferido) |
| 9 | Smart Redact | Parcial |
| 10 | OCR | Respondida a nível de motores; critérios por saber |
| 11 | Modelos/combinar | Respondida (formato `.snagt` observado) |
| 12 | Biblioteca | Respondida (Windows Search + property handler) |
| 13 | Partilha | Respondida a nível de modelo; contratos por saber |
| 14 | Presets | Parcial (sem ficheiro de exemplo) |
| 15–16 | Recursos e exportação | Respondida |
| — | Comportamento em execução (UX, ficheiros, vídeo, efeitos, presets) | **Respondida em grande parte** em `04-observacao-runtime.md`; pendentes em RT13 |
