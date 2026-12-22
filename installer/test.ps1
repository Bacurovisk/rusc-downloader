<#
Teste do instalador gerado em dist\: instala, usa, atualiza por cima e
desinstala, conferindo arquivos, registro e processos.

ATENÇÃO: mexe na instalação do usuário atual e no fim desinstala o Rusc (os
dados ficam). Feito para o CI; não rode no PC em que você usa o Rusc.
#>
$ErrorActionPreference = 'Stop'
$setup = Get-Item (Join-Path (Split-Path $PSScriptRoot) 'dist/rusc-downloader-*-setup-x64.exe')
$app = "$env:LOCALAPPDATA\Programs\Rusc Downloader"
$data = "$env:LOCALAPPDATA\Rusc Downloader"
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$hostKey = 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\rusc.downloader'
$firefoxKey = 'HKCU:\Software\Mozilla\NativeMessagingHosts\rusc.downloader'
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Rusc Downloader.lnk"

function Assert([bool]$Condition, [string]$What) {
    if (-not $Condition) { throw "FALHOU: $What" }
    Write-Host "ok: $What"
}

function Invoke-App([string]$Exe, [string[]]$Arguments) {
    $p = Start-Process $Exe -ArgumentList $Arguments -PassThru
    if (-not $p.WaitForExit(120000)) { throw "Não terminou em 2 minutos: $Exe $Arguments" }
    $p.ExitCode
}

function Wait-Until([scriptblock]$Condition) {
    for ($i = 0; $i -lt 300 -and -not (& $Condition); $i++) { Start-Sleep -Milliseconds 100 }
    [bool](& $Condition)
}

# Lista os pipes em vez de abrir o do Rusc, para não ocupar uma conexão dele.
function Test-Pipe { [IO.Directory]::GetFiles('\\.\pipe\') -contains '\\.\pipe\rusc-downloader' }

function Test-Running { [bool](Get-Process rusc-core -ErrorAction SilentlyContinue) }

function Get-Autostart { (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).'Rusc Downloader' }

if ((Test-Path $app) -or (Test-Running)) { throw 'O Rusc já está instalado ou aberto neste PC.' }
$silent = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'

# Instalação nova
Assert ((Invoke-App $setup ($silent + '/TASKS=autostart')) -eq 0) 'instalou'
foreach ($f in 'rusc-core.exe', 'rusc-ui.exe', 'rusc-host.exe', 'rusc-plugin.exe', 'LICENSE.txt', 'extension\manifest.json', 'plugins\telegram.zip') {
    Assert (Test-Path "$app\$f") "arquivo $f"
}
Assert (Test-Path $shortcut) 'atalho no menu Iniciar'
Assert ((Get-Autostart) -eq "`"$app\rusc-core.exe`"") 'início com o Windows'
$manifest = (Get-Item $hostKey).GetValue('')
Assert ((Get-Content $manifest -Raw | ConvertFrom-Json).path -eq "$app\rusc-host.exe") 'captura pelo navegador registrada'
$manifest = (Get-Item $firefoxKey).GetValue('')
Assert ((Get-Content $manifest -Raw | ConvertFrom-Json).allowed_extensions -contains 'rusc-downloader@bacurovisk.github.io') 'captura pelo Firefox registrada'
Assert (-not (Test-Running)) 'instalação silenciosa não abre o programa'
$info = (Get-Item "$app\rusc-core.exe").VersionInfo
Assert ($info.ProductName -eq 'Rusc Downloader') 'dados de versão no executável'

# Encerrar pela linha de comando
Assert ((Invoke-App "$app\rusc-core.exe" '--quit') -eq 3) '--quit sem núcleo aberto'
Start-Process "$app\rusc-core.exe"
Assert (Wait-Until { Test-Pipe }) 'núcleo abriu'
Assert ((Invoke-App "$app\rusc-core.exe" '--quit') -eq 0) '--quit encerra o núcleo'
Assert (-not (Test-Running)) 'núcleo encerrado quando --quit volta'

# Atualizar por cima com o programa aberto
Start-Process "$app\rusc-core.exe"
Assert (Wait-Until { Test-Pipe }) 'núcleo abriu de novo'
$before = (Get-Process rusc-core).Id
Set-Content "$app\extension\antigo.js" 'x'
Remove-ItemProperty $runKey 'Rusc Downloader'
Assert ((Invoke-App $setup ($silent + '/OPENWINDOW=1')) -eq 0) 'atualizou com o programa aberto'
Assert (Wait-Until { (Test-Running) -and (Get-Process rusc-core).Id -ne $before }) 'núcleo novo voltou para a bandeja'
Assert ((Get-CimInstance Win32_Process -Filter "Name = 'rusc-core.exe'").CommandLine -like '*--open') 'volta com a janela'
# Já cumpriu o papel; o resto do teste é só com o núcleo.
Wait-Until { Get-Process rusc-ui -ErrorAction SilentlyContinue } | Out-Null
Stop-Process -Name rusc-ui -Force -ErrorAction SilentlyContinue
Assert (-not (Test-Path "$app\extension\antigo.js")) 'pasta da extensão renovada'
Assert (-not (Get-Autostart)) 'atualização não religa o início com o Windows'
Assert (Wait-Until { Test-Path "$data\rusc.db" }) 'dados preservados'

# Desinstalar com o programa aberto. O desinstalador se copia para a pasta
# temporária e termina depois do processo iniciado aqui.
Assert (Wait-Until { Test-Pipe }) 'núcleo pronto'
Invoke-App "$app\unins000.exe" $silent | Out-Null
Assert (Wait-Until { -not (Test-Path $app) }) 'pasta do programa removida'
Assert (-not (Test-Running)) 'núcleo encerrado'
Assert (-not (Test-Path $shortcut)) 'atalho removido'
Assert (-not (Test-Path $hostKey)) 'registro do navegador removido'
Assert (-not (Test-Path $firefoxKey)) 'registro do Firefox removido'
Assert (Test-Path "$data\rusc.db") 'dados do usuário mantidos no modo silencioso'
Write-Host 'Instalador aprovado.'
