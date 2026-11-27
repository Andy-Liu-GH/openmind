# OpenMind per-user installer payload (run by the IExpress self-extracting exe).
# Keeps everything under %LOCALAPPDATA%\OpenMind\app so no admin rights are needed.
param(
    [string]$TargetDir
)

$ErrorActionPreference = "Stop"
$source = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $TargetDir) {
    $TargetDir = Join-Path $env:LOCALAPPDATA "OpenMind\app"
}

New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null
$exe = Join-Path $TargetDir "om-app.exe"
Copy-Item (Join-Path $source "om-app.exe") $exe -Force
$licenseDir = Join-Path $TargetDir "licenses"
New-Item -ItemType Directory -Path $licenseDir -Force | Out-Null
Copy-Item (Join-Path $source "OFL-NotoSansSC.txt") (Join-Path $licenseDir "OFL-NotoSansSC.txt") -Force

# Start menu + desktop shortcuts
$shell = New-Object -ComObject WScript.Shell
$programs = [Environment]::GetFolderPath("Programs")
$link = $shell.CreateShortcut((Join-Path $programs "OpenMind.lnk"))
$link.TargetPath = $exe
$link.WorkingDirectory = $TargetDir
$link.Save()
$desktop = [Environment]::GetFolderPath("Desktop")
$link = $shell.CreateShortcut((Join-Path $desktop "OpenMind.lnk"))
$link.TargetPath = $exe
$link.WorkingDirectory = $TargetDir
$link.Save()

# .omind association (per current user)
& $exe --register-association

Start-Process -FilePath $exe -WorkingDirectory $TargetDir
