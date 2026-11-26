# 04 — Observação em execução (runtime)

Sessão de 26/11/2026, com autorização explícita do utilizador para lançar a app (versão 27.0.1.13273,
Windows 11, monitor principal 3840×2160 a 125%). Método:

* Fotografia de referência (*antes*) de `%LOCALAPPDATA%\TechSmith`, `%APPDATA%\TechSmith`,
  `%ProgramData%\TechSmith`, da pasta da biblioteca (hash SHA-256 de cada ficheiro) e de
  `HKCU\Software\TechSmith`. Comparação no fim (*depois*).
* Interação pela interface (computer use): capturas de ecrã, cliques e teclas.
* Leitura das janelas da app (Win32 `EnumWindows`, `GetWindowDisplayAffinity`, UI Automation), dos
  processos (`Win32_Process`), dos *named pipes* e das ligações TCP.
* Os ficheiros produzidos foram lidos com scripts próprios (ZIP/JSON/XML e um leitor de caixas MP4).
* Conteúdos de terceiros foram evitados: as capturas foram feitas sobre zonas vazias do ambiente de
  trabalho e sobre um ficheiro de texto de teste criado para o efeito. O título de janela gravado nos
  metadados foi omitido.

IDs de observação: **RT01…RT14**. Complementam `01-relatorio-funcionalidades.md`.

---

## RT01 — Arranque e processos
* Lançar «Snagit» inicia `SnagitCapture.exe`, que por sua vez lança:
  * `SnagitEditor.exe /X` (o editor arranca de imediato, **oculto**, para abrir rapidamente depois da captura);
  * `SnagPriv.exe` (auxiliar, cria o pipe `\\.\pipe\SnagPriv.27d.3d`);
  * `crashpad_handler.exe` por processo (pipes `crashpad_<pid>_…`).
* Logo no arranque, os dois processos principais abrem ligações **HTTP (porta 80)** para um servidor
  externo. Coincide com a criação de ficheiros em `TrackerbirdFiles` (telemetria Revenera).
* Sair do processo de captura («Sair do Snagit Capture») termina também o `SnagPriv`. O editor continua
  aberto e independente até ser fechado.

## RT02 — Janela de captura
* Três modos: **All-In-One**, **Imagem** e **Vídeo**. Barra inferior: «Predefinições» (presets) e «+».
* Interruptores no modo Imagem: Visualizar no Editor, Copiar para a área de transferência, Cursor e
  Atraso de tempo (com submenu Atraso / Intervalo / Agenda).
* **Seleção** (modo Imagem): Região, Janela, Tela inteira, Etapas, Rolagem, Rolagem automática, Extrair
  texto e **Avançado** → Objeto, Áreas múltiplas, Menu, Área de transferência, Mão livre, Arquivo.
  No All-In-One: Região, Janela e Tela inteira.
* **Efeitos** aplicáveis na captura: Borda, Filtros, Sombra, Informações da captura, Substituição de
  cor, Dimensionar imagem, Arestas, Aparar, Ajuste de cor, Girar imagem, Marca d'água, Resolução da imagem;
  é possível encadear vários («Adicionar outro efeito»).
* **Compartilhar** (destinos): Camtasia Online/Editor, Screencast, Word, PowerPoint, Excel, OneNote,
  SharePoint, OneDrive, Google Drive, Dropbox, Box, Slack, Teams, Evernote, Arquivo, E-mail, FTP,
  Impressora; com possibilidade de vários destinos encadeados.
* Modo **Vídeo**: Abrir no (Editor), Seleção, Compartilhar, Câmera, Desenho na tela, Cursor, Microfone e
  Áudio do sistema. Por omissão, **câmara e microfone ligados**; áudio do sistema desligado.

## RT03 — Experiência de seleção
* Na primeira utilização aparece um **tutorial animado** («Como capturar uma área» → «Minha vez de
  tentar!»). Fica gravado no registo (`CaptureTutorialShown`, `PanoramicTutorialShown`).
* O ecrã fica **congelado e escurecido**; mira em linhas laranja que atravessam o ecrã; **lupa circular**
  junto ao cursor com as dimensões em **píxeis físicos** (ex.: «3840 x 2160» ao pairar sobre o ambiente de
  trabalho, que ilumina automaticamente a janela ou o monitor sob o cursor).
* Dica no topo («Clique, segure e arraste…») e botão «Tela inteira».
* Painel de ajuda de teclado (observado no modo vídeo): **Espaço** inicia a seleção, **Enter** termina-a,
  **setas** movem 1 píxel, **Esc** cancela, **F** ecrã inteiro, **M** liga/desliga a lupa, **G** guias de
  tamanho de vídeo, **Ctrl** fixa 16:9, **Shift** fixa 4:3, **F1** fecha a ajuda.
* Um arrasto de 350×180 pontos lógicos produziu 923×475 px, ou seja, a captura é feita em **resolução física**.

## RT04 — Autosave e biblioteca
* Cada captura é gravada **imediatamente e sem perguntar** na pasta da biblioteca
  (`Documentos\Snagit`), com o nome `AAAA-MM-DD_hh-mm-ss.snagx` (ou `.mp4` para vídeo).
* É criada a pasta **oculta** `.metadata\app\<NomeDaApp>.png` (ícone da aplicação capturada, usado para
  agrupar por aplicação na biblioteca).
* `metadata.json` real (Windows): `AppCompany`, `AppName`, `AppVersion` (lidos do executável da janela
  em primeiro plano), `CaptureDate`, `CaptureId` (GUID), `LanguageCode` (`pt-PT`),
  `OperatingSystemVersion` (texto completo), `WebURL` (vazio fora de navegadores), `WindowName` (título
  completo da janela; **dado potencialmente sensível**).
* As edições são gravadas automaticamente no próprio `.snagx`. **Ctrl+S abre «Salvar como»** (exportar
  para outro ficheiro/formato), não grava o documento.
* A bandeja inferior do editor («Mostrar recentes») lista as capturas da sessão. `Tray.bin` cresce (12 →
  628 → 772 B) à medida que se acrescentam itens.

## RT05 — Página `.snagx` gravada pela versão atual
Diferenças face aos exemplos fornecidos com a app (ver `02` §1):
* `DPI: 120`: reflete a **escala do monitor** (125% × 96), não um valor fixo de 72.
* Campo novo `CursorPosition: "x,y"` (posição do cursor no ecrã virtual, em píxeis; pode ser negativa
  com vários monitores).
* `SimplifySettings` tem agora `ActiveColorPaletteName` (`"ImageColors"`), `LockAllObjects`, `Opacity`
  (0–100) e `SuiDetail`.
* `SmartRedactProperties.RedactionTypesEnabled`: `PostalAddress`, `PhoneNumber`, `WebUrl`, `IPAddress`,
  `Email`, `SocialSecurityNumber`, `CreditCardNumber`, `Date`, `Face` e `Other` (resolve a pergunta
  aberta de §9 do relatório).
* No ZIP, os **PNG são guardados sem compressão** (método 0) e os JSON com Deflate. `thumbnail.png` tem o
  mesmo tamanho que a imagem de fundo (não é uma miniatura pequena).
* Objeto `Arrow` desenhado pelo utilizador: só grava os campos relevantes (sem `StartPoint`/`EndPoint`;
  `PointsArray` com inteiros).

## RT06 — Efeitos são destrutivos, com cópia do original
* Foram aplicados dois «efeitos rápidos» (borda rasgada + dobra de página) e desenhada uma seta.
* Resultado no ficheiro:
  * `Effects` **não existe**: o efeito foi **aplicado aos píxeis** do PNG de fundo (923×475 → 953×505,
    porque a sombra e a dobra aumentam a tela);
  * o original fica no mesmo ZIP como **`{GUID}.backup.png`** + **`{GUID}.backup.json`** (página antes
    dos efeitos, sem objetos);
  * os objetos vetoriais (a seta) continuam editáveis por cima;
  * o `DPI` da página mudou de 120 para 139 depois dos efeitos (**causa por saber**).
* Conclusão: «não destrutivo» só se aplica aos objetos. Os efeitos têm **um** nível de reversão (cópia de
  segurança da imagem original).

## RT07 — Presets (`Presets9.xml`)
* Ficheiro `%LOCALAPPDATA%\TechSmith\Snagit\Presets9.xml` (o número é a versão do esquema), **UTF-16**,
  `XmlSerializer` .NET, raiz `<SavedPresets>` com `Version`, `SelectedMode`, as configurações correntes
  dos modos `AllInOne`, `Image`, `Video` e `OneClick`, e a lista `<Presets>`.
* 8 presets por omissão: All-In-One, Imagem, Vídeo, Abrir no Camtasia Online, Abrir no Camtasia Editor,
  **Captura de rolagem** (`SelectionModePanoramic`), **Extrair texto** (`SelectionModeOcr`) e **Captura de
  etapas** (`SelectionModeStepCapture`).
* Campos por preset (amostra): `CaptureMode`, `SelectionMode`, `SelectionSettingsRegion{RegionSelectionType,
  Region{Left,Top,Width,Height}, SetPosition}`, `CaptureEffects`, `CaptureCursor`, `CopyToClipboard`,
  `PreviewInEditor`, `OpenInLocation`, `TimedCaptureType`, `DelayDuration`, `IntervalDuration`,
  `IntervalUnits`, `IntervalDiscardIdentical`, `ScheduledCaptureTime`, `HotKey`, `HotKeyModifiers`,
  `ShareDestinationIds`, `ShareAutoNameSettings{FileFormat "<Prefix><AutoNum>", Prefix, Digits,
  StartNumber, Overwrite}`, `ShareSettingsFile/FileSave/Email/Ftp/Program` (formato, qualidade, BPP,
  transparência, PDF multipágina e margens), e no vídeo `EnableWebcam`, `SelectedWebcamDevice`,
  `SelectedWebcamPlacement`, `PipShape`, `EnableMicrophone`, `SelectedMicrophone{DevicePath, DisplayName,
  Availability}`, `EnableSystemAudio`, `EnableBackgroundNoiseRemoval`, `CursorHighlightEnabled/Color`,
  `ClickAnimationEnabled/Color`, `ScreenDrawStartsOn`, `ScreenDrawFadeDelay` e `MultiTrackMode`.
* As cores são serializadas em duplicado (`A,R,G,B` e `ScA,ScR,ScG,ScB`, o formato `System.Windows.Media.Color`).
* Os presets guardam **caminhos absolutos** (`FolderName`).

## RT08 — Gravação de vídeo
* Fluxo: Capturar → seleção da região (com a ajuda de teclado de RT03) → painel **«Pronto para gravar»**
  (resumo do cursor, câmara, áudio do sistema e microfone; caixa «Mostrar contagem regressiva») → barra
  com Gravar, câmara, microfone, dimensões editáveis (`924 × 476`), captura de imagem, reiniciar e
  cancelar → **contagem decrescente 3-2-1** → gravação → **Shift+F10** pára → o vídeo abre no editor.
* Dica na primeira vez: «remove automaticamente o ruído de fundo» (registo
  `BackgroundNoiseRemovalAcknowledged`). Confirma o uso do modelo de supressão de ruído (§4 do relatório).
* Ficheiro produzido (`.mp4`, 150 KB, 8,3 s):
  * `ftyp mp42/isom`;
  * vídeo **H.264 High Profile, nível 4.0**, 924×476 (dimensões **arredondadas a par**), base de tempo
    30000;
  * **frame rate variável**: 40 amostras em 8 s com o ecrã parado (só se codificam fotogramas quando há
    alterações; o teto nominal é provavelmente 30 fps);
  * pista **AAC estéreo 44,1 kHz** presente **mesmo com microfone e áudio do sistema desligados** (pista
    silenciosa).
* `GifExportOptions.xml` (criado ao abrir o vídeo): perfis de GIF `ScreenVideo` (5 fps, 1280×720),
  `HighMotionVideo` (15 fps, 640×360, *dithering*), `ReducedFileSize` (3 fps, 400×400) e `Custom`, com
  `SkipSimilarFrames`, `NumberOfLoops` e transições.

## RT09 — Janelas de controlo invisíveis nas capturas
* As janelas HUD da captura com rolagem («Barra de ferramentas de captura de rolagem» e
  `PanoramicPreviewHudWindow`) têm **`WDA_EXCLUDEFROMCAPTURE` (0x11)** em `GetWindowDisplayAffinity`.
  Não aparecem em capturas nem em gravações, incluindo as da própria app. A barra também diz
  «(Removeremos Snagit da imagem)».
* `RecorderWindow` é uma janela transparente que cobre **todo o ecrã virtual** (os dois monitores:
  −1536,0 → 3072,1728 em coordenadas lógicas).

## RT10 — Rolagem automática e panorâmica
* **Rolagem automática**: depois de «Capturar», aparecem **setas laranja** nos limites da área com
  deslocamento e a dica «Clique em uma seta para captura de rolagem automática». Com o Bloco de notas
  moderno (WinUI) as setas ficaram nos limites do ecrã e não da janela. A deteção não reconheceu a área
  de texto deste editor (**por saber** se é limitação geral do controlo ou da sessão).
* **Rolagem (panorâmica)**: tutorial próprio → seleção da região → barra (invisível nas capturas, RT09) com
  estado «Pronto», a dica «role lentamente para obter os melhores resultados» e uma pré-visualização ao vivo
  («Visualizar»).
* No teste, com rolagens de 3 entalhes, o resultado (606×925) **não aumentou** e juntou dois
  fotogramas incoerentes (linhas 062–082 por cima de 029–049). Depois disso o editor mostrou um aviso
  («A imagem não tem o visual esperado? Veja a ajuda»).
* Conclusão: a junção depende de **sobreposição suficiente** entre fotogramas consecutivos. A app não
  bloqueia rolagens demasiado rápidas; avisa depois.

## RT11 — Editor (primeira impressão)
* Barra superior: Editor, Biblioteca, Assets (externo), Capturar, Criar | Favoritos, Seta, Texto,
  Callout, Forma, Seleção, «Mais» | Copiar tudo, **Compartilhar link** (destaque).
* Painel direito com **Estilos rápidos** (tema «Iniciante») e **Ferramenta Propriedades** (cor, sombra,
  pontas, largura, opacidade, «Selecionar tudo»). Rodapé: Mostrar recentes, Etiqueta, zoom,
  dimensões da imagem, **Efeitos** e **Propriedades**.
* Painel de efeitos: grelha de **efeitos rápidos** + lista Borda, Arestas, Informações da captura,
  Perspetiva, Ondulação de página, Sombra, Filtros, Ajuste de cor, …

## RT12 — Registo e definições alteradas
* `HKCU\Software\TechSmith\SnagIt`: contadores (`CaptureCount`, `RecordingCompletedCount`) e *flags* de
  *onboarding* (`OnboardingCapture`, `OnboardingMarkup`, `OnboardingRecord`, `HasEditorEverShown`,
  `ScreenDrawAnimationDisplayed`, …), `MessageBalloons\CaptureHelp`, estado das barras BCG.
* Ficheiros novos: as 3 capturas, `.metadata\app\*.png`, `GifExportOptions.xml`, um perfil **WebView2**
  completo em `%LOCALAPPDATA%\TechSmith\Snagit\WebView2Cache` (conteúdo web dentro da app) e
  `TrackerbirdFiles\*.cfg/.logtmp` (telemetria). Alterados: `Tray.bin` e os XML do *plugin* YouTube.

## RT13 — O que continua por saber
* Captura HDR, menus em cascata, Áreas múltiplas e Mão livre (não testados).
* Rolagem automática num controlo compatível (navegador) e junção bem-sucedida.
* Comportamento exato do *frame rate* com movimento contínuo; *bitrate*.
* Esquema dos ficheiros `.snagpresets` exportados e `.snagarchive`.
* Formatos binários `Tray.bin` e `*.thumb`.

## RT14 — Efeitos secundários deixados no PC (para limpeza, se desejado)
* `Documentos\Snagit\2026-11-26_18-11-24.snagx`, `…_18-13-53.mp4`, `…_18-16-56.snagx` (capturas de teste) e
  `.metadata\app\Claude.png`.
* Contadores e *flags* de *onboarding* no registo; cache WebView2.
* Separador do Bloco de notas com o ficheiro de teste (na área temporária da sessão).
