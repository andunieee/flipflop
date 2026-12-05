; The Windows installer (Inno Setup 6): asks for just this user (no admin rights, %LOCALAPPDATA%\Programs\flipflop) or
; everybody (Program Files), lets you pick the folder and a desktop shortcut, adds a Start menu entry and an
; uninstaller, and offers to start the app at the end. Built by packaging/windows/setup.ps1:
;   iscc /DVersion=0.2.6 /DApp=<folder with flipflop.exe> /DOutput=<dir> flipflop.iss
[Setup]
AppId={{3E7B1C94-2A6D-4F58-8C0B-91D4E5A7F206}
AppName=FlipFlop
AppVersion={#Version}
AppPublisher=andunie
AppPublisherURL=https://flipflop.name
DefaultDirName={autopf}\flipflop
DefaultGroupName=FlipFlop
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#Output}
OutputBaseFilename=flipflop-{#Version}-setup
SetupIconFile=flipflop.ico
UninstallDisplayIcon={app}\flipflop.ico
UninstallDisplayName=FlipFlop
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#App}\flipflop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "flipflop.ico"; DestDir: "{app}"; Flags: ignoreversion

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Icons]
Name: "{group}\FlipFlop"; Filename: "{app}\flipflop.exe"; WorkingDir: "{app}"; IconFilename: "{app}\flipflop.ico"; Comment: "Share files, texts and a scratchpad with your devices"
Name: "{group}\Uninstall FlipFlop"; Filename: "{uninstallexe}"
Name: "{autodesktop}\FlipFlop"; Filename: "{app}\flipflop.exe"; WorkingDir: "{app}"; IconFilename: "{app}\flipflop.ico"; Tasks: desktopicon

; Where `flipflop gui` finds the app (HKCU or HKLM, by how it was installed).
[Registry]
Root: HKA; Subkey: "Software\flipflop"; ValueType: string; ValueName: "InstallDir"; ValueData: "{app}"; Flags: uninsdeletevalue uninsdeletekeyifempty

[Run]
Filename: "{app}\flipflop.exe"; Description: "Launch FlipFlop"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[Code]
// The installers up to 0.2.5 were per-user MSIs (WiX) in %LOCALAPPDATA%\flipflop. Remove them first, so only this
// one is left in "Installed apps" and on the Start menu. Nothing of the user's is lost: the identity, groups and
// downloads live elsewhere.
const
  OldUpgradeCode = '{8F3C6A52-5B1E-4F0C-9A57-4D2E7B1C0F31}';

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Installer, Products: Variant;
  I, Code: Integer;
begin
  Result := '';
  try
    Installer := CreateOleObject('WindowsInstaller.Installer');
    Products := Installer.RelatedProducts(OldUpgradeCode);
    for I := 0 to Products.Count - 1 do
      Exec(ExpandConstant('{sys}\msiexec.exe'), '/x ' + Products.Item(I) + ' /qn', '', SW_HIDE,
        ewWaitUntilTerminated, Code);
  except
    Log('Could not look for the old MSI install: ' + GetExceptionMessage);
  end;
end;
