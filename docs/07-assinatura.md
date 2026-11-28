# 07 — Assinatura e notarização (PLT-02)

O workflow [`app.yml`](../.github/workflows/app.yml) assina os instaladores **só se** existirem estes
segredos no repositório (GitHub → Settings → Secrets and variables → Actions). Sem eles, o CI continua a
gerar pacotes **não assinados**: o Windows mostra o aviso do SmartScreen e o macOS o do Gatekeeper.

## Windows (Authenticode)

| Segredo | Conteúdo |
|---|---|
| `WINDOWS_CERTIFICATE` | certificado de assinatura de código em PFX, codificado em base64 (`[Convert]::ToBase64String([IO.File]::ReadAllBytes("cert.pfx"))`) |
| `WINDOWS_CERTIFICATE_PASSWORD` | palavra-passe do PFX |

O CI importa o PFX para o armazém do utilizador do runner e passa a impressão digital ao Tauri
(`bundle.windows.certificateThumbprint`, SHA-256, carimbo temporal da DigiCert). Assina o executável e os
instaladores NSIS e MSI. Um certificado **EV**, ou o serviço Azure Trusted Signing, remove o aviso do
SmartScreen logo à partida; um certificado OV precisa de ganhar reputação.

## macOS (Developer ID + notarização)

| Segredo | Conteúdo |
|---|---|
| `APPLE_CERTIFICATE` | certificado «Developer ID Application» exportado em `.p12`, em base64 (`base64 -i cert.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | palavra-passe do `.p12` |
| `APPLE_SIGNING_IDENTITY` | ex.: `Developer ID Application: Nome (TEAMID)` |
| `APPLE_ID` | Apple ID da conta de programador |
| `APPLE_PASSWORD` | palavra-passe **específica de app** (appleid.apple.com → Iniciar sessão e segurança) |
| `APPLE_TEAM_ID` | Team ID (10 caracteres) |

Com estas variáveis, a CLI do Tauri cria um *keychain* temporário, assina com *hardened runtime*, envia
para a notarização da Apple e agrafa o bilhete ao `.app`/`.dmg`. É preciso uma conta Apple Developer
(paga).

**Sem certificado** (compilações locais, ou o CI sem estes segredos), o `tauri.conf.json` tem
`bundle.macOS.signingIdentity: "-"`: o pacote sai com **assinatura local** («ad hoc»), completa e válida
(`codesign -v`), que só serve para esta máquina. Sem ela, o Tauri assinava só o executável e o
`codesign -v` falhava («code has no resources but signature indicates they must be present»), o que pode
impedir o macOS de guardar as permissões (Gravação do ecrã, Acessibilidade, Microfone). Com o segredo, a
`APPLE_SIGNING_IDENTITY` sobrepõe-se a este valor.

## Verificação depois de assinar

```powershell
Get-AuthenticodeSignature .\Recorte_0.2.0_x64-setup.exe | Format-List Status, SignerCertificate
```

```bash
codesign --verify --deep --strict --verbose=2 Recorte.app
spctl --assess --type execute --verbose Recorte.app
xcrun stapler validate Recorte.dmg
```

> Os certificados e as palavras-passe são segredos: ficam só nos *GitHub Secrets*, nunca no repositório.
