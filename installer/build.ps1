<#
Gera em dist\ tudo o que vai para um lançamento:
  rusc-downloader-<versão>-setup-x64.exe   instalador (Inno Setup)
  rusc-downloader-<versão>-x64.zip         versão portátil, usada pelo Scoop
  rusc-downloader.json                     manifesto do Scoop
  SHA256SUMS                               hashes dos arquivos acima
  winget\                                  manifestos para enviar ao winget
  firefox\                                 extensão para enviar à loja da Mozilla
  chrome\                                  extensão para enviar às lojas do Chrome e do Edge
  msix\                                    pacotes da Microsoft Store: o de teste e, se o
                                           installer\msix\identity.json estiver preenchido, o de envio

Uso: .\installer\build.ps1
Precisa do Rust, das Build Tools do Visual Studio e do Inno Setup 6
(winget install JRSoftware.InnoSetup).
#>
param(
    # Pasta com os executáveis já compilados (pula a compilação).
    [string]$BinDir
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$dist = Join-Path $root 'dist'
$repo = 'https://github.com/Bacurovisk/rusc-downloader'
$utf8 = [Text.UTF8Encoding]::new($false)

function Invoke-Checked([scriptblock]$Command) {
    & $Command
    if ($LASTEXITCODE -ne 0) { throw "Falhou (código $LASTEXITCODE): $Command" }
}

function Get-Sha256([string]$Path) { (Get-FileHash $Path -Algorithm SHA256).Hash }

# Sempre com \n, para o conteúdo não depender de onde foi gerado.
function Write-Text([string]$Path, [string]$Text) {
    [IO.File]::WriteAllText($Path, $Text.Replace("`r`n", "`n").TrimEnd() + "`n", $utf8)
}

Set-Location $root

# --- Versão: uma só, a do Cargo.toml ---
$cargoToml = [IO.File]::ReadAllText((Join-Path $root 'Cargo.toml'))
if ($cargoToml -notmatch '(?ms)^\[workspace\.package\].*?^version = "(\d+\.\d+\.\d+)"') {
    throw 'Versão não encontrada no Cargo.toml'
}
$version = $Matches[1]
$extVersion = ([IO.File]::ReadAllText((Join-Path $root 'extension/manifest.json')) | ConvertFrom-Json).version
if ($extVersion -ne $version) {
    throw "Versões diferentes: Cargo.toml $version, extension/manifest.json $extVersion"
}

# Data do commit em todos os arquivos: a hora do build não muda o resultado.
$epoch = Invoke-Checked { git log -1 --format=%ct }
$date = [DateTimeOffset]::FromUnixTimeSeconds([long]$epoch).UtcDateTime
$env:SOURCE_DATE_EPOCH = $epoch

# --- Compilar ---
if (-not $BinDir) {
    $target = 'x86_64-pc-windows-msvc'
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $before = $env:CARGO_ENCODED_RUSTFLAGS
    # Separados por 0x1F porque os caminhos podem ter espaços.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        # Sem depender do Visual C++ Redistributable, que um Windows novo não tem.
        '-Ctarget-feature=+crt-static'
        # Sem data de compilação nem caminhos deste PC dentro dos executáveis.
        '-Clink-arg=/Brepro'
        "--remap-path-prefix=$cargoHome=/cargo"
        "--remap-path-prefix=$root=/rusc"
    ) -join [char]0x1F
    try {
        Invoke-Checked { cargo build --workspace --release --locked --target $target }
    }
    finally {
        $env:CARGO_ENCODED_RUSTFLAGS = $before
    }
    $BinDir = Join-Path $root "target/$target/release"
}

# --- Juntar os arquivos do programa ---
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
$stage = Join-Path $dist 'app'
New-Item $stage -ItemType Directory -Force | Out-Null
foreach ($exe in 'rusc-core.exe', 'rusc-ui.exe', 'rusc-host.exe', 'rusc-plugin.exe') {
    Copy-Item (Join-Path $BinDir $exe) $stage
}
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $stage 'LICENSE.txt')
Copy-Item (Join-Path $root 'extension') $stage -Recurse
Remove-Item (Join-Path $stage 'extension/test') -Recurse
# --- Zips (à mão: ordem e datas fixas) ---
Add-Type -AssemblyName System.IO.Compression
function New-Zip([string]$ZipPath, [string]$Folder) {
    $names = [string[]](Get-ChildItem $Folder -Recurse -File |
        ForEach-Object { $_.FullName.Substring($Folder.Length + 1).Replace('\', '/') })
    [Array]::Sort($names, [StringComparer]::Ordinal)
    $zipStream = [IO.File]::Create($ZipPath)
    $zip = [IO.Compression.ZipArchive]::new($zipStream, [IO.Compression.ZipArchiveMode]::Create)
    foreach ($name in $names) {
        $entry = $zip.CreateEntry($name, [IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = [DateTimeOffset]::new($date)
        $out = $entry.Open()
        $bytes = [IO.File]::ReadAllBytes((Join-Path $Folder $name))
        $out.Write($bytes, 0, $bytes.Length)
        $out.Dispose()
    }
    $zip.Dispose()
    $zipStream.Dispose()
}

# Plugins oficiais, prontos para o usuário escolher em "Instalar plugin".
New-Item (Join-Path $stage 'plugins') -ItemType Directory | Out-Null
foreach ($plugin in Get-ChildItem (Join-Path $root 'plugins') -Directory) {
    New-Zip (Join-Path $stage "plugins/$($plugin.Name).zip") $plugin.FullName
}
foreach ($f in Get-ChildItem $stage -Recurse -File) { $f.LastWriteTimeUtc = $date }

$zipName = "rusc-downloader-$version-x64.zip"
$zipPath = Join-Path $dist $zipName
New-Zip $zipPath $stage

# Pacote da extensão para enviar à Mozilla. Numa subpasta para não ir para a
# página do lançamento: sem a assinatura dela, o Firefox não o instala.
$firefox = Join-Path $dist 'firefox'
New-Item $firefox -ItemType Directory | Out-Null
$firefoxExt = Join-Path $firefox 'extension'
Copy-Item (Join-Path $stage 'extension') $firefoxExt -Recurse
$manifestPath = Join-Path $firefoxExt 'manifest.json'
$manifest = [IO.File]::ReadAllText($manifestPath) | ConvertFrom-Json
# Só o Chrome, o Edge e o Brave usam estes campos; o Firefox avisa que não os conhece.
$manifest.PSObject.Properties.Remove('key')
$manifest.PSObject.Properties.Remove('minimum_chrome_version')
Write-Text $manifestPath ($manifest | ConvertTo-Json -Depth 5)
New-Zip (Join-Path $firefox "rusc-downloader-$version-firefox.zip") $firefoxExt
Remove-Item $firefoxExt -Recurse

# O mesmo zip serve à Chrome Web Store e à loja do Edge. Vai sem "key" (é a
# loja que define o ID) e sem o que é só do Firefox: o Edge recusa
# "background.scripts".
$chrome = Join-Path $dist 'chrome'
$chromeExt = Join-Path $chrome 'extension'
New-Item $chrome -ItemType Directory | Out-Null
Copy-Item (Join-Path $stage 'extension') $chromeExt -Recurse
$manifestPath = Join-Path $chromeExt 'manifest.json'
$manifest = [IO.File]::ReadAllText($manifestPath) | ConvertFrom-Json
$manifest.PSObject.Properties.Remove('key')
$manifest.PSObject.Properties.Remove('browser_specific_settings')
$manifest.background.PSObject.Properties.Remove('scripts')
Write-Text $manifestPath ($manifest | ConvertTo-Json -Depth 5)
New-Zip (Join-Path $chrome "rusc-downloader-$version-chrome-edge.zip") $chromeExt
Remove-Item $chromeExt -Recurse

# --- Microsoft Store (MSIX) ---
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw 'makeappx.exe não encontrado. Instale o Windows SDK pelas Build Tools do Visual Studio.' }
$msix = Join-Path $dist 'msix'
New-Item $msix -ItemType Directory | Out-Null

function New-Msix([string]$Name, [string]$Publisher, [string]$PublisherName, [string]$DisplayName, [string]$File) {
    $folder = Join-Path $msix 'app'
    Copy-Item $stage $folder -Recurse
    # Quem instala pela loja usa a extensão das lojas dos navegadores, que fala
    # com o núcleo sem passar pelo rusc-host.
    Remove-Item (Join-Path $folder 'extension') -Recurse
    Remove-Item (Join-Path $folder 'rusc-host.exe')
    Copy-Item (Join-Path $PSScriptRoot 'msix/Assets') $folder -Recurse
    # A loja exige que o primeiro número não seja 0 e que o último seja: a 0.6.0 vira 1.6.0.0.
    $v = [version]$version
    $text = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'msix/AppxManifest.xml')).
        Replace('@VERSION@', "$($v.Major + 1).$($v.Minor).$($v.Build).0")
    foreach ($field in @{ NAME = $Name; PUBLISHER = $Publisher; PUBLISHER_NAME = $PublisherName; DISPLAY_NAME = $DisplayName }.GetEnumerator()) {
        $text = $text.Replace("@$($field.Key)@", [Security.SecurityElement]::Escape($field.Value))
    }
    Write-Text (Join-Path $folder 'AppxManifest.xml') $text
    # Índice dos ícones em cada tamanho.
    $makepri = Join-Path $sdk.DirectoryName 'makepri.exe'
    $config = Join-Path $PSScriptRoot 'msix/priconfig.xml'
    Invoke-Checked { & $makepri new /pr $folder /cf $config /mn (Join-Path $folder 'AppxManifest.xml') /of (Join-Path $folder 'resources.pri') /o | Out-Null }
    Invoke-Checked { & $sdk.FullName pack /o /d $folder /p (Join-Path $msix $File) | Out-Null }
    Remove-Item $folder -Recurse
}

# Sem assinatura: este OID é o que deixa o Windows 11 instalar com
# Add-AppxPackage -AllowUnsigned. Não serve para enviar à loja.
New-Msix 'Bacurovisk.RuscDownloader.Teste' 'CN=RuscTeste, OID.2.25.311729368913984317654407730594956997722=1' `
    'Bacurovisk' 'Rusc Downloader (teste)' "rusc-downloader-$version-teste.msix"
$identity = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'msix/identity.json')) | ConvertFrom-Json
if ($identity.name) {
    # Também sem assinatura: quem assina é a loja.
    New-Msix $identity.name $identity.publisher $identity.publisherName 'Rusc Downloader' "rusc-downloader-$version-store.msix"
}

# --- Instalador ---
$iscc = @(
    $env:ISCC
    (Get-Command iscc -ErrorAction SilentlyContinue).Source
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 não encontrado. Instale com: winget install JRSoftware.InnoSetup' }
$isccArgs = @(
    '/Qp'
    "/DVersion=$version"
    "/DSourceDir=$stage"
    "/DOutputDir=$dist"
    "/DIconFile=$(Join-Path $root 'assets/rusc.ico')"
    (Join-Path $PSScriptRoot 'rusc.iss')
)
Invoke-Checked { & $iscc @isccArgs }
$setupName = "rusc-downloader-$version-setup-x64.exe"
$setupPath = Join-Path $dist $setupName

# --- Scoop ---
$scoop = [ordered]@{
    version      = $version
    description  = 'Gerenciador de downloads leve, gratuito e de código aberto'
    homepage     = $repo
    license      = 'GPL-3.0-or-later'
    notes        = @(
        'Para atualizar, feche antes o Rusc no ícone da bandeja (Sair).'
        'Captura pelo navegador: carregue a pasta "$dir\extension" na página de extensões, com o modo do desenvolvedor ligado.'
    )
    architecture = [ordered]@{
        '64bit' = [ordered]@{
            url  = "$repo/releases/download/v$version/$zipName"
            hash = (Get-Sha256 $zipPath).ToLowerInvariant()
        }
    }
    shortcuts    = @(, @('rusc-core.exe', 'Rusc Downloader', '--open'))
    post_install = '& "$dir\rusc-host.exe" --install | Out-Null'
    pre_uninstall = @(
        'Start-Process "$dir\rusc-core.exe" -ArgumentList ''--quit'' -Wait'
        'if ($cmd -eq ''uninstall'') {'
        '    & "$dir\rusc-host.exe" --uninstall | Out-Null'
        '    Remove-ItemProperty ''HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'' ''Rusc Downloader'' -ErrorAction SilentlyContinue'
        '}'
    )
}
Write-Text (Join-Path $dist 'rusc-downloader.json') ($scoop | ConvertTo-Json -Depth 5)

# --- winget ---
$winget = Join-Path $dist 'winget'
New-Item $winget -ItemType Directory | Out-Null
foreach ($template in Get-ChildItem (Join-Path $PSScriptRoot 'winget') -Filter *.yaml) {
    $text = [IO.File]::ReadAllText($template.FullName).
        Replace('@VERSION@', $version).
        Replace('@DATE@', $date.ToString('yyyy-MM-dd')).
        Replace('@SHA256@', (Get-Sha256 $setupPath))
    Write-Text (Join-Path $winget $template.Name) $text
}

# --- Hashes ---
$sums = foreach ($name in $setupName, $zipName, 'rusc-downloader.json') {
    "$((Get-Sha256 (Join-Path $dist $name)).ToLowerInvariant())  $name"
}
Write-Text (Join-Path $dist 'SHA256SUMS') ($sums -join "`n")

Remove-Item $stage -Recurse
Write-Host "`nPronto em ${dist}:"
$sums | Write-Host
