# AudioLib Explorer Agent CLI API v1

外部 Agent 通过 `AudioLibCli agent` 调用软件。适合从自然语言需求找到真实音效、取得本机路径、把原件或片段交付给项目，并按需联动桌面。常用入口有 [Agent Skill](../.agents/skills/audiolib-explorer/SKILL.md)、[调用代码](../app/audiolib-cli/src/agent/mod.rs) 和 [输入与输出定义](../app/audiolib-cli/src/agent/api.rs)。

**默认检索路径**　Agent 根据需求自主构词，直接用 `agent search`。无需先查离线词表，无需运行 `suggest` 或 `ai-search`。用户明确选择内置推荐时才使用相应工具。配置模型可能外发描述并产生费用。

### 可选的自然语言转检索词提示词

`AudioLibCli agent describe search` 会在 `data.keyword_prompt` 返回随 Skill 分发的[参考提示词](../.agents/skills/audiolib-explorer/references/keyword-prompt.md)。可以直接使用、改写或跳过，选择语言、检索角度和分组数量由 Agent 判断。只需要关键词时无需打开音库。查库时传 `query` 或 `queries`，不把提示词作为输入字段。读取提示词不运行推荐模型，也不修改桌面端的自定义提示词。

## 从 Release 安装 Skill

从 [GitHub Releases](https://github.com/Freedragonlancer/AudioLib-Explorer/releases) 下载与客户端版本匹配的 `AudioLibExplorer-<tag>-cli-skill.zip` 和 `.sha256`。核对 ZIP 的 SHA256 后解压，将整个 `audiolib-explorer` 目录放入支持 Agent Skills 的工具的技能目录。Codex 用户级目录为 `$HOME/.agents/skills/`，安装后应能看到 `$HOME/.agents/skills/audiolib-explorer/SKILL.md`。保留已有的个人配置。

压缩包包含技能、参数参考、Agent 配置和可选的音频处理脚本。另行安装客户端，按下节配置 CLI 位置。希望自动绑定路径时，可直接从已安装的 CLI 导出 Skill。两种安装方式任选其一。新会话中试用「audio lib 找出玻璃破碎的 WAV，列出前五条」。

## 接入与快速验证

使用含此功能的 Windows 或 macOS 客户端。把可信的 CLI 加入 PATH，或将可执行文件绝对路径写入 Agent 的 `AUDIOLIB_CLI` 环境变量。Windows 便携目录中为 `AudioLibCli.exe`，macOS 默认可用 `"/Applications/AudioLib Explorer.app/Contents/MacOS/AudioLibCli"`。CLI 和桌面应使用相同的版本、发行通道与数据目录。保留已有 `AUDIOLIB_DATA_DIR`。

```text
AudioLibCli agent capabilities
AudioLibCli agent libraries
AudioLibCli agent describe search
AudioLibCli agent search --query "ice crack" --query "ice break" --limit 8
AudioLibCli agent index "door" --path "Foley"
AudioLibCli agent skill export --to .agents/skills
```

最后一条在目标父目录创建独立的 `audiolib-explorer/`。已有同名目录会保留并返回失败。将它放在支持 `SKILL.md` 的 Agent 能发现的技能目录中。Skill 已内嵌于 CLI，导出不依赖源码、Python 或原有关键词 Skill，也不会安装程序或复制个人配置。

### 让 Codex 在其他项目里找到 AudioLib

[Codex 的 Skill 发现规则](https://learn.chatgpt.com/docs/build-skills)支持项目目录和用户目录。仓库自带的 `.agents/skills/audiolib-explorer` 适合在本项目中使用。跨项目使用时，建议从可信的固定安装位置导出到用户目录，一次完成 Skill 安装和程序定位。

当前导出包括 Audio Process 子技能、包络与函数塑形、效果链、预混和声音设计参考。可选的合轨和手势转移脚本仅供另行使用。CLI 自身的 DSP 调用无需 Python。默认导出不包含任何本机 CLI 绑定，已有同名目录会保留。

Windows 在包含新版 `AudioLibCli.exe` 的目录中运行以下 PowerShell 命令。

```powershell
.\AudioLibCli.exe agent skill export --to "$HOME/.agents/skills" --bind-cli
```

macOS 使用实际安装的应用路径。

```sh
"/Applications/AudioLib Explorer.app/Contents/MacOS/AudioLibCli" agent skill export --to "$HOME/.agents/skills" --bind-cli
```

- **何时调用**　使用触发词 `audio lib`，例如「audio lib 为这个项目找 5 个冰裂 WAV，先列出候选」。Codex 可根据 Skill 描述自动匹配，也可以用 `$audiolib-explorer` 显式调用。若新安装的 Skill 未出现，可重启 Codex。
- **程序位置**　`--bind-cli` 在用户级 Skill 内额外写入 `local-cli.json`，只保存导出进程自身的绝对路径 `cli_path`。无需设置 PATH 或启动常驻服务。Skill 优先使用用户指定的 `AUDIOLIB_CLI`，其次读取用户级绑定，两者都没有才尝试 PATH 和可信的安装目录。移动软件后可用 `AUDIOLIB_CLI` 覆盖旧路径。同名 Skill 目录不会被覆盖。分发或提交仓库时不要带 `--bind-cli` 或分享本机路径文件。
- **音库位置**　先运行 `agent capabilities` 核对版本，再用 `agent libraries` 枚举当前配置的音库，无需提供数据库文件位置。程序路径不会改变数据目录。使用单独的 beta 资料库时，应让 Codex 与 beta 启动器使用相同的 `AUDIOLIB_DATA_DIR`，以免误用另一套配置。

### 核对 Skill 与当前 CLI

`agent capabilities` 的 `data.skill` 包含内嵌技能版本、API 版本、受管文件数量、内容 SHA256 和 DSP 目录修订号。`agent skill status --to "$HOME/.agents/skills"` 或 `skill check` 只读比较指定父目录下的 `audiolib-explorer`，忽略 CRLF 差异，不读取个人绑定或额外文件，不跟随包内链接。命令成功表示检查完成。用 `data.matches` 判断内容一致性，用 `missing` 和 `different` 查看差异。内容不同可能是个人定制。可导出到新目录对照，保留个人绑定和修改。

### 从当前库复制第一条匹配素材

下面的 PowerShell 7 示例从当前库复制第一条匹配素材。命中为空时停止。搜索与导出之间沿用同一来源，使用返回的完整 `asset_ref`。

```powershell
$binding = Join-Path $HOME '.agents/skills/audiolib-explorer/local-cli.json'
$cli = if ($env:AUDIOLIB_CLI) {
    $env:AUDIOLIB_CLI
} elseif (Test-Path -LiteralPath $binding) {
    (Get-Content -LiteralPath $binding -Raw | ConvertFrom-Json).cli_path
} else {
    'AudioLibCli'
}
$page = & $cli agent search --query "ice crack" --limit 5 | ConvertFrom-Json
if (!$page.success) { throw $page.error }
if (!$page.data.returned_count) { throw '没有匹配的 WAV 素材' }
$asset = $page.data.results[0].asset_ref
$payload = @{ destination = 'Audio/Ice'; items = @(@{ asset_ref = $asset; mode = 'copy' }) }
$receipt = $payload | ConvertTo-Json -Depth 6 -Compress | & $cli agent export --input - | ConvertFrom-Json
$receipt.data.items
if (!$receipt.success) { throw $receipt.error }
```

## 协议与音库

- 以进程参数数组调用。每个命令可用 `--input -` 从标准输入读一个 UTF-8 JSON 对象，最多 1 MiB。JSON 字段使用下划线，命令行标志用连字符。字符串数组可重复标志，复杂结构优先传 JSON。不要把返回的标签、文件名或模型输出拼接成 shell 命令。
- `agent capabilities` 返回 `api_version`、`data.operations`、调用限制、平台、桌面状态、配置可读性与来源信息。`configured_profile` 表示发现已选配置，连通性和凭据要在执行时确认。`agent describe <operation>` 返回输入 schema、示例和输出结构。操作间的条件约束还会在执行时检查。
- stdout 为单个 JSON 对象。顶层有 `api_version=1`、`request_id`、`success`、`data`、`warnings`、`error_code`、`error`、`timestamp`、`metadata` 和 `execution_time_ms`。诊断和进度走 stderr。退出码 0 成功，2 输入错误，3 部分成功，1 其他失败。零命中是成功返回。
- 远程原件或 Waveform 读取超过约 5 秒时，CLI 可通过 `GET /roots` 读取对应库根的缓存状态。若服务器报告 `waking` 或 `checking`，stderr 每约 5 秒提示一次，例如 `audio_wait status=waking elapsed_secs=10`。请等待当前命令返回，避免重复提交。NAS 机械盘唤醒可能需要 15–30 秒，外层任务超时还应覆盖后续下载和处理。查询状态失败不影响原请求，搜索本地快照不触发磁盘唤醒。
- 默认读取已保存的当前库。可把 `libraries` 中的 `source` 原样传入 `--source local:<id>` 或 `--source server:<id>`。也可用 `AudioLibCli --database <已有数据库> agent search ...`。一次操作使用一个来源，保持已保存的活动库不变。普通搜索不会创建新库，也不会从调用项目读取旧版 YAML。引用包含来源、记录 ID 和文件版本信息的摘要，不能只用整数 ID 代替。
- 服务器检索使用匹配的本地只读快照。缺失时返回 `SNAPSHOT_REQUIRED`。用户要求联网更新时执行 `agent sync --source server:<id>`，`--force` 要求强制同步。读取原件和服务器写入还会核对实际服务器及库标识。不要把服务器 Metadata 的路径当成本地路径。
- `agent stats`、`folders [--parent <id>]`、`albums`、`history --kind plays|scans` 浏览概况、目录、专辑及历史。分页默认 `limit=20`，上限 500，`offset` 从 0 开始。

## 先按目录和音效库缩小范围

在同一数据来源中，`agent index` 按左侧「音效库」的专辑实体和目录汇总关键词命中。它读取现有库或已验证的服务器快照，不扫描磁盘。可先用 `agent describe index` 查看参数。

```powershell
AudioLibCli agent index --depth 1 --limit 15
AudioLibCli agent index --album-kind metadata --depth 2
AudioLibCli agent index "door" --path "Foley/Wood" --album-name "Studio" --limit 10
AudioLibCli agent index "door" --folder 42 --depth 1 --album-id 7
AudioLibCli agent search "door" --folder 42 --album-id 7 --direct-only
```

- `--album-kind metadata` 对应侧栏「音效库」中的专辑。`--album-kind folder` 只看无内嵌专辑的目录推导分组。默认同时列出两种，以 `album_kind` 和 `album_id` 区分同名分组。无目录归属的记录仍可用普通搜索查找。
- 示例中的 42 和 7 分别代表结果的 `folder_id` 和 `album_id`。同名目录或专辑按各自 ID 区分。跨调用保持同一个 `--source` 和快照，切库后重新获取 ID。
- `--depth` 支持 1 到 64，从指定目录的下一层或虚拟库根开始计数。到达指定层时合并其下所有文件。更浅层的直属文件单列，避免重复计数。省略时返回每个直属目录。可连续指定 `--folder` 和 `--depth 1` 下钻。
- `--path` 匹配展示目录的完整路径片段，兼容两种路径分隔符。查深层名称时省略 depth。`--album-name` 匹配专辑名片段。两项都忽略大小写，百分号与下划线按字面匹配。关键词、目录、专辑、格式和标签取交集。默认仅统计存在的 WAV/BWF，`--type all` 可查其余格式。
- `total_matches` 和 `total_groups` 为分页前的精确数量。结果按命中数降序、目录 ID、专辑 ID 排列。可用 `next_offset` 续页。每项的 `matching_count` 对应 `search` 参数。将该对象作为 UTF-8 JSON 传给 `agent search --input -`。若只浏览目录未输入关键词，先补上 `query` 数组。
- `folder_rating` 和 `album_rating` 分别表示当前目录和专辑的质量评分。Agent 选库时默认将 `0.0` 与 `null` 都视为未评分，不加权、不降级。正分可供安排试听顺序时参考。CLI 保留原始值，评分不继承，不改变默认相关性排序。`search` 和 `ai-search` 的单条结果也包含两个 ID 和评分。`folders` 和 `albums` 分别附带对应的评分。

## 评分

每个目录、每个音效库各有一个评分，桌面端和 CLI 共享，后一次成功保存的值生效。在桌面端右键目录或音效库，选择「设置评分…」即可更新或清除。文件详情显示直属目录和所属音效库的评分。打开目录页「全部声音」右侧的「目录树选项」可以切换「显示评分」。该设置跟随本机窗口布局，隐藏后仍可从详情和悬停提示查看。

Agent 可用 `rate` 查询、更新或清除评分。使用 `index` 返回的目录 ID 或音效库 ID，每次只指定一种目标。以下示例中的数字是示意值。

```powershell
AudioLibCli agent rate --folder 42 --score 8.6
AudioLibCli agent rate --album-id 7 --score 9.0
AudioLibCli agent rate --folder 42
AudioLibCli agent rate --album-id 7 --clear
```

返回字段为 `rating`。省略分数和清除标志时只查询。检索不会自动修改评分。提供 `--source-key` 和 `--identity` 可以校验来源和目标，值分别取自索引的 `source_key` 及目标的完整 `path` 或 `album_name`。批处理建议用 UTF-8 JSON 标准输入传递这些值。切换来源后重新获取 ID。评分随库保存，桌面打开时使用当前桌面的写入队列，服务器模式经过权限与版本检查。

## 三种文字查找方式

1. Agent 自主构词，直接向 `search` 提交相互独立的短关键词组。可以同时查成品与分层素材，无需离线词表或额外模型。
2. 直接向 `ai-search` 提交描述。默认 `offline` 用软件内置的词表、UCS 和场景配方生成候选，再按当前筛选条件通过 FTS5 验证。离线词表的覆盖有限，可改用多组同义词查询。
3. 显式设置 `--engine configured` 使用已保存的模型、提示词、凭据、请求路由及用量记录。可能发送输入描述并产生费用。用户明确要求时调用，不自动付费重试。只需要关键词计划时改用 `suggest`，它不会验证音库命中。直接复用 `data.search.stdin` 可向 `search --input -` 传递可执行字段，另外保留原来源与筛选。离线推荐按英文词边界及中文短语匹配，忽略常见排除子句。关键词无法保证录音中不含某种声音，仍需试听。`--layers` 启用分层建议。两种内置方式都基于关键词与 Metadata 检索，未分析实际音频听感。

例如将以下对象传给 `agent search --input -`。

```json
{
  "queries": [
    {"text":"ice magic"},
    {"text":"ice crack","kind":"layer","layer":"冰裂"},
    {"text":"crystal shimmer","kind":"layer","layer":"尾音"}
  ],
  "filters":{"type":"wav","duration_max":8,"exclude_tags":["reject"]},
  "scope":"all","limit":12
}
```

每组普通词按 AND 匹配，每条最多 500 字符，一次最多 12 组。独立提交同义词。`agent search` 和 `agent ai-search` 默认用 `all`，允许关键词分别命中文件名、Metadata 和目录路径。省略 `scope` 且目录索引未就绪时，仍可查主字段。显式指定 `all` 或 `path` 需要目录索引就绪。`main` 限定文件名及 Metadata，`filename` 只查文件名，`path` 只查目录。

文件格式默认只取在库且后缀为 .wav 或 .bwf 的记录，大小写不敏感，筛选在计数和分页前完成。用 `--type all` 放宽格式。可限定目录、专辑、时长、采样率、位深、声道、收藏、颜色、标签及可见性，字段见 `describe search`。

`groups` 保留各组查询、引用列表、计数及游标。`total_count_exact=false` 表示下界。`results` 按组轮流取样并去重，`matched_queries` 为匹配组的零基下标。`truncated_merge=true` 时还有组内候选可用。分页按组计算，续查时保留原筛选，单独提交该组并使用 `next_cursor` 或增加 `offset`。把返回的 next_cursor 交给单组 search 的 `--cursor`，保持原查询和页大小。CLI 复核上页末条记录，遇到 `STALE_CURSOR` 时从头查询。多次调用之间的本地库仍可能更新。没有完整计数时不要推测跨组总量。

## 按参考音查找

### 相似音频 Agent 工具

优先检查 `agent capabilities` 返回的 `operations`。API v1 保持原有信封。执行 `agent audio_tools` 获取 `tools[]`，各项提供 `name`、`description`、`inputSchema`、`annotations.readOnlyHint`。宿主按名称白名单分派给 `agent <name> --input -`，输入是单个 UTF-8 对象。也可使用下列参数。此入口提供工具描述与处理器，未自动向外部服务注册。固定可信 CLI、数据目录和允许的媒体路径，勿把模型产出的字符串拼接为命令。声音、频谱和短试听均需按敏感素材处理。P3.3 仅有 [AudioReviewer 接口](../crates/audiolib-core/src/similarity.rs)，默认无提供方，不会外发录音或计费。

| 操作名 | 输入与行为 |
|---|---|
| `audio_find_similar` | `asset_ref`、`refs` 或 `paths`。默认返回 3 个不同文件。可用 `channel=auto`、`dsp384`、`style128`、`both`。自动模式优先使用可用的两路，检查 `warnings` 中的 `DSP_ONLY` 或 `STYLE_NO_HITS`。两路强制模式需要 Style。支持 `keyword`、库范围、帧选区和原有 DSP 参数。Style 单路不能带 DSP 调节选项。 |
| `audio_refine` | 保留原查询和范围，附加 `positive_refs` 或 `negative_refs` 完整引用，也可用 `positive`、`negative` 对象数组选择精确片段。正负反馈各最多 8 条，正例和原参考合计不超过 16。 |
| `audio_analyze` | `asset_ref`、`refs`、`items` 或 `paths`，共 1–12 项。按库内 items、refs 和本地路径的顺序处理，单个 asset_ref 放在最前面。每个输入给出最长有效事件的 `summary` 和原始帧范围。 |
| `audio_compare` | 至少两个输入，相对于首条返回 `versus_first`。时长、调性及噪声为差值，音高按谱峰比值换算半音，四类轮廓使用平均绝对字节差除以 255。 |
| `audio_preview_batch` | 库内引用、`items` 或授权的本地 `paths`，1–12 条。每项 `wav_base64` 解码为 16 kHz 单声道 PCM16 WAV。默认 2000 ms，`preview_ms` 允许 100–5000。以源帧参数限定试听，不足时按原区间结束。 |
| `audio_index_status` | 同时返回 DSP 和 Style 覆盖。没有建库时为零，不启动任务。 |
| `audio_index_inventory` | 查询有效覆盖、各索引磁盘和向量内存字节数，返回目录与专辑的 ID、名称、路径和已索引文件数。两张列表分别使用同一 `offset` 和 `limit`（默认 100，最大 500）。 |
| `audio_style_status` | 查询客户端模型。返回所选 `device` 和是否有可复用的 `gpu_runtime`。传 `verify=true` 用固定输入执行推理并返回实际 `backend` 与 `fallback`。不下载。 |
| `audio_style_install` | 需要用户授权并显式传 `confirm=true`，优先使用明确指定的来源或本地模型，否则先尝试固定版本的 GitHub Release，再尝试绑定的服务器。可选本机模型绝对路径 `model_file`。不传 `device` 保持原有安装行为。可选 `device=auto/cuda/cpu`，同时应用设备选择。自动或 CUDA 模式在 Windows x64 可能额外下载 1.68 GB，请事先说明。已安装的组件可复用，`restart_required` 表示需要客户端重启。详见[模型安装](Rust_Timbre_Search.md#安装与验证模型)。 |
| `audio_index_control` | 写操作，需要用户主动选择。增加仅对服务器生效的 `release-memory`，卸载向量缓存并保留磁盘索引。支持 `build`、`joint-build`、`style-build`、`pause`、`resume`、`cancel`。本地 CLI 在当前进程执行，跨进程控制仅适用于服务端 DSP。联合模式本地先 DSP 后 Style，远程由本机跟随服务端任务，客户端退出后不再领取，已提交数据可复用。Style 建库结果含本机 `processed`、`clips_per_second`、`backend`、`fallback` 和可选整卡显存 `gpu.used_mib`、`gpu.total_mib`。 |

**可编辑参考集**　`audio_find_similar`、`audio_refine` 与 `timbre search` 都可用 `references` 一次指定 1–16 项，替代旧式引用和全局帧范围。每项只指定一个 `asset_ref` 或授权本机 `path`。各自可带成对的半开帧范围，`role` 可取 `reference`（默认）、`positive` 或 `negative`。正负各最多 8 条。至少一条普通或正参考，精排还需要至少一个正例或负例。增强查询返回的 `results[].reference` 可直接复制到数组中指定角色。保持来源和范围不变，修改角色或删去一项后重新查询即可。旧式输入也可追加 `positive_paths` 或 `negative_paths`。外部文件只在本机读取，启用外部反馈需支持这一扩展的服务器。

两种 Agent 查询即使使用旧开关 `style=false` 或 `style=true`，也分别按 `channel=dsp384` 或 `channel=style128` 返回带 `reference` 和 `evidence` 的结果。两个选择器互斥。只传 `weights` 不会自动选择自定模式，必须同时传 `mode=custom`。旧式全局帧范围只作用于 `asset_ref`、`refs`、`paths`，仅传反馈时在具体条目上指定区间。缺少对应种子或范围不完整返回 `INVALID_INPUT`。`audio_index_control` 成功时也返回 `data.source_key`，远程启动后仍需核对同一任务的最终状态和有效覆盖。

```json
{
  "channel": "auto",
  "references": [
    {"path": "D:/Ref/A0.wav"},
    {"asset_ref": "<A1>", "role": "positive", "start_frame": 8000, "end_frame": 42000},
    {"path": "D:/Ref/avoid.wav", "role": "negative"}
  ],
  "limit": 12
}
```

`folder_id`、`folder_path`、`album_id` 三选一。路径按已有库或当前只读快照中的目录解析，跨机器仅发送 ID。建库只处理指定范围，子目录也包含在内。省略表示所有可访问目录。限定 Style 工作范围时用 `joint-build`，已有 DSP 可复用。限定查询时默认严格过滤，`prefer=true` 时额外允许同一来源的其他候选。关键词只对声学候选加权。旧端不认识范围或融合时不自动发送扩大范围的请求。

```powershell
AudioLibCli agent audio_tools
AudioLibCli agent audio_index_status
AudioLibCli agent audio_find_similar --paths D:\Ref\A0.wav --album-id 18 --prefer --keyword "liquid bubbles" --limit 6
AudioLibCli agent audio_refine --asset-ref $a0 --positive-refs $like --negative-refs $avoid --channel auto
AudioLibCli agent audio_compare --refs $a0 --refs $like
@{items=@(@{asset_ref=$like;start_frame=12000;end_frame=48000});preview_ms=1000} | ConvertTo-Json -Depth 5 | AudioLibCli agent audio_preview_batch --input -
```

音频查询结果保留 `asset_ref` 和 `matches`，增强结果另含首选区间的 `start_frame`、`end_frame`、`rank_score`、`summary` 和 `evidence`。证据中的各通道提供原始名次与分数，另列范围命中、关键词比例和正负例相似度。源帧范围左闭右开，每个 `items` 或反馈对象需要 `asset_ref`，可选起止帧必须同时给出。不可跨来源复用引用。详情见[以声搜声](Rust_Timbre_Search.md)。

### 兼容命令

查询 `audio_index_status` 时，`style.indexed` 为已写入的真实向量数，`style.total` 为当前可编码代表数，`style.quiet` 单独表示近静音数量。旧服务端缺失该字段时按 0 处理。联合任务完成后的 `style.coverage` 使用相同口径。未解决的暂时错误仍记入任务的 `skipped`。客户端已对短时繁忙做有限退避，最终收到 `BUSY` 时应等待后再试，避免重复启动建库。

`agent timbre` 用音频查找相似片段。先在已有库执行一次 `build`，用 `status` 确认覆盖情况。与 `search` 的关键词条件及排序独立。用 `agent describe timbre` 读取请求结构。下例的库、文件与引用均需换成本机的有效值。

```powershell
AudioLibCli --database D:\Library\audio.db agent timbre build
AudioLibCli --database D:\Library\audio.db agent timbre status
AudioLibCli --database D:\Library\audio.db agent timbre search --paths D:\Ref\a.wav --paths D:\Ref\b.wav --mode timbre --bias tonal --limit 12
AudioLibCli --database D:\Library\audio.db agent timbre search --refs $assetRef --start-frame 24000 --end-frame 72000 --group-files false
```

- 省略 `--database` 使用当前来源。也可以按本页的来源规则指定 `--source`。远程来源需要已同步的快照及支持[音色接口](api/README.md)的服务端。外部文件在客户端提取特征。
- `paths` 和 `refs` 合计 1–16 条，可以混合。重复开关追加一条。起止帧一起指定，作用于所有输入，按各自原采样率解释，左闭右开。库内引用排除自身，外部文件允许命中内容相同的库内文件。
- `mode` 可选 `overall`、`timbre`、`envelope`、`movement`、`pitch`、`custom`，`bias` 可选 `auto`、`tonal`、`noise`。默认综合、自动。布尔参数 `strict_pitch`、`strict_duration` 默认关闭，`group_files` 默认开启。命令行用连字符加 `true` 或 `false`。默认返回 30 条，最多 100 条。
- `data.results[]` 提供 `asset_ref`、`sample_rate`、`events`、`representatives` 与按分数排列的 `matches`。取同一结果的 `asset_ref` 和某个匹配的 `range.start`、`range.end`，分别作为下文 `agent export` 的 `asset_ref`、`start_frame`、`end_frame`，模式用 `slice`。分数是排序线索。
- 本地 CLI 构建在本进程执行，Ctrl+C 中止，再次 `build` 复用已提交文件。跨进程只共享已落盘的计数与锁。本地桌面可操作本窗口的任务。远程 `build` 提交后台任务，`pause`、`resume`、`cancel` 操作服务端的活动任务，需要管理权限。

用 `--transpose` 打开变调检索，`matches[].semitones` 是候选的建议试听半音数。`--dtw false` 关闭默认的动态对齐，`--explore` 用第一轮最佳片段再查一次，优先显示新文件。选择 `custom` 后可传 `weights` 对象，五项数值分别为 0–100 的整数，未给出的项取默认值。以下示例使用 PowerShell。

```powershell
'{"action":"search","paths":["D:/Ref/a.wav"],"mode":"custom","weights":{"overall":20,"timbre":40,"movement":15,"envelope":10,"pitch":15},"transpose":true,"dtw":true}' | AudioLibCli agent timbre --input -
AudioLibCli agent timbre search --paths D:\Ref\a.wav --explore
AudioLibCli agent timbre send --paths D:\Ref\take.wav
```

`send` 仅接收一个外部 WAV，将特征交给已启动桌面当前库，并沿用界面参数。成功回执表示桌面已接收，结果在面板内异步更新。此操作不接受 `--database` 或 `--source`。可用 [REAPER 脚本](../tools/reaper/AudioLib%20-%20Find%20similar%20sounds.lua)自动发送所选 Take。

分段规则、容量与派生库升级详见[音色检索实现](Rust_Timbre_Search.md)。

### Style 128 和三维坐标

同一套命令可用于本地库和绑定快照的远程库。先用 `build` 准备 DSP 代表段。按[使用说明](Rust_Timbre_Search.md)在承担推理的机器配置模型。远程 `style-build` 需要管理权限，执行命令的客户端持续领取并编码片段，已完成的批次在中断后保留。

```powershell
AudioLibCli --database D:\Library\audio.db agent timbre style-status
AudioLibCli --database D:\Library\audio.db agent timbre style-build
AudioLibCli --database D:\Library\audio.db agent timbre search --refs $assetRef --style --map --limit 50
AudioLibCli --database D:\Library\audio.db agent timbre search --paths D:\Ref\voice.wav --style --explore --limit 10
AudioLibCli --database D:\Library\audio.db agent timbre search --refs $assetRef --map
```

- `style-status` 返回 `model`、`indexed`、`leased` 和 `total`。后三项以代表片段计。`style-build` 返回 `coverage`、`processed`、`skipped`、`backend` 及 `spectrum_bytes`。最后一项是本次处理的 Base64 频谱字节总数，本地模式下也会统计。
- `--style` 只使用 Style 128 相似度。支持音频、帧范围、引用、分组及探索。不要同时传 DSP 专用的模式、权重、偏好、严格筛选、变调或 DTW。
- `--map` 在任一通道增加 `data.map.nodes`，顺序与 `data.results` 相同。每个节点带三个浮点数 `xyz` 和近邻行号 `neighbors`（从 0 开始）。没有匹配时数组为空。省略这两个参数保留原 DSP 返回格式。

## Agent DSP

支持 `synth` 的 CLI 可以在无音库、无宿主时直接合成。使用 `agent dsp describe --tool synth` 获取可执行模板。普通请求可在 `input`、`synth`、`project` 之间选一个。Take 可选 `input` 或 `synth`。合成结果可通过 `data.search.stdin` 交给 `agent audio_find_similar --input -` 进行独立的只读查询。读取参考录音沿用素材引用和源帧验证。详见[离线合成](../.agents/skills/audiolib-explorer/references/dsp.md#离线合成)。

合成精度由 `synth.quality` 选择，默认 `ultra`。可用 `synth.oversampling` 指定内部倍率。外层 `quality.oversampling` 控制后续 DSP 效果。普通渲染的 `data.synthesis[]` 返回精度、实际倍率及 `working_rate`，重合成另报 `root_hz` 和 `sinc_taps`。

DSP 目录第 3 版仍使用 Agent API v1。`agent dsp list` 返回 `catalog_revision`、`tool_count`、`clap_count` 以及每项的 `role/action/insertable/writes_files`。用 `describe` 的 `data.call.stdin` 构造带动作的完整 JSON，替换媒体和输出后交给 `agent dsp --input -`。仅拼接效果时使用 `data.effect`。按需用 `options.band` 和 `options.sample_rate` 限制参数清单并查询 Nyquist 上界。旧版没有这些字段。详见[调用步骤](dsp/README.md#让-agent-生成可执行请求)。

先用 `agent dsp list` 检查当前版本的工具清单、调用文档及 Skill 位置。参数和预设用 `agent dsp describe --tool <id>` 获取。支持 `analyze`、`align`、`validate`、`render` 和 `export-rpp`，以及无需媒体的 [envelope 与 waveshaper](../.agents/skills/audiolib-explorer/references/envelopes.md)。输入可为显式 WAV/BWF 路径或同一库的 `asset_ref`。工程可使用相对媒体路径，渲染只创建新文件。单输入可用 `output.tail_ms` 延长末端。多段瞬态与色散使用 `multiband_transient_shaper` 和 `bass_drop_shaper`。参见 [Bass Drop 制作指南](dsp/Bass_Drop.md)。详细参数、限制、REAPER 维护方式及验证范围见 [DSP 调用 README](dsp/README.md) 与 [Skill 参考](../.agents/skills/audiolib-explorer/references/dsp.md)。

## Agent 彩色 Waveform 与动态参考

先检查 `capabilities.data.operations` 与 `agent describe waveform` 的参数。API v1 的老版本可能缺少操作或参数。Skill 允许为波形操作设置本机备用绑定，详见 [Waveform 分析](../.agents/skills/audiolib-explorer/references/waveform.md)。分层设计、循环和验收的工作流见 [声音设计](../.agents/skills/audiolib-explorer/references/sound-design.md)。

```text
AudioLibCli agent describe waveform
AudioLibCli agent waveform --ref <asset_ref> --summary-only --colors false
AudioLibCli agent waveform --ref <asset_ref> --start-seconds 0.1 --end-seconds 0.4 --buckets 256
AudioLibCli agent waveform --ref <asset_ref> --start-frame 9600 --end-frame 9792 --buckets 256
AudioLibCli agent waveform --ref <asset_ref> --quality auto --summary-only
AudioLibCli agent waveform --ref <asset_ref> --quality cached --buckets 256
AudioLibCli agent waveform --ref <asset_ref> --quality exact --metrics --summary-only
AudioLibCli agent reapeaks --path clip.wav.reapeaks --buckets 128 --analysis-level 1
AudioLibCli agent build-peaks --ref <asset_ref> --mode private --loudness
```

- 库内分析沿用 search 的来源和引用。`exact` 为默认值，保留本地原件解码及旧服务器 JSON 区间请求，校验采样率、声道数、覆盖区间和每行长度。普通查询无需下载原件。结果来自查询当时的源版本。查询不会锁定以后的导出，素材变化时应重新查询。
- 默认整段，或给一对源帧或秒数。秒数四舍五入到源帧，终点随源时长截短。源帧区间左闭右开且不能超过原件。每声道目标桶数 64–2048，默认 128，声道数乘目标桶数不超过 32768。返回 `bucket_count` 为实际桶数。第 i 桶从 `start_frame + i * bucket_frames` 开始，最后一桶止于 `end_frame`。区间足够短时一桶一帧。频谱分析仍有自己的窗口和步长。
- JSON 保留线性幅度，1 表示数字满刻度，禁止逐条拉伸后比较。按 `columns` 读取 `peaks[channel][bucket]` 的最小值、最大值、RMS、主频 Hz、音调性和 RGB 三元组。`--colors false` 关闭频谱计算。`--summary-only` 省略全部峰值行，`peaks` 为 null。关色、无频谱或缺失的统计以 null 表示。
- `summary` 按声道给出样本峰值、按帧数加权的 RMS、峰均比、最早最强桶的帧区间和可用的频谱。静音时对数电平及峰值位置均为 null。`nonzero_rms_p95_p10_db` 是非零桶 RMS 电平的第 95 与第 10 百分位差，按排序后索引线性插值。只用于相似时间分辨率下的包络比较。原件测量另见 `metrics`。
- `auto` 在本机查找由路径、大小、时间戳、源格式和长度匹配的原生缓存，以及桌面私有缓存。精度或颜色不足时回到原件。服务器优先请求 [二进制数据包](api/README.md#native-detail)，兼容旧 JSON 服务。`cached` 仅取已有缓存，缺失时返回 `CACHE_MISS`。外部缓存返回 `origin=reapeaks`，私有配对缓存为 `reapeaks_private` 或 `reapeaks_server`，后两者可通过附属文件提供 RMS。
- `--metrics` 只允许 `exact`，按独立区间读取原始采样。远端会校验版本并准备完整原件。按 [ITU-R BS.1770-5](https://www.itu.int/rec/R-REC-BS.1770/en) 使用 K 加权、400 ms 块及 100 ms 步长、绝对与相对门限估算综合响度。单声道与立体声要求采样率至少 8 kHz，有通过门限的完整块。四相插值估算真峰值。立体声给出左右归一化内积和单声道折叠功率，另给出每声道首尾跳变、斜率差与两端各最多 50 ms 的 RMS。无可用值时返回 null。
- `reapeaks` 独立读取显式路径，无需音库。按 [Cockos ReaPeaks 格式](https://www.reaper.fm/sdk/reapeaks.txt) 解析 RPKN 和 RPKL 的最细声道峰值对，区间向外对齐，聚合时保留极值。频谱取每桶最强原始峰值同索引的频率和密度，用 AudioLib 默认配色。缺失的频谱记录不会套用相邻颜色。`--analysis-level 1` 或其他正索引的样本层可按时间和声道读取相应 128 箱 12 位声谱图与 M/S 加权均方值。缺少的图层返回空数组。一次最多 4096 个分析声道列。不支持仅有单个峰值的 RPKM。最多读取 16777216 个声道峰值对，超出时缩小区间。
- `build-peaks` 只接受本地素材引用，必须指定 `private`、`shared` 或 `adjacent`。每秒 1 至 4000 桶，默认 300。`--loudness` 另写 20 Hz 和 1 Hz 的 M/S 数据，要求采样率至少 8 kHz 且可被 20 整除，峰值分辨率高于 20 桶/秒。已有文件报 `ALREADY_EXISTS`，不会覆盖。路径与升级规则见 [原生 Waveform](Rust_Spectral_Audition.md#reapeaks)。
- 独立 `reapeaks` 的 `total_frames`、RMS 及其派生值均为 null。`cache.coverage_frames_upper_bound` 是包含尾桶填充的帧数上界。`source_verified=false` 表示不保证缓存与 WAV 的对应关系，不按散列文件名猜测原件。缓存不可用时，优先回到库内引用。`INVALID_PEAKS` 表示格式不支持或缓存损坏，`INVALID_WAVEFORM` 表示响应结构或波形数据异常。

## 取得路径和交付片段

`info --ref <asset_ref>` 返回 Metadata，`resolve --ref <asset_ref>` 返回可访问的 `data.path`，`probe` 还返回实际音频参数。服务器原件可能需要下载，`cached=true` 的路径会受缓存淘汰影响。长期项目交付请使用 `export`。本地文件按实际路径、允许扫描根、记录大小及可用的修改时间校验。

```json
{
  "destination":"Audio/Ice",
  "items":[
    {"asset_ref":"<引用 A>","mode":"copy"},
    {"asset_ref":"<引用 B>","mode":"slice","start_seconds":0.2,"end_seconds":1.4},
    {"asset_ref":"<引用 B>","mode":"slice","start_frame":0,"end_frame":24000,"filename":"attack.wav"}
  ],
  "manifest":true
}
```

每批最多 100 项。copy 原样复制，slice 输出 WAV。区间左闭右开，秒数换算到源帧，保留原采样率和声道。服务器短 PCM 片段可按原件版本分段读取，无法使用时走完整原件。桌面试听的变速、变调和混单声道不应用到交付文件。发布时同名自动编号，保持既有文件与源素材不变。逐项检查 `success`、`path`、`range`、`frames` 和错误码。默认附带 JSON 清单，`manifest=false` 可关闭。遇到部分失败只重试失败项。

## 收藏标签

在「收藏 → 收藏标签」点击名称右侧的复制图标，即可取得当前安装的只读命令。收藏标签固定在所属库，改名后原命令仍有效。服务器模式读取本机已同步快照，跨设备更新按现有同步策略生效。

```text
AudioLibCli agent describe theme
AudioLibCli agent theme list --source <source>
AudioLibCli agent theme create --source <source> --name "雨夜"
AudioLibCli agent theme show --source <source> --id <uuid> --limit 100 --offset 0
AudioLibCli agent theme rename --source <source> --id <uuid> --name "雨夜街道"
AudioLibCli agent theme add --source <source> --id <uuid> --input -
AudioLibCli agent theme remove --source <source> --id <uuid> --input -
AudioLibCli agent theme delete --source <source> --id <uuid> --confirm
```

- `list` 返回 themes。`show` 返回 theme、items、total_count、offset 和下一页 next_offset，末页为 null。清单包含所有音频格式和缺失记录。请先检查 missing 再试听。
- 用 `theme list` 取同来源的标签 ID，`search`、`index` 和可选的 `ai-search` 均接受 `filters.design_theme_id`，在计数和分页之前与其他条件取交集。示例为 `{"query":["wood door"],"filters":{"design_theme_id":"00000000-0000-0000-0000-000000000001"}}`。该 ID 为 Default，`filters.favorites_only` 覆盖全部星标。普通素材标签仍用 `include_tags` 和 `exclude_tags`。
- `add` 和 `remove` 的标准输入为 `{"refs":["<asset_ref>"]}`，每次 1 至 100 条，同批原子提交。使用同一来源，跨库、失效引用会被拒绝。写入结果包含 id、changed 和 skipped。
- 已有星标进入 `Default`。一条音效可以属于多个收藏标签，移出最后一个收藏标签后取消星标。删除自定义收藏标签时仅属于该收藏标签的音效转入 `Default`。旧版 favorite=false 无法移除自定义收藏标签中的成员。
- 桌面运行时写入走同一实例的 IPC，关闭后 CLI 直接走本地库或服务器 API。切库、版本冲突或写入结果不确定时，先核对来源和同步状态再重读清单。

## 只读检查与有条件的写入

- `history --kind plays` 无历史时返回空数组，不初始化历史库。查询旧版音色索引会返回 `INDEX_UPGRADE_REQUIRED`。只有明确选择维护或建库才升级派生表，旧特征可能需要重算。旧服务端的读取行为取决于其版本。
- `edit` 可加 `dry_run=true`，返回修改前的 `before`、拟应用的 `patch`、`tag_mode` 及 `snapshot_revision`，不提交写入。远程提交须从审阅时的 search、info 或 dry_run 取 `snapshot_revision` 并传入 `expected_revision`。举例为 `{"refs":["<asset_ref>"],"notes":"reviewed","expected_revision":42}`。本地编辑不传版本。
- 远程条件写入要求匹配的客户端、桌面（运行时）及支持条件批量接口的服务器。版本冲突或扫描期间可能返回 `CONFLICT`，整批不执行。核实来源、按授权同步、重新审阅后再提交，禁止盲目替换版本重试。旧服务器拒绝时不会退回无条件写入。

## 桌面与写操作

| 操作 | 行为 |
| --- | --- |
| `desktop status`、`desktop context` | 查看运行状态、当前库标识、搜索条件、所选记录和实际 Waveform 选区 |
| `desktop show --query "ice crack" --query "ice break"` | 按桌面文本任务条件建立搜索任务，最多提交 8 组，受剩余任务数限制 |
| `desktop select --ref <asset_ref>`、`playback play --ref <asset_ref>` | 请求选中或试听指定素材。返回 accepted 后可查 context 或 playback status 确认 |
| `playback status`、`play`、`pause`、`stop`、`seek --seconds 2`、`volume --volume 0.5` | 控制当前桌面播放器，音量范围 0 到 1 |
| `playback audition --pitch -2 --rate 1 --mono --repeat` | 设置当前试听参数 |
| `export --selection --to Audio/Ice` | 以实际 Waveform 对应的音频和帧范围导出，发布前再次核对选区 |
| `edit --input -` | 例 `{"refs":["<asset_ref>"],"favorite":true,"tags":"review","tag_mode":"append"}`。最多 100 项，支持 notes、color 与标签追加、移除、替换 |
| `scan --path <目录>` | 对已有本地库执行增量扫描。显式 `--full` 会按扫描规则核对缺失文件 |

`agent desktop context` 的 `data.active_view` 可取 `text`、`ai`、`similarity`。`request` 始终表示已执行的文本任务条件，不含 AI 输入草稿。旧桌面缺少视图字段时，不能据此推断前台视图。`selected` 表示详情素材，`selection` 来自播放器的实际 Waveform，二者可以不同。`show`、`select` 和带引用的 `play` 从以声搜声返回文本任务。

以声搜声视图下，`similarity.channel` 表示当前通道（`auto` 为融合），`busy` 表示仍在处理。`query` 在没有已提交或正在执行的检索时为空，提交后记录当次的 `channel`、`scope`、`prefer`、`keyword` 和 `options`，不含参考音路径或音频。`result_scope` 和 `filters` 仅缩小已召回的结果。`visible_count` 为筛选后行数，`total_files` 为筛选前的不同文件数。其他视图下 `similarity` 为空。

后台搜索不会改动桌面。只有需要展示、选中、试听或读取选区时才要求桌面运行。带来源的桌面请求必须与运行中的库匹配。无引用的播放控制和上下文查询作用于当前桌面。Windows 使用命名管道，macOS 使用验证本机用户身份的 Unix 域套接字。消息上限 64 KiB。桌面只交换控制信息，不新增网络监听端口。

运行中的桌面接管已配置模型请求和 Metadata 写入。CLI 等待执行回执，写入沿用桌面队列和关闭时的排空逻辑。一次接受一个后台 Agent 作业，保留最近 16 个作业。遇到中断或超时，可用 `desktop job --job-id <id>` 查询。仅生成作业支持 `desktop cancel --job-id <id>`，已提交写入请先核实结果。遇到 `STALE_ASSET`、`SOURCE_CHANGED`、`STALE_SELECTION` 时重新搜索或读取选区。遇到 `DESKTOP_UNAVAILABLE` 检查发行通道、数据目录及桌面版本。

Agent 命令不提供删除源文件、删除音库、还原、迁移、修改凭据或任意 SQL。只在用户要求时写入 Metadata、扫描、同步或向项目交付文件。请求协议是本机自动化入口，执行者仍需具备对应文件与音库权限。

## 验证范围

### 原生 ReaPeaks 详情

[跨版本与 REAPER 双向验证记录](Rust_Validation.md#native-reapeaks) 覆盖新的桌面详情缓存、CLI、服务端及旧库升级。

### Waveform 和声音设计 Skill 初版（9fb3446）

2026-12-12 在 Windows x64、Rust 1.97.1 MSVC 的 CLI 默认功能下，格式检查、严格 Clippy、9 项 Agent 集成测试与 90 项发布资产回归通过。测试涵盖短尾桶加权、静音、区间、过期引用、服务器库身份和选段、RPKN 与 RPKL 合成数据、频谱缺项、截断与无效计数。导出 Skill 的 8 个文件与源码逐一核对，验证用户级主 CLI 搜索所得引用可交给已校验的备用 CLI 查询。同一有效版本的桌面、音频引擎、播放及服务器实现均未更改，沿用既有基线。本次未重新构建发布包或验证其他平台。

另在授权的服务器库对 4 条 96/192 kHz 原件做只读抽检。逐桶对照独立 PCM 计算的极值和 RMS，声道汇总峰值及 RMS 误差小于 0.000001 dB，细查首声道至单帧均命中。12 份本机 RPKN 缓存覆盖 1、2、4 声道，共核对 2581 个输出声道桶的极值。RPKL 只用合成文件测试。未将音库原件、缓存、私有配置或运行记录纳入仓库。

### 既有 Agent CLI 基线

[CLI 集成测试](../app/audiolib-cli/tests/agent.rs) 从独立临时目录启动真实 CLI。用混合格式和非静音双声道样本核对分页、查询来源、跨库拒绝、复制字节、剪切起止帧、同名文件保护、部分失败及 Skill 导出。模型和音库服务器在回环接口模拟，使用合成数据。桌面 [IPC 回归](../app/audiolib-desktop/src/agent_control_tests.rs) 通过本机传输和 Slint 测试后端验证桌面联动。无需读取个人音库或使用付费账号。

2026-12-12 的验证使用独立测试资料库。Windows 与 macOS arm64 均通过 5 项 Agent CLI 集成测试与 49 项桌面定向回归，覆盖两次独立调用间续页、写入与搜索重叠、任务切换、选区绑定及 IPC。两端均实际启动开发版桌面，通过 CLI 选中 WAV、更新收藏并读回、静音试听、停止并打开搜索任务。Windows 另通过 41 项数据库定向测试，以及播放 IPC、数据保护和关闭回归。Skill 的六个导出文件与源文件逐一核对。没有访问生产服务器或付费模型，也未测量声学延迟。

2026-12-12 在 Windows x64、AMD Ryzen 7 9800X3D、Rust 1.97.1 release 下，用 `search-benchmark` 的同一份 100 万条合成记录进行复测。每组先执行首轮，再循环 100 次。目标为 **P95 latency <500ms for 1M+ records**。

| DataProvider 查询 | 首轮 P95 | 循环 P50 | 循环 P95 |
| --- | ---: | ---: | ---: |
| 标准用例 | 248.15 ms | 2.56 ms | 130.51 ms |
| WAV 专项 10 组，默认相关度排序，每页 20 条 | 249.92 ms | 0.34 ms | 1.84 ms |

WAV 专项使用 explosion、footstep metal、door outdoor、车辆、ambient、impact、swoosh、nature、wind crack、vehicle。合成库均为 WAV 文件名。混合格式的正确性另由测试覆盖。重复查询复用同一进程的排序及格式缓存。结果只计 DataProvider 查询，不含进程启动、模型生成、网络或导出。实际脚本应将多个关键词组放进同一次调用。

集成审查另覆盖本机绑定及长文件名。以独立临时目录模拟用户级安装，从另一个工作目录用绑定的程序请求 capabilities，并核对无绑定导出中不含本机路径文件。使用超过默认文件名上限的素材验证两次剪切都保留扩展名、片段后缀和同名保护。

沿用 [Rust 验证记录](Rust_Validation.md) 中未改动的设备后端、编解码器和发布流程基线。本次复用已有剪切和播放引擎，新增的资产取得、IPC 和剪切调用分别验证。没有调整底层驱动、安装包或库结构。
