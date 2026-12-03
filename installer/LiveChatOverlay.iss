; Installer Live Chat Overlay — khusus Windows 64-bit.
; Dibuat otomatis oleh GitHub Actions:
;   iscc /DAppVersion=4.0.12 /DSourceExe=..\dist\LiveChatOverlay.exe installer\LiveChatOverlay.iss

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\target\release\live-chat-overlay.exe"
#endif

#define AppName "Live Chat Overlay"
#define AppExe  "LiveChatOverlay.exe"

[Setup]
; AppId jangan diganti: ini yang membuat update menimpa versi lama (bukan dobel).
AppId={{8E3C5B52-4D1A-4C77-9B0E-6F2A1D7C9A41}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=ridho_video
AppPublisherURL=https://github.com/ridhovideo/Overlay-Komentar-Live
AppSupportURL=https://github.com/ridhovideo/Overlay-Komentar-Live/issues
AppUpdatesURL=https://github.com/ridhovideo/Overlay-Komentar-Live/releases
VersionInfoVersion={#AppVersion}

; Hanya Windows 64-bit.
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0

; Tanpa hak admin secara bawaan (terpasang untuk pengguna ini); bisa pilih "untuk semua pengguna".
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog

DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#AppExe}
SetupIconFile=..\assets\icon.ico
UninstallDisplayName={#AppName}
CloseApplications=yes
RestartApplications=no

OutputDir=..\dist
OutputBaseFilename=LiveChatOverlay-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{group}\{#AppName} (Demo)"; Filename: "{app}\{#AppExe}"; Parameters: "--demo"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
