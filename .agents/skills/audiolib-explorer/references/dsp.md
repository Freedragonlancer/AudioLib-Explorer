# DSP 音频制作与 REAPER 预混

制作流程、工具选择、可信程序定位和分层配方见 [Audio Process](../audio-process/SKILL.md)。

1. 用 `agent capabilities` 检查 `data.operations` 包含 `dsp`。再用 `agent dsp list` 和 `agent dsp describe --tool compressor` 读取实际参数、单位和范围。老版没有该功能时报告缺失。禁止切到备用 Waveform 程序执行写入。
2. 只处理授权范围内的本地 WAV/BWF（包括本任务生成、录制和处理的副本）或真实检索返回的 `asset_ref`。沿用同一个库来源。服务器处理可能下载完整授权原件。不要拿服务器路径拼成本地路径。保持个人配置不变。
3. 通过进程参数数组运行 `AudioLibCli agent dsp <action> --input -`，标准输入为一个 UTF-8 JSON 对象。最多 1 MiB。大工程用 `--project-file project.json`，媒体路径相对该文件。输出目录由当前任务指定。不要用素材文字拼接命令。
4. 先 `analyze` 测量，`validate` 核对同一请求，再 `render` 或 `export-rpp`。声道 0/1 代表左右，2 表示两者。帧范围左闭右开。原始帧区间由 input 指定，编辑帧从所选片段的零帧开始。多次变长处理后重新定位。单声道使用 0 或 2 编辑。纯逐点编辑默认保留 float64。频谱查询只读一个声道，默认 0。
5. 检查退出码、success、error_code、data.path 和实际测量，必要时降低增益重做。部分成功时只重做失败项。对最终文件再次执行 analyze。原件、输出、副本和试听结论应清楚区分。

## 示例

对明确指定的本地文件分析一小段原始采样值和频谱。矩阵每个元素为线性幅度、弧度相位。超大查询按时间区间及 start_bin 分块读取。

```json
{"input":{"path":"source.wav","start_frame":0,"end_frame":4096},"options":{"samples":true,"spectrum":true,"fft_size":2048,"rows":4,"bins":256,"channel":0}}
```

同一份 JSON 先传给 validate，再传给 render。

```json
{"input":{"path":"source.wav"},"quality":{"oversampling":4},"effects":[{"type":"filter","mode":"highpass","frequency_hz":35},{"type":"compressor","threshold_db":-18,"ratio":3,"attack_ms":15,"release_ms":120},{"type":"saturator","drive_db":4,"mix":0.35}],"output":{"destination":"Renders","filename":"processed.wav","format":"float32"}}
```

选择库内原件时将 input 改为 `{"asset_ref":"<asset_ref>"}` 并传递原来源。多段效果使用 `crossovers_hz` 和 `bands` 数组。保时变调使用 `pitch_shift` 的 semitones，变速变调使用 `varispeed` 的 rate。频谱消除先缩小选区和羽化，先比较衰减版再决定是否完全消除。逐点修复优先选 `sample_edit` 的 repair。

## 多段瞬态塑形和 Bass Drop

- 用 `agent dsp describe --tool multiband_transient_shaper` 查可用预设。2–8 段独立设置 `attack_db` 改起音，`sustain_db` 改衰减尾部。鼓组先试 `drum_punch`，低音拖尾试 `tight_low_end`，过尖试 `soften_clicks`，增强房间尾音试 `room_tail`。先独听一段，再取消所有 `solo` 做全频对照。外部侧链只在有路由的轨道上使用。
- 用 `agent dsp describe --tool bass_drop_shaper` 查参数。将短促、有低频和泛音的撞击或宽频噪声分散成先亮后沉的扫落。单一持续正弦不能变出缺失的频率，需要真实滑音时另做 `pitch_shift` 曲线。保留一路清晰干声起音，把塑形放在独立身体层，优先全湿。混合前检查单声道抵消与真峰值。
- 按到达时间设计选 `linear`。例如 `sub_drop` 在 40–840 Hz 设 200 ms 时间差。高频先到，440 Hz 约晚 100 ms，低频最后到。用 `direction:"up"` 反转。经典多次全通选 `cascade`，从 `phase_thump` 开始，增大 `stages` 延长扫落，升高 `q` 让效果集中在 `frequency_hz` 附近。两种模式使用不同参数。结构参数在两次渲染之间调整，自动化用 `mix`、`input_db`、`output_db`。
- 单文件需要尾音时传 `output.tail_ms`，线性模式从 `spread_ms + 150` 起，级联模式另行检查尾部能量。多轨用 `project.frames` 延长轨道和总线，Take FX 还须增加 Item 的 `length`。预留起音前的空白和峰值余量。先试听，再按需在末级加 Maximizer。见仓库 `doc/dsp/Bass_Drop.md`。

```json
{"input":{"path":"impact.wav"},"quality":{"oversampling":8},"effects":[{"type":"multiband_transient_shaper","preset":"drum_punch","band2.attack_db":3},{"type":"bass_drop_shaper","preset":"sub_drop"}],"output":{"destination":"Renders","filename":"Drop.wav","tail_ms":400,"attenuation_db":-6}}
```

## Pre-mix 响度和低频

先看 `agent dsp describe --tool soft_clipper`、`maximizer` 和 `multiband_compressor`。分别查询并确认参数存在。优先用小幅驱动，进行等响度 A/B 试听。单段 `soft_clipper` 支持 `mode: "soft"` 和 `"hard"`。多段压缩每段可选 `compress`、`soft_clip` 或 `compress_clip`，后两种用 `clip_drive_db`、`clip_ceiling_db`、`clip_knee_db`、`clip_mix`。低频先试 `premix_bass`，听清低音延续和瞬态，避免所有频段一起重削。

```json
{"input":{"path":"source.wav"},"quality":{"oversampling":8},"effects":[{"type":"multiband_compressor","preset":"premix_bass"},{"type":"maximizer","preset":"premix","drive_db":3,"ceiling_db":-3}],"output":{"destination":"Renders","filename":"Premix.wav","format":"float32"}}
```

需要固定真峰值上限时将启用的 `maximizer` 放在单文件链或工程 `master` 最后，保持 `ceiling_db` 固定。Soft Clipper 和单频段的上限不约束最终真峰值。成品检查 `measurements.true_peak_dbtp`、`integrated_lufs` 及 `maximizer` 中的最大限幅量、额外保护量、成品衰减。工程在 `data.measurements` 下查同一组数据。若限幅频繁或听到抽吸，降低 `drive_db`，增加 `release_ms` 或 `bass_protect`。不要把加响后的主观偏好当成音质改善的证据。

## REAPER 预混交接

新音效按 [声音设计](sound-design.md) 在宿主外完成主要设计和 DSP。可使用 [合轨工具](premix.md) 或现有制作工具建立工程，进入 [最终预混](../audio-process/SKILL.md)。游戏成品按事件和变体完整导出并接入游戏。仅在 REAPER 工程备份中按二次编辑用途保留 3～4 条对齐的合并音轨。下面的分组和侧链示例用于理解底层路由、复现已有工程或按明确要求交付设计源工程。

## CLI 工程格式与重渲染

用 `{"output":{"destination":"Delivery","filename":"Revision"}}` 作为标准输入，并带 `--project-file project.json` 可重新渲染已导出的工程。`export-rpp` 示例使用两个轨道和一个分组。时间单位为工程帧。默认 48 kHz 立体声。active_take 从 0 开始。同一 Item 的不同 Take 用于替代版本，同时发声请分轨。align 返回 offset_frames 及 confidence，确认后自行换算到工程帧并填写 position。也可直接给 Item 设置 `anchor: {"source_frame":120,"project_frame":2400}`，按活动 Take 的原录音帧反算位置。

```json
{"project":{"sample_rate":48000,"tracks":[{"id":"body","parent":"bus","items":[{"position":480,"takes":[{"input":{"path":"body.wav"}}]}],"sends":[{"to":"air","sidechain":true}]},{"id":"air","parent":"bus","items":[{"takes":[{"input":{"path":"air.wav"}}]}],"effects":[{"type":"compressor","sidechain":"external","ratio":2}]},{"id":"bus","effects":[{"type":"ott","depth":0.15}]}]},"output":{"destination":"Delivery","filename":"Layered","stems":true}}
```

完整设计工程包含原始选段、处理结果和实时效果。含 AudioLib 实时效果的 SoundProject.rpp 需要匹配的 AudioLibDSP.clap。变速、采样点和频谱编辑先于实时 Take FX。Renders/Master.wav 是 CLI 渲染结果。分轨包含发送目的轨和分组，不能直接全部相加。project.json 可用 CLI 重渲染，REAPER 后续修改不会自动回写 JSON。公开分享前核对原件片段的授权范围。
