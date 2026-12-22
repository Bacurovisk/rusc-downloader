<#
Cria, uma única vez, o par de chaves que assina as versões novas do Rusc:
  pública:  crates\rusc-core\update.pub (vai no commit e dentro do programa)
  privada:  %USERPROFILE%\.rusc\update.key (só sua; vai nos Secrets do GitHub)

Uso: .\installer\new-key.ps1
Precisa do Node.js. Se a chave privada ou a senha se perder, os Rusc já
instalados deixam de aceitar atualizações e precisam ser reinstalados à mão.
#>
$ErrorActionPreference = 'Stop'
$public = Join-Path (Split-Path $PSScriptRoot) 'crates/rusc-core/update.pub'
$private = Join-Path $HOME '.rusc/update.key'
$secrets = 'https://github.com/Bacurovisk/rusc-downloader/settings/secrets/actions'

if (@(Get-Content $public).Count -gt 1) { throw "Já existe uma chave em $public" }
if (Test-Path $private) { throw "Já existe uma chave em $private" }
New-Item (Split-Path $private) -ItemType Directory -Force | Out-Null

# A mesma ferramenta e versão de sign.ps1. Ela pergunta a senha.
npx --yes '@tauri-apps/cli@2.13.1' signer generate -w $private
if ($LASTEXITCODE -ne 0) { throw "Falhou (código $LASTEXITCODE)" }

# A ferramenta embrulha a chave em base64; guardamos no formato do minisign.
$text = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([IO.File]::ReadAllText("$private.pub")))
[IO.File]::WriteAllText($public, $text)

Write-Host @"

Pronto. Agora:
1. Guarde uma cópia de $private e da senha num lugar seguro.
2. Em $secrets
   crie dois "Repository secrets":
     UPDATE_KEY           o conteúdo do arquivo (para copiar: Get-Content '$private' -Raw | Set-Clipboard)
     UPDATE_KEY_PASSWORD  a senha
3. Faça o commit de crates\rusc-core\update.pub.
"@
