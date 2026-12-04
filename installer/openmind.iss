; OpenMind 安装包（Inno Setup 6）
; 由 installer/build-installer.ps1 传入 AppVersion 与 SourceDir：
;   ISCC.exe /DAppVersion=0.1.0 /DSourceDir=..\target\package\OpenMind-0.1.0 openmind.iss
; 未安装 Inno Setup 时脚本只生成便携版 zip，安装包模板保持可用。

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\target\package\OpenMind-0.1.0"
#endif

#define AppName "OpenMind"
#define AppExe "om-app.exe"

[Setup]
AppId={{B2F5C0A4-6D1E-4F7B-9C3A-1E5D8A2B7C40}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=OpenMind
DefaultDirName={autopf}\OpenMind
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir=..\target\package
OutputBaseFilename=OpenMind-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\{#AppExe}
; 默认按当前用户安装，不需要管理员权限；需要全机安装时可在向导里切换
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog

[Languages]
; 简体中文语言包不在 Inno Setup 官方发行里，没有装就只出英文向导，不能让编译直接失败
#if FileExists(AddBackslash(CompilerPath) + "Languages\ChineseSimplified.isl")
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
#endif
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式"; GroupDescription: "附加任务："

[Files]
Source: "{#SourceDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Parameters: "--register-association"; Flags: runhidden; StatusMsg: "注册 .omd 文件关联…"
Filename: "{app}\{#AppExe}"; Description: "运行 {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#AppExe}"; Parameters: "--unregister-association"; Flags: runhidden; RunOnceId: "UnregisterAssociation"
