; Inno Setup script for metadata (Windows, per-user, no administrator rights).
;
; Build with:  iscc packaging\windows\metadata-here.iss /DAppVersion=0.1.0
; Expects target\release\metadata-here.exe (the app) and target\release\metadata.exe (the CLI).
;
; The app registers its right-click entries under HKEY_CURRENT_USER, so the installer is
; per-user too: no UAC prompt, and the entries belong to the same account as the files.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#define AppName "metadata"
#define AppExe "metadata-here.exe"
#define CliExe "metadata.exe"
#define Root "..\.."

[Setup]
AppId={{6C1F3A52-7B0E-4E52-9E43-0C8A5B6D1F10}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=metadata contributors
AppCopyright=metadata contributors
DefaultDirName={localappdata}\Programs\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#Root}\dist
OutputBaseFilename=metadata-here-setup-{#AppVersion}-x64
SetupIconFile={#Root}\crates\metadata-here-app\assets\metadata-here.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
LicenseFile={#Root}\LICENSE-MIT
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; Replaces a running copy instead of failing on a locked file.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "contextmenu"; Description: "Add ""Inspect with metadata"" to the Explorer right-click menu"; GroupDescription: "Explorer:"
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked
Name: "addtopath"; Description: "Add the metadata command-line tool to PATH"; GroupDescription: "Command line:"; Flags: unchecked

[Files]
Source: "{#Root}\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\target\release\{#CliExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; The CLI directory on the user's PATH, only when asked for.
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: addtopath; Check: NeedsAddPath(ExpandConstant('{app}'))

[Run]
; The app writes its own context menu entries (and removes them again), so the
; installer and the Settings switch can never disagree about what is registered.
Filename: "{app}\{#AppExe}"; Parameters: "--register-context-menu"; Flags: runhidden waituntilterminated; Tasks: contextmenu; StatusMsg: "Adding the right-click menu entry..."
Filename: "{app}\{#AppExe}"; Description: "Open {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#AppExe}"; Parameters: "--unregister-context-menu"; Flags: runhidden waituntilterminated; RunOnceId: "UnregisterContextMenu"

[Code]
function NeedsAddPath(Param: string): Boolean;
var
  Existing: string;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Existing) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Param) + ';', ';' + Uppercase(Existing) + ';') = 0;
end;

// Takes this install's folder back out of PATH when the app is uninstalled.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Existing, Folder: string;
  At: Integer;
begin
  if CurUninstallStep <> usPostUninstall then exit;
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Existing) then exit;
  Folder := ExpandConstant('{app}');
  At := Pos(';' + Uppercase(Folder), Uppercase(Existing));
  if At = 0 then exit;
  Delete(Existing, At, Length(Folder) + 1);
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Existing);
end;
