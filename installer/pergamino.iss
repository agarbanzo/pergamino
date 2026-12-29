; ---------------------------------------------------------------------------
; Pergamino — instalador para Inno Setup 6 (probado con 6.7.1)
;
; Para generar el instalador usá el script de la raíz:
;   pwsh scripts\build-installer.ps1
; que compila el ejecutable en modo release y luego llama a ISCC.
;
; La versión se lee de la sección [package] de Cargo.toml (única fuente de
; verdad). El ejecutable debe existir antes en target\release\pergamino.exe.
;
; Se puede sobreescribir la versión desde ISCC:
;   ISCC.exe /DAppVersion=0.2.0 installer\pergamino.iss
; ---------------------------------------------------------------------------

#define AppName "Pergamino"
#define AppPublisher "Andrey Garbanzo"
#define AppURL "https://github.com/agarbanzo/pergamino"
#define AppExeName "pergamino.exe"
#define AppExeRelPath "..\target\release\" + AppExeName

; Versión: [package] version de Cargo.toml (relativo a este script).
#ifndef AppVersion
  #define AppVersion ReadIni(AddBackslash(SourcePath) + "..\Cargo.toml", "package", "version")
#endif
; Versión numérica de 4 partes para los recursos del .exe del instalador.
#ifndef AppVersionNum
  #define AppVersionNum AppVersion + ".0"
#endif

#if AppVersion == ""
  #error No se pudo leer la version desde Cargo.toml
#endif

#if !FileExists(AddBackslash(SourcePath) + AppExeRelPath)
  #error Falta ..\target\release\pergamino.exe: ejecuta antes "cargo build --release"
#endif

[Setup]
; AppId fijo: cada instalador nuevo reconoce y actualiza la instalación anterior.
AppId={{7E9335EE-2DC2-46FE-883A-9EF983399845}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
VersionInfoVersion={#AppVersionNum}
VersionInfoProductVersion={#AppVersion}
VersionInfoProductTextVersion={#AppVersion}
VersionInfoCompany={#AppPublisher}
VersionInfoDescription=Instalador de {#AppName}
VersionInfoProductName={#AppName}

; Por defecto instala solo para el usuario actual (%LOCALAPPDATA%\Programs\Pergamino)
; sin pedir administrador. Si se ejecuta como administrador, el asistente permite
; elegir «para todos los usuarios».
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog

DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
SetupIconFile=..\assets\pergamino.ico
OutputDir=..\dist
OutputBaseFilename={#AppName}-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExeName}
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
SetupLogging=yes

[Languages]
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "openwithmd"; Description: "Registrar Pergamino para abrir archivos .md (menú «Abrir con»)"; GroupDescription: "Integración con Windows:"

[Files]
Source: "{#AppExeRelPath}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
; «Abrir con» para archivos .md (no cambia la asociación predeterminada del usuario).
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExeName}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"; Flags: uninsdeletekey; Tasks: openwithmd
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExeName}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExeName},0"; Tasks: openwithmd
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExeName}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" ""%1"""; Tasks: openwithmd
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExeName}\SupportedTypes"; ValueType: string; ValueName: ".md"; ValueData: ""; Tasks: openwithmd
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "Pergamino.md"; ValueData: ""; Flags: uninsdeletevalue; Tasks: openwithmd
Root: HKA; Subkey: "Software\Classes\Pergamino.md"; ValueType: string; ValueName: ""; ValueData: "Documento Markdown"; Flags: uninsdeletekey; Tasks: openwithmd
Root: HKA; Subkey: "Software\Classes\Pergamino.md\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExeName},0"; Tasks: openwithmd
Root: HKA; Subkey: "Software\Classes\Pergamino.md\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExeName}"" ""%1"""; Tasks: openwithmd

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
