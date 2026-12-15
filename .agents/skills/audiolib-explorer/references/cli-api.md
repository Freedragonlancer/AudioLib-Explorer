# CLI API v1

用 `AudioLibCli agent capabilities` 查本机操作，`agent describe <operation>` 查字段与示例。旧版缺少 `theme`、`index` 或 `rate` 时可按任务改用已支持的方式。无法满足指定范围时说明缺口，别静默扩大搜索。

`--input -` 接收单个 UTF-8 JSON 对象，最多 1 MiB。标志用连字符，JSON 键用下划线。检查退出码、`success`、`error_code`、`error` 和 `warnings`。退出 2 为输入错误，3 为部分失败，1 为其他失败。批量结果逐项看 `data.items`。

## 只读操作

- `agent libraries` 返回可用的 `source`。默认跟随当前库。传 `--source` 可显式选择来源，无需改动当前库。切换来源后重新取得 ID 和引用。`source_key` 用于核对返回的库身份。
- `agent stats` 看概况，`agent folders --parent <id>` 和 `agent albums` 浏览目录和专辑，`agent history --kind plays` 或 `scans` 查历史。按需用[交叉索引、收藏标签或直接检索](semantic-search.md)。
- `agent rate --folder <folder_id>` 或 `agent rate --album-id <album_id>` 读取 `data.rating`。省略 `score` 和 `clear` 即只读。一次选一个目标。选库时 `0.0` 与 `null` 默认等同，均按未评分处理。查原始记录时保留返回值，无需把零分写回或清除。
- `agent info --ref <asset_ref>` 查完整 Metadata。服务器路径不能直接当本机文件使用。分析见 [Waveform](waveform.md)，处理见 [DSP](dsp.md)。
- 服务器模式检索本机已同步快照。遇到 `STALE_CURSOR`、`STALE_ASSET`、`SOURCE_CHANGED` 或 `STALE_SELECTION` 时核对来源，再取相应页面、引用或选区。服务升级期间的 `503 UNAVAILABLE` 可稍后重试。旧快照可能仅含 WAV。勿自行迁移或清理缓存。

## 仅在请求修改时使用

以下操作沿用同一 `--source`。结果不确定时先读回状态，避免重复写入。

- **收藏标签**　`agent theme create --name <name>` 新建，`rename --id <uuid> --name <name>` 改名。`agent theme add --id <uuid> --input -` 或 `remove` 接收 `{"refs":["<asset_ref>"]}`，每批 1–100 条。可同时属于多个收藏标签，移出最后一个会取消星标。`agent theme delete --id <uuid> --confirm` 删除自定义标签，仅属于该标签的成员转入 `Default`。
- **素材标注**　`agent edit --input -` 可传 `{"refs":["<asset_ref>"],"favorite":true,"tags":"review","tag_mode":"append"}`。普通标签默认追加，也可 `remove` 或 `replace`。`notes`、`color` 会覆盖原值。移出指定收藏标签用 `theme remove`。
- **共享评分**　桌面和 CLI 共用同一个值。`agent rate --input -` 可用 `index` 的 `data.source_key` 和目标 `identity` 保护写入。目录用 `folder` 指定 ID，`identity` 填完整 `path`。专辑用 `album_id` 指定 ID，`identity` 填 `album_name`。加 `score` 覆盖评分（0–10，最多一位小数），或加 `"clear":true` 清除。两者互斥。
- **库维护**　`agent scan --path <dir>` 扫描本地目录，`agent sync` 同步服务器快照。
