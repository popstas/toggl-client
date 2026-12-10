; Per-user Windows installer, Inno Setup 6. From the repo root:
;   cargo build --release
;   iscc installer\toggl-tracker.iss

; Cargo.toml reads as an INI file; Windows strips the quotes around the value.
; The path must be absolute, a relative one is looked up in the Windows folder.
#define AppVersion ReadIni(AddBackslash(SourcePath) + "..\Cargo.toml", "package", "version", "")
#if AppVersion == ""
  #error No [package] version found in Cargo.toml
#endif

#define AppName "Toggl Tracker"
#define AppExe "toggl-tracker.exe"
#define AppIcon "toggl-tracker.ico"

[Setup]
; Never change AppId: upgrades and the uninstall entry are matched by it
AppId={{5F8CB123-7357-4248-9F15-145DF7C46853}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=popstas
AppPublisherURL=https://github.com/popstas/toggl-client
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\toggl-tracker
DisableDirPage=yes
DisableProgramGroupPage=yes
SourceDir=..
OutputDir=target\installer
OutputBaseFilename=toggl-tracker-setup-{#AppVersion}
SetupIconFile=installer\{#AppIcon}
; The exe has no embedded icon, so the .ico is installed next to it
UninstallDisplayIcon={app}\{#AppIcon}

; The uninstaller removes only these files; anything else in {app} stays
[Files]
Source: "target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "installer\{#AppIcon}"; DestDir: "{app}"; Flags: ignoreversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\{#AppIcon}"
