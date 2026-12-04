# 样例自检：文件级看字段是否写进去了，再用程序自己的 MCP 读一遍结构。
# 用法：pwsh -File samples/verify-samples.ps1
$ErrorActionPreference = "Continue"
$PSNativeCommandUseErrorActionPreference = $false
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Split-Path -Parent $PSScriptRoot
$samples = Join-Path $root "samples"
$exe = Join-Path $root "target/release/om-app.exe"
if (-not (Test-Path -LiteralPath $exe)) { throw "找不到 $exe" }

# 容器里 content.json 的原文，用来核对任务字段、清单、表格、演说备注确实落盘了
function Read-Content([string]$Path) {
    $zip = [System.IO.Compression.ZipFile]::OpenRead($Path)
    try {
        $entry = $zip.Entries | Where-Object { $_.Name -eq 'content.json' } | Select-Object -First 1
        $reader = New-Object System.IO.StreamReader($entry.Open())
        try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $zip.Dispose() }
}

$failed = 0
function Check($Name, [bool]$Ok, $Detail) {
    if ($Ok) { Write-Output ("[通过] " + $Name) }
    else { Write-Output ("[失败] " + $Name + "：" + $Detail); $script:failed += 1 }
}

$roadmap = Read-Content (Join-Path $samples '01-2027产品路线图.omd')
Check '01 依赖关系落盘' ($roadmap -match '"deps":\[6\]') '没找到 deps'
Check '01 清单三项落盘' (([regex]::Matches($roadmap, '"checklist":')).Count -eq 2) '清单节点数不对'
Check '01 表格四行落盘' ($roadmap -match '"rows":\[\["指标","当前","目标","优先级"\]') '没找到表头'
Check '01 里程碑标记' ($roadmap -match '"milestone":true') '没找到 milestone'

$review = Read-Content (Join-Path $samples '03-2026年度复盘.omd')
Check '03 演说备注落盘' ($review -match '"speaker_notes":"增长主要来自企业版') '没找到 speaker_notes'
Check '03 胶囊样式落盘' ($review -match '"shape":"capsule"') '没找到 capsule'
Check '03 字号放大落盘' ($review -match '"font_scale":1.3') '没找到 font_scale'

$kb = Read-Content (Join-Path $samples '02-AI工程知识体系.omd')
Check '02 节点数量 138' (($kb -match '"id":138,') -or ($kb -match ',138:"')) '节点计数不对'

# 再用程序自己的 MCP 通道读结构与容器类型（加密文档必须能用口令读开）
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $exe
$psi.Arguments = "--mcp"
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$process = [System.Diagnostics.Process]::Start($psi)
$script:id = 0
function Rpc($tool, $arguments) {
    $script:id += 1
    return (@{ jsonrpc = '2.0'; id = $script:id; method = 'tools/call'; params = @{ name = $tool; arguments = $arguments } } |
        ConvertTo-Json -Depth 30 -Compress)
}
$lines = @('{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}')
$lines += Rpc 'openmind_info' @{ path = (Join-Path $samples '01-2027产品路线图.omd') }
$lines += Rpc 'openmind_info' @{ path = (Join-Path $samples '02-AI工程知识体系.omd') }
$lines += Rpc 'openmind_info' @{ path = (Join-Path $samples '03-2026年度复盘.omd') }
$lines += Rpc 'openmind_info' @{ path = (Join-Path $samples '04-并购尽调清单（加密）.omd'); password = 'openmind' }
$lines += Rpc 'openmind_info' @{ path = (Join-Path $samples '05-项目周会纪要.omd') }
foreach ($line in $lines) { $process.StandardInput.WriteLine($line) }
$process.StandardInput.Close()
$output = $process.StandardOutput.ReadToEnd()
$process.WaitForExit(20000) | Out-Null

foreach ($reply in ($output -split "`n" | Where-Object { $_.Trim() -ne "" } | ForEach-Object { $_ | ConvertFrom-Json })) {
    if ($null -eq $reply.result -or $null -eq $reply.result.content) { continue }
    if ($reply.result.isError) { Write-Output ("[失败] MCP id=" + $reply.id + "：" + $reply.result.content[0].text); $failed += 1; continue }
    $info = $reply.result.content[0].text | ConvertFrom-Json
    if ($reply.id -eq 4) { Check '04 是 AES 加密容器' ($info.container -eq 'Encrypted') ('容器=' + $info.container) }
    else { Check ((Split-Path -Leaf $info.path) + ' 可读') ($info.topics -gt 0) ('节点=' + $info.topics) }
}

if ($failed -gt 0) { throw ("自检失败 " + $failed + " 项") }
Write-Output "全部通过"
