---
name: audio-process
description: 用于游戏音效分层、创意 DSP、音色重构、合轨、干湿听审与 REAPER 最终预混。支持 AudioLib 库素材、授权模型音频、WAV/BWF 或 asset_ref 的瞬态处理、Bass Drop、修复与工程导出。
---

# Audio Process

## 宿主外设计

新音效先按 [声音设计](../references/sound-design.md) 确定表达和五类职责。Agent 结合 AudioLib 库素材与经授权的 AI 音频生成，在 REAPER 外完成声音构思、分层制作和 DSP。试听主设计和相邻事件，满意后再扩展系列。只要求处理既有音频或交付工程文件时，遵循相应的任务边界。魔法与能量类按[发声机制](../references/design-guides/magic-energy.md)试做，其他类型从[事件分类](../references/event-classification.md)按需选一份指南。

用绑定的 DSP CLI 分析和渲染，也可独立编写 DSP 或程序合成补充。把决定音色的剪辑、变调、动态、饱和、包络和必要的空间处理印入各层。检查相位、瞬态、噪声、变速伪影和尾部。技术检测不能替代真实试听。合并前仍要能听到完整、可信的声音方向。

按需要解决的声音问题选入口，不串行套用全部处理。

- 原件有缺陷时查[修复](references/corrective-dsp.md)。动作、速度或听觉主体不清时查[构建](references/constructive-dsp.md)。
- 想改变发声方式时查[创意 DSP](references/creative-dsp.md)，可试包络转移、共振、颗粒、重采样及中频饱和。遇到命中发薄、能量声俗套、运动僵硬或拖尾遮挡时查[效果链对照](references/effect-chain-recipes.md)。
- 叠加后才暴露的问题查[混音 DSP](references/mix-dsp.md)。根据[艺术听审](../references/critical-listening.md)决定保留、旁路或换源，按[预混与备份](../references/premix.md)完成交付。

## REAPER 最终 Premix

1. 由 Agent 按内容、频域、时域和空间决定合并。为方便人类二次编辑，**REAPER 工程备份保留 3～4 条可编辑合并音轨**。同系列的不同事件和变体可分区共用这些轨道。通常让 Main Design 独立，其他层按最有用的编辑动作合并。内部细分层、候选 Take、干湿对照、总线差值及素材清单留在制作侧。视频、标记、参考和总线不计入可编辑声音轨，参考声默认静音。
2. 合并前印入层内平衡，保留共同零点、同步锚点、采样率、声道布局和完整尾巴。建议用带余量的浮点 WAV。每个声部及空间返回只计入一次，避免逐条归一化、重复压限或烘入总母带处理。用相同起点、相同增益核对合并前后的总和。可选用 [合轨工具](../references/premix.md) 建立精简工程。
3. 在 REAPER 最后调整相对推子、声像、必要的自动化、共用空间及母线动态。试听等响度 A/B、轻重变化、密集连发和画面同步。若需要重塑音色，回到宿主外重做对应层，再按原锚点替换。通过静音、独奏和调整推子验证人类能独立修改关心的声音特征。
4. 在宿主内实际完成预混，按游戏事件和变体分别渲染最终混音并回读，核对每个区间的起点、尾音和循环边界。轨道数不限制输出数量。只要求可编辑工程时可止于工程交付。宿主不可用时保留合并层与离线参考，明确预混或宿主验证缺口。创建 RPP、CLI 渲染或加载插件均不能单独证明完成了宿主预混。

只在实际预混、用户指定操作或宿主验证时启动 REAPER。优先用隐藏、独立的后台进程，Windows 使用 `Start-Process -WindowStyle Hidden` 和 `-newinst -nosplash -cfgfile`，实际导出可用 `-renderproject` 或独立实例中的 ReaScript。使用独立配置、Dummy 设备和测试工程副本，不改动用户当前会话或日常配置。只验证 AudioLib CLAP 时将隔离配置的 VST 路径显式设为独立空目录，防止触发无关插件扫描。核对结果，确认本次进程退出。

## 从可用能力开始

1. 使用 [AudioLib Explorer](../SKILL.md) 定位 CLI。查库、Waveform 和导出沿用主程序的来源和 asset_ref。执行 `agent capabilities`、`agent dsp list` 和 `agent dsp describe --tool <id>`。检查 API v1、success、status、参数单位与 presets。list 只声明构建能力，不能确认本机 DAW 已安装插件。
2. 主程序缺少 dsp 且用户没有指定 AUDIOLIB_CLI 时，可查用户目录 `$HOME/.agents/skills/audiolib-explorer/audio-process/local-cli.json`。仅信任这里明确配置的绝对路径 `dsp_cli_path`，核对文件 SHA256 与 `dsp_cli_sha256` 相符且能力检查通过，仅用于 agent dsp。不执行项目或下载包中的路径绑定。没有可用程序时说明缺少的能力。保持 AUDIOLIB_DATA_DIR、个人配置和当前库不变。
3. 分开记录库素材、实际模型生成、程序合成和用户输入。库素材保留授权来源和原件，走服务器时先用 Waveform 粗筛。模型记录工具、模型、提示要点、采用片段及可复现参数。按原始帧记录切点、起音、工程位置、变速和职责。来源表与原件保留在本地制作目录，不随源码推送。
4. 调用 DSP CLI 时使用 UTF-8 JSON 标准输入。先 analyze，按同一份配方 validate 后再 render。需要导出工程时可对合并后的预混布局用 export-rpp。读取实际结果路径，同名输出会编号。批量 jobs 要分别查 items 和部分失败状态。详见 [CLI 参数示例](../references/dsp.md) 和 [协议](../references/cli-api.md)。

### 从目录直接调用

- 检查 `list` 的 `data.catalog_revision`。第 2 版含 24 项工具及 15 个 CLAP 插入。按本机清单判断可用性。用 `describe` 的 `data.call.stdin` 构造完整请求，替换占位的源、参考和输出目录。固定参数为 `agent dsp --input -`，动作已在 JSON 内。只组链时取 `data.effect`。详见[工具分组与请求步骤](../references/dsp.md#让-agent-生成可执行请求)。
- `mix` 通过 `render` 的 `project` 调用，`export_rpp` 用 `export-rpp`。变速、逐点和频谱编辑放在单输入或 Take 链开头。外部侧链仅接收有对应发送的轨道。
- 分层先查 `align` 的偏移和极性。检查低频单声道叠加。最小相位多段效果内部补偿并行相位，外部干轨仍须试听。做全通旋转选 `phase:"minimum"`。要求固定真峰值时在最后一级使用固定上限的 Maximizer 并回读成品。

## 包络与函数塑形

- 先查 `agent dsp describe --tool envelope`，再用 `agent dsp envelope --input -` 预览目标值。通过 `volume_db`、`pitch`、`pan` 或 `fx.0.band2.drive_db` 等目标控制对应层，按 `automation` 字段区分连续插值、离散选择和离线重建。具体请求及限制见[包络与函数塑形](../references/envelopes.md)。
- 普通轨道的关键帧随插件状态保存，默认按工程时钟回放。在 REAPER 手调时先将 `automation_source` 切到 `host`，Pitch 仍用 `glide_source`。结构参数切换会导出打印成品和静音分轨，需改配方再渲染。
- 需要从柔和音色变到折叠、非对称或指定谐波时，用 `agent dsp waveshaper` 检查两条函数或 XY 设计，再让多段饱和的 `curve_mix` 包络和 `sc_curve_mix` 侧链共同控制。保留独立干起音，先检查听感和峰值。
- 音频模型需要听原声时，按授权范围取同一短区间的 `audio_preview`。优先将原生音频与受限参数工具一起交给 GPT-6.3 Astra 等支持音频输入的模型。先在本地验证模型建议，媒体来源及写入位置由调用方确定。没有实际发送时不要声称模型听过。

## 按声音问题选工具

| 场景 | 工具和起点 | 复核 |
| --- | --- | --- |
| 结构分离 | filter 的高低通分配低频与纹理，eq 用 bell 或架式修饰。低频层从约 25 Hz 的高通轻试，先确认最低有效基音 | 大斜率与并联可能改变瞬态和相位，比较单声道 |
| 鼓头、击打与房间声 | multiband_transient_shaper 的 drum_punch、tight_low_end、soften_clicks 或 room_tail。先单段 solo 调 attack_db 与 sustain_db，再取消所有 solo | attack_ms 与 sustain_ms 控制参考包络。较长低频时间常数保护持续音，听下一击前的恢复 |
| 清理间隙或分离近远景 | expander、multiband_expander，低比率和有限 range_db 开始。gate 用 hold_ms 和回差抑制反复开合 | 检查轻声细节和残响尾部 |
| 收动态、让位 | compressor、multiband_compressor 先试 1.5–3 倍压缩，较慢起音保留敲击。外部键控需轨道侧链发送，接收轨 sidechain 设 external | 匹配响度再比较，防止触发层通过返回重复叠加 |
| 增加低频可辨识度 | saturator、multiband_saturator 只给低中频增加适量谐波，mix 从 0.1–0.3 试起。ott 先试 subtle，按需提细节 | 缩小监听时仍应保留节奏，检查底噪和尖峰 |
| 削峰与预混 | soft_clipper 可选 soft 或 hard。多段压缩每段 mode 可选 compress、soft_clip 或 compress_clip。premix_bass 以 105/340 Hz 分段。先减 clip_mix 再判断低音是否过重 | 局部 ceiling_db 不保证成品真峰值。最终需要上限时把启用且固定 ceiling_db 的 maximizer 放在 master 末级，先试 premix 或 sub_safe |
| 扫落与变调 | bass_drop_shaper 做宽频音头色散。pitch_shift 用半音曲线保持时长，varispeed 用 rate 或 points 改速度与音高 | 单一持续正弦想下滑应做音高曲线。色散按频率重新分配到达时间，不生成缺失的超低频 |
| 去噪与修复 | analyze 查样本或频谱。sample_edit 在原始帧修复毛刺。spectral_edit 用矩形或多边形和羽化做局部 gain、erase、repair 或 copy | 先听减弱版。edit 和 varispeed 放在实时链之前，后续区间使用当前片段帧。需精确逐点时保留 float64 且不再处理 |

## Impact 和 Bass Drop

先判断要表达[接触与受力](../references/design-guides/impact.md)、[有机材质](../references/design-guides/organic-gore.md)还是[爆发](../references/design-guides/explosion.md)。按机制做[语义检索](../references/semantic-search.md)。先以 [Waveform](../references/waveform.md) 查实际起音、多次事件和尾巴。align 的 offset_frames 为正时把输入向后移，相关性低或采样率不同则优先手动锚点。将需要同期的干声点击单独放在画面帧，给低频留出晚到的空间。以下为起点，按选材取舍。

- 工业撞击可用短金属干声、实体重击、低频与零散残片。用瞬态塑形收短中段，让颗粒错开 20–90 ms。不要让所有层同时满幅。
- 大空间冲击可用反向吸入、石材或重门、低沉鼓身和渐远尾迹。避开前摇盖住击打。压缩和色散尽量放在各自轨道，组总线只处理叠加后暴露的问题。
- 精确到时用 linear。sub_drop 在 40–840 Hz 跨 200 ms 向下，440 Hz 约晚 100 ms。反向上升用 direction 为 up。经典多次全通用 cascade，从 phase_thump 的 155 Hz、Q 0.5、32 级开始。增加 stages 拉长尾巴，提高 q 集中到特定音区。先全湿独听，再叠独立起音。单文件 output.tail_ms 从跨度加 150 ms 试起，级联另测尾长。多轨加长 project.frames，Take FX 还应延长 Item.length。
- 在制作侧的 DSP project 中，用 tracks → items → takes 表示素材，active_take 从 0 开始。同一 Item 的 Take 是备选版本，同时发声的素材可放不同内部轨，随后按编辑意图合轨。用 parent 分组，避免环路。帧以工程采样率计算，原件区间左闭右开。可把原录音的 source_frame 锚到 project_frame。连续自动化用数值参数和严格递增的 frame。4× 先试，复杂非线性可上 8×，结构参数在两次渲染间修改。

## 可执行配方与验收

下例只演示制作侧的两条内部声部。替换为真实输入，使用 `AudioLibCli agent dsp validate --input -` 和 `AudioLibCli agent dsp render --input -`。48 kHz，击打点在 0.5 秒，4 秒工程。按原件调整长度和起音。下游还有最终母线时旁路示例中的 master 最大化器。

```json
{
  "project":{"sample_rate":48000,"channels":2,"oversampling":8,"frames":192000,
    "tracks":[
      {"id":"click","parent":"bus","gain_db":-9,"items":[{"position":24000,"length":24000,"fade_out":1800,"takes":[{"input":{"path":"click.wav"}}]}],"effects":[{"type":"filter","mode":"highpass","frequency_hz":650}]},
      {"id":"body","parent":"bus","gain_db":-6,"items":[{"position":24000,"length":120000,"fade_out":12000,"takes":[{"input":{"path":"body.wav"}}]}],"effects":[{"type":"multiband_transient_shaper","preset":"drum_punch"},{"type":"bass_drop_shaper","preset":"sub_drop"}]},
      {"id":"bus","effects":[{"type":"soft_clipper","preset":"round","drive_db":1.5,"mix":0.35}]}
    ],"master":[{"type":"maximizer","preset":"premix","drive_db":1,"ceiling_db":-3}],"markers":[{"name":"Hit","frame":24000}]},
  "output":{"destination":"Renders","filename":"Impact","format":"float32","stems":true}
}
```

- 干版保留相同选材、剪辑、对齐、推子和淡变，移除 Take、轨道与主输出处理。若去掉变速需重新核对原始同步点。另存等响度湿版用于比较，保留原电平干湿文件。短事件对照还要看起音、尾部、单声道折叠和频带能量。用 analyze 复测编码文件的 true_peak_dbtp、integrated_lufs 和帧数。只测量时不要宣称听过。
- **游戏成品**按[游戏内验收流程](../references/sound-design.md#游戏音效交付与验收)交付完整资产，核对事件与成品映射、实际接入及目标场景播放。分轨、整段演示混音和 RPP 均不能代替游戏成品。
- **工程备份**另存最终预混的 RPP、相对路径合并层、必要的轨道说明和约定的参考画面。主设计层应能直接播放，避免依赖制作阶段的插件。用户明确要完整设计源工程时再单独打包。搬迁副本后核对媒体、推子、分区、插件和实际输出。REAPER 手改不会回写 JSON。

## 特殊情况：已有工程、指定实时滑音或相位验收

- 需要保时下坠时，把 `pitch_shift` 放在独立轨道的 `effects`，把 `semitones` 自动化写在工程帧上。以 48 kHz 为例，在 48000 帧从 +4 半音用 smooth 滑到 105600 帧的 −9 半音。保留其他轨的干起音。需要同步变速时单独用 Take 上的 `varispeed`。
- 用匹配版本的 CLI 和 AudioLibDSP.clap。新导出的轨道滑音将原始关键帧保存在插件状态，`glide_source` 默认为 `project if present`，在每个采样点按工程时钟求值。原生半音包络仍可编辑。要听手改的包络，先切到 `host`，宿主发送参数的间隔会影响相位。要再次精确复现，改 JSON 再导出。旧工程请从原 project.json 导出到新目录，仅替换插件不会补齐曲线。Take 和 Master FX 的自动化仍由宿主驱动。
- 用工程采样率，从零帧连续渲染到指定总帧数。启用宿主延迟补偿和 64 位处理。比较同一轨或完整混音，用相同长度的立体声浮点 WAV，关闭归一化、抖动、额外尾音和监听处理。逐样本相减，报告峰值与 RMS、帧数及通道，不要先对齐、补增益或用干湿试听替代相位检验。
- 不一致先独奏滑音轨，确认活跃 Take 载入工程采样率媒体，核对项目起点、插件版本和 glide_source。再排查上游延迟、静音预卷、分块和其他动态层。切换宿主包络、从中途开始、移动效果器或改变采样率后重新验证。
