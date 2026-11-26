# 02 — Formatos de ficheiro que a app original lê e grava

Referências `R-*` e `L*` como em `01-relatorio-funcionalidades.md` §0.
Este documento descreve **estrutura e semântica observadas**, não código. Serve de base a uma eventual
função de **importação** na app nova e para fundamentar o desenho do formato próprio.

Resumo:

| Extensão / ficheiro | Contentor | Papel | Estado |
|---|---|---|---|
| `.snagx` | ZIP (Deflate) + JSON + PNG | documento de captura editável (atual) | **Observado em pormenor** |
| `.snag` | desconhecido | documento legado (v8–2021) | Só nome do filtro [L12] |
| `.snagt` | JSON (UTF-8 com BOM) | modelo de combinação | Observado [L09] |
| `.snagtheme` | JSON | tema de estilos rápidos | Observado [L04] |
| `.snagpalette` | JSON | paleta de cores (Simplificar) | Observado [L04] |
| `Favorites.json` | JSON | estilos favoritos | Observado [L04] |
| `packageinfo.json` | JSON | metadados de uma categoria de carimbos | Observado [L05] |
| `Cursor/*.json` | JSON | *hotspot* de cursor vetorial | Observado [L06] |
| `.snagitstamps` | desconhecido (provavelmente ZIP) | pacote de carimbos | Só nome [L12, L13] |
| `Presets{n}.xml` | XML UTF-16 (`XmlSerializer`) | presets de captura | **Observado em runtime** [RT07] |
| `.snagpresets`, `.snagprof` | desconhecido | exportação/importação de presets | Só nomes [L13] |
| `GifExportOptions.xml` | XML UTF-8 | perfis de exportação GIF | Observado [RT08] |
| `.mp4` (gravação) | MP4 (`mp42`), H.264 High@4.0 VFR + AAC 44,1 kHz | vídeo | Observado [RT08] |
| `.snagarchive` | desconhecido | arquivo/restauro da biblioteca | Só nome [L13] |
| `.snagtz` | desconhecido | pacote de temas (inferido) | Só nome [L13] |
| `AppSettings.json`, `features.json`, `ProgramOutputs.xml`, `*OutputSettings*.xml` | JSON/XML | definições | Observado [L10, L14] |
| `ShareHistory.xml`, `RecentFonts.json`, `MyColors.json`, `PersistentEffects.xml`, `Tools.xml`, `Tools2.xml`, `CombineDialogProperties.json`, `MaintenanceInfoCache.json` | JSON/XML | estado da UI | Só nomes [L13] |
| `Tray.bin`, `Thumbnails/*.64.thumb` | binário próprio | cache da bandeja e miniaturas | Só cabeçalho [L10] |
| Registo `HKCU\Software\TechSmith\Snagit` | registo | estado de janelas e associações | Observado [L11] |
| Imagem/vídeo de exportação | BMP, TIF, JPG, GIF, PNG, TGA, RAS, WMF, EMF, EPS, WFX, WPG, PSD, ICO, CUR, PDF, MHT, WebP, MP4, GIF animado | saída | Lista observada [L12] |

---

## 1. `.snagx`: documento de captura

### 1.1 Contentor

Ficheiro **ZIP** normal (assinatura `PK\x03\x04`, método 8 = Deflate) [R-SNAGX, L02]. Entradas observadas
em 18 ficheiros [L03]:

| Entrada | Obrigatória | Conteúdo |
|---|---|---|
| `index.json` | sim | lista de páginas |
| `metadata.json` | sim | metadados da captura |
| `thumbnail.png` | sim | miniatura renderizada |
| `{GUID}.json` | sim (uma por página) | página: fundo + objetos |
| `{GUID}.png` | não (12 de 18) | imagem de fundo da página (ausente em documentos só vetoriais/modelo) |

O GUID está em maiúsculas, entre chavetas, e é o mesmo para o JSON e o PNG da página.

### 1.2 `index.json`

```json
{ "Pages": ["{GUID}.json"], "Version": "1.0" }
```
Todos os exemplos têm uma única página. **Por saber:** se a app suporta várias páginas.

### 1.3 `metadata.json`

| Campo | Tipo | Notas |
|---|---|---|
| `Version` | string | `"1.0"` |
| `CaptureDate` | string | `"AAAA-MM-DD hh:mm:ss"` (hora local, sem fuso; inferido) |
| `Tags` | string[] | etiquetas do utilizador (opcional) |
| `AppName`, `AppCompany`, `AppVersion` | string | aplicação capturada (opcional; versão Windows) |
| `WindowName` | string | título da janela capturada |
| `WebURL` | string | URL quando a captura vem de um navegador |
| `CaptureId`, `LanguageCode`, `OperatingSystemVersion` | string | opcionais |

Estes campos correspondem às propriedades do Windows `TechSmith.Snagit.*` do `.propdesc` [L08]. São
expostos ao Windows Search pelo *property handler* (inferido).

### 1.4 Página `{GUID}.json`: campos de topo

| Campo | Tipo/forma | Exemplo/semântica |
|---|---|---|
| `Version` | string | `"1.0"` |
| `SoftwareVersion` | string | `"2027.0.0.13005"`, `"2023.2.0"` |
| `ExportedFromPlatform` | `"win"` \| `"mac"` | formato partilhado entre plataformas |
| `PreSnagx` | bool | documento convertido de `.snag` (inferido) |
| `DPI` | número | `72` |
| `CaptureCanvasWidth`/`Height` | número (px) | tamanho da tela |
| `CaptureBackgroundImage` | string | nome da entrada PNG de fundo |
| `CaptureBackgroundLocation` | `"x,y"` | posição do fundo na tela |
| `BackgroundSize` | `"w,h"` | tamanho de desenho do fundo |
| `CaptureBackgroundColor` | `#AARRGGBB` | cor da tela |
| `GradientBackgroundColor` | objeto | `{ GradientAngle, GradientColors[], GradientStyle: "GradientStyleSolid" … }` |
| `CornerRadiusRatio` | 0–1 | cantos arredondados da tela |
| `CaptureColorSpace` | Base64 | **perfil ICC** completo (sRGB IEC61966-2.1 nos exemplos) |
| `CaptureObjects` | array | objetos de anotação (§1.5) |
| `Effects` | array | efeitos de imagem (vazio em todos os exemplos; **esquema por saber**) |
| `Sections`, `AddSectionCount`, `ShowSectionGuides` | | estrutura de modelo (§3) |
| `SimplifySettings` | objeto | `{ CurrentColorPalette[4], IsLocked, ShowOriginal, SimplifyOpacity, SuiDetail }` |
| `SmartRedactProperties` | objeto | `{ SmartRedactEnabled }` |
| `StepToolSequenceNumeric` / `…LowercaseLetter` / `…UppercaseLetter` | inteiro | próximo valor de cada sequência de passos |
| `ImageExpansionFromObjects`, `ViewBoxExpansionFromObjects` | `["x,y","x,y"]` | expansão da tela por objetos fora da imagem |
| `ShouldAutoZoomToFit`, `CanvasScrollLocation` | | estado de vista |

### 1.5 Objetos (`CaptureObjects[]`)

**Convenções de codificação** [L03]:
* Cores: `"#AARRGGBB"` (alfa primeiro).
* Pontos: **strings** `"x,y"` com até 6 casas decimais, em px da tela; `PointsArray` tem normalmente 2 cantos
  (caixa delimitadora ou extremos da linha).
* Texto: `RTFEncodedText` = RTF em Base64; `PlaceholderText` idem; `PlainText` para passos.
* Imagens embebidas (`Image`): Base64 de **PNG** (`iVBOR…`) ou **PDF** (`JVBER…`) para recursos vetoriais.
* `ObjectID`: GUID em maiúsculas, sem chavetas.

**Campos comuns** (presentes na maioria dos tipos): `ToolMode`, `ObjectID`, `PointsArray`, `StartPoint`,
`EndPoint`, `Opacity` (0–100), `ForegroundColor`, `BackgroundColor`, `StrokeWidth`, `DashType`
(`Solid`/`Dash`), `RotationAngle`, `AspectRatio`, `DropShadowEnabled`, `ShadowColor`, `ShadowBlur`,
`ShadowOpacity`, `ShadowDirectionX/Y`, `IsLocked` (0/1), `IsFlattened`, `Anchored`, `ObjectPriority`,
`DropZoneGroupId`, `IgnoresUndoAll`.

**Campos específicos por `ToolMode`** (união observada):

| ToolMode | Campos específicos |
|---|---|
| `Arrow` | `ArrowStart`, `ArrowEnd` (`Flat`, `Round`, `RoundedArrow`, `TaperArrow`, `BarbedArrow`), `ArrowStartWidth`, `ArrowEndWidth`, `BezierCurve` |
| `Line` | `ArrowStart`, `ArrowEnd` |
| `Shape` | `ToolShape` (`Rectangle`, `RoundedRectangle`, `Ellipse`), `BorderStyle` (`Inset`, `Middle`, `Outset`), `CornerRadiusRatio` |
| `Callout` | `CalloutShape` (`CTRoundedRectWithArrow`, `CTBalloon2`, `CTBalloon6`, `CTArrow1`…), `CalloutStyle`, `CalloutTails[]`, `ControlPoints[]`, `TailStyle` (`Arrow`, `Triangle`, `None`), `TailHeadStyle`, `TailLineStyle`, `TailWidth`, `TailColor`, `BorderStyle` + campos de texto |
| `Text` | `TextStyle` (`Standard`), `Placeholder`, `CalloutShape`, `TailStyle` + campos de texto |
| (campos de texto) | `FontFamily`, `FontName`, `FontSize`, `RTFEncodedText`, `PlaceholderText`, `TextOutlineColor`, `TextOutlineWidth`, `TextSelectionBold/Italic/Underline/Strikethrough/Color`, `ToolHorizontalAlign` (`Left`/`Center`/`Right`), `ToolVerticalAlign` (`Top`/`Center`), `ToolPadding`, `FitToWidth`, `Antialiasing`, `TextDeselectBehavior` (`Delete`), `CurrentScale` |
| `Highlight` | `BackgroundColor`, `Opacity`, `PointsArray` |
| `Blur` | `BlurType` (`Gaussian`, `SolidBlack`), `BlurIntensity`, `FillColor`, `ToolShape`, `CornerRadiusRatio` |
| `Magnify` | `MagnifyScale` (%), `MagnifyOffset` (`"dx,dy"`), `ToolShape`, `BorderStyle` |
| `Step` | `StepStyle` (`Circle`…), `StepSequenceType` (`Number`…), `PlainText` (`"1"`), `Image` (glifo PDF) |
| `Stamp` | `Image` (PDF/PNG embebido), `StampFile` (caminho de origem, **absoluto**) |
| `Image` | `Image` (PNG/PDF embebido) |
| `DropZone` | `ToolShape`, `CornerRadiusRatio`, `Image`, `ImagePosition` (`"x,y"` relativo), `ImageSize` |
| `Simplify` | `SimplifyShape` (`Rectangle`, `RoundedRectangle`, `TextVariable`), `SimplifyColorIndex`, `SimplifyTextHeight`, `SimplifyLineSpacing`, `SimplifyAutoGenerated`, `FillColor`, `ToolHorizontalAlign` |

Ordem de desenho: a ordem do array (inferido; existe ainda `ObjectPriority`).

**Por saber:** objetos `Pen`, `Fill` e `Cursor` (só vistos em temas), anotações de vídeo, `Effects`.

### 1.5b Complementos observados em runtime (RT04–RT06)
* PNG guardados **sem compressão** no ZIP (método 0); JSON com Deflate. `thumbnail.png` tem o tamanho real.
* `DPI` reflete a escala do monitor (120 a 125%). Campo `CursorPosition: "x,y"` (ecrã virtual).
* `SimplifySettings` com `ActiveColorPaletteName`, `LockAllObjects` e `Opacity`;
  `SmartRedactProperties.RedactionTypesEnabled[]`.
* **Efeitos aplicados**: sem lista `Effects`; o fundo `{GUID}.png` já inclui o efeito e o original fica em
  `{GUID}.backup.png` + `{GUID}.backup.json` (página sem objetos).
* `metadata.json` real inclui `AppCompany/AppName/AppVersion` da app em primeiro plano, `CaptureId`,
  `LanguageCode`, `OperatingSystemVersion` e `WindowName` (título completo da janela).
* Biblioteca: pasta oculta `.metadata\app\<NomeDaApp>.png` com o ícone de cada aplicação de origem.

### 1.6 Notas para um leitor (importação) na app nova
* Preferir `{GUID}.backup.*`, quando existe, como «original», e tratar o fundo atual como «com efeitos».
* Tolerar tipos numéricos flexíveis (`1` vs `1.0`; `IsLocked` inteiro ou bool nos modelos).
* Ignorar `StampFile`; usar sempre o `Image` embebido.
* Converter o RTF para o modelo de texto próprio (subconjunto: fonte, tamanho, cor, B/I/U/S, alinhamento).
* Aplicar o perfil ICC ao converter o fundo para o espaço de trabalho.

---

## 2. Recursos de estilo

### 2.1 `.snagtheme` (JSON)
```text
{ Name, Id (GUID), Version "5.0", ExportedFromPlatform,
  ThemeColors: [4 × "#AARRGGBB"], FontFamily, FontEmphasis, DropShadow, IsChecked, IsDefault,
  QuickStyles: [ { Version "2.0", ToolMode, IsDefault, Opacity, StrokeWidth, ForegroundColor,
                   BackgroundColor, ShadowColor, DashType, DropShadowEnabled, LineType, ArrowType,
                   LineStartCap, LineEndCap, ArrowStart, ArrowEnd, ArrowStartWidth, ArrowEndWidth,
                   ArrowWidth, ArrowColor, TailHeadStyle, TailWidth, TailColor, TailLineStyle,
                   CalloutTails, … } × 138 ] }
```
Distribuição de `ToolMode` no tema «Basic»: Callout 20, Text 16, Step 16, Magnify 16, Cursor 16,
Shape 14, Arrow 12, Line 8, Pen 8, Fill 8, Highlight 4 [L04]. Cópias do utilizador ficam em
`%LOCALAPPDATA%\…\Themes\{Id}.snagtheme`, com cópia de segurança em `Themes\Backup` [L10].

### 2.2 `.snagpalette`
`{ Id, Name, PaletteColors: [4 × "#AARRGGBB"] }` [L04]. Cópias do utilizador: `Palettes\{Id}.snagpalette` [L10].

### 2.3 `Favorites.json`
`{ SchemaVersion: 1, CustomQsAdded: bool, Quickstyles: [QuickStyle…] }`, com o mesmo esquema de QuickStyle
do tema, mais `ToolShape`, `CalloutShape`, `StepStyle` e `StepSequenceType` [L04].

### 2.4 Carimbos: `packageinfo.json`
`{ Version "1.0", AssetCategory, Category: {en,de,es,fr,ja,pt}, Stamps: [ { Filename "NNN_nome.pdf",
Keywords: {en,…,pt: "a, b, c"} } ] }` [L05]. Cada carimbo é um PDF vetorial na mesma pasta.

### 2.5 Cursores
`{ cursor_hotspot_x, cursor_hotspot_y, cursor_pre_scale }` + PDF homónimo [L06].

---

## 3. `.snagt`: modelo de combinação

JSON numa só página [L09]. Campos de topo: `TemplateName`, `Category`, `Keywords`, `Languages`,
`CreatedDate`, `Version`, `ExportedFromPlatform`, `Thumbnail` (Base64), `CaptureCanvasWidth`/`Height`,
`CaptureBackgroundColor`, `GradientBackgroundColor`, `DPI`, `DropZoneCount`, `LayoutArray`,
`CaptureObjects`, `Sections`.

Cada **secção**: `{ DropZoneGroupId, IsLocked, MinRequiredVersion "2.0", PointsArray, StartPoint, EndPoint,
RotationAngle, SectionGraphics: [objeto…] }`. Os objetos da secção usam o esquema de §1.5 (texto, *drop
zones*, passos), com `ObjectPriority` para a ordem.

---

## 4. Definições e estado

| Ficheiro | Local | Estrutura observada |
|---|---|---|
| `AppSettings.json` | `%LOCALAPPDATA%\TechSmith\Snagit` | `{ LibraryDirectory, TrayMaxItemCount, DisableShareContextualFileName }` [L10] |
| `features.json` | `%APPDATA%\TechSmith` | `{ "SnagitV27.0": { <Switch>: bool, … } }` [L14] |
| `ProgramOutputs.xml` | `%LOCALAPPDATA%\…` | UTF-16, `XmlSerializer` → `<ArrayOfProgramOutputSettings/>` [L10] |
| `Preferences\Output\{plugin}\{instância}\*.xml` | `%APPDATA%\…` | XML por destino, por exemplo `<evernote_config>` com campos de destino e opções de UI; os segredos têm campos próprios, vazios aqui [L10] |
| `Snagit.tscsupport` | `%LOCALAPPDATA%\…` | JSON de diagnóstico (`ProductName`, `FeaturePath`, `CrashDumpPath`, …) [L10] |
| `RegInfo.ini` | `%ProgramData%\…` | INI (18 B) [L10] |
| Registo | `HKCU\Software\TechSmith\Snagit` | `FileAssociations\CreatedFileExts`; `Profiles\<nome>\SnagKey` (DWORD); `SnagItEditor\Settings\BCG*` (estado de barras, `WindowPlacement` binário, `Recent File List`, `Pinned`) [L11] |

## 5. Ficheiros binários próprios (só cabeçalhos)

* `Tray.bin` (12 B): `be88 0000 0000 0000 fffe ff00` [L10]. **Formato por saber.**
* `Thumbnails/*.64.thumb`: começa por `08 00 cd ab`, seguido de inteiros de 32 bits (dimensões prováveis).
  Os nomes seguem os padrões `<hex16>.64.thumb`, `CImageGalleryItem 27.0.1 <md5>.64.thumb` e
  `StampProp 27.0.1 <md5>.64.thumb` [L10]. **Formato por saber**; é cache que se pode descartar.

## 6. Integração com o Windows Search

Esquema `.propdesc` com 7 propriedades `TechSmith.Snagit.*` (String; `formatID` GUID próprio + `propID`
105–113): `OperatingSystemVersion`, `WebURL`, `WindowName`, `AppVersion`, `AppCompany`, `AppName` e
`OCRText` [L08]. A biblioteca consulta `SYSTEMINDEX` por `System.ItemUrl`, datas, dimensões, duração e
`System.Keywords` [L13].

## 7. Formatos de exportação

Lista completa de filtros observada em [L12]: BMP, OS/2 BMP, TIF, JPG/JPEG/JPE, GIF, PNG, TGA, RAS,
WMF, EMF, EPS (tons de cinzento), WFX, WPG, PSD, ICO, CUR, PDF, MHT, `.snag`, `.snagx`, WebP, MP4,
GIF (animado) e `.prn` (impressão para ficheiro).
