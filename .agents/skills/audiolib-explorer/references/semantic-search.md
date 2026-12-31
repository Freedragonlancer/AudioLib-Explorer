# 从描述到素材

用自己的专业判断把需求转成音库里可能出现的表达。可选的[参考提示词](keyword-prompt.md)也能从 `agent describe search` 的 `data.keyword_prompt` 取得。无需调用内置推荐或额外模型。

## 同一句话可以有不同的选词

下面是构思示例，尚未查库或试听。

- 「有人在隔壁把门轻轻带上」如果关键是锁舌扣住的细响，可试 `latch click`。若要让听众感到隔了一堵墙，可从 `muffled door` 或 `distant door close` 找空间感。
- 「夜里的车站空下来」可听听 `platform ambience` 的空间，也可以让 `train recede` 之后留下的安静承担情绪。若指定只能用现场录音，保留这个限制。
- 「一道光被收回掌心」可以从 `energy absorb` 找成品。若更想要细丝收拢的触感，试试 `wire tension` 或 `silk pull`。选择哪条路取决于画面和审美。

用户指定的库、收藏或数值范围放到对应筛选条件。偏好可以影响选材。不能由文字证实的要求留到试听核实。

## 直接查文件

字段或版本不明时用 `agent describe search` 核对。若旧版没有 Agent 搜索接口，查看 `AudioLibCli search --help`。仅在目标库和筛选条件均可保留时逐组执行，例如 `AudioLibCli search "ice crack" --limit 12`。没有 `--scope` 的旧版只查主字段。权限或索引错误需直接说明。

```text
AudioLibCli agent search --query "ice crack" --query "ice break" --limit 12
```

命中太少时可去掉猜测性的修饰词，看看同库文件名和 Metadata 的用词，或换一种[声源](source-selection.md)。若用户指定 `configured` 检索模型，留意描述外发和费用授权。

- 一组词按 AND 匹配，替代词分组。最多 12 组，每组最多 500 字符。英文可匹配片段，`wind` 可能命中 `window`。不使用布尔、引号或通配语法。
- 1.6 起默认 `all` 搜文件名、Metadata 和已索引目录。省略 `scope` 时索引未就绪仍可搜主字段。明确指定 `all` 或 `path` 需要目录索引。`main` 只搜文件名和 Metadata，`filename` 只搜文件名。默认查存在的 WAV/BWF，其他格式可用 `--type all`。
- 对 `agent search --input -`，用 `{"query":["ice crack","ice break"]}` 或 `{"queries":[{"text":"ice crack","kind":"layer","layer":"裂纹"}]}`。结果 `results` 交替合并去重，`matched_queries` 对应 `groups` 的零基序号。需要某组更多候选时看 `asset_refs`，按该组原条件和页大小单独用 `next_cursor` 续查。`total_count_exact=false` 表示下界。

## 收藏标签、星标与素材标签

| 想找什么 | 怎么查 |
| --- | --- |
| 某个收藏标签里的素材 | `agent theme list --source <source>` 取 `data.themes[].id`，再用 `agent theme show --source <source> --id <uuid>`。已有 ID 可直接查。用 `next_offset` 续页，检查 `items[].missing`，沿用 `asset_ref`。含所有格式及缺失记录。 |
| 任意已加星标的素材 | 在 `search` 或 `index` 的 JSON 中加 `"filters":{"favorites_only":true}`。 |
| 用户或源文件里的普通标签 | `"filters":{"include_tags":["wood","dry"],"exclude_tags":["wet"]}`。包含项均需命中，排除项命中任一即剔除。只看标签文本，不能排除所有含某种声音的录音。 |

需要「某个收藏标签里的木门声」时，用同一来源的标签 ID 直接调用 `search`，传 `{"query":["wood door"],"filters":{"design_theme_id":"<uuid>"}}`。先筛选再统计和分页，`index` 也支持。文件格式和可见性限制仍生效。普通标签用 `include_tags`。旧版可用 `describe search` 检查支持情况，缺少该字段时才将同一来源、同一快照的 `theme show` 和 `search` 分页结果按 `asset_ref` 求交，不扩大范围。

## 交叉索引与评分

```text
AudioLibCli agent index "door" --path "Foley" --album-name "Studio"
AudioLibCli agent index --album-kind metadata --depth 1
```

`index` 在同一个数据来源内按目录 × 音效库（专辑）统计，关键词、路径片段、专辑名片段和过滤条件取交集。JSON 的 `query` 是单个字符串。省略 `depth` 看直属目录，`--folder <folder_id> --depth 1` 看下一层。侧栏音效库对应 `album_kind=metadata`，缺少内嵌专辑时按目录推导的分组为 `folder`。同名分组按类型和 ID 区分。

看 `data.groups[].matching_count`，需要更多组时用 `next_offset`。选中一组后，将它的 `search` 对象传给同来源的 `agent search --input -`，保留 `folder`、`direct_only`、`album_id` 和过滤条件。无关键词浏览时补 `"query":["door"]`。不必读完全部分组才能选材。

### 用评分辅助选库

`index` 在 `data.groups` 返回评分，`search` 和 `ai-search` 在 `data.results` 返回评分。`folder_rating` 属于该目录，`album_rating` 属于该专辑。两者独立，不向下继承。

选库时默认将 `0.0` 和 `null` 都视为未评分，不加权、不降级、不排除。仅在评分大于 0 时，可参考它决定先听哪个库，也可完全忽略评分。例如需要近距离干声，未评分的近录可能比高分的大厅录音更合适。CLI 没有评分排序或最低分筛选，选材无需写分。读写详见[CLI 协议](cli-api.md)。
