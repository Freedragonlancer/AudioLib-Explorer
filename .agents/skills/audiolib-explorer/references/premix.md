# 从制作分层到 REAPER Premix

[prepare_premix.py](../audio-process/scripts/prepare_premix.py) 是可选的合轨工具。它执行 Agent 已经听审决定的分组，用相对路径生成预混起始工程。工程中的 3～4 条合并音轨用于保留可编辑备份。工具不自动选材、生成声音、替人判断艺术效果或完成最终预混。

## 预混的判断顺序

先用真实游戏间隔排一次相邻事件或导入静音参考视频，确认要突出什么。工具的分区间隔只用于独立导出。先做相对推子平衡，确认主动作、材质和空间各有位置，再按需做声像、自动化、共用返回和[总线动态](../audio-process/references/mix-dsp.md)。有意的力度差应保留，避免逐样本归一化。

用[艺术听审](critical-listening.md)比较母线旁路与启用版、低音量与原音量、单发与最密连发。关掉空间仍应保留需要的信息。音色有误回到设计层，只有叠加出问题再调预混。按[编辑需要](layer-design.md)分组，例如运动主导时保留独立位移控制，接触主导时让触点与身体可分别回调。简单事件可与同组变体共用备份轨道，避免为填满推子增加声部。

若单个事件只有一段完整的表演，先考虑与系列中其他事件共用推子，或在有编辑价值的转折处拆分并复核合成结果。不要为了通过合轨工具而复制输入、补静音文件或强行叠加。精简工程里可以保留供人类后续编辑的空轨，注明实际有声的部分。下方可选工具要求整组事件用到每条推子，只适用于有相应合并声部的布局。

## 准备

将设计完成的内部声部印成 WAV。保留层内音色、相对增益、时序、必要的空间返回和峰值余量。整个工程使用相同采样率和单声道或立体声布局。同一事件的所有输入从同一零点开始，帧数相同，必要时前后补静音，避免截断尾巴。不同事件长度可以不同。只加入相互独立的声部，避免同一声音和它的分组总线被重复计入。

用 UTF-8 JSON 保存布局。groups 的键是人类看到的推子名，按书写顺序排轨。标签对应 [五类声音职责](layer-design.md)，依次为 `main`、`whoosh`、`power_texture`、`transient_sweetener`、`tail`。把服务同一编辑动作的声音合并，保留至少一个主体。例子中点睛音跟随主体，风、力度和空间可以分别修改。

```json
{
  "groups": {
    "Main Design": ["main", "transient_sweetener"],
    "Whoosh": ["whoosh"],
    "Power and Texture": ["power_texture"],
    "Tail": ["tail"]
  },
  "gap_ms": 350,
  "events": [
    {
      "name": "Release 01",
      "tracks": {
        "Main Design": [
          {"path": "prints/body.wav", "role": "main"},
          {"path": "prints/detail.wav", "role": "transient_sweetener"}
        ],
        "Whoosh": [{"path": "prints/motion.wav", "role": "whoosh"}],
        "Power and Texture": [
          {"path": "prints/weight.wav", "role": "power_texture"},
          {"path": "prints/grain.wav", "role": "power_texture"}
        ],
        "Tail": [{"path": "prints/space.wav", "role": "tail"}]
      }
    }
  ]
}
```

使用清单所在目录内的相对路径，避免使用未清理的素材元数据作为名称。同系列多个变体追加到 events，工具按区间排列，复用同一组推子。某事件缺少某个次要声部时省略对应键。做三轨时，按编辑意图合并或省略一组，同步修改 groups 和 tracks。若不同事件的编辑意图冲突，分成不同的精简布局。

新清单在各素材上标 `role`，写主要职责并与所在组的允许标签对应。每个事件都要有实际声明为 `main` 的输入且其求和非静音。同一事件内避免混用对象和旧式路径字符串。旧清单仍可导出，报告中 `main_source_check` 为 `unverified`。`nonzero_tagged_sum` 只证明标记为主设计的信号存在，无法判断是否标对、能否听见或是否有个性。

## 执行与核对

需要 Python 3.10+、NumPy 和 SoundFile。从技能根目录运行，第二个参数用新的输出目录。

```powershell
python audio-process/scripts/prepare_premix.py "Session/layout.json" "Session/Premix"
```

工具以浮点求和，保留原增益，不加效果。输出仅含 Premix.rpp、Layers 下的分组 WAV 和 Layout.json。每个事件在同一组轨道上各放一段媒体。报告记录帧位置、分组、采样峰值和回读求和残差。若提示余量不足，回到设计侧调整增益再用新目录输出。采样峰值与真峰值应分别检查。

在 REAPER 中按上述原则完成最终预混。逐组静音或调整推子，检查能否单独改动所需特征。按需加入画面与静音参考。留足效果尾部和渲染预卷，检查相邻区域没有串音。持续声单独按[循环指南](design-guides/loop.md)做稳态渲染。按事件与变体导出独立成品，核对[游戏音效交付与验收](sound-design.md#游戏音效交付与验收)。

另存与游戏成品对应的最终预混工程作为备份，保留推子、自动化、分区及相对路径媒体。检查搬迁副本能否重开和单独重导指定变体。工具生成的初始工程不能替代这份备份。
