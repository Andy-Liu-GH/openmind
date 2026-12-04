# 给 samples/ 里的样例文档出预览图与导出物，顺便当"文件能正常打开"的读校验。
# 用法：pwsh -File samples/export-previews.ps1 [-Exe target/release/om-app.exe]
param(
    [string]$Exe = "target/release/om-app.exe"
)
$ErrorActionPreference = "Continue"
# 程序的进度信息走 stderr，别让它被当成终止性错误
$PSNativeCommandUseErrorActionPreference = $false
$root = Split-Path -Parent $PSScriptRoot
$samples = Join-Path $root "samples"
$preview = Join-Path $samples "预览"
New-Item -ItemType Directory -Path $preview -Force | Out-Null
if (-not (Test-Path -LiteralPath $Exe)) { throw "找不到 $Exe，先 cargo build --release -p om-app" }
$Exe = (Resolve-Path -LiteralPath $Exe).Path

# GUI 子系统程序用 & 调用不会等它跑完，退出码也拿不到；统一走 Process + WaitForExit。
function Invoke-Cli([string[]]$CliArgs) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Exe
    foreach ($argument in $CliArgs) { $psi.ArgumentList.Add($argument) }
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $process = [System.Diagnostics.Process]::Start($psi)
    $stdout = $process.StandardOutput.ReadToEnd()
    $stderr = $process.StandardError.ReadToEnd()
    $process.WaitForExit()
    foreach ($line in ($stdout + $stderr) -split "`n") { if ($line.Trim()) { Write-Output ("  " + $line.Trim()) } }
    if ($process.ExitCode -ne 0) { throw ("命令失败（exit=" + $process.ExitCode + "）：" + ($CliArgs -join " ")) }
}
function Export-Png($source, $target, $width, $height, $scale) {
    Invoke-Cli @('--export-png', $source, $target, '--width', "$width", '--height', "$height", '--scale', "$scale")
}
function Export-Pdf($source, $target) {
    Invoke-Cli @('--export-pdf', $source, $target)
}

Export-Png (Join-Path $samples '01-2027产品路线图.omd') (Join-Path $preview '01-2027产品路线图.png') 1400 700 2
Export-Pdf (Join-Path $samples '01-2027产品路线图.omd') (Join-Path $preview '01-2027产品路线图.pdf')
Export-Png (Join-Path $samples '02-AI工程知识体系.omd') (Join-Path $preview '02-AI工程知识体系.png') 1400 3600 1
Export-Png (Join-Path $samples '03-2026年度复盘.omd') (Join-Path $preview '03-2026年度复盘.png') 1400 500 2

# 03 的 PPTX 与 05 的 Markdown 回导，只有程序自己的导出器能写，走 MCP
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $Exe
$psi.Arguments = "--mcp"
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$process = [System.Diagnostics.Process]::Start($psi)

function Rpc($id, $tool, $arguments) {
    return (@{ jsonrpc = '2.0'; id = $id; method = 'tools/call'; params = @{ name = $tool; arguments = $arguments } } |
        ConvertTo-Json -Depth 30 -Compress)
}

$lines = @()
$lines += '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}'
$lines += Rpc 2 'openmind_export' @{ path = (Join-Path $samples '03-2026年度复盘.omd'); output_path = (Join-Path $preview '03-2026年度复盘.pptx'); format = 'pptx' }
$lines += Rpc 3 'openmind_export' @{ path = (Join-Path $samples '05-项目周会纪要.omd'); output_path = (Join-Path $preview '05-项目周会纪要（回导）.md'); format = 'markdown' }
$lines += Rpc 4 'openmind_info' @{ path = (Join-Path $samples '04-并购尽调清单（加密）.omd'); password = 'openmind' }

foreach ($line in $lines) { $process.StandardInput.WriteLine($line) }
$process.StandardInput.Close()
$output = $process.StandardOutput.ReadToEnd()
$process.WaitForExit(20000) | Out-Null
foreach ($reply in ($output -split "`n" | Where-Object { $_.Trim() -ne "" } | ForEach-Object { $_ | ConvertFrom-Json })) {
    if ($null -ne $reply.error) { throw ("MCP 调用失败（id=" + $reply.id + "）：" + $reply.error.message) }
    if ($null -eq $reply.result -or $null -eq $reply.result.content) { continue }
    if ($reply.result.isError) { throw ("MCP 调用失败（id=" + $reply.id + "）：" + $reply.result.content[0].text) }
    Write-Output ("  " + $reply.result.content[0].text)
}

Get-ChildItem -LiteralPath $preview | Select-Object Name, Length | Format-Table -AutoSize | Out-String | Write-Output
