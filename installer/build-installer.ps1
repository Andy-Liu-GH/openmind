# OpenMind 打包脚本：Release 构建 → 便携版 zip →（有 Inno Setup 时）安装包 exe
#
# 用法：
#   powershell -ExecutionPolicy Bypass -File installer\build-installer.ps1
#   powershell -ExecutionPolicy Bypass -File installer\build-installer.ps1 -SkipBuild
#
# 产物在 target\package\：
#   OpenMind-<version>\                 便携目录（exe + licenses）
#   OpenMind-<version>-portable.zip     便携版压缩包
#   OpenMind-<version>-setup.exe        安装包（需要 Inno Setup 6 的 ISCC.exe）

param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)

# 版本号以 workspace 的 Cargo.toml 为准，避免和关于页两处不一致
$versionLine = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "(.+)"' | Select-Object -First 1
if (-not $versionLine) { throw "读不到 workspace 版本号" }
$version = $versionLine.Matches.Groups[1].Value

$exe = Join-Path $root "target\release\om-app.exe"
if (-not $SkipBuild) {
    Push-Location $root
    try {
        $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
        & cargo build --release -p om-app
        if ($LASTEXITCODE -ne 0) { throw "cargo build 失败" }
    }
    finally {
        Pop-Location
    }
}
if (-not (Test-Path $exe)) { throw "找不到 $exe，请先构建 Release" }

$package = Join-Path $root "target\package"
$stage = Join-Path $package "OpenMind-$version"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Path (Join-Path $stage "licenses") -Force | Out-Null
Copy-Item $exe (Join-Path $stage "om-app.exe") -Force
Copy-Item (Join-Path $root "crates\om-text\assets\OFL.txt") (Join-Path $stage "licenses\OFL-NotoSansSC.txt") -Force

$zip = Join-Path $package "OpenMind-$version-portable.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip -CompressionLevel Optimal
Write-Host "便携版目录: $stage"
Write-Host "便携版压缩包: $zip"

# 安装包：找到 Inno Setup 的 ISCC 才编译，否则只产出便携版
$isccCandidates = @(
    "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
    "C:\Program Files\Inno Setup 6\ISCC.exe",
    "C:\Program Files (x86)\Inno Setup 5\ISCC.exe"
)
$iscc = $isccCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) {
    $command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($command) { $iscc = $command.Source }
}

if ($iscc) {
    & $iscc "/DAppVersion=$version" "/DSourceDir=$stage" (Join-Path $root "installer\openmind.iss")
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup 编译失败" }
    Write-Host "安装包: $(Join-Path $package "OpenMind-$version-setup.exe")"
}
else {
    Write-Warning "未找到 Inno Setup 6（ISCC.exe）。改用 IExpress 生成自解压安装包；装有 Inno Setup 时重跑可得到标准安装包。"
    $iexpress = Join-Path $env:WINDIR "System32\iexpress.exe"
    if (-not (Test-Path $iexpress)) {
        Write-Warning "系统里也没有 IExpress，只保留便携版 zip。"
        exit 0
    }
    # IExpress 对含空格的路径支持不好，统一放到无空格的临时目录里打包再复制回来
    $iexpressRoot = Join-Path $env:TEMP "openmind-iexpress"
    if ($iexpressRoot -match ' ') { $iexpressRoot = "C:\Windows\Temp\openmind-iexpress" }
    if (Test-Path $iexpressRoot) { Remove-Item -Recurse -Force $iexpressRoot }
    New-Item -ItemType Directory -Path $iexpressRoot -Force | Out-Null
    Copy-Item (Join-Path $stage "om-app.exe") (Join-Path $iexpressRoot "om-app.exe") -Force
    Copy-Item (Join-Path $root "crates\om-text\assets\OFL.txt") (Join-Path $iexpressRoot "OFL-NotoSansSC.txt") -Force
    Copy-Item (Join-Path $root "installer\install.ps1") (Join-Path $iexpressRoot "install.ps1") -Force

    $setupExe = Join-Path $package "OpenMind-$version-setup.exe"
    $setupTemp = Join-Path $iexpressRoot "OpenMind-$version-setup.exe"
    if (Test-Path $setupExe) { Remove-Item -Force $setupExe }
    $sed = Join-Path $iexpressRoot "openmind.sed"
    $sedText = @"
[Version]
Class=IEXPRESS
SEDVersion=3
[Options]
PackagePurpose=InstallApp
ShowInstallProgramWindow=1
HideExtractAnimation=0
UseLongFileName=1
InsideCompressed=0
CAB_FixedSize=0
CAB_ResvCodeSigning=0
RebootMode=N
InstallPrompt=
DisplayLicense=
FinishMessage=
TargetName=$setupTemp
FriendlyName=OpenMind $version Setup
AppLaunched=powershell.exe -NoProfile -ExecutionPolicy Bypass -File install.ps1
PostInstallCmd=<None>
AdminQuietInstCmd=
UserQuietInstCmd=
SourceFiles=SourceFiles

[SourceFiles]
SourceFiles0=$iexpressRoot\

[SourceFiles0]
om-app.exe=
OFL-NotoSansSC.txt=
install.ps1=
"@
    [System.IO.File]::WriteAllText($sed, $sedText, (New-Object System.Text.ASCIIEncoding))
    Start-Process -FilePath $iexpress -ArgumentList '/N', '/Q', $sed -Wait
    Start-Sleep -Seconds 2
    if (Test-Path $setupTemp) {
        Copy-Item $setupTemp $setupExe -Force
        Write-Host "安装包: $setupExe（IExpress 自解压，按当前用户安装到 %LOCALAPPDATA%\OpenMind\app）"
    }
    else {
        Write-Warning "IExpress 打包失败，保留便携版 zip。"
    }
}
