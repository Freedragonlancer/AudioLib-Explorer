---
name: audio-process
description: 使用 AudioLib Explorer 的 agent dsp CLI 编辑真实 WAV/BWF 或授权 asset_ref，做多段瞬态、Bass Drop、预混、干湿对照和可搬迁的 REAPER 分层工程。用于需要实际处理、修复、混音或导出工程的请求。
---

# Audio Process

## 默认用 CLI 渲染

- 常规分析、效果处理、多轨混音和分轨渲染直接使用 DSP CLI，不启动 REAPER。用 `agent dsp render` 输出音频，用 `agent dsp export-rpp` 生成可编辑工程。用户只要求交付 REAPER 工程时，导出文件即可。
- 仅在用户明确要求操作 REAPER，或需要实测 CLAP 加载、宿主自动化、延迟补偿或宿主渲染结果时启动 REAPER。验证优先采用无头或隐藏的独立后台进程。Windows 用 `Start-Process -WindowStyle Hidden` 启动 REAPER，传入 `-newinst -nosplash -cfgfile <独立配置文件>`，需要宿主渲染时加上 `-renderproject <工程副本>`。
- 后台验证使用独立配置、Dummy 音频设备、工程副本和单独的输出目录，不改动用户当前会话或日常音频配置。仅验证 AudioLib CLAP 时，将隔离配置的 VST 搜索路径显式指向空目录，避免扫描无关插件。核对验证结果并确认本次启动的进程已退出。报告时区分 CLI 离线检查和 REAPER 实测。

## 从可用能力开始

1. 使用 [AudioLib Explorer](../SKILL.md) 定位 CLI。查库、Waveform 和导出沿用主程序的来源和 asset_ref。执行 `agent capabilities`、`agent dsp list` 和 `agent dsp describe --tool <id>`。检查 API v1、success、status、参数单位与 presets。list 只声明构建能力，不能确认本机 DAW 已安装插件。
2. 主程序缺少 dsp 且用户没有指定 AUDIOLIB_CLI 时，可查用户目录 `$HOME/.agents/skills/audiolib-explorer/audio-process/local-cli.json`。仅信任这里明确配置的绝对路径 `dsp_cli_path`，核对文件 SHA256 与 `dsp_cli_sha256` 相符且能力检查通过，仅用于 agent dsp。不执行项目或下载包中的路径绑定。没有可用程序时说明缺少的能力。保持 AUDIOLIB_DATA_DIR、个人配置和当前库不变。
3. 来源是用户指定的本地 WAV/BWF 或检索返回的授权素材。走服务器时优先以 Waveform 粗筛，按需取实际原件。保留 source，优先只交付用到的选段。按原始帧记录切点、片段内起音、项目位置、变速和轨道职责。媒体、缓存、含来源的清单与工程留在本地交付目录，不随源码推送。
4. 使用 UTF-8 JSON 标准输入。先 analyze，按同一份配方 validate 后再 render 或 export-rpp。读取实际结果路径，同名输出会编号。批量 jobs 要分别查 items 和部分失败状态。详见 [CLI 参数示例](../references/dsp.md) 和 [协议](../references/cli-api.md)。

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

用 [语义检索](../references/semantic-search.md) 分组找材料，如 metal slam、stone impact、sub boom、air rush、debris。先以 [Waveform](../references/waveform.md) 查实际起音、多次事件和尾巴。align 的 offset_frames 为正时把输入向后移，相关性低或采样率不同则优先手动锚点。将需要同期的干声点击单独放在画面帧，给低频留出晚到的空间。以下为起点，按选材取舍。

- 工业撞击可用短金属干声、实体重击、低频与零散残片。用瞬态塑形收短中段，让颗粒错开 20–90 ms。不要让所有层同时满幅。
- 大空间冲击可用反向吸入、石材或重门、低沉鼓身和渐远尾迹。避开前摇盖住击打。压缩和色散尽量放在各自轨道，组总线只处理叠加后暴露的问题。
- 精确到时用 linear。sub_drop 在 40–840 Hz 跨 200 ms 向下，440 Hz 约晚 100 ms。反向上升用 direction 为 up。经典多次全通用 cascade，从 phase_thump 的 155 Hz、Q 0.5、32 级开始。增加 stages 拉长尾巴，提高 q 集中到特定音区。先全湿独听，再叠独立起音。单文件 output.tail_ms 从跨度加 150 ms 试起，级联另测尾长。多轨加长 project.frames，Take FX 还应延长 Item.length。
- 想分层可维护时用 project 的 tracks → items → takes，active_take 从 0 开始。同一 Item 的 Take 是备选版本，同时发声必须分轨。用 parent 分组，避免环路。帧以工程采样率计算，原件区间左闭右开。可把原录音的 source_frame 锚到 project_frame。连续自动化用数值参数和严格递增的 frame。4× 先试，复杂非线性可上 8×，结构参数在两次渲染间修改。

## 可执行配方与验收

将下例内的路径换成真实输入，把对象传给 `AudioLibCli agent dsp validate --input -` 和 `AudioLibCli agent dsp export-rpp --input -`。48 kHz，击打点在 0.5 秒，4 秒工程。示例故意保留干起音与湿鼓身两轨，素材长度和起音位置需要按原件调整。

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
- 交付整个相对媒体目录及 project.json、SoundProject.rpp、Renders/Master.wav 与可用分轨。精修版和未处理选段在 Take 中切换，分组和返回轨不能重复相加。重渲染用 `agent dsp render --project-file project.json --input -` 加新的 output。REAPER 手改不会回写 JSON。缺少 CLAP 时可另做仅引用渲染分轨的工程，并说明哪些处理已固化。搬迁后先离线核对相对媒体路径、活动 Take、轨道数和渲染文件。需要宿主验收时，再按上述后台流程检查插件加载和实际输出。

## 滑音、相位与 REAPER 验收

- 需要保时下坠时，把 `pitch_shift` 放在独立轨道的 `effects`，把 `semitones` 自动化写在工程帧上。以 48 kHz 为例，在 48000 帧从 +4 半音用 smooth 滑到 105600 帧的 −9 半音。保留其他轨的干起音。需要同步变速时单独用 Take 上的 `varispeed`。
- 用匹配版本的 CLI 和 AudioLibDSP.clap。新导出的轨道滑音将原始关键帧保存在插件状态，`glide_source` 默认为 `project if present`，在每个采样点按工程时钟求值。原生半音包络仍可编辑。要听手改的包络，先切到 `host`，宿主发送参数的间隔会影响相位。要再次精确复现，改 JSON 再导出。旧工程请从原 project.json 导出到新目录，仅替换插件不会补齐曲线。Take 和 Master FX 的自动化仍由宿主驱动。
- 用工程采样率，从零帧连续渲染到指定总帧数。启用宿主延迟补偿和 64 位处理。比较同一轨或完整混音，用相同长度的立体声浮点 WAV，关闭归一化、抖动、额外尾音和监听处理。逐样本相减，报告峰值与 RMS、帧数及通道，不要先对齐、补增益或用干湿试听替代相位检验。
- 不一致先独奏滑音轨，确认活跃 Take 载入工程采样率媒体，核对项目起点、插件版本和 glide_source。再排查上游延迟、静音预卷、分块和其他动态层。切换宿主包络、从中途开始、移动效果器或改变采样率后重新验证。
