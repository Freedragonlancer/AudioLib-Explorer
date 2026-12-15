# 从描述到素材

`folder_rating` 和 `album_rating` 分别是目录和专辑的质量评分。相关性接近时，优先试听评分较高的候选，保留未评分素材。用户提出评分任务时，可按 [CLI API](cli-api.md) 用 `agent rate` 更新评分。

要限定在侧栏「音效库」显示的专辑，使用 `agent index --album-kind metadata`。同名的 `folder` 分组来自缺少内嵌专辑信息的素材，不要混用其 ID 和评分。

大库检索先看 capabilities。有 `index` 时，可用 `agent index "door" --path "Foley" --album-name "Studio"` 交叉查看目录、音效库和命中数，条件可省略。用 `--depth 1` 总览，再用 `--folder <folder_id> --depth 1` 下钻。按需求选择 groups 中的范围，将该项 search 对象原样交给同来源的 `agent search --input -`。浏览时若未给关键词，补上 query 数组。评分范围为 0.0 到 10.0，`null` 表示未评。检索时只读取评分。

声音事件、动作、材质、空间与距离是独立线索。明确找成品时优先检索成品。创作新音效时按[声源选择](source-selection.md)把缺少的动作、介质和表演拆为独立短词组，成品可用来对照。可执行 `agent suggest "科幻爆炸" --engine offline --layers` 查内置词表、配方和 UCS。离线无匹配时自行组词。若明确要求软件参与检索，运行 `agent ai-search "科幻爆炸" --engine offline --layers` 或指定 configured。一次生成即可，不自动重试付费调用。

普通搜索示例 `AudioLibCli agent search --query "ice crack" --query "ice break" --limit 12`。复杂请求通过 `agent search --input -` 传入以下结构。

```json
{"queries":[{"text":"ice magic"},{"text":"ice crack","kind":"layer","layer":"冰裂"},{"text":"energy charge","kind":"layer","layer":"蓄力"},{"text":"crystal shimmer","kind":"layer","layer":"尾音"}],"filters":{"type":"wav","duration_max":8},"limit":20}
```

- 每组普通词为 AND，最多 12 组，每条最多 500 字符。不要使用引号、布尔表达式或通配符。不同拼写和同义词分别查。英文可匹配片段，wind 也可能命中 window。
- 默认范围 all 搜文件名、Metadata 和已索引的目录。索引未就绪时，省略 scope 仍可搜主字段。main 只查文件名和 Metadata，filename 只查文件名，path 只查目录。默认 wav 包括 BWF，显式 type=all 可查其他格式。排除标签只针对库标签，无法保证排除某种声音。
- results 是轮流合并并去重的候选，matched_queries 是 groups 的零基序号。分层数量不足时检查对应组的 asset_refs，用 info 查看细节或单独续查该组。total_count_exact 为 false 表示下界。按组将 next_cursor 传给 search 的 `--cursor` 或增加 offset，保持原条件和页大小。若返回 STALE_CURSOR，重新检索。
- 零命中先去修饰词，再换同义词，再拆素材层。最多三轮，保留声源、硬筛选和用户所选范围。标明设计替代层，勿冒充原始声源。
