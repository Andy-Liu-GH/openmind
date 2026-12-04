# MCP 端到端自检：用 CreateProcess + 重定向拉起 om-app.exe --mcp，
# 发 initialize / tools/list / tools/call 三条请求，校验回包是否齐全。
#
# 必须用 .NET ProcessStartInfo 而不是 PowerShell 的 `|` 管道：发布版是 GUI 子系统程序，
# 管道接不上标准输入输出（会报 os error 232）。CI 与本地都用同一套。
param(
    [string]$Exe = "target/release/om-app.exe"
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $Exe)) {
    throw "找不到 $Exe，先跑 cargo build --release -p om-app"
}
$Exe = (Resolve-Path -LiteralPath $Exe).Path

$root = Join-Path ([System.IO.Path]::GetTempPath()) ("om-mcp-e2e-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $root | Out-Null
$doc = Join-Path $root "e2e.omd"

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $Exe
$psi.Arguments = "--mcp"
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$process = [System.Diagnostics.Process]::Start($psi)

$escaped = $doc.Replace('\', '\\')
$requests = @(
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}',
    '{"jsonrpc":"2.0","id":2,"method":"tools/list"}',
    ('{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"openmind_create","arguments":{"path":"' + $escaped + '","title":"端到端"}}}'),
    ('{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"openmind_outline","arguments":{"path":"' + $escaped + '"}}}')
)
foreach ($request in $requests) {
    $process.StandardInput.WriteLine($request)
}
$process.StandardInput.Close()
$output = $process.StandardOutput.ReadToEnd()
$process.WaitForExit(15000) | Out-Null

$lines = $output -split "`n" | Where-Object { $_.Trim() -ne "" }
if ($lines.Count -ne 4) {
    throw "回包数量不对：期望 4 条，实际 $($lines.Count) 条`n$output"
}
$replies = $lines | ForEach-Object { $_ | ConvertFrom-Json }

$initialize = $replies | Where-Object { $_.id -eq 1 }
if ($initialize.result.protocolVersion -ne "2025-06-18") {
    throw "协议版本没有回显：$($initialize.result.protocolVersion)"
}
if ($initialize.result.serverInfo.name -ne "openmind") {
    throw "serverInfo.name 不对：$($initialize.result.serverInfo.name)"
}

$list = $replies | Where-Object { $_.id -eq 2 }
$toolCount = $list.result.tools.Count
if ($toolCount -lt 12) {
    throw "工具数量不足：$toolCount"
}

$created = $replies | Where-Object { $_.id -eq 3 }
if ($created.result.isError -ne $false -or $created.result.content[0].text -notmatch "已写入") {
    throw "create 失败：$($created | ConvertTo-Json -Depth 6)"
}
if (-not (Test-Path -LiteralPath $doc)) {
    throw "create 没有落盘：$doc"
}

$outline = $replies | Where-Object { $_.id -eq 4 }
if ($outline.result.content[0].text -notmatch "端到端") {
    throw "outline 没有读出根节点：$($outline.result.content[0].text)"
}

$size = (Get-Item -LiteralPath $doc).Length
Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
Write-Output "MCP 端到端通过：4 条回包，$toolCount 个工具，文档 $size 字节"
