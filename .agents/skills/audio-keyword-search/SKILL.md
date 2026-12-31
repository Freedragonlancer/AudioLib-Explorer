---
name: audio-keyword-search
description: 将声音设计需求转成 AudioLib Explorer 可用的检索词，用于英文扩词、消歧、收窄搜索或寻找替代声源。
---

# Audio Keyword Search

用自己的审美、录音知识和设计经验，想象用户真正想听到什么，再构思目标音库可能采用的专业说法。语言、数量、是否分层都由语境决定。可从成品找起，也可以跨材质联想，例如用纸张绷裂寻找冰面开裂的质感。保留指定范围与排除项。

只要搜索词时直接给建议，无需查库、词表或脚本。需要灵感时可以借用这句提示，也可以自行改写。

> 如果我录到了这个声音，最值得写进文件名或描述的细节是什么？请用你认为合适的专业检索词表达。若有更贴切的替代声源，也可以给出它能带来的听感。

实际查库时优先将自拟词组交给 `audiolib-explorer` 的 `agent search`。需要完整提示词时可从 `agent describe search` 的 `data.keyword_prompt` 获取。内置推荐只在用户选用时调用。

- 一组词按 AND 匹配，替代方案分开查，如 `ice crack` 和 `paper tear`。英文可匹配片段，`wind` 可能命中 `window`。不用布尔、引号或通配语法。每组最多 500 字符，不含分号或 NUL。
- 实际查库时按 `audiolib-explorer` 的定位规则选定可信 CLI，先运行 `AudioLibCli agent capabilities`，确认 `success`、`api_version=1` 和 `data.operations`，只调用已支持的操作。
- 字段不明时可用 `agent describe search` 查看当前版本支持的范围。1.6 起 `agent search` 默认 `all`，涵盖文件名、Metadata 和已索引目录。指定范围时显式传入 `main`、`filename`、`path` 或 `all`。目录索引未就绪时，省略范围可能只查主字段。
- 有参考录音或片段、想找近似声音时，使用 `audiolib-explorer` 的 `agent audio_find_similar`。这里的 `keyword` 按命中词比例加分，不会强制包含或排除。用户指定的必选词和排除项需要另行核对。
- `agent index` 可交叉查看目录和音效库，`agent theme` 查收藏标签。按指定收藏检索时，若当前版本支持，用同来源的 `filters.design_theme_id`。普通标签用 `filters.include_tags` / `exclude_tags`。收藏和评分仅供参考。选库时默认将 `0.0` 和 `null` 都视为未评分，不加权、不降级。

旧版 CLI 明确不支持 `agent` 或缺少 `search` 操作时，按[旧版查库说明](references/output-contract.md#旧版查库)处理。遇到权限、库或索引错误时报告原因，保留用户指定的来源和范围。

按需参考[检索技巧](references/search-techniques.md)或[建议格式](references/output-contract.md)。仅需追溯词条或核对 UCS 时查[来源](references/sources.md)。
