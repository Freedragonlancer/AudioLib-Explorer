# CLI API v1

用 `AudioLibCli agent capabilities` 查本机操作，`agent describe <operation>` 查字段与示例。旧版缺少 `theme`、`index` 或 `rate` 时可按任务改用已支持的方式。无法满足指定范围时说明缺口，别静默扩大搜索。

`--input -` 接收单个 UTF-8 JSON 对象，最多 1 MiB。标志用连字符，JSON 键用下划线。检查退出码、`success`、`error_code`、`error` 和 `warnings`。退出 2 为输入错误，3 为部分失败，1 为其他失败。批量结果逐项看 `data.items`。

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
- **素材标注**　`agent edit --input -` 可传 `{"refs":["<asset_ref>"],"favorite":true,"tags":"review","tag_mode":"append"}`。普通标签默认追加，也可 `remove` 或 `replace`。`notes`、`color` 会覆盖原值。移出指定收藏标签用 `theme remove`。
- **共享评分**　桌面和 CLI 共用同一个值。`agent rate --input -` 可用 `index` 的 `data.source_key` 和目标 `identity` 保护写入。目录用 `folder` 指定 ID，`identity` 填完整 `path`。专辑用 `album_id` 指定 ID，`identity` 填 `album_name`。加 `score` 覆盖评分（0–10，最多一位小数），或加 `"clear":true` 清除。两者互斥。
- **库维护**　`agent scan --path <dir>` 扫描本地目录，`agent sync` 同步服务器快照。

## 相似音频工具

选择与应用同一版本和数据目录的可信 CLI。先读 `agent capabilities`，若支持 `audio_tools`，用 `agent audio_tools` 获取实际可用工具的 `name`、`inputSchema`、只读提示。把输入 JSON 作为对应 `agent <name> --input -` 的标准输入。始终检查 `success`、`warnings`、`source_key`。缺少 P3 时可以按能力使用 `agent timbre search` 或 `--style` 单路查询，不能丢掉用户指定的范围。更老的程序可能没有音色检索。不要根据操作名自行切换音库、重建索引或上传音频。

- `audio_style_status` 检查本机模型，`verify=true` 执行测试推理并返回实际设备。仅在用户授权时，使用 `audio_style_install`（可选 `device=auto/cuda/cpu`，Windows 自动或 CUDA 模式在缺少可复用组件时可能额外下载 1.68 GB），明确传入 `confirm=true`，支持指定绝对路径 `model_file`，未指定来源且没有离线包时，先尝试固定版本的 GitHub Release，不可用时再尝试已绑定的库服务器。不会启动建库。
- `audio_index_inventory` 返回有效覆盖、磁盘与向量内存字节数、目录及专辑明细，分别用同一组 `offset`、`limit` 翻页。服务器向量内存只在用户要求时通过 `audio_index_control` 的 `release-memory` 释放，磁盘索引保留。
- `audio_index_status` 读取已提交覆盖。普通扫描不授权音色分析。只有用户明确同意时才调用 `audio_index_control`，建库 `action` 取 `build` 或 `joint-build`。目录及子目录用 `folder_id` 或库内完整 `folder_path`，指定专辑用 `album_id`，三者互斥。省略范围表示所有可访问目录。独立 `style-build` 适用于已有 DSP 的全库。服务端管理需要权限。
- `audio_find_similar` 用 `asset_ref`、`refs` 或获准的本地 WAV `paths`，可带 `start_frame`、`end_frame`。默认 `channel=auto`、`limit=3`。可选择 `both`、`dsp384`、`style128`。关键词 `keyword` 只加分，支持空格分词。指定目录或专辑后默认只返回范围内素材，`prefer=true` 允许同库其他素材入选。以每个命中的 `evidence` 和源帧区间为准，排名得分不是概率。
- 若发现清单中有 `references`，可用该数组替代所有旧式输入，最多 16 项。每条只用 `asset_ref` 或获准的本机 `path`，可带成对的 `start_frame`、`end_frame`。角色 `role` 为 `reference`、`positive` 或 `negative`。保留至少一条普通或正参考。直接将 `results[i].reference` 加入数组并指定角色，可重复修改、移除后重发，保持同一来源与检索范围。指定范围或角色不受支持时请报告，不自行放宽。
- `audio_refine` 需要至少一条正或负参考。旧式输入可以用 `positive_paths`、`negative_paths` 传完整本机文件，或附加 `positive`、`negative`，每个元素含 `asset_ref` 和可选的成对起止帧。也可用 `positive_refs`、`negative_refs` 选择完整素材。保持原参考和用户指定范围。正负例各最多 8 条。
- `audio_analyze`、`audio_compare` 返回最长有效事件的结构化特征和相对首条的变化。用 `audio_preview_batch` 的 `items` 请求库内片段，或用 `paths` 试听授权本地文件，合计至多 12 条。`items` 每个元素含 `asset_ref` 和可选帧范围。默认每段最多 2 秒，`preview_ms` 范围 100–5000。解析 `wav_base64` 在本机试听。区分实际听感和摘要推断。向第三方发音频前需用户授权。P3.3 没有启用外部评审。
