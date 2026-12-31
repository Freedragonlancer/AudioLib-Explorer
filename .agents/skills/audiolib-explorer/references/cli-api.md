# CLI API v1

用 `AudioLibCli agent capabilities` 查本机操作，`agent describe <operation>` 查字段与示例。旧版缺少 `theme`、`index` 或 `rate` 时可按任务改用已支持的方式。无法满足指定范围时说明缺口，别静默扩大搜索。

`--input -` 接收单个 UTF-8 JSON 对象，最多 1 MiB。标志用连字符，JSON 键用下划线。检查退出码、`success`、`error_code`、`error` 和 `warnings`。退出 2 为输入错误，3 为部分失败，1 为其他失败。批量结果逐项看 `data.items`。

远程原件首次读取可能需要等 NAS 硬盘唤醒约 15–30 秒。看到 stderr 的 `audio_wait` 时继续等当前进程，按最终 stdout JSON 和退出码判断结果，避免重复启动下载或导出。给单次读取预留至少 120 秒的外层执行时间，大文件和批量操作另加传输与处理时间。

工具版本有疑问时用 `agent skill status --to <技能父目录>` 比较受管文件和内嵌版本。检查不读取个人绑定，也不会覆盖文件。核对 `data.matches`、`missing` 和 `different`。刷新前保留个人修改。

## 只读操作

- `agent libraries` 返回可用的 `source`。默认跟随当前库。传 `--source` 可显式选择来源，无需改动当前库。切换来源后重新取得 ID 和引用。`source_key` 用于核对返回的库身份。
- `agent stats` 看概况，`agent folders --parent <id>` 和 `agent albums` 浏览目录和专辑，`agent history --kind plays` 或 `scans` 查历史。按需用[交叉索引、收藏标签或直接检索](semantic-search.md)。
- `agent rate --folder <folder_id>` 或 `agent rate --album-id <album_id>` 读取 `data.rating`。省略 `score` 和 `clear` 即只读。一次选一个目标。选库时 `0.0` 与 `null` 默认等同，均按未评分处理。查原始记录时保留返回值，无需把零分写回或清除。
- `agent info --ref <asset_ref>` 查完整 Metadata。服务器路径不能直接当本机文件使用。分析见 [Waveform](waveform.md)，处理见 [DSP](dsp.md)。
- `agent dsp list` 的 `data.synthesis` 列出[离线合成](dsp.md#离线合成)能力。可用 `synth` 代替普通输入或工程 Take 的 `input`。成品返回的 `search.stdin` 可交给 `agent audio_find_similar --input -`，批量结果取 `data.items[].result.search.stdin`。显式库来源随请求保留，无需自动建库。
- 服务器模式检索本机已同步快照。遇到 `STALE_CURSOR`、`STALE_ASSET`、`SOURCE_CHANGED` 或 `STALE_SELECTION` 时核对来源，再取相应页面、引用或选区。服务升级期间的 `503 UNAVAILABLE` 可稍后重试。旧快照可能仅含 WAV。勿自行迁移或清理缓存。

## 仅在请求修改时使用

以下操作沿用同一 `--source`。结果不确定时先读回状态，避免重复写入。

- **收藏标签**　`agent theme create --name <name>` 新建，`rename --id <uuid> --name <name>` 改名。`agent theme add --id <uuid> --input -` 或 `remove` 接收 `{"refs":["<asset_ref>"]}`，每批 1–100 条。可同时属于多个收藏标签，移出最后一个会取消星标。`agent theme delete --id <uuid> --confirm` 删除自定义标签，仅属于该标签的成员转入 `Default`。
- **素材标注**　`agent edit --input -` 可传 `{"refs":["<asset_ref>"],"favorite":true,"tags":"review","tag_mode":"append"}`。先加 `"dry_run":true` 检查 `before` 和 `patch`。远程提交必须附上本次审阅的 `snapshot_revision` 作为 `expected_revision`，去掉 `dry_run`。若遇到 `CONFLICT`，核对来源、按授权更新快照并重新审阅，禁止自动套用新版本重试。旧服务器不支持条件写入时停止。普通标签默认追加，也可 `remove` 或 `replace`。`notes`、`color` 会覆盖原值。移出指定收藏标签用 `theme remove`。
- **共享评分**　桌面和 CLI 共用同一个值。`agent rate --input -` 可用 `index` 的 `data.source_key` 和目标 `identity` 保护写入。目录用 `folder` 指定 ID，`identity` 填完整 `path`。专辑用 `album_id` 指定 ID，`identity` 填 `album_name`。加 `score` 覆盖评分（0–10，最多一位小数），或加 `"clear":true` 清除。两者互斥。
- **库维护**　`agent scan --path <dir>` 扫描本地目录，`agent sync` 同步服务器快照。

## 相似音频工具

用户要求沿用桌面条件时先读[桌面上下文](desktop-control.md)。`data.active_view=similarity` 时，`data.similarity.query` 表示召回条件，`result_scope`、`filters` 是返回结果上的二次筛选。`data.request` 属于文本任务。缺少视图标识时不要猜测前台范围。

遇到 `INDEX_UPGRADE_REQUIRED` 时，报告派生索引需要升级，由用户选择是否建库，不自动重建。先用 `agent capabilities` 确认 `audio_tools`，再从 `agent audio_tools` 的 `data.tools[]` 读取 `name`、`inputSchema` 和 `annotations.readOnlyHint`。实际调用用 `AudioLibCli agent <name> --input -`，一次传一个 UTF-8 JSON 对象。旧版只提供 `agent timbre search` 时先读 `agent describe timbre`，无法保留范围或角色就说明限制。始终使用可信的 CLI、同一数据目录和 `agent libraries` 返回的同一 `source`。核对 `success`、顶层 `warnings` 及结果中的 `data.source_key`。

### 先确认范围

- `audio_index_status` 看任务和覆盖。`dsp.indexed` 包含已处理但没有可检索片段的文件。用 `audio_index_inventory` 的 `coverage.files` 看有效 DSP 文件数，`folders`、`albums` 看对应的 `id` 和 `files`。两张表各自应用 `offset` 和 `limit`（默认 100，最大 500），父目录包括子目录。`style.indexed` 计向量，`style.quiet` 计近静音片段。
- 限定范围时，`folder_id`、库内完整 `folder_path`、`album_id` 只传一个。默认只搜该范围，参考可以在范围外。只有用户允许其他范围入选时才加 `prefer=true`。没有覆盖、范围失效或未命中时保留限制，说明原因。不要靠省略字段、传 `null` 或自动建库来重试。
- `keyword` 按空白分词，只给已有候选加分。若用户要求必须包含、排除某种声音或限定收藏，另查 Metadata、收藏成员并试听核对。要多听同一文件的片段，可设 `group_files=false`，或读 `matches[].range`。

### 从参考音到短试听

下面是 `audio_find_similar` 的输入示例。用实际来源、目录 ID 和已获准读取的 WAV 路径替换示例值。库内片段用 `asset_ref` 代替 `path`。帧号按各自原文件采样率计算，`start_frame` 和 `end_frame` 成对传入，左闭右开。整条录音省略两者。

```json
{
  "source": "<source>",
  "folder_id": 42,
  "references": [{"path": "<authorized-wav-path>", "start_frame": 12000, "end_frame": 48000}],
  "channel": "auto",
  "keyword": "metal latch",
  "limit": 6
}
```

1. 默认取 3 个不同文件，`limit` 为 1–100。`channel=auto` 可用两路，`DSP_ONLY` 表示仅用了 DSP，`STYLE_NO_HITS` 表示 Style 没有贡献候选。`both` 要求两路可用。`dsp384` 适合包络、频谱变化、音高等，`style128` 适合找质感变体。优先用 `channel`，避免旧版 `style` 开关导致返回字段不同。
2. `data.results[i].reference` 是最佳片段，含 `asset_ref` 和起止帧。将这些对象原样放进 `audio_preview_batch` 的 `items` 数组。选其他变体时，用同一 `asset_ref` 和 `matches[j].range.start/end` 构造 `start_frame/end_frame`。不要把整行结果或 `role` 传给 `items`。返回的 `data.items[].wav_base64` 是 16 kHz 单声道 PCM16 WAV，解码后在本机试听。每批 1–12 段，`preview_ms` 默认 2000，范围 100–5000。
3. `audio_analyze` 给出区间内最长有效事件的 `summary`。`audio_compare` 对 2–12 段给出相对首条的 `versus_first`。混用输入时顺序为 `asset_ref`、`items`、`refs`、本机 `paths`，若要库内原参考排第一，就将其放在 `items` 首位。`items` 与全局帧范围互斥。谱峰可能是泛音。`evidence` 看通道名次和反馈相似度，`rank_score` 只表示本次相对排名。区分测量与实际听感。向第三方发送试听或录音前须用户授权。
4. `audio_refine` 每次提交完整请求。沿用原来的 `source`、范围、关键词、通道和原参考，给所选 `reference` 增加 `"role":"positive"` 或 `"role":"negative"` 后加入 `references`。已有同一区间时直接改角色。正例参与召回并加分。库内负例排除整个来源文件，其他近似片段降分。外部负例只降分。反馈不修改库内标签或星标。

`references` 共 1–16 项，每条只用 `asset_ref` 或 `path`。普通参考可省略 `role`。正负各最多 8 条，至少保留一条普通或正参考，`audio_refine` 还需要正例或负例。不要混用旧字段。旧式输入用 `asset_ref`、`refs` 或 `paths`，全局帧范围只用于这些种子。`positive` / `negative` 可逐项带库内帧范围，`positive_refs` / `negative_refs`、`positive_paths` / `negative_paths` 取整段。

需要精调时再查 `agent describe audio_find_similar`。`transpose=true` 允许建议变调，`matches[].semitones` 表示候选的试听调整。`strict_pitch`、`strict_duration` 限制匹配，`mode=custom` 才能配 `weights`。Style 单路省略所有 DSP 调节项。`explore=true` 用首轮最佳片段再找，剩余文件很少时可能为空。

### 模型与建库

- `audio_style_status` 只检查本机配置，`verify=true` 可验证已配置的推理设备。已索引的库内参考有时无需本机模型。外部音频在本机分析，服务器检索会收到特征或向量。`audio_style_install` 须用户授权并传 `confirm=true`。可指定模型绝对路径 `model_file`，默认尝试 GitHub Release 和绑定服务器镜像。`device=auto/cuda/cpu` 可选，Windows 自动或 CUDA 模式可能额外下载 1.68 GB。安装不会建库。
- 仅经用户明确选择才用 `audio_index_control`。`build` 建 DSP，`joint-build` 联合建库，二者可指定单个目录或专辑。省略范围会处理全部可访问目录，可能耗时数小时。`style-build` 仅补全库已有 DSP 对应的 Style。普通扫描不授权建库。
- 远程 `build` 可异步返回，核对 `job` 和范围后用 `audio_index_status` 查 `running`、`cancelled`、`failed`、`error`，再查有效覆盖。结果不明时先查状态。`pause`、`resume`、`cancel` 控制服务端当前 DSP 任务，`release-memory` 释放服务器向量缓存并保留磁盘索引。管理操作需要相应权限。
