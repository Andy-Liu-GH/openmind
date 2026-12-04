# 生成 samples/ 下的演示导图（.omd）。
#
# 每张图都是一份真实参考数据，不是占位内容：
#   01-化学元素周期表   118 种元素，按周期分组，备注带族与类别
#   02-世界各国与首都   约 190 个主权国家，按大洲分组，首都挂子节点
#   03-计算机网络知识体系 分层 / 协议 / 端口表 / 排错清单
#
# 用法：pwsh -File .github/scripts/build-samples.ps1 [-OutDir <dir>]
param(
    [string]$OutDir = ""
)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.IO.Compression

$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $OutDir) { $OutDir = Join-Path $repo "samples" }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# ---------------------------------------------------------------- 文档写出

$script:Nodes = $null
$script:Seq = 0

function T {
    param(
        [string]$Title,
        [string]$Note = "",
        [object[]]$Kids = @(),
        [hashtable]$Style = $null,
        [hashtable]$Table = $null,
        [object[]]$Checklist = @(),
        [object[]]$Labels = @()
    )
    if ($Style -isnot [hashtable]) { $Style = $null }
    if ($Table -isnot [hashtable]) { $Table = $null }
    if ($null -eq $Kids) { $Kids = @() }
    return @{ t = $Title; note = $Note; kids = $Kids; style = $Style; table = $Table; checklist = $Checklist; labels = $Labels }
}

function Esc([string]$s) {
    if ([string]::IsNullOrEmpty($s)) { return "" }
    return $s.Replace('\', '\\').Replace('"', '\"').Replace("`r", "").Replace("`n", '\n')
}

function Add-NodeRec {
    param($Node, [int]$ParentId)
    $script:Seq++
    $id = $script:Seq
    $rec = [ordered]@{
        id        = $id
        parent    = $ParentId
        title     = $Node.t
        note      = $Node.note
        style     = $Node.style
        table     = $Node.table
        checklist = $Node.checklist
        labels    = $Node.labels
        children  = @()
    }
    $script:Nodes.Add($rec) | Out-Null
    if ($ParentId -gt 0) { $script:Nodes[$ParentId - 1].children += $id }
    foreach ($kid in $Node.kids) {
        if ($null -ne $kid) { Add-NodeRec $kid $id }
    }
}

function Write-Omd {
    param([string]$Path, [hashtable]$Root)

    $script:Nodes = New-Object System.Collections.ArrayList
    $script:Seq = 0
    Add-NodeRec $Root 0
    $count = $script:Seq

    $sb = New-Object System.Text.StringBuilder (1024 * 256)
    [void]$sb.Append('{"schemaVersion":1,"root":1,"next_id":').Append($count + 1).Append(',"topics":{')

    $first = $true
    foreach ($n in $script:Nodes) {
        if (-not $first) { [void]$sb.Append(',') }
        $first = $false
        [void]$sb.Append('"').Append($n.id).Append('":{"id":').Append($n.id)
        [void]$sb.Append(',"title":"').Append((Esc $n.title)).Append('"')
        if ($n.parent -gt 0) { [void]$sb.Append(',"parent":').Append($n.parent) }
        if ($n.children.Count -gt 0) {
            [void]$sb.Append(',"children":[').Append(($n.children -join ',')).Append(']')
        }
        if ($n.note) { [void]$sb.Append(',"notes":"').Append((Esc $n.note)).Append('"') }
        if ($n.labels.Count -gt 0) {
            $lab = ($n.labels | ForEach-Object { '"' + (Esc $_) + '"' }) -join ','
            [void]$sb.Append(',"labels":[').Append($lab).Append(']')
        }
        if ($n.checklist.Count -gt 0) {
            $items = ($n.checklist | ForEach-Object {
                    '{"text":"' + (Esc $_.text) + '"' + $(if ($_.done) { ',"done":true' } else { '' }) + '}'
                }) -join ','
            [void]$sb.Append(',"checklist":[').Append($items).Append(']')
        }
        if ($n.table) {
            $rows = ($n.table.rows | ForEach-Object {
                    '[' + (($_ | ForEach-Object { '"' + (Esc $_) + '"' }) -join ',') + ']'
                }) -join ','
            [void]$sb.Append(',"table":{"rows":[').Append($rows).Append(']}')
        }
        if ($n.style) {
            [void]$sb.Append(',"style":').Append((ConvertTo-Json $n.style -Compress))
        }
        [void]$sb.Append('}')
    }
    [void]$sb.Append('},"relationships":[],"boundaries":[],"summaries":[],"next_element_id":1,')

    $style = @{
        node       = @{ shape = 'rounded_rect'; fill = '#FFFFFF'; root_fill = '#2F6BD8'; text = '#1A2230'; root_text = '#FFFFFF'; border_color = '#D3DCE8'; border_width = 1.0; corner_radius = 10.0; selection_outline = $true }
        edge       = @{ color = '#A9B8CC'; width = 2.0; dash = 'solid'; arrow = 'none' }
        background = @{ color = '#F6F8FB'; pattern = 'dots'; pattern_color = '#DCE4EE'; spacing = 26.0; opacity = 0.55 }
    }
    [void]$sb.Append('"style":').Append((ConvertTo-Json $style -Depth 8 -Compress)).Append('}')

    $manifest = [ordered]@{
        format           = 'openmind'
        format_version   = 1
        app_version      = '0.1.0'
        saved_at_unix_ms = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        root             = 1
        topic_count      = $count
    } | ConvertTo-Json -Compress

    $fs = [System.IO.File]::Create($Path)
    $zip = New-Object System.IO.Compression.ZipArchive($fs, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($pair in @(@('manifest.json', $manifest), @('content.json', $sb.ToString()))) {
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
    Write-Output ("  已生成 " + (Split-Path -Leaf $Path) + "  节点 " + $count + "  " + (Get-Item $Path).Length + " 字节")
}

# ---------------------------------------------------------------- 配色

$cMetal = @{ fill = '#FBE2E2'; text = '#8C2B2B' }        # 碱金属
$cAlkaline = @{ fill = '#FCEBDC'; text = '#8A4B16' }     # 碱土金属
$cTransition = @{ fill = '#FFF4D6'; text = '#7A5A10' }   # 过渡金属
$cPost = @{ fill = '#EAF2DD'; text = '#4C6318' }         # 贫金属
$cMetalloid = @{ fill = '#DCF1EA'; text = '#155E4C' }    # 类金属
$cNonmetal = @{ fill = '#E1EDFB'; text = '#1B4A85' }     # 非金属
$cHalogen = @{ fill = '#E9E2F8'; text = '#452C7C' }      # 卤素
$cNoble = @{ fill = '#F4E5F1'; text = '#73305F' }        # 稀有气体
$cLanth = @{ fill = '#E4F0FA'; text = '#1E5378' }        # 镧系
$cActin = @{ fill = '#F8E8F3'; text = '#7A2F55' }        # 锕系
$cPlain = @{ fill = '#EDF1F7'; text = '#2B3A4F' }        # 分组头

$categoryStyle = @{
    '碱金属'   = $cMetal
    '碱土金属' = $cAlkaline
    '过渡金属' = $cTransition
    '贫金属'   = $cPost
    '类金属'   = $cMetalloid
    '非金属'   = $cNonmetal
    '卤素'     = $cHalogen
    '稀有气体' = $cNoble
    '镧系'     = $cLanth
    '锕系'     = $cActin
}

# ---------------------------------------------------------------- 01 元素周期表

# 序号|符号|中文|周期|族|类别
$elementRows = @'
1|H|氢|1|1|非金属
2|He|氦|1|18|稀有气体
3|Li|锂|2|1|碱金属
4|Be|铍|2|2|碱土金属
5|B|硼|2|13|类金属
6|C|碳|2|14|非金属
7|N|氮|2|15|非金属
8|O|氧|2|16|非金属
9|F|氟|2|17|卤素
10|Ne|氖|2|18|稀有气体
11|Na|钠|3|1|碱金属
12|Mg|镁|3|2|碱土金属
13|Al|铝|3|13|贫金属
14|Si|硅|3|14|类金属
15|P|磷|3|15|非金属
16|S|硫|3|16|非金属
17|Cl|氯|3|17|卤素
18|Ar|氩|3|18|稀有气体
19|K|钾|4|1|碱金属
20|Ca|钙|4|2|碱土金属
21|Sc|钪|4|3|过渡金属
22|Ti|钛|4|4|过渡金属
23|V|钒|4|5|过渡金属
24|Cr|铬|4|6|过渡金属
25|Mn|锰|4|7|过渡金属
26|Fe|铁|4|8|过渡金属
27|Co|钴|4|9|过渡金属
28|Ni|镍|4|10|过渡金属
29|Cu|铜|4|11|过渡金属
30|Zn|锌|4|12|过渡金属
31|Ga|镓|4|13|贫金属
32|Ge|锗|4|14|类金属
33|As|砷|4|15|类金属
34|Se|硒|4|16|非金属
35|Br|溴|4|17|卤素
36|Kr|氪|4|18|稀有气体
37|Rb|铷|5|1|碱金属
38|Sr|锶|5|2|碱土金属
39|Y|钇|5|3|过渡金属
40|Zr|锆|5|4|过渡金属
41|Nb|铌|5|5|过渡金属
42|Mo|钼|5|6|过渡金属
43|Tc|锝|5|7|过渡金属
44|Ru|钌|5|8|过渡金属
45|Rh|铑|5|9|过渡金属
46|Pd|钯|5|10|过渡金属
47|Ag|银|5|11|过渡金属
48|Cd|镉|5|12|过渡金属
49|In|铟|5|13|贫金属
50|Sn|锡|5|14|贫金属
51|Sb|锑|5|15|类金属
52|Te|碲|5|16|类金属
53|I|碘|5|17|卤素
54|Xe|氙|5|18|稀有气体
55|Cs|铯|6|1|碱金属
56|Ba|钡|6|2|碱土金属
57|La|镧|6|3|镧系
58|Ce|铈|6|镧系|镧系
59|Pr|镨|6|镧系|镧系
60|Nd|钕|6|镧系|镧系
61|Pm|钷|6|镧系|镧系
62|Sm|钐|6|镧系|镧系
63|Eu|铕|6|镧系|镧系
64|Gd|钆|6|镧系|镧系
65|Tb|铽|6|镧系|镧系
66|Dy|镝|6|镧系|镧系
67|Ho|钬|6|镧系|镧系
68|Er|铒|6|镧系|镧系
69|Tm|铥|6|镧系|镧系
70|Yb|镱|6|镧系|镧系
71|Lu|镥|6|镧系|镧系
72|Hf|铪|6|4|过渡金属
73|Ta|钽|6|5|过渡金属
74|W|钨|6|6|过渡金属
75|Re|铼|6|7|过渡金属
76|Os|锇|6|8|过渡金属
77|Ir|铱|6|9|过渡金属
78|Pt|铂|6|10|过渡金属
79|Au|金|6|11|过渡金属
80|Hg|汞|6|12|过渡金属
81|Tl|铊|6|13|贫金属
82|Pb|铅|6|14|贫金属
83|Bi|铋|6|15|贫金属
84|Po|钋|6|16|类金属
85|At|砹|6|17|卤素
86|Rn|氡|6|18|稀有气体
87|Fr|钫|7|1|碱金属
88|Ra|镭|7|2|碱土金属
89|Ac|锕|7|3|锕系
90|Th|钍|7|锕系|锕系
91|Pa|镤|7|锕系|锕系
92|U|铀|7|锕系|锕系
93|Np|镎|7|锕系|锕系
94|Pu|钚|7|锕系|锕系
95|Am|镅|7|锕系|锕系
96|Cm|锔|7|锕系|锕系
97|Bk|锫|7|锕系|锕系
98|Cf|锎|7|锕系|锕系
99|Es|锿|7|锕系|锕系
100|Fm|镄|7|锕系|锕系
101|Md|钔|7|锕系|锕系
102|No|锘|7|锕系|锕系
103|Lr|铹|7|锕系|锕系
104|Rf|Rf|7|4|过渡金属
105|Db|Db|7|5|过渡金属
106|Sg|Sg|7|6|过渡金属
107|Bh|Bh|7|7|过渡金属
108|Hs|Hs|7|8|过渡金属
109|Mt|Mt|7|9|过渡金属
110|Ds|Ds|7|10|过渡金属
111|Rg|Rg|7|11|过渡金属
112|Cn|Cn|7|12|过渡金属
113|Nh|Nh|7|13|贫金属
114|Fl|Fl|7|14|贫金属
115|Mc|Mc|7|15|贫金属
116|Lv|Lv|7|16|贫金属
117|Ts|Ts|7|17|卤素
118|Og|Og|7|18|稀有气体
'@

$periodNote = @{
    '1' = '第 1 周期：只有 H、He 两种元素，电子层数 1'
    '2' = '第 2 周期：8 种元素，电子层数 2'
    '3' = '第 3 周期：8 种元素，电子层数 3'
    '4' = '第 4 周期：18 种元素，电子层数 4，首个含过渡金属的周期'
    '5' = '第 5 周期：18 种元素，电子层数 5'
    '6' = '第 6 周期：32 种元素，含镧系 15 种，电子层数 6'
    '7' = '第 7 周期：32 种元素（含人工合成），含锕系 15 种，电子层数 7'
}

$periodBuckets = [ordered]@{}
foreach ($line in ($elementRows -split "`r?`n")) {
    if ([string]::IsNullOrWhiteSpace($line)) { continue }
    $f = $line -split '\|'
    $no = [int]$f[0]; $sym = $f[1]; $cn = $f[2]; $period = $f[3]; $group = $f[4]; $cat = $f[5]
    $groupText = if ($group -in @('镧系', '锕系')) { $group } else { '第 ' + $group + ' 族' }
    $displayName = if ($no -ge 104) { "$no $sym" } else { "$no $cn（$sym）" }
    $note = "符号 $sym ｜ 原子序数 $no ｜ $period 周期 · $groupText ｜ $cat"
    if ($no -ge 104) { $note += ' ｜ 人工合成的超重元素，半衰期极短' }
    $attrs = @(
        (T ("符号 " + $sym) ("拉丁名缩写；国际通用记法，配平时写化学式直接用它") @())
        (T ("第 " + $period + " 周期 · " + $groupText) ("周期 = 电子层数，族 = 最外层电子数（主族）；决定化合价与化学性质") @())
        (T $cat ("所属类别；同类元素性质相近，反应规律一致") @())
    )
    if (-not $periodBuckets.Contains($period)) { $periodBuckets[$period] = New-Object System.Collections.ArrayList }
    $periodBuckets[$period].Add((T $displayName $note $attrs $categoryStyle[$cat])) | Out-Null
}

$periodNodes = @()
foreach ($p in @('1', '2', '3', '4', '5', '6', '7')) {
    $periodNodes += T ("第 $p 周期（" + $periodBuckets[$p].Count + " 种）") $periodNote[$p] @($periodBuckets[$p]) $cPlain
}

$root1 = T "化学元素周期表" "按周期排列的 118 种元素；节点底色区分元素类别，备注里带符号、原子序数、族与类别。数据为通行周期表标准值。" @(
    T "周期总览" "周期数 = 电子层数；同一周期从左到右金属性减弱、非金属性增强。" @($periodNodes) $cPlain
    T "元素类别" "周期表的十个分区，同族元素化学性质相近。" @(
        T "碱金属" "第 1 族（不含 H）：锂、钠、钾、铷、铯、钫。最外层 1 个电子，极易失电子，遇水剧烈反应。" @() $cMetal
        T "碱土金属" "第 2 族：铍、镁、钙、锶、钡、镭。最外层 2 个电子，活泼性次于碱金属。" @() $cAlkaline
        T "过渡金属" "第 3~12 族：钪到锌、钇到镉、铪到汞等。d 轨道参与成键，多有可变化合价，常见催化剂与合金材料。" @() $cTransition
        T "贫金属" "铝、镓、铟、锡、铊、铅、铋等：金属性较弱，常呈两性。" @() $cPost
        T "类金属" "硼、硅、锗、砷、锑、碲、钋：性质介于金属与非金属之间，是半导体材料的主力。" @() $cMetalloid
        T "非金属" "氢、碳、氮、氧、磷、硫、硒：成共价键，构成有机体与大气的主要成分。" @() $cNonmetal
        T "卤素" "第 17 族：氟、氯、溴、碘、砹、Ts。最外层 7 个电子，氧化性极强。" @() $cHalogen
        T "稀有气体" "第 18 族：氦、氖、氩、氪、氙、氡等。最外层满电子，化学性质极稳定。" @() $cNoble
        T "镧系" "57~71 号：镧到镥。4f 轨道逐层填充，化学性质高度相似，分离困难。" @() $cLanth
        T "锕系" "89~103 号：锕到铹。多为放射性元素，铀、钚是核燃料与核材料基础。" @() $cActin
    ) $cPlain
    T "周期表常识" "" @(
        T "原子序数" "等于核内质子数，也等于中性原子的核外电子数；周期表按原子序数递增排列。" @()
        T "周期与族" "横行叫周期（7 个），纵列叫族（18 列）；主族 A、副族 B，第 8~10 列合称第Ⅷ族。" @()
        T "金属性递变" "同周期从左到右金属性减弱；同主族从上到下金属性增强。" @()
        T "原子半径" "同周期从左到右减小，同主族从上到下增大。" @()
    ) $cPlain
) -Labels @('参考数据')

Write-Omd (Join-Path $OutDir '01-化学元素周期表.omd') $root1

# ---------------------------------------------------------------- 02 世界各国与首都

# 大洲|国家|首都
$countryRows = @'
亚洲|中国|北京
亚洲|日本|东京
亚洲|韩国|首尔
亚洲|朝鲜|平壤
亚洲|蒙古|乌兰巴托
亚洲|越南|河内
亚洲|老挝|万象
亚洲|柬埔寨|金边
亚洲|泰国|曼谷
亚洲|缅甸|内比都
亚洲|马来西亚|吉隆坡
亚洲|新加坡|新加坡
亚洲|印度尼西亚|雅加达
亚洲|文莱|斯里巴加湾市
亚洲|菲律宾|马尼拉
亚洲|东帝汶|帝力
亚洲|印度|新德里
亚洲|巴基斯坦|伊斯兰堡
亚洲|孟加拉国|达卡
亚洲|斯里兰卡|科伦坡
亚洲|尼泊尔|加德满都
亚洲|不丹|廷布
亚洲|马尔代夫|马累
亚洲|哈萨克斯坦|阿斯塔纳
亚洲|吉尔吉斯斯坦|比什凯克
亚洲|塔吉克斯坦|杜尚别
亚洲|乌兹别克斯坦|塔什干
亚洲|土库曼斯坦|阿什哈巴德
亚洲|阿富汗|喀布尔
亚洲|伊朗|德黑兰
亚洲|伊拉克|巴格达
亚洲|叙利亚|大马士革
亚洲|黎巴嫩|贝鲁特
亚洲|约旦|安曼
亚洲|沙特阿拉伯|利雅得
亚洲|也门|萨那
亚洲|阿曼|马斯喀特
亚洲|阿拉伯联合酋长国|阿布扎比
亚洲|卡塔尔|多哈
亚洲|巴林|麦纳麦
亚洲|科威特|科威特城
亚洲|土耳其|安卡拉
亚洲|塞浦路斯|尼科西亚
亚洲|格鲁吉亚|第比利斯
亚洲|亚美尼亚|埃里温
亚洲|阿塞拜疆|巴库
欧洲|俄罗斯|莫斯科
欧洲|乌克兰|基辅
欧洲|白俄罗斯|明斯克
欧洲|摩尔多瓦|基希讷乌
欧洲|波兰|华沙
欧洲|捷克|布拉格
欧洲|斯洛伐克|布拉迪斯拉发
欧洲|匈牙利|布达佩斯
欧洲|罗马尼亚|布加勒斯特
欧洲|保加利亚|索非亚
欧洲|塞尔维亚|贝尔格莱德
欧洲|克罗地亚|萨格勒布
欧洲|斯洛文尼亚|卢布尔雅那
欧洲|波斯尼亚和黑塞哥维那|萨拉热窝
欧洲|黑山|波德戈里察
欧洲|北马其顿|斯科普里
欧洲|阿尔巴尼亚|地拉那
欧洲|希腊|雅典
欧洲|意大利|罗马
欧洲|梵蒂冈|梵蒂冈城
欧洲|圣马力诺|圣马力诺
欧洲|马耳他|瓦莱塔
欧洲|西班牙|马德里
欧洲|葡萄牙|里斯本
欧洲|安道尔|安道尔城
欧洲|法国|巴黎
欧洲|摩纳哥|摩纳哥
欧洲|英国|伦敦
欧洲|爱尔兰|都柏林
欧洲|荷兰|阿姆斯特丹
欧洲|比利时|布鲁塞尔
欧洲|卢森堡|卢森堡市
欧洲|德国|柏林
欧洲|瑞士|伯尔尼
欧洲|奥地利|维也纳
欧洲|列支敦士登|瓦杜兹
欧洲|丹麦|哥本哈根
欧洲|挪威|奥斯陆
欧洲|瑞典|斯德哥尔摩
欧洲|芬兰|赫尔辛基
欧洲|冰岛|雷克雅未克
欧洲|爱沙尼亚|塔林
欧洲|拉脱维亚|里加
欧洲|立陶宛|维尔纽斯
非洲|埃及|开罗
非洲|利比亚|的黎波里
非洲|突尼斯|突尼斯
非洲|阿尔及利亚|阿尔及尔
非洲|摩洛哥|拉巴特
非洲|苏丹|喀土穆
非洲|南苏丹|朱巴
非洲|埃塞俄比亚|亚的斯亚贝巴
非洲|厄立特里亚|阿斯马拉
非洲|吉布提|吉布提市
非洲|索马里|摩加迪沙
非洲|肯尼亚|内罗毕
非洲|乌干达|坎帕拉
非洲|坦桑尼亚|多多马
非洲|卢旺达|基加利
非洲|布隆迪|基特加
非洲|刚果（金）|金沙萨
非洲|刚果（布）|布拉柴维尔
非洲|中非共和国|班吉
非洲|喀麦隆|雅温得
非洲|乍得|恩贾梅纳
非洲|尼日尔|尼亚美
非洲|尼日利亚|阿布贾
非洲|贝宁|波多诺伏
非洲|多哥|洛美
非洲|加纳|阿克拉
非洲|科特迪瓦|亚穆苏克罗
非洲|利比里亚|蒙罗维亚
非洲|塞拉利昂|弗里敦
非洲|几内亚|科纳克里
非洲|几内亚比绍|比绍
非洲|塞内加尔|达喀尔
非洲|冈比亚|班珠尔
非洲|马里|巴马科
非洲|布基纳法索|瓦加杜古
非洲|毛里塔尼亚|努瓦克肖特
非洲|佛得角|普拉亚
非洲|圣多美和普林西比|圣多美
非洲|赤道几内亚|马拉博
非洲|加蓬|利伯维尔
非洲|安哥拉|罗安达
非洲|赞比亚|卢萨卡
非洲|马拉维|利隆圭
非洲|莫桑比克|马普托
非洲|津巴布韦|哈拉雷
非洲|博茨瓦纳|哈博罗内
非洲|纳米比亚|温得和克
非洲|南非|比勒陀利亚
非洲|莱索托|马塞卢
非洲|斯威士兰|姆巴巴内
非洲|马达加斯加|塔那那利佛
非洲|毛里求斯|路易港
非洲|塞舌尔|维多利亚
非洲|科摩罗|莫罗尼
北美洲|加拿大|渥太华
北美洲|美国|华盛顿
北美洲|墨西哥|墨西哥城
北美洲|危地马拉|危地马拉城
北美洲|伯利兹|贝尔莫潘
北美洲|洪都拉斯|特古西加尔巴
北美洲|萨尔瓦多|圣萨尔瓦多
北美洲|尼加拉瓜|马那瓜
北美洲|哥斯达黎加|圣何塞
北美洲|巴拿马|巴拿马城
北美洲|古巴|哈瓦那
北美洲|牙买加|金斯敦
北美洲|海地|太子港
北美洲|多米尼加|圣多明各
北美洲|巴哈马|拿骚
北美洲|巴巴多斯|布里奇敦
北美洲|特立尼达和多巴哥|西班牙港
北美洲|格林纳达|圣乔治
北美洲|圣卢西亚|卡斯特里
北美洲|圣文森特和格林纳丁斯|金斯敦
北美洲|安提瓜和巴布达|圣约翰
北美洲|圣基茨和尼维斯|巴斯特尔
北美洲|多米尼克|罗索
南美洲|巴西|巴西利亚
南美洲|阿根廷|布宜诺斯艾利斯
南美洲|智利|圣地亚哥
南美洲|秘鲁|利马
南美洲|哥伦比亚|波哥大
南美洲|委内瑞拉|加拉加斯
南美洲|厄瓜多尔|基多
南美洲|玻利维亚|苏克雷
南美洲|巴拉圭|亚松森
南美洲|乌拉圭|蒙得维的亚
南美洲|圭亚那|乔治敦
南美洲|苏里南|帕拉马里博
大洋洲|澳大利亚|堪培拉
大洋洲|新西兰|惠灵顿
大洋洲|巴布亚新几内亚|莫尔兹比港
大洋洲|斐济|苏瓦
大洋洲|所罗门群岛|霍尼亚拉
大洋洲|瓦努阿图|维拉港
大洋洲|萨摩亚|阿皮亚
大洋洲|汤加|努库阿洛法
大洋洲|图瓦卢|富纳富提
大洋洲|基里巴斯|塔拉瓦
大洋洲|瑙鲁|亚伦
大洋洲|帕劳|恩吉鲁穆德
大洋洲|马绍尔群岛|马朱罗
大洋洲|密克罗尼西亚联邦|帕利基尔
'@

$continentOrder = @('亚洲', '欧洲', '非洲', '北美洲', '南美洲', '大洋洲')
$continentColor = @{
    '亚洲'   = @{ fill = '#FBE6E3'; text = '#8B3A2E' }
    '欧洲'   = @{ fill = '#E4EEFB'; text = '#1E4B7A' }
    '非洲'   = @{ fill = '#FDF0DA'; text = '#7C5314' }
    '北美洲' = @{ fill = '#E3F2E8'; text = '#1F5C39' }
    '南美洲' = @{ fill = '#F0E7F8'; text = '#4E2C74' }
    '大洋洲' = @{ fill = '#E4F3F3'; text = '#1B5858' }
}
$countryByContinent = @{}
foreach ($line in ($countryRows -split "`r?`n")) {
    if ([string]::IsNullOrWhiteSpace($line)) { continue }
    $f = $line -split '\|'
    $cont = $f[0]
    if (-not $countryByContinent.ContainsKey($cont)) { $countryByContinent[$cont] = New-Object System.Collections.ArrayList }
    $capitalNode = T $f[2] "首都" @()
    $countryNode = T $f[1] ("首都 " + $f[2] + " ｜ " + $cont) @($capitalNode) $null
    $countryByContinent[$cont].Add($countryNode) | Out-Null
}

$continentNodes = @()
$total = 0
foreach ($cont in $continentOrder) {
    $list = $countryByContinent[$cont]
    $total += $list.Count
    # 国家节点的备注里带首都，让子节点「首都」承担结构层级
    $fixed = @()
    foreach ($c in $list) {
        $capital = $c.kids[0].t
        $fixed += T $c.t ("首都 " + $capital + " ｜ " + $cont) $c.kids $null
    }
    $continentNodes += T ($cont + "（" + $list.Count + " 国）") ("$cont 主要主权国家与首都，共 " + $list.Count + " 条") @($fixed) $continentColor[$cont]
}

$root2 = T "世界各国与首都" ("按大洲分组的 " + $total + " 个主权国家；国家节点下挂首都，备注写明所属大洲。") @(
    T "按大洲浏览" "六大洲分组，节点数即该洲收录国家数。" @($continentNodes) $cPlain
    T "使用说明" "" @(
        T "检索" "直接搜国家名或首都名，例如「努库阿洛法」可一步定位到汤加。" @()
        T "口径" "以通行中文译名为准；少数国家存在法定首都与实际办公地不一致的情况（如荷兰阿姆斯特丹为法定首都）。" @()
        T "更新" "国名与首都会随建交、改名变化，做正式材料时请以最新官方口径复核。" @()
    ) $cPlain
) -Labels @('参考数据')

Write-Omd (Join-Path $OutDir '02-世界各国与首都.omd') $root2

# ---------------------------------------------------------------- 03 计算机网络知识体系

$portTable = @{ rows = @(
        @('端口', '协议', '用途')
        @('20 / 21', 'FTP', '文件传输（数据 / 控制）')
        @('22', 'SSH', '远程登录、SFTP')
        @('23', 'Telnet', '明文远程登录（不建议使用）')
        @('25', 'SMTP', '邮件发送')
        @('53', 'DNS', '域名解析（UDP 为主，TCP 用于大响应）')
        @('67 / 68', 'DHCP', '地址分配（服务端 / 客户端）')
        @('80', 'HTTP', '明文 Web')
        @('110', 'POP3', '邮件收取')
        @('143', 'IMAP', '邮件收取（多端同步）')
        @('443', 'HTTPS', 'TLS 加密 Web')
        @('3306', 'MySQL', '关系型数据库')
        @('5432', 'PostgreSQL', '关系型数据库')
        @('6379', 'Redis', '内存键值库')
        @('8080', 'HTTP 备用', '常见反向代理 / 开发端口')
        @('9200', 'Elasticsearch', '搜索引擎 HTTP 接口')
        @('27017', 'MongoDB', '文档数据库')
    )
}

$troubleshoot = @(
    @{ text = '确认物理链路与网卡状态（插线、指示灯、ipconfig / ifconfig）'; done = $true }
    @{ text = '看本机地址、掩码、网关是否正确（ipconfig /all）'; done = $true }
    @{ text = 'ping 网关，确认二层可达'; done = $false }
    @{ text = 'ping 8.8.8.8 等公网 IP，确认三层出网'; done = $false }
    @{ text = 'nslookup / dig 域名，确认 DNS 解析'; done = $false }
    @{ text = 'telnet 或 Test-NetConnection 目标端口，确认四层连通'; done = $false }
    @{ text = 'curl -v 看 HTTP 状态码与证书'; done = $false }
    @{ text = 'tracert / mtr 定位是哪一跳开始丢包'; done = $false }
    @{ text = 'tcpdump / Wireshark 抓包复核重传、RST'; done = $false }
)

$root3 = T "计算机网络知识体系" "从分层模型到协议细节、端口速查和排错流程；含一张端口表和一个九步排错清单。" @(
    T "分层模型" "分层的意义：每层只解决一类问题，层间通过接口解耦。" @(
        T "OSI 七层" "理论模型，教学与排错时按层定位问题。" @(
            T "7 应用层" "为应用提供网络服务：HTTP、FTP、SMTP、DNS。" @()
            T "6 表示层" "编解码、压缩、加密：TLS 部分功能、字符集转换。" @()
            T "5 会话层" "建立、管理、终止会话：RPC、会话保持。" @()
            T "4 传输层" "端到端可靠传输与复用：TCP、UDP。" @()
            T "3 网络层" "寻址与路由：IP、ICMP、ARP（ARP 常被归到二层半）。" @()
            T "2 数据链路层" "成帧、差错检测、MAC 寻址：以太网、PPP、VLAN。" @()
            T "1 物理层" "比特流传输：双绞线、光纤、无线电磁波。" @()
        ) $cPlain
        T "TCP/IP 四层" "工程上实际使用的模型。" @(
            T "应用层" "HTTP、DNS、SSH、SMTP、MQTT 等，对应 OSI 上三层。" @()
            T "传输层" "TCP、UDP、QUIC。" @()
            T "网际层" "IP、ICMP、ARP、路由协议。" @()
            T "网络接口层" "以太网、Wi-Fi、PPP，对应 OSI 下两层。" @()
        ) $cPlain
        T "封装与解封装" "数据自上而下加头、自下而上剥头：应用数据 → TCP 段 → IP 包 → 以太网帧。" @()
    ) $cPlain
    T "传输层" "" @(
        T "TCP" "面向连接、可靠、字节流。" @(
            T "三次握手" "SYN → SYN+ACK → ACK；目的是同步双方序号并确认双向可达。" @()
            T "四次挥手" "FIN → ACK → FIN → ACK；主动关闭方最后进入 TIME_WAIT。" @()
            T "TIME_WAIT" "等待 2MSL，保证最后一个 ACK 能重传、旧连接报文不在新连接中出现。" @()
            T "滑动窗口" "接收方通告窗口大小，实现流量控制。" @()
            T "拥塞控制" "慢启动、拥塞避免、快重传、快恢复；拥塞窗口随 ACK 增长。" @()
            T "重传机制" "超时重传 + 快速重传（三个重复 ACK）。" @()
            T "粘包与拆包" "TCP 是字节流没有消息边界，需要在应用层定长度前缀或分隔符。" @()
            T "常见调优" "关闭 Nagle（TCP_NODELAY）降延迟；调整 SO_REUSEADDR、keepalive。" @()
        ) $cPlain
        T "UDP" "无连接、不可靠、首部仅 8 字节。" @(
            T "适用场景" "实时音视频、游戏、DNS 查询、日志上报。" @()
            T "广播与组播" "UDP 支持一对多，TCP 不支持。" @()
        ) $cPlain
        T "QUIC" "基于 UDP 的可靠传输，内置 TLS1.3 与多路复用，是 HTTP/3 的底座。" @()
    ) $cPlain
    T "网络层" "" @(
        T "IPv4 地址" "32 位，点分十进制；A/B/C 类已由 CIDR 取代。" @(
            T "私有地址" "10.0.0.0/8、172.16.0.0/12、192.168.0.0/16，不可在公网路由。" @()
            T "子网掩码与 CIDR" "/24 表示前 24 位为网络号，可用主机 254 个。" @()
            T "NAT" "私网地址与公网地址转换，缓解 IPv4 枯竭。" @()
        ) $cPlain
        T "IPv6" "128 位，冒号十六进制；无 NAT、地址自动配置（SLAAC）。" @()
        T "ARP" "由 IP 求 MAC，只在同一广播域内生效；ARP 欺骗是内网常见攻击。" @()
        T "ICMP" "差错与控制报文：ping 用 Echo，tracert 靠 TTL 超时。" @()
        T "路由协议" "" @(
            T "静态路由" "手工配置，适合小型或边界明确的网络。" @()
            T "OSPF" "链路状态、区域内收敛快，企业内网主力。" @()
            T "BGP" "路径向量、自治系统之间，互联网骨干的粘合剂。" @()
        ) $cPlain
    ) $cPlain
    T "应用层协议" "" @(
        T "HTTP" "无状态请求-响应协议。" @(
            T "HTTP/1.1" "长连接 + 管道化，队头阻塞仍然存在。" @()
            T "HTTP/2" "二进制分帧、多路复用、头部压缩 HPACK；仍受 TCP 层队头阻塞影响。" @()
            T "HTTP/3" "跑在 QUIC/UDP 上，彻底绕开 TCP 队头阻塞。" @()
            T "常见状态码" "200 成功、301/302 跳转、304 协商缓存、400 参数错、401 未认证、403 无权限、404 不存在、500 服务端错误、502 网关错误、504 网关超时。" @()
        ) $cPlain
        T "HTTPS 与 TLS" "TLS1.3 握手下往返 1-RTT（会话恢复 0-RTT）。" @(
            T "证书链" "站点证书 → 中间 CA → 根 CA，根证书内置在系统信任库。" @()
            T "握手要点" "ClientHello（含 SNI）→ ServerHello + 证书 → 密钥交换 → Finished。" @()
        ) $cPlain
        T "DNS" "把域名解析成 IP。" @(
            T "解析流程" "浏览器缓存 → 系统 hosts → 本地 DNS → 根 → 顶级域 → 权威服务器。" @()
            T "记录类型" "A / AAAA / CNAME / MX / TXT / NS / SRV。" @()
            T "TTL" "缓存有效期，迁移时先调小 TTL 再切流量。" @()
        ) $cPlain
        T "DHCP" "DORA 四步：Discover、Offer、Request、Ack。" @()
        T "邮件" "SMTP 发信；POP3 下载式收信；IMAP 多端同步。" @()
        T "远程与文件" "SSH（22）、SFTP、FTP（21/20）、SMB（445）。" @()
        T "WebSocket" "一次 HTTP 升级后转为全双工，适合推送与协同编辑。" @()
        T "MQTT" "发布订阅、轻量，物联网常用（1883 / 8883）。" @()
    ) $cPlain
    T "端口速查表" "常用服务端口，排查连通性时先对表。" @() $null $portTable
    T "排错九步" "从物理层往上逐层排除，避免一上来就抓包。" @() $null $null $troubleshoot
    T "网络设备与拓扑" "" @(
        T "二层交换机" "按 MAC 转发，维护 MAC 地址表；VLAN 用来隔离广播域。" @()
        T "三层交换机" "带路由能力，做 VLAN 间互通，性能高于路由器。" @()
        T "路由器" "按路由表转发，连接不同网段与出口。" @()
        T "防火墙" "状态检测与策略控制；云上对应安全组。" @()
        T "负载均衡" "四层（LVS/NLB）按连接分发，七层（Nginx/ALB）按 URL 分发。" @()
        T "正向与反向代理" "正向代客户端出网，反向代服务端接流量。" @()
        T "CDN" "就近缓存静态资源，回源策略决定命中率。" @()
        T "VPN 网关" "IPSec / SSL VPN，把远端拉进同一网段。" @()
    ) $cPlain
    T "以太网与二层" "" @(
        T "MAC 地址" "48 位，前 24 位是厂商 OUI；交换机按它建表转发。" @()
        T "VLAN" "802.1Q 打 4 字节标签，Trunk 口透传多个 VLAN。" @()
        T "STP 生成树" "防二层环路，RSTP 秒级收敛，大规模用 MSTP。" @()
        T "链路聚合" "LACP 把多条链路捆成一条，提升带宽与冗余。" @()
        T "PPPoE" "拨号上网，宽带接入常见。" @()
    ) $cPlain
    T "无线与移动接入" "" @(
        T "Wi-Fi 频段" "2.4GHz 穿墙好但拥挤，5GHz 速率高，6GHz 干扰最少。" @()
        T "Wi-Fi 6/7" "OFDMA、MU-MIMO、1024QAM；Wi-Fi 7 增加 320MHz 与多链路。" @()
        T "信道规划" "2.4GHz 只有 1/6/11 三个互不重叠信道。" @()
        T "漫游" "802.11r/k/v 决定切换快慢，弱信号不踢是掉线主因。" @()
        T "蜂窝网络" "4G LTE 与 5G NR；5G 分 Sub-6 与毫米波。" @()
    ) $cPlain
    T "云上网络" "" @(
        T "VPC 与子网" "自定网段，按可用区划子网。" @()
        T "安全组与 ACL" "有状态白名单，默认拒绝入站。" @()
        T "EIP 与 NAT 网关" "公网出入口；NAT 网关让私网主机共享出网。" @()
        T "负载均衡 SLB" "四层/七层，健康检查自动摘除故障后端。" @()
        T "专线与 VPN" "专线稳定低延迟，VPN 便宜但受公网抖动影响。" @()
        T "CDN 回源" "源站带宽决定回源成本，缓存键设计决定命中率。" @()
    ) $cPlain
    T "报文结构" "" @(
        T "以太网帧" "目的 MAC 6 + 源 MAC 6 + 类型 2 + 数据 46~1500 + FCS 4。" @()
        T "IPv4 头" "20 字节起，含版本、首部长度、TTL、协议号、源/目的地址。" @()
        T "TCP 头" "20 字节起，含端口、序号、确认号、标志位、窗口、校验和。" @()
        T "TLS 记录层" "把握手与应用数据切成记录，逐条加密并做完整性校验。" @()
    ) $cPlain
    T "性能指标" "" @(
        T "带宽与吞吐" "带宽是上限，吞吐是实测；受窗口、RTT、丢包共同限制。" @()
        T "带宽时延积" "BDP = 带宽 × RTT，决定打满链路需要多大窗口。" @()
        T "丢包与抖动" "实时业务看抖动，传输业务看丢包重传。" @()
        T "排查顺序" "先确认不是 DNS，再看 TCP 建连，最后看应用处理耗时。" @()
    ) $cPlain
    T "常用命令" "" @(
        T "ping" "-n 次数 / -t 持续；看丢包率与 RTT 抖动。" @()
        T "tracert / mtr" "逐跳看时延突增点，判断是本地、运营商还是对端。" @()
        T "nslookup / dig" "换 @8.8.8.8 对比解析结果，判断是否本地 DNS 污染。" @()
        T "netstat / ss" "ss -lntp 看监听端口与进程，ss -s 看连接统计。" @()
        T "curl" "-v 看握手与响应头，-w 打印耗时分解，--resolve 绕过 DNS。" @()
        T "tcpdump" "tcpdump -i any port 443 -w a.pcap，抓完用 Wireshark 分析。" @()
    ) $cPlain
    T "演进方向" "" @(
        T "IPv6 过渡" "双栈为主，NAT64 / DNS64 兜底。" @()
        T "SDN 与 Overlay" "控制面与转发面分离，VXLAN 打通跨机房二层。" @()
        T "eBPF / XDP" "内核态可编程，做高性能观测与转发。" @()
        T "DPDK / RDMA" "绕过内核协议栈，追求百万级 PPS 与微秒级时延。" @()
    ) $cPlain
    T "TCP 连接状态" "十一种状态构成 TCP 的完整生命周期，排查时看状态比看日志更快。" @(
        T "CLOSED" "初始/关闭态，没有连接。" @()
        T "LISTEN" "服务端等待 SYN。" @()
        T "SYN_SENT" "客户端已发 SYN，等 SYN+ACK。" @()
        T "SYN_RCVD" "服务端收到 SYN 并回 SYN+ACK。" @()
        T "ESTABLISHED" "连接已建立，可收发数据。" @()
        T "FIN_WAIT_1" "主动关闭方发出 FIN。" @()
        T "FIN_WAIT_2" "收到对方 ACK，等对方 FIN。" @()
        T "CLOSE_WAIT" "被动关闭方收到 FIN，等本端关闭——堆积说明代码没 close。" @()
        T "LAST_ACK" "被动关闭方发出 FIN，等最后 ACK。" @()
        T "TIME_WAIT" "主动关闭方等 2MSL；量大说明短连接多，可改用连接池。" @()
        T "CLOSING" "双方同时发 FIN 的少见分支。" @()
    ) $cPlain
    T "典型故障案例" "按现象对号入座，先假设再验证。" @(
        T "能 ping 通但网页打不开" "多半是四层以上：端口没监听、安全组未放行、或代理配置错。" @()
        T "偶发超时、重传多" "看丢包与 MTU 黑洞，抓包看是否长期停在 SYN_SENT。" @()
        T "TIME_WAIT 堆积" "短连接高并发导致，改长连接或调 tcp_tw_reuse。" @()
        T "CLOSE_WAIT 堆积" "应用未调用 close，属代码缺陷。" @()
        T "连接被重置（RST）" "中间设备拦截、后端进程崩溃或半开连接超时。" @()
        T "证书报错" "过期、域名不匹配、证书链不全三类，用 openssl s_client 复核。" @()
        T "解析到错误 IP" "本地 DNS 缓存或 hosts 有残留，换 DNS 对比。" @()
        T "大文件传输慢" "受 BDP 限制，开大窗口或启用 BBR。" @()
    ) $cPlain
    T "TCP 与 UDP 对比" "选型只看两件事：要不要可靠、能不能容忍延迟。" @() $null @{ rows = @(
            @('维度', 'TCP', 'UDP')
            @('连接', '面向连接', '无连接')
            @('可靠性', '确认 + 重传 + 排序', '不保证')
            @('首部', '20 字节起', '8 字节')
            @('传输方式', '字节流', '数据报')
            @('拥塞控制', '有', '无（QUIC 在应用层自建）')
            @('典型场景', '网页、文件、数据库', '音视频、游戏、DNS')
        ) }
    T "安全" "" @(
        T "常见攻击" "" @(
            T "DDoS" "流量或连接耗尽，防护靠清洗与限速。" @()
            T "ARP 欺骗" "伪造网关 MAC 做中间人，防护靠静态绑定与 DAI。" @()
            T "DNS 劫持" "篡改解析结果，防护靠 DNSSEC 与可信 DNS。" @()
            T "中间人" "证书校验是最后一道防线。" @()
            T "注入与越权" "属应用层问题：参数化查询、最小权限。" @()
        ) $cPlain
        T "防护手段" "" @(
            T "防火墙与安全组" "按最小开放原则收敛端口。" @()
            T "WAF" "拦 SQL 注入、XSS 等 Web 攻击。" @()
            T "零信任" "不默认信任内网，全部流量鉴权。" @()
        ) $cPlain
    ) $cPlain
) -Labels @('知识体系')

Write-Omd (Join-Path $OutDir '03-计算机网络知识体系.omd') $root3

Write-Output ("完成，输出目录 " + $OutDir)
