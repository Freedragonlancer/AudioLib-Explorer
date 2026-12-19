# 可选的检索建议格式

需要结构化建议时可沿用以下格式。自主构词时无需填写词表 ID。只有实库查询成功后才把 `executed` 置为 `true`。

```json
{
  "schema_version": 1,
  "intent": "科幻爆炸",
  "queries": [
    {"text":"scifi explosion","purpose":"成品"},
    {"text":"energy burst","purpose":"能量主体"}
  ],
  "layers": [{"role":"低频","queries":["sub boom","bass drop"]}],
  "exclusions": [],
  "executed": false
}
```

## Agent API v1

确认 `agent capabilities` 支持所需操作后，传给 `agent search --input -` 时只取可执行字段。直接查用 `{"query":["scifi explosion","energy burst"]}`，标注用途可用 `{"queries":[{"text":"sub boom","kind":"layer","layer":"低频"}]}`。一次最多 12 组。`agent index` 接收单个字符串，如 `{"query":"door","path":"Foley"}`。

`filters.exclude_tags` 只匹配素材标签。文字标签无法保证声音里完全没有某个成分。收藏标签 ID、库引用与评分从实际 CLI 结果获取，只给建议时无需填写。

## 旧版查库

先用 `AudioLibCli search --help` 确认参数和目标库。可用时每组词单独执行，例如 `AudioLibCli search "ice crack" --limit 12`。旧版没有 `--scope` 时按主字段（文件名和 Metadata）处理，只在该范围满足需求时使用。标签可按帮助用 `--tag` 和 `--exclude-tag`。不要向普通 `search` 传 Agent JSON，或从普通搜索结果推断收藏标签、目录命中或相似度。无法保留指定来源、范围或过滤条件时只给检索建议，并保持 `executed=false`。
