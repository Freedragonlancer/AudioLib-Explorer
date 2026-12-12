# 交付原件和片段

`agent resolve --ref <asset_ref>` 核实本机可读路径，服务器素材会下载原件。cached 为 true 时路径可能被缓存淘汰，长期项目引用应复制。用 `agent probe --ref <asset_ref>` 获取实际帧数和采样率。仅查询候选时无需下载。

按用户指定目录向 `agent export --input -` 提交 JSON，替换每个引用。一次最多 100 项。同一素材可以重复使用不同区间。

```json
{"destination":"Audio/Ice","items":[{"asset_ref":"<ref1>","mode":"copy"},{"asset_ref":"<ref2>","mode":"slice","start_seconds":0.2,"end_seconds":1.5,"filename":"Crystal.wav"},{"asset_ref":"<ref2>","mode":"slice","start_frame":0,"end_frame":24000}],"manifest":true}
```

每个区间起点包含、终点不包含。秒数四舍五入到最近源帧并限制在源时长内。使用原采样率和全部源声道。filename 仅填安全的文件名，copy 保留扩展名，slice 用 .wav。同名自动编号，以返回路径为准。桌面选区用 `agent export --selection --to Audio/Ice`。逐项检查 items 及 manifest，部分失败时仅处理未成功项。
