# OpenMind per-user installer payload (run by the IExpress self-extracting exe).
# Keeps everything under %LOCALAPPDATA%\OpenMind\app so no admin rights are needed.
param(
    [string]$TargetDir,
    [string]$Version = "0.1.0",
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"
$source = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $TargetDir) {
    $TargetDir = Join-Path $env:LOCALAPPDATA "OpenMind\app"
}

# 覆盖安装前先让正在运行的实例退出：exe 被占用时 Copy-Item 会失败
Get-Process om-app -ErrorAction SilentlyContinue | ForEach-Object { $_.CloseMainWindow() | Out-Null }
Start-Sleep -Milliseconds 300
Get-Process om-app -ErrorAction SilentlyContinue | Stop-Process -Force

New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null
$exe = Join-Path $TargetDir "om-app.exe"
Copy-Item (Join-Path $source "om-app.exe") $exe -Force
$licenseDir = Join-Path $TargetDir "licenses"
New-Item -ItemType Directory -Path $licenseDir -Force | Out-Null
Copy-Item (Join-Path $source "OFL-NotoSansSC.txt") (Join-Path $licenseDir "OFL-NotoSansSC.txt") -Force
# 卸载脚本随安装目录一起落地，供「设置 → 应用」里的卸载入口调用
Copy-Item (Join-Path $source "uninstall.ps1") (Join-Path $TargetDir "uninstall.ps1") -Force

# Start menu + desktop shortcuts
$shell = New-Object -ComObject WScript.Shell
$programs = [Environment]::GetFolderPath("Programs")
# 快捷方式显式写图标索引与描述，避免走「目标 exe 的第 0 个图标」之外的回退
$links = @(
    (Join-Path $programs "OpenMind.lnk"),
    (Join-Path ([Environment]::GetFolderPath("Desktop")) "OpenMind.lnk")
)
foreach ($path in $links) {
    $link = $shell.CreateShortcut($path)
    $link.TargetPath = $exe
    $link.WorkingDirectory = $TargetDir
    $link.IconLocation = "$exe,0"
    $link.Description = "OpenMind 思维导图"
    $link.Save()
}

# 写入「设置 → 应用」的卸载项（当前用户范围，无需管理员）
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenMind"
New-Item -Path $uninstallKey -Force | Out-Null
$uninstallCommand = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$TargetDir\uninstall.ps1`""
$estimatedKb = [int](((Get-Item $exe).Length) / 1KB)
$values = @{
    DisplayName     = "OpenMind"
    DisplayVersion  = $Version
    Publisher       = "OpenMind"
    DisplayIcon     = "$exe,0"
    InstallDate     = (Get-Date -Format "yyyyMMdd")
    UninstallString = $uninstallCommand
    QuietUninstallString = $uninstallCommand
    InstallLocation = $TargetDir
    EstimatedSize   = $estimatedKb
    NoModify        = 1
    NoRepair        = 1
}
foreach ($name in $values.Keys) {
    New-ItemProperty -Path $uninstallKey -Name $name -Value $values[$name] -PropertyType ($(if ($name -in @('EstimatedSize', 'NoModify', 'NoRepair')) { 'DWord' } else { 'String' })) -Force | Out-Null
}

# .omd association (per current user)
& $exe --register-association

if ($NoLaunch) {
    Write-Output "已安装到 $TargetDir（-NoLaunch，未启动）"
}
else {
    Start-Process -FilePath $exe -WorkingDirectory $TargetDir
}
