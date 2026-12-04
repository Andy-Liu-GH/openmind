# 从 AreaCity 四级区划 CSV 生成「全国省市县乡」思维导图（.omd）。
#
# 数据：https://github.com/xiangyuecn/AreaCity-JsSpider-StatsGov
#   src/采集到的数据/ok_data_level4.csv（省/市/区县/乡镇街道 四级，40k+ 行）
#
# 用法：pwsh -File .github/scripts/build-china-admin-map.ps1 [-Csv <csv>] [-Out <omd>]
param(
    [string]$Csv = "$env:TEMP\ok_level4.csv",
    [string]$Out = ""
)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.IO.Compression

$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $Out) { $Out = Join-Path $repo "全国省市县乡行政区划.omd" }
if (-not (Test-Path -LiteralPath $Csv)) { throw "找不到 CSV：$Csv" }

# ---------- 读数据 ----------
$rows = Import-Csv -LiteralPath $Csv -Encoding UTF8
$byId = @{}          # 区划 id -> 行
$children = @{}      # 父 id -> 子 id 列表（按 CSV 顺序）
$provinceIds = @()
$maxId = 0
foreach ($row in $rows) {
    # 数据源自带的「国外」是境外条目，不属于全国区划，跳过
    if ($row.name -eq "国外" -or $row.ext_name -eq "国外") { continue }
    $id = [int64]$row.id
    $parentId = [int64]$row.pid
    $byId[$id] = $row
    if ($id -gt $maxId) { $maxId = $id }
    if ($parentId -eq 0) { $provinceIds += $id }
    else { $children[$parentId] = $children[$parentId] + , $id }
}

$rootId = 1
$nextId = $maxId + 1
$topicCount = $byId.Count + 1

function Esc([string]$value) {
    return $value.Replace('\', '\\').Replace('"', '\"').Replace("`n", '\n').Replace("`r", '')
}
function JsIds($list) {
    if (-not $list) { return "[]" }
    return "[" + (($list | ForEach-Object { $_ }) -join ",") + "]"
}

# ---------- 拼 content.json ----------
$sb = New-Object System.Text.StringBuilder (1024 * 1024 * 8)
[void]$sb.Append('{"schemaVersion":1,"root":1,"next_id":').Append($nextId).
    Append(',"topics":{"1":{"id":1,"title":"中华人民共和国","children":').Append((JsIds $provinceIds)).Append('}')

$provinceFill = [ordered]@{ fill = '#DCE8FA'; text = '#16345F' }
foreach ($row in $rows) {
    if ($row.name -eq "国外" -or $row.ext_name -eq "国外") { continue }
    $id = [int64]$row.id
    $title = $row.ext_name
    if ([string]::IsNullOrWhiteSpace($title)) { $title = $row.name }
    [void]$sb.Append(',').Append('"').Append($id).Append('":{').Append('"id":').Append($id)
    [void]$sb.Append(',"title":"').Append((Esc $title)).Append('"')
    $parentForJson = if ([int64]$row.pid -ne 0) { [int64]$row.pid } else { 1 }
    [void]$sb.Append(',"parent":').Append($parentForJson)
    $kids = $children[$id]
    if ($kids) { [void]$sb.Append(',"children":').Append((JsIds $kids)) }
    # 省市县带 12 位区划代码备注，乡镇不带（免得 4 万个备注把文件撑大）
    if ([int]$row.deep -le 2) {
        [void]$sb.Append(',"notes":"区划代码 ').Append((Esc $row.ext_id)).Append('"')
    }
    if ([int]$row.deep -eq 0) {
        [void]$sb.Append(',"style":').Append((ConvertTo-Json $provinceFill -Compress))
    }
    [void]$sb.Append('}')
}
[void]$sb.Append('},"relationships":[],"boundaries":[],"summaries":[],"next_element_id":1,')

# 文档外观：与程序默认的现代风格一致
$style = @{
    node       = @{ shape = 'rounded_rect'; fill = '#FFFFFF'; root_fill = '#2F6BD8'; text = '#1A2230'; root_text = '#FFFFFF'; border_color = '#D3DCE8'; border_width = 1.0; corner_radius = 10.0; selection_outline = $true }
    edge       = @{ color = '#A9B8CC'; width = 2.0; dash = 'solid'; arrow = 'none' }
    background = @{ color = '#F6F8FB'; pattern = 'dots'; pattern_color = '#DCE4EE'; spacing = 26.0; opacity = 0.55 }
}
[void]$sb.Append('"style":').Append((ConvertTo-Json $style -Depth 8 -Compress)).Append('}')
$content = $sb.ToString()

$manifest = [ordered]@{
    format           = 'openmind'
    format_version   = 1
    app_version      = '0.1.0'
    saved_at_unix_ms = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    root             = $rootId
    topic_count      = $topicCount
} | ConvertTo-Json -Compress

# ---------- 写 zip 容器 ----------
$fs = [System.IO.File]::Create($Out)
$zip = New-Object System.IO.Compression.ZipArchive($fs, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($pair in @(@('manifest.json', $manifest), @('content.json', $content))) {
        $entry = $zip.CreateEntry($pair[0], [System.IO.Compression.CompressionLevel]::NoCompression)
        $writer = New-Object System.IO.StreamWriter($entry.Open(), (New-Object System.Text.UTF8Encoding($false)))
        $writer.Write($pair[1])
        $writer.Flush()
        $writer.Dispose()
    }
} finally {
    $zip.Dispose()
    $fs.Dispose()
}
Write-Output ("已生成 " + $Out)
Write-Output ("  节点 " + $topicCount + "（省 " + $provinceIds.Count + " / 市 " + $children.Keys.Count + " 个父级 / 总行 " + $rows.Count + "），" + (Get-Item $Out).Length + " 字节")
