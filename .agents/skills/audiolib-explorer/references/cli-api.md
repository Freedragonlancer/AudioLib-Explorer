# CLI API v1

每个目录或音效库有一个评分，CLI 与桌面端共享。先用 `agent index` 确认来源和目标，保持相同的 `--source`。通过 `agent rate --input -` 传入 `source_key`、`identity`（目录完整路径或专辑名）和 `folder` 或 `album_id` 之一，读取返回的 `rating`。用户要求改分时，传入 `score`（0.0 到 10.0，最多一位小数）覆盖原评分，或用 `clear: true` 清除。说明评分所依据的试听、测量或资料范围，避免凭标题给整库打分。

`agent index` 支持关键词、路径片段、专辑名片段、目录 ID、专辑 ID 和相对目录层数交叉统计。输入示例见 `agent describe index`。结果中的 `search` 对象可用于同一来源的文件检索。评分为 `null` 表示未评分，`0.0` 是有效分数。

使用 `AudioLibCli agent describe <operation>` 获取输入 schema 和示例。所有操作支持 `--input -` 接收一个 UTF-8 JSON 对象，最大 1 MiB。直接标志用连字符，JSON 用下划线。stdout 只有一份 JSON。检查进程状态及 success，失败时读 error_code、error、data.items。退出 2 表示输入错误，3 表示部分失败，1 表示其他失败。

- `libraries` 枚举来源，`stats` 获取概况，`folders --parent <id>` 和 `albums` 浏览分类，`history --kind plays` 或 scans 读取历史。默认跟随当前库。
- 远程库启动升级期间可能暂时返回 `503 UNAVAILABLE`。保留原来源，稍后有限次重试，持续失败就报告。若诊断能看到 `library_schema=9` 和快照 `schema_version=8`，可能正在使用仅含 WAV 的兼容快照。找不到非 WAV 素材时先确认客户端能力和快照范围。不要代替管理员迁移、回滚或删除缓存。
- `waveform --ref <asset_ref>` 和 `reapeaks --path <file.reapeaks>` 的分桶、区间、摘要与版本兼容见 [Waveform 分析](waveform.md)。`build-peaks` 可以显式创建本机缓存，默认工作流只查已有缓存。`INVALID_PEAKS` 表示缓存损坏或不受支持，`INVALID_WAVEFORM` 表示波形结构或覆盖异常，不能当成静音。
- `info --ref <asset_ref>` 获取完整 Metadata。不要用服务器记录里的 file_path 当作本机路径。STALE_ASSET、SOURCE_CHANGED 或 STALE_SELECTION 需要重新查找或重新读取选区。
- 用户提供收藏标签时，先核对 CLI、来源与数据目录。用 `agent theme list` 查找收藏标签，`agent theme show --source <source> --id <uuid>` 读取成员，按 next_offset 续页。名称可能改变，用 id 定位。通过 items 中的 asset_ref 继续操作。
- 仅按明确请求维护收藏标签。`agent theme create --name <name>` 新建，`rename --id <uuid> --name <name>` 改名。用 `agent theme add --id <uuid> --input -` 或 `remove` 传入 `{"refs":["<asset_ref>"]}`，每次最多 100 条。始终沿用同一 --source。移出最后一个收藏标签会取消星标。`agent theme delete --id <uuid> --confirm` 删除自定义收藏标签，孤立成员转入 `Default`。
- 仅按明确请求执行 `edit --input -`，例如 `{"refs":["<asset_ref>"],"favorite":true,"tags":"review","tag_mode":"append"}`。标签默认为追加，可显式 remove 或 replace。notes 与 color 会替换现值，先确认覆盖意图。
- 仅按明确请求执行本地 `scan --path <dir>` 或服务器 `sync`，默认增量。不要擅自执行全量扫描、数据库维护、移除、迁移或应用设置修改。

DSP 先查 `agent dsp list`。目录第 2 版用 `agent dsp describe --tool <id>` 获取 `data.call.stdin` 完整请求和可插入效果的 `data.effect`。动作只传一次。见 [DSP 工具与 REAPER 工程](dsp.md)。
