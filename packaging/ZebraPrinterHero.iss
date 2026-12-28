#ifndef SourceExe
  #define SourceExe "..\target\release\ZebraPrinterHero.exe"
#endif
#define AppVersion GetStringFileInfo(SourcePath + SourceExe, "ProductVersion")

[Setup]
AppId=bommerts.ZebraPrinterHero
AppName=Zebra Printer Hero
AppVersion={#AppVersion}
AppPublisher=Bommerts, LLC
AppPublisherURL=https://github.com/bommerts/Zebra-Printer-Hero
AppUpdatesURL=https://github.com/bommerts/Zebra-Printer-Hero/releases
DefaultDirName={localappdata}\Programs\Zebra Printer Hero
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
RestartApplications=no
SetupIconFile=..\assets\ZebraPrinterHero.ico
UninstallDisplayIcon={app}\ZebraPrinterHero.exe
VersionInfoVersion={#AppVersion}.0
VersionInfoProductName=Zebra Printer Hero
OutputDir=..\release
OutputBaseFilename=ZebraPrinterHero-{#AppVersion}-win-x64-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Zebra Printer Hero"; Filename: "{app}\ZebraPrinterHero.exe"
Name: "{userdesktop}\Zebra Printer Hero"; Filename: "{app}\ZebraPrinterHero.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\ZebraPrinterHero.exe"; Description: "{cm:LaunchProgram,Zebra Printer Hero}"; Flags: nowait postinstall skipifsilent
