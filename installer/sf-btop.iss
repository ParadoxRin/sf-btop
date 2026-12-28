; sf-btop Inno Setup Installer Script
#define MyAppName "sf-btop"
#define MyAppVersion "0.3.0"
#define MyAppPublisher "sf-btop"
#define MyAppExeName "sf-btop.exe"

[Setup]
AppId={{8E9B3F12-6C4A-4D7E-9A21-5F8B0C3D1E42}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=output
OutputBaseFilename=sf-btop-Setup-v{#MyAppVersion}-x64
SetupIconFile=sf-btop.ico
UninstallDisplayIcon={app}\sf-btop.ico
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式 (Create a desktop shortcut)"; GroupDescription: "附加选项:"
Name: "startup"; Description: "开机自动启动 sf-btop (Start automatically with Windows)"; GroupDescription: "附加选项:"

[Files]
Source: "..\dist\*"; DestDir: "{app}"; Excludes: "config.json,*.bat,*.pdb,*.tmp"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "sf-btop.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\sf-btop.ico"
Name: "{group}\{#MyAppName} 控制台 (WinUI 3)"; Filename: "{app}\sf-btop-settings.exe"; IconFilename: "{app}\sf-btop.ico"
Name: "{group}\{#MyAppName} 窗口预览模式"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--windowed"; IconFilename: "{app}\sf-btop.ico"
Name: "{group}\使用说明"; Filename: "{app}\README.txt"
Name: "{group}\卸载 {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\sf-btop.ico"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "sf-btop"; ValueData: """{app}\{#MyAppExeName}"""; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "立即启动 {#MyAppName} 桌面监视器"; Flags: nowait postinstall skipifsilent
Filename: "{app}\sf-btop-settings.exe"; Description: "打开 WinUI 3 控制台"; Flags: nowait postinstall skipifsilent unchecked

[UninstallDelete]
Type: files; Name: "{app}\config.json"

[Code]
procedure CloseRunningApp();
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM sf-btop.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM sf-btop-settings.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(300);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  CloseRunningApp();
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  CloseRunningApp();
  Result := True;
end;
