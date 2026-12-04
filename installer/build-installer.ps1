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
    [switch]$SkipBuild,
    # 追加到产物名后缀，例如 -Suffix "-r2"：已安装的旧版本正在运行时也能并存出新包
    [string]$Suffix = ""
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
$label = "OpenMind-$version$Suffix"
$stage = Join-Path $package $label
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Path (Join-Path $stage "licenses") -Force | Out-Null
Copy-Item $exe (Join-Path $stage "om-app.exe") -Force
Copy-Item (Join-Path $root "crates\om-text\assets\OFL.txt") (Join-Path $stage "licenses\OFL-NotoSansSC.txt") -Force

# exe 资源段的版本信息（app.rc + build.rs 写入）：缺了说明资源没编进去
$stagedVersion = [System.Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $stage "om-app.exe")).FileVersion
if ($stagedVersion) { Write-Host "exe 版本信息: $stagedVersion" } else { Write-Warning "exe 资源段没有版本信息（检查 app\app.rc 与 build.rs）" }

$zip = Join-Path $package "$label-portable.zip"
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
    Write-Host "安装包: $(Join-Path $package "$label-setup.exe")"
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
    Copy-Item (Join-Path $root "installer\uninstall.ps1") (Join-Path $iexpressRoot "uninstall.ps1") -Force

    $setupExe = Join-Path $package "$label-setup.exe"
    $setupTemp = Join-Path $iexpressRoot "$label-setup.exe"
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
AppLaunched=powershell.exe -NoProfile -ExecutionPolicy Bypass -File install.ps1 -Version $version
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
uninstall.ps1=
"@
    [System.IO.File]::WriteAllText($sed, $sedText, (New-Object System.Text.ASCIIEncoding))
    Start-Process -FilePath $iexpress -ArgumentList '/N', '/Q', $sed -Wait
    Start-Sleep -Seconds 2
    if (Test-Path $setupTemp) {
        Copy-Item $setupTemp $setupExe -Force
        # IExpress 的 stub 自带「光盘+软件盒」图标，换成本项目的图标，双击时和 om-app.exe 一致
        $iconScript = Join-Path $root "installer\set-exe-icon.ps1"
        $icon = Join-Path $root "app\assets\OpenMind.ico"
        # 优先用当前宿主（pwsh 7）调子进程；没有 pwsh 的老系统退回 Windows PowerShell
        $shell = Join-Path $PSHOME "pwsh.exe"
        if (-not (Test-Path -LiteralPath $shell)) { $shell = "powershell.exe" }
        try {
            $iconMessage = & $shell -NoProfile -ExecutionPolicy Bypass -File $iconScript -Exe $setupExe -Ico $icon
            Write-Host "安装包图标: $iconMessage"
        }
        catch {
            Write-Warning "安装包图标写入失败（setup.exe 仍是 IExpress 默认图标）：$_"
        }
        Write-Host "安装包: $setupExe（IExpress 自解压，按当前用户安装到 %LOCALAPPDATA%\OpenMind\app）"
    }
    else {
        Write-Warning "IExpress 打包失败，保留便携版 zip。"
    }
}

# 更新清单与校验和：给「检查更新」和交付验收一个可核对的口径。
# 本机没有代码签名证书，签名状态如实写进清单，不假装已签名。
$setupExe = Join-Path $package "$label-setup.exe"
$hashes = @{}
foreach ($artifact in @($zip, $setupExe)) {
    if (Test-Path $artifact) {
        $hashes[(Split-Path -Leaf $artifact)] = (Get-FileHash -Algorithm SHA256 -LiteralPath $artifact).Hash
    }
}
$signature = "unsigned"
if (Test-Path $setupExe) {
    $status = (Get-AuthenticodeSignature -LiteralPath $setupExe).Status
    $signature = if ($status -eq "Valid") { "valid" } else { "unsigned" }
}
$checksums = Join-Path $package "$label-checksums.txt"
$lines = foreach ($name in ($hashes.Keys | Sort-Object)) { "$($hashes[$name])  $name" }
Set-Content -LiteralPath $checksums -Value $lines -Encoding UTF8
Write-Host "校验和: $checksums"

$manifest = [ordered]@{
    schema     = "openmind.update.v1"
    version    = $version
    channel    = "stable"
    signed     = $signature
    artifacts  = [ordered]@{}
}
foreach ($name in ($hashes.Keys | Sort-Object)) {
    $manifest.artifacts[$name] = [ordered]@{
        sha256 = $hashes[$name]
        bytes  = (Get-Item -LiteralPath (Join-Path $package $name)).Length
    }
}
$manifestPath = Join-Path $package "$label-update.json"
$manifest | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
Write-Host "更新清单: $manifestPath（签名状态 $signature）"
