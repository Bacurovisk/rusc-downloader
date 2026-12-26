; Instalador do Rusc Downloader (Inno Setup 6.3 ou mais novo).
; Não compile direto: use installer\build.ps1, que gera os executáveis e passa
; Version e SourceDir para cá.

#ifndef Version
  #error Use installer\build.ps1 para gerar o instalador
#endif

; Nunca mude: é por ele que uma versão nova reconhece a instalada.
#define AppGuid "{0A6EE38B-C277-4791-A703-33139298DF80}"
#define AppName "Rusc Downloader"
#define RepoUrl "https://github.com/Bacurovisk/rusc-downloader"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"

[Setup]
AppId={{#AppGuid}
AppName={#AppName}
AppVersion={#Version}
AppVerName={#AppName} {#Version}
AppPublisher=Bacurovisk
AppPublisherURL={#RepoUrl}
AppSupportURL={#RepoUrl}/issues
AppUpdatesURL={#RepoUrl}/releases
VersionInfoVersion={#Version}

; Só para o usuário atual, sem administrador. Os dados ficam em outra pasta
; (%LOCALAPPDATA%\Rusc Downloader) e não são tocados ao atualizar.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#AppName}
DisableProgramGroupPage=yes
DisableReadyPage=yes
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\rusc-core.exe

ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 1809
MinVersion=10.0.17763

; O núcleo é encerrado em PrepareToInstall; isto cobre o que ainda sobrar.
CloseApplications=force
RestartApplications=no

SourceDir={#SourceDir}
OutputDir={#OutputDir}
OutputBaseFilename=rusc-downloader-{#Version}-setup-x64
SetupIconFile={#IconFile}
WizardStyle=modern
; Segue o idioma do Windows; nos que não estão aqui, o primeiro da lista.
ShowLanguageDialog=no
Compression=lzma2/max
SolidCompression=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[CustomMessages]
en.Autostart=Start with Windows (tray icon only)
ptbr.Autostart=Iniciar com o Windows (só o ícone na bandeja)
en.RegisteringHost=Registering browser capture...
ptbr.RegisteringHost=Registrando a captura pelo navegador...
en.BrowserHelp=See how to turn on browser capture
ptbr.BrowserHelp=Ver como ativar a captura pelo navegador
en.CannotQuit=Could not close Rusc Downloader, which is running. Right-click its tray icon, choose Exit and try again.
ptbr.CannotQuit=Não foi possível encerrar o Rusc Downloader que está em execução. Clique com o botão direito no ícone dele na bandeja, escolha Sair e tente de novo.
en.DeleteData=Also delete the download list, queues, settings, plugins, languages you created and video components?%n%nThe files you downloaded are not deleted.
ptbr.DeleteData=Apagar também a lista de downloads, as filas, as configurações, os plugins, os idiomas que você criou e os componentes de vídeo?%n%nOs arquivos que você baixou não são apagados.

[Tasks]
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked
; Só na primeira instalação: depois disso quem manda é o menu da bandeja.
Name: "autostart"; Description: "{cm:Autostart}"; Flags: unchecked; Check: IsFirstInstall

[InstallDelete]
; A extensão é carregada como pasta: não deixar arquivos de versões antigas.
Type: filesandordirs; Name: "{app}\extension"

[Files]
; Primeiro da lista: PrepareToInstall o extrai para encerrar o núcleo antigo.
Source: "rusc-core.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "*"; Excludes: "\rusc-core.exe"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\rusc-core.exe"; Parameters: "--open"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\rusc-core.exe"; Parameters: "--open"; Tasks: desktop

[Registry]
; O mesmo valor que o menu da bandeja grava. Se ele já existia (até de outra
; pasta), passa a apontar para esta instalação.
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\rusc-core.exe"""; Check: WantsAutostart
Root: HKCU; Subkey: "{#RunKey}"; ValueType: none; ValueName: "{#AppName}"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\rusc-host.exe"; Parameters: "--install"; StatusMsg: "{cm:RegisteringHost}"; Flags: runhidden
Filename: "{app}\rusc-core.exe"; Parameters: "--open"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: postinstall nowait skipifsilent
Filename: "{#RepoUrl}#extens%C3%A3o-do-navegador"; Description: "{cm:BrowserHelp}"; Flags: postinstall shellexec nowait skipifsilent unchecked
; Atualização silenciosa (winget ou pela janela do Rusc): volta se estava aberto.
Filename: "{app}\rusc-core.exe"; Parameters: "{code:RestartParams}"; Flags: nowait; Check: ShouldRestartCore

[UninstallRun]
Filename: "{app}\rusc-host.exe"; Parameters: "--uninstall"; Flags: runhidden; RunOnceId: "browser-host"

[Code]
var
  FirstInstall: Boolean;
  CoreWasRunning: Boolean;

function IsFirstInstall: Boolean;
begin
  Result := FirstInstall;
end;

function InitializeSetup: Boolean;
begin
  FirstInstall := not RegKeyExists(HKCU,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppGuid}_is1');
  Result := True;
end;

function WantsAutostart: Boolean;
begin
  Result := WizardIsTaskSelected('autostart') or
    RegValueExists(HKCU, '{#RunKey}', '{#AppName}');
end;

function ShouldRestartCore: Boolean;
begin
  Result := CoreWasRunning and WizardSilent;
end;

{ Pela janela do Rusc (/OPENWINDOW=1, veja crates\rusc-core\src\update.rs) ela
  volta junto; senão, só o ícone na bandeja. }
function RestartParams(Param: String): String;
begin
  Result := '';
  if ExpandConstant('{param:OPENWINDOW|0}') = '1' then
    Result := '--open';
end;

{ A janela fecha sozinha quando o núcleo encerra, mas leva um instante. }
procedure WaitUntilClosed(const FileName: String);
var
  Stream: TFileStream;
  Tries: Integer;
begin
  for Tries := 1 to 50 do
  begin
    if not FileExists(FileName) then
      Exit;
    try
      { O Windows não deixa abrir para escrita um programa em execução. }
      Stream := TFileStream.Create(FileName, fmOpenReadWrite or fmShareExclusive);
      Stream.Free;
      Exit;
    except
      Sleep(100);
    end;
  end;
end;

{ Encerra o núcleo (o progresso fica salvo) e espera a pasta ficar livre.
  Devolve False se ele continuou rodando. }
function QuitCore(const CoreExe, AppDir: String; var WasRunning: Boolean): Boolean;
var
  Code: Integer;
begin
  { 0 = encerrou; 3 = não estava rodando (veja crates\rusc-core\src\quit.rs) }
  Result := Exec(CoreExe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) and
    ((Code = 0) or (Code = 3));
  WasRunning := Result and (Code = 0);
  if Result then
  begin
    WaitUntilClosed(AppDir + '\rusc-ui.exe');
    WaitUntilClosed(AppDir + '\rusc-host.exe');
    WaitUntilClosed(AppDir + '\rusc-plugin.exe');
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  ExtractTemporaryFile('rusc-core.exe');
  if not QuitCore(ExpandConstant('{tmp}\rusc-core.exe'), ExpandConstant('{app}'), CoreWasRunning) then
    Result := CustomMessage('CannotQuit');
end;

procedure QuitCoreOrAbort;
var
  AppDir: String;
  WasRunning: Boolean;
begin
  AppDir := ExpandConstant('{app}');
  if FileExists(AppDir + '\rusc-core.exe') and
    not QuitCore(AppDir + '\rusc-core.exe', AppDir, WasRunning) then
  begin
    SuppressibleMsgBox(CustomMessage('CannotQuit'), mbError, MB_OK, IDOK);
    Abort;
  end;
end;

{ Apaga só o que o Rusc cria; a pasta some se não sobrar mais nada nela. }
procedure DeleteUserData;
var
  Dir: String;
begin
  Dir := ExpandConstant('{localappdata}\{#AppName}');
  DelTree(Dir + '\tools', True, True, True);
  DelTree(Dir + '\plugins', True, True, True);
  DelTree(Dir + '\languages', True, True, True);
  DelTree(Dir + '\rusc.db*', False, True, False);
  DeleteFile(Dir + '\rusc-core.log');
  RemoveDir(Dir);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  { Primeiro passo depois que o usuário confirma. }
  if CurUninstallStep = usAppMutexCheck then
    QuitCoreOrAbort;
  { Sem perguntar (winget, modo silencioso), os dados ficam. }
  if (CurUninstallStep = usPostUninstall) and
    (SuppressibleMsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then
    DeleteUserData;
end;
