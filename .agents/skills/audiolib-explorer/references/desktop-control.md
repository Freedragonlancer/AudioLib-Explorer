# 桌面控制

只有用户要求展示、选中、试听或使用当前界面条件时才联动。先用 `agent desktop context` 确认 `data.source_key` 和 `data.active_view`。`selected` 是详情素材，`selection` 是播放器实际 Waveform 选区；两者可来自不同文件。桌面未运行时使用无界面搜索和指定区间导出，说明依赖桌面的步骤尚未完成。

- `text` 和 `ai` 下，`request` 是已执行的文本检索条件，不含尚未提交的 AI 描述。旧桌面缺少 `active_view` 时，无法从 `request` 推断前台是否为以声搜声。
- `similarity` 下，`request` 仍属于后台文本任务。读 `similarity.channel`（`auto` 表示融合），核对 `busy` 和 `query`。查询进行中先等待，`query=null` 时没有已提交的查询条件。`query.scope`、`prefer`、`keyword`、`options` 来自实际音色检索，`result_scope` 和 `filters` 只作用于已召回结果。`visible_count` 计显示行，`total_files` 计筛选前的不同文件。不要将结果筛选当作原始搜索范围，或把后台文本条件当作前台筛选。
- 上下文不提供参考音路径。复用用户明确指定的素材或选区时，按同一来源传入 `audio_find_similar` 的 `references`。不要把上下文对象直接提交给搜索或建库。匹配页仅支持按素材收藏，不能用后台勾选项代表当前匹配。

- `agent desktop show --query "ice crack" --query "ice magic"` 沿用文本任务条件新建搜索任务，最多提交 8 组。show、select 和带引用的 play 会切回文本任务，可指定来源且须与桌面一致。任务与后台的合并排名不同。
- `agent desktop select --ref <asset_ref>` 选中，`agent playback play --ref <asset_ref>` 试听。可用 status、pause、stop、seek --seconds 2、volume --volume 0.5、audition --pitch -2 --rate 1 --mono --repeat。试听设置不改变导出。
- 查看任务用 `agent desktop job --job-id <id>`。仅可取消仍在生成的模型任务。遇到超时先核实任务状态，避免重复提交。
