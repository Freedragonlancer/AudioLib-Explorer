# 桌面控制

只有用户要求展示、选中、试听或使用当前界面条件时才联动。先用 `agent desktop context` 检查 source_key、request、当前选择及 selection。桌面未运行时使用无界面搜索和指定区间导出，说明依赖桌面的步骤尚未完成。

- `agent desktop show --query "ice crack" --query "ice magic"` 在当前桌面条件下新建搜索任务，最多提交 8 组。只有 show、select 和带引用的 play 可指定来源，且须与桌面一致。任务与后台的合并排名不同。
- `agent desktop select --ref <asset_ref>` 选中，`agent playback play --ref <asset_ref>` 试听。可用 status、pause、stop、seek --seconds 2、volume --volume 0.5、audition --pitch -2 --rate 1 --mono --repeat。试听设置不改变导出。
- 查看任务用 `agent desktop job --job-id <id>`。仅可取消仍在生成的模型任务。遇到超时先核实任务状态，避免重复提交。
