# Snagit_one — análise para uma ferramenta própria de captura e anotação

Este repositório guarda a **Fase 1 (análise)** de um projeto para construir uma aplicação própria de
captura de ecrã, anotação e partilha, com funcionalidades semelhantes às de uma ferramenta comercial
instalada no PC (versão 27.0.1.13273, Windows x64), e o código da app nova — **Recorte** — em [`app/`](app/) (MVP, Windows + macOS).

| Documento | Conteúdo |
|---|---|
| [docs/01-relatorio-funcionalidades.md](docs/01-relatorio-funcionalidades.md) | Relatório por funcionalidade: observado / inferido / por saber, com Evidence IDs |
| [docs/02-formatos-de-ficheiro.md](docs/02-formatos-de-ficheiro.md) | Formatos que a app original lê e grava |
| [docs/03-especificacao-funcional.md](docs/03-especificacao-funcional.md) | Especificação funcional da app nova (nome de trabalho: **Recorte**), para **Windows e macOS** |
| [docs/04-observacao-runtime.md](docs/04-observacao-runtime.md) | Observação em execução (autorizada): UX, ficheiros gravados, vídeo, efeitos, presets |
| [docs/05-prototipo-tecnico.md](docs/05-prototipo-tecnico.md) | Fase 2, passo 0: protótipo Rust + Tauri 2, resultados e decisão |
| [docs/06-mvp.md](docs/06-mvp.md) | **MVP** em [`app/`](app/): cobertura dos requisitos, medições, verificação e próximos passos |
| [docs/07-assinatura.md](docs/07-assinatura.md) | Assinatura (Windows) e notarização (macOS) no CI: segredos necessários |
| [docs/08-v1.md](docs/08-v1.md) | **v1** por marcos: M1 (editor completo e partilha local), M2 (OCR), M3 (combinar capturas), M4 (captura com rolagem) e M5 (vídeo) e M6-A (inglês, tutorial, controlos e URL na seleção, HDR, e-mail, SVG) e M6-B (paridade macOS: captura, cursor, OCR, rolagem, vídeo, áudio, elementos de UI, impressora, HDR e miniaturas no Finder) feitos, exceto modo passos e menus em cascata no macOS; ensaios à mão por fazer |
| [docs/09-v2.md](docs/09-v2.md) | **v2** por marcos: M1 (edição avançada e lote), M2 (privacidade e texto), M3 (passos, várias páginas, modelos e vídeo de imagens), M4 (menus, várias áreas, webcam e panorâmica manual), M5 (vídeo avançado, sem IA; fundo da webcam adiado), M6 (simplificar, remover fundo e ícones) e M7 (FTP/SFTP, histórico, impressora virtual, importar .snagx, HEIF e miniaturas no Explorador; nuvem e pesquisa adiadas) feitos |
| [docs/10-v3.md](docs/10-v3.md) | **v3**: M1 (gravação multipista — ecrã, cursor, câmara, microfone e sistema em pistas, editáveis depois no Estúdio) feito no Windows e no macOS; M2 (partilha por link) adiado |
| [docs/11-comparacao.md](docs/11-comparacao.md) | Comparação com o site público da ferramenta original (nov. 2026): correções ao estado e propostas |
| [docs/evidence-index.json](docs/evidence-index.json) | Índice das evidências REA (ID, operação, artefacto, SHA-256) |

## Metodologia

* **Primeiro, análise estática** (docs 01–02). Depois, com autorização explícita, **observação em
  execução** (doc 04): interação pela UI, comparação antes/depois de ficheiros e registo, leitura de
  janelas (Win32/UI Automation), processos, pipes e ligações de rede. Nenhum código foi instrumentado nem
  descompilado.
* Ferramentas:
  * **REA** (`rea-agents`), para inventário do diretório, classificação PE/CLI, importações e exportações
    nativas, metadados .NET (nomes de tipos e namespaces) e inventário ZIP. Cada conclusão cita o
    `evidence_id` (prefixo `ev_…`; o ID completo está em `docs/evidence-index.json`).
  * **Leitura direta** de ficheiros de dados fornecidos com a app (JSON/XML/ZIP), das definições do
    utilizador e do registo (só leitura). Estas observações têm IDs `L01…L15`, com caminho e SHA-256,
    em `docs/01-relatorio-funcionalidades.md` (§0).
* **Não foi descompilado nenhum código** (nem IL, nem pseudocódigo nativo). Os nomes de tipos e funções
  serviram só como *pistas funcionais*.

## Regras de clean-room para a Fase 2

1. Reimplementar **comportamento** descrito nestes documentos, nunca código da original.
2. Não reutilizar ícones, imagens, carimbos, cursores, modelos, temas, vídeos, textos de interface,
   mensagens, nomes, extensões de ficheiro nem a marca da original.
3. A leitura opcional do formato de documento da original (importação) é feita a partir do esquema
   observado e descrito em `02-formatos-de-ficheiro.md`, sem copiar código.
4. Os ficheiros de exemplo da app original **não** são incluídos neste repositório.
