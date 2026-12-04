# OpenMind per-user uninstaller (invoked by 「设置 → 应用」/ IExpress installer).
# 只删除程序本体与快捷方式、文件关联；用户文档与偏好（language.txt）保留。
param(
    [string]$TargetDir
)

$ErrorActionPreference = "SilentlyContinue"
if (-not $TargetDir) {
    $TargetDir = Join-Path $env:LOCALAPPDATA "OpenMind\app"
}
$exe = Join-Path $TargetDir "om-app.exe"

# 先让正在运行的实例退出（单实例协议会把无窗口僵尸一起清掉）
Get-Process om-app | ForEach-Object { $_.CloseMainWindow() | Out-Null }
Start-Sleep -Milliseconds 300
Get-Process om-app | Stop-Process -Force

if (Test-Path $exe) { & $exe --unregister-association }

$programs = [Environment]::GetFolderPath("Programs")
Remove-Item (Join-Path $programs "OpenMind.lnk") -Force
$desktop = [Environment]::GetFolderPath("Desktop")
Remove-Item (Join-Path $desktop "OpenMind.lnk") -Force
Remove-Item "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenMind" -Recurse -Force

Start-Sleep -Milliseconds 200
Remove-Item -LiteralPath $TargetDir -Recurse -Force
# 文件关联用的图标副本（%LOCALAPPDATA%\OpenMind\openmind.ico）一并清掉；
# 偏好（language.txt / panel_prefs.json / recent_colors.json）保留，重装后还是原来的设置
Remove-Item (Join-Path $env:LOCALAPPDATA "OpenMind\openmind.ico") -Force
