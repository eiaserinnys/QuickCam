; Inno Setup. 저장소 루트에서 `ISCC /DAppVersion=0.3.0 installer\quickcam.iss`.
#ifndef AppVersion
  #define AppVersion "0.3.0"
#endif

[Setup]
AppId={{9B0E7C1A-5C1E-4B8E-9F3B-2D6A4E7C8B21}
AppName=퀵캠
AppVersion={#AppVersion}
AppPublisher=eiaserinnys
AppPublisherURL=https://github.com/eiaserinnys/QuickCam
; 관리자 권한 없이 사용자 폴더에 깐다.
PrivilegesRequired=lowest
DefaultDirName={autopf}\QuickCam
DisableProgramGroupPage=yes
DisableDirPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; 녹화에서 조작 막대를 빼려면 Windows 10 2004가 필요하다.
MinVersion=10.0.19041
OutputDir=..\dist
OutputBaseFilename=QuickCam-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
UninstallDisplayName=퀵캠
UninstallDisplayIcon={app}\quickcam.exe
WizardStyle=modern

[Languages]
#if FileExists(CompilerPath + "Languages\Korean.isl")
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"
#else
Name: "english"; MessagesFile: "compiler:Default.isl"
#endif

[Files]
Source: "..\target\release\quickcam.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD_PARTY_NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\퀵캠"; Filename: "{app}\quickcam.exe"

[Run]
Filename: "{app}\quickcam.exe"; Description: "{cm:LaunchProgram,퀵캠}"; Flags: nowait postinstall skipifsilent
