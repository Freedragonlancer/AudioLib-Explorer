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

实际传给 `agent search --input -` 时只取可执行字段。直接查用 `{"query":["scifi explosion","energy burst"]}`，标注用途可用 `{"queries":[{"text":"sub boom","kind":"layer","layer":"低频"}]}`。一次最多 12 组。`agent index` 接收单个字符串，如 `{"query":"door","path":"Foley"}`。

`filters.exclude_tags` 只匹配素材标签。文字标签无法保证声音里完全没有某个成分。收藏标签 ID、库引用与评分从实际 CLI 结果获取，只给建议时无需填写。
