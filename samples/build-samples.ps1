# 生成 OpenMind 演示项目（样例文档）。
#
# 产物全部落在 samples/ 下：01~03 由本脚本直接按文档格式组装成 zip 容器（与程序保存的
# 容器一致：manifest.json + content.json，Stored 不压缩）；04/05 走 om-app 的 MCP 通道
# （加密文档与 Markdown 导入只有程序自己能写）。
#
# 用法：pwsh -File samples/build-samples.ps1 [-Exe target/release/om-app.exe]
param(
    [string]$Exe = "target/release/om-app.exe"
)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.IO.Compression

$root = Split-Path -Parent $PSScriptRoot
$samples = Join-Path $root "samples"
New-Item -ItemType Directory -Path $samples -Force | Out-Null

# ---------- 文档组装 ----------

$script:topics = $null
$script:nextId = 0
$script:titleToId = $null

function Add-Topic {
    param($Node, $ParentId)
    $script:nextId++
    $id = $script:nextId
    $t = [ordered]@{ id = $id; title = $Node.title }
    if ($ParentId -gt 0) { $t['parent'] = $ParentId }
    foreach ($key in @('notes', 'priority', 'progress', 'start', 'due', 'speaker_notes', 'shape', 'labels', 'milestone', 'collapsed', 'layout')) {
        if ($null -ne $Node[$key] -and $Node[$key] -ne '' -and $Node[$key] -ne $false) { $t[$key] = $Node[$key] }
    }
    if ($null -ne $Node['style']) { $t['style'] = $Node['style'] }
    if ($null -ne $Node['checklist']) { $t['checklist'] = @($Node['checklist'] | ForEach-Object { @{ text = $_; done = $true } }) }
    if ($null -ne $Node['checklistOpen']) {
        $t['checklist'] = @($Node['checklistOpen'] | ForEach-Object { @{ text = $_ } })
    }
    if ($null -ne $Node['tableRows']) { $t['table'] = @{ rows = @($Node['tableRows']) } }
    if ($Node['children']) {
        $kids = @()
        foreach ($child in $Node['children']) { $kids += (Add-Topic $child $id) }
        $t['children'] = $kids
    }
    $script:topics["$id"] = $t
    $script:titleToId[$Node['title']] = $id
    if ($Node['deps']) { $script:depsList += , @{ id = $id; deps = $Node['deps'] } }
    return $id
}

function Save-Omd {
    param([string]$Path, $RootNode)
    $script:topics = [ordered]@{}
    $script:nextId = 0
    $script:titleToId = @{}
    $script:depsList = @()
    $rootId = Add-Topic $RootNode 0
    # deps 用标题写，id 全部定下来后再回填
    foreach ($entry in $script:depsList) {
        $id = $entry.id
        $depIds = @()
        foreach ($depTitle in $entry.deps) {
            if (-not $script:titleToId.ContainsKey($depTitle)) { throw "deps 指向不存在的节点：$depTitle" }
            $depIds += $script:titleToId[$depTitle]
        }
        if ($depIds.Count -gt 0) { $script:topics["$id"]['deps'] = $depIds }
    }
    $doc = [ordered]@{
        schemaVersion    = 1
        root             = $rootId
        next_id          = ($script:nextId + 1)
        topics           = $script:topics
        relationships    = @()
        boundaries       = @()
        summaries        = @()
        next_element_id  = 1
        bookmarks        = @()
        style            = [ordered]@{
            node       = [ordered]@{
                shape = 'rounded_rect'; fill = '#FFFFFF'; root_fill = '#2F6BD8'; text = '#1A2230'
                root_text = '#FFFFFF'; border_color = '#D3DCE8'; border_width = 1.0; corner_radius = 10.0
                selection_outline = $true
            }
            edge       = [ordered]@{ color = '#A9B8CC'; width = 2.0; dash = 'solid'; arrow = 'none' }
            background = [ordered]@{ color = '#F6F8FB'; pattern = 'dots'; pattern_color = '#DCE4EE'; spacing = 26.0; opacity = 0.55 }
        }
    }
    $content = $doc | ConvertTo-Json -Depth 40 -Compress
    $manifest = [ordered]@{
        format = 'openmind'; format_version = 1; app_version = '0.1.0'
        saved_at_unix_ms = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        root = $rootId; topic_count = $script:nextId
    } | ConvertTo-Json -Compress

    $fs = [System.IO.File]::Create($Path)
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
    Write-Output ("  " + (Split-Path -Leaf $Path) + "：" + $script:nextId + " 节点，" + (Get-Item $Path).Length + " 字节")
}

# ---------- 01 产品路线图：任务属性 + 甘特 ----------

$roadmap = @{
    title = 'OpenMind 2.7 路线图'; layout = 'down'
    notes = "把 2027 年上半年的重点排进一张图。`n每个任务带起止日期、进度与优先级，表格视图切到甘特即可看排期。"
    children = @(
        @{ title = '战略目标'; notes = '完成率 68% → 85%，重点压在「大文档不再卡」和「多人能协同」两件事上。'; labels = @('OKR'); children = @(
            @{ title = '完成率 85%'; progress = 20; start = '2027-01-04'; due = '2027-06-30'; labels = @('高') }
            @{ title = '大文档 20 万节点可用'; progress = 10; start = '2027-02-01'; due = '2027-06-15'; labels = @('性能', '高') }
        ) }
        @{ title = 'Q1 地基'; children = @(
            @{ title = '文档格式 v2'; progress = 100; start = '2027-01-04'; due = '2027-02-26'; labels = @('格式', '核心'); notes = '分片 + 懒加载子树，把冷读从 37.7ms 压到 30ms 以内。' }
            @{ title = '增量布局'; progress = 70; start = '2027-01-18'; due = '2027-03-12'; deps = @('文档格式 v2'); labels = @('中'); checklist = @('锚点失效回退全量', '改一叶只重排分支', '回归 2 万节点用例') }
            @{ title = '大文档懒加载'; progress = 35; start = '2027-02-15'; due = '2027-03-31'; deps = @('增量布局'); labels = @('中'); checklistOpen = @('可视区外不建文字', '滚动增量补建', '内存峰值 < 1.2GB') }
        ) }
        @{ title = 'Q2 协作'; children = @(
            @{ title = '多人批注'; progress = 0; start = '2027-04-01'; due = '2027-05-28'; labels = @('协作', '中') }
            @{ title = '版本对比'; progress = 0; start = '2027-05-04'; due = '2027-06-20'; labels = @('低') }
            @{ title = '指标看板'; tableRows = @(@('指标', '当前', '目标', '优先级'), @('20k 冷读', '37.7ms', '<30ms', '高'), @('首屏文字', '6.8ms', '<10ms', '高'), @('崩溃率', '0.2%', '<0.05%', '中')) }
        ) }
        @{ title = '1.0 发布评审'; milestone = $true; start = '2027-06-30'; due = '2027-06-30'; shape = 'diamond'; labels = @('里程碑') }
        @{ title = '主要风险'; notes = "格式改造会碰兼容性：老文件必须能原样打开，不能要求用户迁移。`n备选方案是保留旧格式 + 旁挂索引，代价是双份代码。"; style = @{ fill = '#FFF4E5'; text = '#8A4B00' } }
    )
}
Save-Omd (Join-Path $samples '01-2027产品路线图.omd') $roadmap

# ---------- 02 知识体系：深树 + 节点量 ----------

$kb = @(
    @{ n = '模型与训练'; subs = @(
        @{ n = '预训练'; leaves = @('数据配比', '长上下文', '训练稳定性', '混合精度') }
        @{ n = '微调'; leaves = @('全参微调', 'LoRA', '指令微调') }
        @{ n = '分布式'; leaves = @('数据并行', '张量并行', '流水并行') }
        @{ n = '数据治理'; leaves = @('去重', '质量打分', '版权合规') }
    ) }
    @{ n = '推理与部署'; subs = @(
        @{ n = '量化'; leaves = @('INT8', 'INT4', 'KV Cache 量化') }
        @{ n = '引擎'; leaves = @('vLLM', 'TensorRT-LLM', 'SGLang') }
        @{ n = '调度'; leaves = @('连续批处理', '前缀缓存', '抢占式调度') }
        @{ n = '边缘推理'; leaves = @('端侧模型', 'NPU 适配', '内存预算') }
    ) }
    @{ n = '数据工程'; subs = @(
        @{ n = '采集'; leaves = @('爬虫合规', '日志埋点', '冷启动数据') }
        @{ n = '清洗'; leaves = @('格式归一', '脏词过滤', '多语种识别') }
        @{ n = '标注'; leaves = @('标注规范', '一致性校验', '主动学习') }
        @{ n = '版本'; leaves = @('数据集快照', '血缘追踪', '回滚策略') }
    ) }
    @{ n = 'Agent 与工具'; subs = @(
        @{ n = '工具调用'; leaves = @('Schema 设计', '参数校验', '错误分级') }
        @{ n = '规划'; leaves = @('任务拆解', '反思重试', '多步执行') }
        @{ n = '记忆'; leaves = @('短期上下文', '长期记忆', '检索增强') }
        @{ n = '多 Agent'; leaves = @('角色分工', '消息总线', '冲突仲裁') }
    ) }
    @{ n = '评测与对齐'; subs = @(
        @{ n = '离线评测'; leaves = @('基准集', '人工打分', '自动评测') }
        @{ n = '在线评测'; leaves = @('A/B 实验', '灰度放量', '指标看板') }
        @{ n = '对齐'; leaves = @('RLHF', 'DPO', '安全对齐') }
        @{ n = '回归'; leaves = @('幻觉检测', '长尾用例', '版本对比') }
    ) }
    @{ n = '系统工程'; subs = @(
        @{ n = '算力'; leaves = @('GPU 池化', '显存碎片', '弹性伸缩') }
        @{ n = '存储'; leaves = @('对象存储', '特征库', '缓存分层') }
        @{ n = '可观测'; leaves = @('链路追踪', 'Token 计量', '告警分级') }
        @{ n = '成本'; leaves = @('单价核算', '预算闸门', '降本路径') }
    ) }
    @{ n = '产品与商业'; subs = @(
        @{ n = '定位'; leaves = @('目标用户', '场景取舍', '差异化') }
        @{ n = '定价'; leaves = @('订阅制', '按量计费', '成本底线') }
        @{ n = '增长'; leaves = @('获客渠道', '留存曲线', '口碑传播') }
        @{ n = '交付'; leaves = @('私有化', 'SLA', '培训体系') }
    ) }
    @{ n = '安全与合规'; subs = @(
        @{ n = '数据安全'; leaves = @('加密存储', '脱敏', '审计日志') }
        @{ n = '内容安全'; leaves = @('输入过滤', '输出审核', '申诉通道') }
        @{ n = '合规'; leaves = @('生成式备案', '个人信息保护', '跨境传输') }
        @{ n = '供应链'; leaves = @('模型来源', '依赖审计', '许可证') }
    ) }
)

$kbChildren = @()
foreach ($branch in $kb) {
    $subChildren = @()
    foreach ($sub in $branch.subs) {
        $leafChildren = @()
        foreach ($leaf in $sub.leaves) { $leafChildren += @{ title = $leaf } }
        $subChildren += @{ title = $sub.n; children = $leafChildren }
    }
    $kbChildren += @{ title = $branch.n; children = $subChildren }
}
$kbDoc = @{
    title = 'AI 工程知识体系'; notes = '八条主线、一百多个节点：用来试大纲滚动、搜索定位、折叠展开与深树布局。'
    children = $kbChildren
}
Save-Omd (Join-Path $samples '02-AI工程知识体系.omd') $kbDoc

# ---------- 03 年度复盘：演示模式 + 演说备注 ----------

$review = @{
    title = '2026 年度复盘'; layout = 'down'
    notes = '演示模式下按章节推进，每页的演说要写在节点备注里（N 键调出）。'
    children = @(
        @{ title = '业务结果'; children = @(
            @{ title = '收入 1.8 亿，同比 +42%'; speaker_notes = '增长主要来自企业版，客单价从 12 万提到 19 万。' }
            @{ title = '付费客户 3,100 家'; speaker_notes = '净增 860 家，流失率 4.1%，比去年降了 1.2 个点。' }
            @{ title = '关键结论：增长靠客单价，不是靠拉新'; shape = 'capsule'; style = @{ fill = '#2F6BD8'; text = '#FFFFFF'; font_scale = 1.15 }; speaker_notes = '明年继续拉高客单价，拉新预算不再加码。' }
        ) }
        @{ title = '关键动作'; children = @(
            @{ title = '重做样式面板'; speaker_notes = '原来工具条和面板两套入口，合并后客诉降 60%。' }
            @{ title = 'MCP 服务端上线'; speaker_notes = '12 个工具，模型可以直接读写文档，成了新的增长点。' }
            @{ title = '大文档性能攻坚'; speaker_notes = '20k 节点冷读 37.7ms，渲染 31.4ms，老板演示时不再卡。' }
        ) }
        @{ title = '问题复盘'; children = @(
            @{ title = '协作能力缺位'; speaker_notes = '客户走访里 7 家提到「不能多人同时编辑」，是明年的第一优先级。' }
            @{ title = '安装包体验'; speaker_notes = 'IExpress 自解压弹黑框，用户以为中毒；明年换正规安装器。' }
            @{ title = '文档可发现性差'; speaker_notes = '新用户第一次打开不知道点哪，白底按钮等于隐形，这轮才开始补描边。' }
        ) }
        @{ title = '2027 规划'; children = @(
            @{ title = 'Q1 格式 v2 + 增量布局'; progress = 15; labels = @('中') }
            @{ title = 'Q2 多人批注'; progress = 0; labels = @('中') }
            @{ title = '全年目标：完成率 85%'; style = @{ font_scale = 1.3 } }
        ) }
    )
}
Save-Omd (Join-Path $samples '03-2026年度复盘.omd') $review

# ---------- 04 加密文档：尽调清单（MCP，带口令） ----------

$dueDiligence = @{
    title = '并购尽调清单（加密）'
    children = @(
        @{ title = '财务'; children = @(
            @{ title = '近三年审计报告'; notes = '已收，2025 年有保留意见，需复核。' }
            @{ title = '应收账款账龄'; notes = '一年以上占比 18%，高于同业。' }
            @{ title = '关联方资金往来'; notes = '待补银行流水。' }
        ) }
        @{ title = '法务'; children = @(
            @{ title = '诉讼与仲裁'; notes = '在诉 2 起，标的不大。' }
            @{ title = '知识产权归属'; notes = '核心专利 3 项在个人名下，需转签。' }
        ) }
        @{ title = '业务'; children = @(
            @{ title = '前十大客户集中度'; notes = '62%，依赖偏重。' }
            @{ title = '核心人员留任'; notes = 'CTO 合同 2027 年到期。' }
        ) }
    )
}
$dueChildren = @($dueDiligence.children)

# ---------- 05 Markdown 导入 ----------

$markdownPath = Join-Path $samples '05-项目周会纪要.md'
$markdown = @'
# 项目周会纪要 2026-W49

## 进展
- 面板分隔线双线问题已修，命中区放宽到 6px
- 输入框、进度条、滑块补了描边与凹槽色
- 样例项目集（5 份）产出

## 阻塞
- 安装包仍是 IExpress 自解压，缺 Inno Setup
- 加密文档的 MCP 导出还没有覆盖

## 下周
- 真装一次 setup 验证安装/卸载
- 打 v0.1.0 tag
- MCP 验收清单定稿
'@
[System.IO.File]::WriteAllText($markdownPath, $markdown, (New-Object System.Text.UTF8Encoding($false)))

# ---------- 交给程序自己写的两份 ----------

if (-not (Test-Path -LiteralPath $Exe)) { throw "找不到 $Exe，先 cargo build --release -p om-app" }
$Exe = (Resolve-Path -LiteralPath $Exe).Path

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $Exe
$psi.Arguments = "--mcp"
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$process = [System.Diagnostics.Process]::Start($psi)

$encryptedPath = Join-Path $samples '04-并购尽调清单（加密）.omd'
Remove-Item -LiteralPath $encryptedPath -ErrorAction SilentlyContinue

function Rpc($id, $tool, $arguments) {
    return (@{ jsonrpc = '2.0'; id = $id; method = 'tools/call'; params = @{ name = $tool; arguments = $arguments } } |
        ConvertTo-Json -Depth 30 -Compress)
}

$requests = @()
$requests += '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}'
$requests += Rpc 2 'openmind_build_tree' @{
    path = $encryptedPath; password = 'openmind'; title = $dueDiligence.title; children = $dueChildren
}
$requests += Rpc 3 'openmind_import' @{
    input_path = $markdownPath; output_path = (Join-Path $samples '05-项目周会纪要.omd'); format = 'markdown'
}
$requests += Rpc 4 'openmind_outline' @{ path = $encryptedPath; password = 'openmind' }

foreach ($request in $requests) { $process.StandardInput.WriteLine($request) }
$process.StandardInput.Close()
$output = $process.StandardOutput.ReadToEnd()
$process.WaitForExit(20000) | Out-Null

$replies = ($output -split "`n" | Where-Object { $_.Trim() -ne "" } | ForEach-Object { $_ | ConvertFrom-Json })
foreach ($reply in $replies) {
    if ($null -ne $reply.error) { throw ("MCP 调用失败（id=" + $reply.id + "）：" + $reply.error.message) }
    # initialize 的回包没有 content，直接跳过
    if ($null -eq $reply.result -or $null -eq $reply.result.content) { continue }
    $text = $reply.result.content[0].text
    if ($reply.result.isError) { throw ("MCP 调用失败（id=" + $reply.id + "）：" + $text) }
    Write-Output ("  MCP id=" + $reply.id + "：" + $text)
}

foreach ($name in @('04-并购尽调清单（加密）.omd', '05-项目周会纪要.omd')) {
    $path = Join-Path $samples $name
    if (-not (Test-Path -LiteralPath $path)) { throw "没有生成 $name" }
    Write-Output ("  " + $name + "：" + (Get-Item $path).Length + " 字节")
}
Write-Output "样例项目已生成到 $samples"
