<#
Assina o instalador que está em dist\, criando ao lado dele o .minisig que o
Rusc confere antes de se atualizar. Usado pelo release.yml.

Uso: .\installer\sign.ps1
A chave vem de TAURI_SIGNING_PRIVATE_KEY e TAURI_SIGNING_PRIVATE_KEY_PASSWORD
(nomes da ferramenta que assina).
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$setup = Get-Item (Join-Path $root 'dist/rusc-downloader-*-setup-x64.exe')

# Bytes 2 a 9 da segunda linha: o número da chave.
function Get-KeyId([string[]]$Lines) {
    if ($Lines.Count -lt 2) { throw 'Sem chave pública: rode installer\new-key.ps1' }
    [BitConverter]::ToString([Convert]::FromBase64String($Lines[1]), 2, 8)
}
$public = Get-KeyId (Get-Content (Join-Path $root 'crates/rusc-core/update.pub'))

npx --yes '@tauri-apps/cli@2.13.1' signer sign $setup.FullName
if ($LASTEXITCODE -ne 0) { throw "Falhou (código $LASTEXITCODE)" }

# A ferramenta embrulha a assinatura em base64; publicamos no formato do minisign.
$sig = "$($setup.FullName).sig"
$text = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([IO.File]::ReadAllText($sig)))
Remove-Item $sig
if ((Get-KeyId ($text -split "`n")) -ne $public) {
    throw 'A chave dos Secrets não é o par de crates\rusc-core\update.pub: o Rusc recusaria a atualização'
}
[IO.File]::WriteAllText("$($setup.FullName).minisig", $text)
Write-Host "Assinado: $($setup.Name).minisig"
