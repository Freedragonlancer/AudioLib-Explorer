# Agent DSP 调用与 REAPER 工程

本功能从 CLI 运行，不需要启动 AudioLib 桌面。已有发行版未必支持。先在要调用的二进制上执行以下命令。

```powershell
AudioLibCli agent capabilities
AudioLibCli agent dsp list
AudioLibCli agent dsp describe --tool compressor
AudioLibCli agent describe dsp
```

`data.operations` 应含 `dsp`。`list` 给出工具 ID、可用状态、调用动作、CLAP 支持、README 和 Skill 位置。`describe --tool` 给出参数、单位、范围、预设和示例。`status=available` 表示该构建实现了工具，`clap=true` 表示独立插件包包含该效果。清单不检测本机插件安装或音频设备。

- [Audio Process 子技能](../../.agents/skills/audiolib-explorer/audio-process/SKILL.md) 按声音问题提供可选方法，声源、轨数和效果链由 Agent 结合任务决定。CLI 清单通过 `data.process_skill` 返回位置。
- [Agent Skill 入口](../../.agents/skills/audiolib-explorer/SKILL.md) 和 [随 CLI 导出的 DSP 参考](../../.agents/skills/audiolib-explorer/references/dsp.md)
- [Agent CLI API v1](../Rust_Agent_API.md)、[CLAP 安装](CLAP.md) 和 [实测与已知限制](Validation.md)

## 工具状态

目录第 3 版按 `role` 分为合成、分析、设计、离线编辑、插入效果、渲染和工程七组。[工具分组](../../.agents/skills/audiolib-explorer/references/dsp.md#工具分组)列出各组 ID 和调用动作。14 项 `insert` 和 `envelope` 支持 CLAP。另有 3 项离线编辑只能插在单输入或 Take 链开头。`waveshaper` 可预览曲线，实际处理通过多段饱和实现。

| ID | CLI | Windows x64 CLAP | 参数与用途 |
| --- | --- | --- | --- |
| `filter` | 可用 | 可用 | 低通、高通、带通、陷波、全通、钟形、低架、高架、倾斜及带阻。`frequency_hz`、`q`、`gain_db`，高低通 `slope_db_oct` 为 6 的倍数，最大 96 |
| `eq` | 可用 | 可用 | 1–24 段。每段用 `mode` 和滤波参数，`channel` 可为 `stereo/mid/side/left/right` |
| `compressor` | 可用 | 可用 | 峰值或 RMS 检测、软拐点、预读、左右联动、外部侧链 |
| `multiband_compressor` | 可用 | 可用 | 2–8 段独立压缩、软削波、先压后削、补偿增益和旁通 |
| `soft_clipper` | 可用 | 可用 | 软削波、硬削波、可调膝宽和驱动 |
| `maximizer` | 可用 | 可用 | 立体声联动、预读、低频自适应释放和真峰值保护 |
| `multiband_transient_shaper` | 可用 | 可用 | 2–8 段独立起音、衰减、灵敏度、预读、独听和外部侧链 |
| `bass_drop_shaper` | 可用 | 可用 | 线性群延迟扫落与上行、1–128 级二阶全通串联 |
| `expander` | 可用 | 可用 | `downward` 下扩、`upward` 上扩、`gate` 门限及 `hysteresis_db` 回差 |
| `multiband_expander` | 可用 | 可用 | 2–8 段独立扩展或门限 |
| `saturator` | 可用 | 可用 | `soft_clip/asymmetric/tape/tube/symmetric` 五种非线性，驱动、偏置、增益补偿和干湿比 |
| `multiband_saturator` | 可用 | 可用 | 2–8 段独立饱和，XY、自定义函数、双曲线变形及内外侧链 |
| `envelope` | 可用 | 音量与声像 | 检查关键帧，按路径控制整个效果链。保时音高使用 pitch_shift |
| `waveshaper` | 可用 | 集成在多段饱和内 | 本地查询 XY 或函数的传输曲线与正弦谐波 |
| `ott` | 可用 | 可用 | 三段上下行压缩。`depth`、`time` 及每段 `lower_db`、`up_ratio`。独立实现 |
| `pitch_shift` | 可用 | 可用 | 保持时长，±24 半音，可保留共振峰、保护瞬态和滑音 |
| `varispeed` | 可用 | 离线 Take | 0.25–4 倍变速，音高随速度变化 |
| `sample_edit` | 可用 | 离线 Take | 原始采样网格精确编辑 |
| `spectral_edit` | 可用 | 离线 Take | 矩形或多边形选区、羽化、增减益、消除、邻域修复、复制替换 |
| `analyze` / `align` | 可用 | 无 | 原件测量、原始样本、复数频谱查询、对齐建议 |
| `mix` / `render` / `export_rpp` | 可用 | 工程 | `mix` 使用 `render` 的 project 输入。`export_rpp` 对应 CLI 动作 `export-rpp` |

## 离线合成

`synth`、`oscillator`、`wavetable`、`modulation` 和 `resynthesis` 是同一离线引擎的五个入口。工具只提供模板，Agent 自主组合发生器。可对合成干声使用 `analyze` 或 `align`，用 `validate` 检查完整合成与效果链，使用 `render` 或 `export-rpp` 生成成品和工程。详见[可执行请求和字段示例](../../.agents/skills/audiolib-explorer/references/dsp.md#离线合成)。

- `synth.quality` 默认 `ultra`，根据调制目标与深度为整段选择 16×、32× 或 64×。`high` 使用对应倍率的一半，`preview` 使用 4×。普通渲染可用 `synth.oversampling` 单独指定 4、8、16、32、64。外层 `quality.oversampling` 仍控制效果链的 4× 或 8×。超出工作量预算时返回错误，不会自动降低精度。
- 发生器按拓扑顺序传递声像前的单声道信号。控制先取关键帧，再叠加调制。线性 FM 用梯形积分，允许通过零点。锯齿和脉冲分别修正每个跳变，噪声使用固定的 4× 随机序列并插值。周期表采用双精度带限分层和周期插值。公式波形在 Ultra 下以 65536 点计算并检查错位采样误差。极端调制仍可能混叠。
- 录音基频检测在原采样率上比较多个窗口，自动估计失败时可用 `root_hz`。周期抽取使用加窗 sinc，Preview、High、Ultra 分别为 32、64、128 抽头。`alignment` 支持 `original`、`fundamental`、`all`，与旧的 `align` 二选一。波表默认保留相位，重合成默认对齐基频。
- 谐波、相位、公式、采样点可作为帧定义。移除直流，整表峰值超过 1 时统一缩放。频谱变形沿相邻帧的幅度与最短相位差插值。重合成按录音选区内的一个基频截取周期。立体声折叠严重相消时选较强声道。自动估计不稳定时指定 `root_hz`，返回的 `period_correlation` 是周期相关性。此模式提取音色与动态，无法忠实复原所有非周期瞬态。
- 每个合成源限制 1–32 个发生器、每个最多 16 个 Unison 声部、合计最多 128 个声部、128 路调制和 128 条显式包络。每条最多 4096 点。一个源上限 8,388,608 帧，工作量还受采样率、倍率与路由数量限制。单请求最多 64 个合成源，录音读入和生成分别限 16,777,216 帧。按周期打包导出为单声道 float WAV，每周期 2048 点。
- `validate` 在内存合成并核验，不发布文件。工程存放生成的 PCM，保留相对路径和已有实时效果。原始合成参数请保存为独立的输入 JSON，交接时检查录音路径和素材授权。宿主无需合成器插件。可选的音色搜索只返回后续调用参数，不自动建库或上传。

## 让 Agent 生成可执行请求

`agent dsp list` 的 `data.catalog_revision>=2` 表示支持完整样例。按实际 `tools[].id` 选择工具，用 `role`、`action`、`insertable` 和 `writes_files` 判断调用方式。第 3 版有 29 项，其中 15 个可作 CLAP 插入。老版缺少这些字段时，只用其已有文档和已确认的能力。

1. 调用 `agent dsp describe --tool <id>`。保留已核验的 CLI 可执行文件。取 `data.call.stdin` 作为请求模板，替换所有媒体和输出占位符，包含嵌套 Take 和 reference。核对采样率、区间、尾音和写入目录。使用固定参数数组 `["agent","dsp","--input","-"]`，与 `data.call.args` 一致。把整个请求序列化一次写入 stdin。请求已有 `action`，不要再加位置动作。
2. 组链时只提取 `insertable=true` 项的 `data.effect` 放入 `effects`。查看 `placement`、`band_count`、`accepts_external_key` 和 `guidance`。旧字段 `example` 可能只是片段。查询单段可向 `agent dsp describe --tool multiband_saturator --input -` 传 `{"options":{"band":2,"sample_rate":44100}}`。返回全局参数与第 2 段，仍须配置实际段数。频率同时满足参数范围和严格小于 `exclusive_max_hz` 的要求。检查 `multiple_of`、`allowed_values`、`choices`、`automation`。超采样统一在 `quality.oversampling` 设 4 或 8。
3. 对写入请求复制一份，把副本的 `action` 换成 `validate`。成功后将原请求交给同一个 CLI。若使用 `agent dsp render --input -` 这种位置动作写法，移除 JSON 中的 `action`。检查真实输出与测量。只执行离线渲染和导出时无需启动 REAPER。

例如在 PowerShell 7 查询中段驱动参数并准备一份可执行请求。将示例文件名换成已授权素材。若使用多个库，传入原有来源配置。

```powershell
$ErrorActionPreference = 'Stop'
$desc = '{"options":{"band":2,"sample_rate":48000}}' |
    & AudioLibCli agent dsp describe --tool multiband_saturator --input - | ConvertFrom-Json
if (!$desc.success -or !$desc.data.call.stdin) { throw 'Need DSP catalog revision 2' }
$desc.data.parameters | Where-Object name -eq 'band2.drive_db'
$job = $desc.data.call.stdin
$job.input.path = 'source.wav'
$job.output.destination = 'Renders'
foreach ($action in 'validate','render') {
    $job.action = $action
    $r = $job | ConvertTo-Json -Depth 64 -Compress |
        & AudioLibCli agent dsp --input - | ConvertFrom-Json
    if (!$r.success) { throw $r.error }
}
$r.data.path
```

## 第一次渲染

以下命令在 PowerShell 7 中运行，将 `source.wav` 换成用户给出的文件。使用进程参数数组，标准输入为单个 UTF-8 JSON 对象。不要把素材名称或 Metadata 拼接成可执行命令。位置参数给过动作时，JSON 里省略 `action`。

```powershell
$spec = @'
{
  "input": {"path":"source.wav"},
  "quality": {"oversampling":4},
  "effects": [
    {"type":"filter","preset":"rumble"},
    {"type":"eq","bands":[{"mode":"bell","frequency_hz":315,"q":1.2,"gain_db":-2}]},
    {"type":"compressor","preset":"dialogue","ratio":3},
    {"type":"saturator","preset":"warm"}
  ],
  "output": {"destination":"Renders","filename":"Voice.wav","format":"float32","attenuation_db":-3}
}
'@
$spec | AudioLibCli agent dsp validate --input -
if ($LASTEXITCODE -eq 0) {
    $spec | AudioLibCli agent dsp render --input -
}
```

也可把 `input` 改成 `{"asset_ref":"<检索结果中的完整引用>","start_frame":4800,"end_frame":28800}`，保留查库时的 `--source local:<id>`、`--source server:<id>` 或全局 `--database` 选择。显式路径限本地 WAV/BWF，遵循已配置的允许根目录。非 WAV 库内素材用 `agent search --type all` 检索。可解码的压缩素材先用已有解码器导出私有临时选段，FLAC 保留整数精度，有损编码按解码精度处理。服务器使用匹配快照和已授权原件，可能下载完整原件。预览文件和服务器路径不能代替原件。

一次请求用 `input`、`project` 或 `project_file` 之一。`validate` 会打开媒体并试算离线编辑，检查参数、边界和路由，不发布音频。文件可写性、剩余空间、整数超限和最终音质以实际渲染为准。`render` 支持 `{"jobs":[...]}`，1–100 个独立任务共用同一来源。任务内省略 `source` 和 `action`。失败检查 `success`、`error_code` 和 `data.items`。退出码 0 表示成功，2 表示输入无效，3 表示部分成功，1 表示其他失败。部分成功时已完成的文件会保留。

### 时间轴与音质

- 所有帧从 0 起，区间左闭右开。`input` 用原件帧，编辑用当前片段帧。离线编辑按列表顺序执行，遇到变速后，后续编辑用变速后的位置。单文件与 Take 都要求离线操作排在实时效果之前。
- 支持 8–384 kHz、单声道或立体声。效果器及频谱合成采用 f64 内部计算，`quality.oversampling` 默认 4，可选 8。采样点编辑直接在原始采样网格上操作。读样本和查询频谱不改变音频。时间轴路由、平衡及求和按工程帧处理。无需为纯增益或复制做升降采样。
- `float32` 为常规输出。纯采样点编辑默认 `float64`，这样原有 32 位整数或 64 位浮点的未选样本也能保留。也可指定 `float64/pcm16/pcm24/pcm32`。整数输出只对需要量化的样本施加确定性 TPDF 抖动，超限报 `PCM_CLIPPING`。浮点保留超出满刻度的音频，检查 `headroom_warning` 及 `measurements.true_peak_dbtp`。`attenuation_db` 取 −120 至 0。主动改格式、衰减、其他效果和混音会改变未选样本。
- 单文件默认 `Processed.wav`。同名自动追加序号，最终路径以 `data.path` 为准。报告含音频数据 SHA256、声道、帧数、采样峰值、RMS、响度、真峰值、立体声与循环边界测量。过短或静音时部分结果为 null。输出是新 WAV/RF64，原始 BWF 时间戳和 Metadata 不自动搬入新片段。
- 单文件实时效果链按块流式处理，每级延迟单独补偿，边界按静音填充并裁回原时长。需要尾音时可设工程 `frames` 延长总线，Take 需要留出 Item 长度。纯流式链估算工作内存超过 1 GiB 时拒绝。每条链最多 64 个操作。非流式编辑、分析、单个 Take 和工程上限各 16,777,216 帧。工程还有 67,108,864 个轨道帧的累积上限，含主输出。频谱编辑的工作区及上下文共计最多 16,777,216 个超采样帧。超出时缩小选区。超长工程分段需自行预留重叠及尾音。

## 多段瞬态塑形与 Bass Drop

`AudioLibCli agent dsp describe --tool multiband_transient_shaper` 返回参数、预设和示例。`multiband_transient_shaper` 使用每段独立的起音与衰减参考包络。默认三段、线性相位、1 ms 预读。频带的左右声道共用检测器和增益。预读范围 0–10 ms，可用 `sidechain:"external"` 从其他轨的侧链发送检测，键控信号同样按频段拆分。

| 每段参数 | 使用方法 |
| --- | --- |
| `attack_db`、`sustain_db` | 各 ±18 dB，正值加强、负值减弱。前者处理起音，后者处理衰减部分。稳定持续音不施加固定的 sustain 增益 |
| `attack_ms`、`sustain_ms` | 1–150 和 20–2000 ms。分别控制慢起音参考与慢释放参考的时间常数。调大通常会扩大对应的作用时间 |
| `sensitivity` | 0–1，越大越容易响应细微变化。若底噪和房间声也被带起，可调低或减少尾音增益 |
| `gain_db`、`mix` | 每段湿声补偿 −24 至 +12 dB，混合比例 0–1。全局另有 input_db、output_db 和 mix |
| `solo`、`bypass` | 可同时独听多段。旁通保留原频带。独听时建议设全局 mix 为 1，正式输出前检查已清除所有 solo |

默认参数为中性。预设 `drum_punch` 增强鼓头、收紧尾音，`tight_low_end` 侧重 350 Hz 以下，`soften_clicks` 压低尖锐起音，`room_tail` 突出中高频的空间衰减。在 48 kHz 的前一秒内逐渐减弱中段起音可参考下例。

```json
{"input":{"path":"drums.wav"},"quality":{"oversampling":8},"effects":[{"type":"multiband_transient_shaper","preset":"drum_punch","automation":{"band2.attack_db":[{"frame":0,"value":5},{"frame":48000,"value":1}]}}],"output":{"destination":"Renders","filename":"Punch.wav","attenuation_db":-6}}
```

设计参考 [SPL 关于差分包络的说明](https://spl.audio/wp-content/uploads/TransientDesigner4_9842_OM_E.pdf#page=7)。本实现以频带下界决定滑动峰值窗口，利用归一化包络差减少电平依赖。低于约 −80 dBFS 时逐渐退出检测。起音和衰减均经过双级平滑。低频保持较长，连续低音的每个波峰不应触发一次新起音。切换到最小相位分频会产生相位旋转，做并行处理优先选择线性相位。

要将短冲击变成向下或向上扫动的音效，查询 `AudioLibCli agent dsp describe --tool bass_drop_shaper`。支持反复串联全通和按频率线性分配群延迟两种方式。单输入用 `output.tail_ms` 补尾音，默认 0。参考 [Bass Drop Shaper 制作指南和研究资料](Bass_Drop.md)。

## 预混响度与低频

先听低频的起音、延续和尾部，再比较相同综合响度下的质感。对冲击类音效可先只开分段处理，按需加全频削波，最后在总线上控制真峰值。以下示例为后续混音留出 3 dB 真峰值余量。

```powershell
$premix = @'
{
  "input": {"path":"source.wav"},
  "quality": {"oversampling":8},
  "effects": [
    {"type":"multiband_compressor","preset":"premix_bass"},
    {"type":"soft_clipper","preset":"drum_bus","drive_db":2.5,"knee_db":5},
    {"type":"maximizer","preset":"premix","drive_db":3.5,"ceiling_db":-3}
  ],
  "output": {"destination":"Renders","filename":"Premix.wav","format":"float32"}
}
'@
$premix | AudioLibCli agent dsp validate --input -
if ($LASTEXITCODE -eq 0) {
    $premix | AudioLibCli agent dsp render --input -
}
```

- **多段压缩**。每段 `mode` 默认 `compress`，保留旧工程的压缩行为。`soft_clip` 直接削波，跳过压缩和补偿增益。`compress_clip` 在压缩和补偿后削波。调节 `clip_drive_db`、`clip_ceiling_db`、`clip_knee_db` 和 `clip_mix`。例如在上述第一项加 `"band2.clip_mix":0.35` 可减少中低频染色。`premix_bass` 在 105 和 340 Hz 分频，低段先压后削，中低段只削，高段旁通。较短冲击可试 `impact`。分段上限只作用于该段湿声，谐波可能延伸到分频点之外。
- **Soft Clipper**。预设有 `round`、`drum_bus`、`hard`。用 `drive_db` 控制推入量，`ceiling_db` 设湿声削平电平，`knee_db` 控制进入削波前的过渡宽度。`mode:"hard"` 或零膝宽可得到硬削波。干湿混合、输出增益、分段重组和重建滤波都可能让成品超出这个电平。
- **Maximizer**。预设有 `premix`、`impact`、`sub_safe`。用 `drive_db` 推向目标，`ceiling_db` 设真峰值上限。`lookahead_ms` 取 0.5–20，`release_ms` 取 5–1000。两声道共用增益包络。`bass_protect` 从 0 到 1 增强低频占比对释放时间的影响。若低音发毛可增大它，若连续鼓点变扁可先减小驱动。真峰值保护在输出增益和干湿混合后运行，完全关闭用 `bypass:true`。
- **交付检查**。将已启用、上限固定的 Maximizer 放在单文件效果链或工程 `master` 最后。CLI 使用临时 float64 WAV 复核片段边界、预留量化余量，在必要时整体衰减，编码后复测。预留额外磁盘空间。查看 `data.measurements.integrated_lufs`、`data.measurements.true_peak_dbtp` 和 `data.maximizer`。工程输出在 `data.measurements` 下查同样字段。`peak_reduction_db` 与 `guard_reduction_db` 分别是主限幅器和重建保护的最大衰减量，发生时刻可能不同。`file_trim_db` 是成品额外增益，负值表示衰减。上限随时间变化、后接其他效果或在 DAW 里另行混音时，须重新测量最终文件。

设计参考 [BOOM UBERLOUD 的分段响度工作流](https://manuals.boomlibrary.com/uberloud-manual.html)，声音算法独立实现。[分段多项式抗混叠研究](https://www.dafx.de/paper-archive/2023/DAFx23_paper_61.pdf#page=1) 提供了反导积分的思路。这里采用二阶导数连续的软拐点，按局部斜率估计在当前超采样点两侧积分。Maximizer 在超采样域做预读和两级增益平滑，回到输出采样率后用 [ITU-R BS.1770-5 附录 2](https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1770-5-202311-I%21%21PDF-E.pdf#page=20) 的四相 FIR 辅助检测采样间峰值。测量结果见 [验证记录](Validation.md)。

## 参数、关键帧和 Pitch

`preset` 先展开，再按输入逐字段覆盖。`bands` 数组整体覆盖。多段处理传 `N` 个 band 对象和 `N-1` 个升序 `crossovers_hz`。频率须低于原采样率的一半。多段默认 `phase: "linear"`，可用 `minimum` 降低延迟。最小相位多段的内部并行干路匹配各处分频器的相位，外部独立轨道没有该补偿。旁通和全干仍为延迟对齐的直接信号。滤波和 EQ 默认 `minimum`。全通旋转必须用 `minimum`。`linear` 仅支持静态立体声滤波参数，切换系数需要离线重建。动态处理的 `detector` 为 `peak` 或 `rms`，`threshold_db`、`ratio`、`knee_db`、`attack_ms`、`release_ms`、`hold_ms`、`range_db`、`makeup_db` 和 `link` 在多段中分段填写。`lookahead_ms` 和 `sidechain` 为整个处理器的参数。

```json
{
  "input":{"path":"voice.wav"},
  "quality":{"oversampling":8},
  "effects":[
    {"type":"varispeed","points":[{"frame":0,"value":1,"shape":"smooth"},{"frame":24000,"value":0.8}]},
    {"type":"pitch_shift","preserve_formants":true,"transient_protect":0.8,
     "automation":{"semitones":[{"frame":0,"value":0},{"frame":12000,"value":3},{"frame":36000,"value":0}]}},
    {"type":"multiband_compressor","crossovers_hz":[160,3100],
     "bands":[{"ratio":3},{"ratio":1.5},{"ratio":2}],
     "automation":{"band1.threshold_db":[{"frame":0,"value":-20},{"frame":24000,"value":-15}]}}
  ],
  "output":{"destination":"Renders","filename":"Glide.wav"}
}
```

关键帧严格递增。首点之前沿用静态值，末点之后保持末值。`shape` 作用于下一段，可以是 `linear`、`smooth` 或 `step`。频率和速度用对数插值。变速曲线按输出帧积分。实时参数有平滑，Pitch 的实际响应还受分析窗限制。Take FX 自动化从 Item 开头算，轨道和主输出从工程零点算。参数策略以 `describe` 返回的 automation 为准。枚举用 step，结构参数用离线分状态渲染，导出为成品和静音分轨。详见[参数包络、XY、函数塑形与音频预览](../../.agents/skills/audiolib-explorer/references/envelopes.md)。

设计依据为 [DAFx 2023 分段多项式波形塑形的抗混叠方法](https://www.dafx.de/paper-archive/2023/DAFx23_paper_61.pdf)及 [PCHIP 的加权调和平均斜率](https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.PchipInterpolator.html)。这里将端点斜率归零以衔接常量尾段，解析计算各段原函数。音频适配依据 [OpenAI 原生音频输入](https://developers.openai.com/api/docs/guides/audio-understanding)与[函数工具协议](https://developers.openai.com/api/docs/guides/function-calling)。

## Waveform 采样点与高精度 FFT

下列请求传给 `agent dsp analyze --input -`。选择任意原始帧区间读取样本与时频矩阵。`samples` 最多 8192 帧，返回按帧排列的各声道。查询频谱时设 `options.spectrum=true`，才可传 `channel`、`fft_size`、`rows`、`start_bin` 或 `bins`。频谱查询单一声道，0 为左或单声道，1 为右。返回 `bin_hz`、`hop` 和 `data[时间行][频点][线性幅度,相位弧度]`。第 j 行窗从 `start_frame + j * hop` 开始，末端补零。`rows` 最大 512，行列乘积最多 65536。用 `start_bin` 和帧范围分块。

```json
{"input":{"path":"source.wav","start_frame":0,"end_frame":8192},
 "options":{"samples":true,"spectrum":true,"channel":0,"fft_size":4096,"rows":5,"start_bin":0,"bins":512}}
```

将下列对象放入渲染请求的 `effects`。所有位置均为帧，频率单位 Hz。编辑 `channel` 默认 2 表示两个声道，单声道可用 0 或 2。只需某项修复时保留对应操作即可。

```json
[
  {"type":"sample_edit","mode":"write","channel":0,"start_frame":100,"end_frame":102,"values":[0.02,0.025]},
  {"type":"sample_edit","mode":"repair","start_frame":480,"end_frame":486},
  {"type":"spectral_edit","mode":"gain","fft_size":4096,"start_frame":2400,"end_frame":9600,
   "low_hz":1200,"high_hz":2100,"gain_db":-18,"feather_frames":512,"feather_hz":80,
   "polygon":[[2400,1200],[6400,1350],[9600,1700],[7200,2100],[3000,1800]]},
  {"type":"spectral_edit","mode":"repair","fft_size":2048,"start_frame":13200,"end_frame":15000,
   "low_hz":2400,"high_hz":3000,"feather_frames":256,"feather_hz":80},
  {"type":"spectral_edit","mode":"copy","fft_size":2048,"start_frame":18000,"end_frame":20000,
   "low_hz":3000,"high_hz":3800,"from_frame":8000,"from_hz":2000}
]
```

- `sample_edit` 支持逐样本 `write`、插值绘制 `draw`、`silence`、`invert`、`gain`、`fade_in`、`fade_out`、端点与斜率插值 `repair` 和同一片段内 `copy`。`values` 长度等于选区帧数。绘制的 `points` 使用相对于选区起点的帧和值。复制用 `from_frame`，源和目标可重叠。
- `spectral_edit` 支持 `gain`、`erase`、`repair` 与 `copy`。`start_frame/end_frame/low_hz/high_hz` 定义矩形，`polygon` 为 3–256 个 `[片段帧,Hz]` 点，与矩形取交集。`feather_frames`、`feather_hz` 从选区边缘向内羽化。`from_frame/from_hz` 指向同一片段的源矩形左下角，频率平移取最近 FFT 频点。修复至少需要一侧留出一个分析窗的上下文，双侧都有上下文时可同时使用。
- `fft_size` 是原采样率的窗长，取 256–131072 的二次幂，默认 8192。步长为窗长 1/8，频率间隔为采样率除以窗长。编辑使用居中的 Hann 窗，在超采样率下同步扩大 FFT 长度。复数差值经共轭重建、重叠相加和抗混叠降采样后加回原信号。窗口及滤波器会影响选区附近，短瞬态宜用较短窗。小于一个步长的选区配过宽羽化可能几乎无效。消除某一频带也可能损伤同频的有效声音，请比较处理前后。

## 多轨、对齐与总线

`agent dsp align --input -` 接受 `{"input":{"path":"layer.wav"},"reference":{"path":"main.wav"},"options":{"search_frames":512}}`。以两个片段的瞬态粗定位，同采样率时再做归一化互相关。`offset_frames` 单位为参考采样率，正值表示将 input 向后移。以两个选段的起点为基准（`offset_basis=selection_starts`），两个 anchor 则为各自原件的绝对帧。按相关绝对值选择最强候选，`correlation` 保留符号，`confidence` 取绝对值，`polarity` 为 normal、inverted 或 unknown。强反相可能有很高的分数。异采样率只给瞬态建议，分数为 0。静音和周期信号需要另行核对。工具不会移动或翻转音频。

把以下 JSON 保存为 `session.json`。工程媒体路径相对于这个文件。使用 `--input -` 内嵌时用 `{"project":{...},"output":{...}}`，路径相对于 CLI 当前目录。

```json
{
  "version":1,"sample_rate":48000,"channels":2,
  "tracks":[
    {"id":"body","name":"Body","parent":"bus",
     "items":[{"position":0,"fade_in":48,"fade_out":480,"active_take":0,
       "takes":[{"name":"Body","input":{"path":"body.wav"},"effects":[{"type":"filter","preset":"rumble"}]},
                {"name":"Alternate","input":{"path":"alternate.wav"}}]}],
     "sends":[{"to":"air","tap":"post_fader","sidechain":true}]},
    {"id":"air","parent":"bus","gain_db":-6,"pan":0.15,
     "volume_envelope":[[0,-6],[24000,-9]],
     "items":[{"anchor":{"source_frame":1000,"project_frame":1800},
               "takes":[{"input":{"path":"air.wav"}}]}],
     "effects":[{"type":"compressor","sidechain":"external","ratio":2}]},
    {"id":"bus","name":"Group","effects":[{"type":"ott","depth":0.15}]}
  ],
  "master":[{"type":"eq","preset":"presence"}],
  "markers":[{"frame":0,"end_frame":24000,"name":"Attack"}]
}
```

```powershell
$out = '{"output":{"destination":"Delivery","filename":"Sound01","stems":true,"attenuation_db":-6}}'
$out | AudioLibCli agent dsp validate --project-file session.json --input -
if ($LASTEXITCODE -eq 0) {
    $out | AudioLibCli agent dsp export-rpp --project-file session.json --input -
}
```

- 工程默认 48 kHz、立体声。最多 128 条轨道，每轨 `id` 唯一。`parent` 指向分组轨，未指定则送主输出。轨道可有 `mute`、`solo`、`gain_db`、`pan`、`color`、`volume_envelope`、`pan_envelope`、`items`、`effects` 和 `sends`。包络用 `[工程帧,值]`，音量输入 dB、点间按线性幅度插值。声像为 −1 到 1。发送可选 `pre_fx/pre_fader/post_fader`，`sidechain:true` 送到 3/4，接收轨将动态处理的 `sidechain` 设为 `external`。包含侧链在内的环路会拒绝。
- Item 的 `position`、`length`、`fade_in`、`fade_out`、`snap_offset` 及 Take 的 `offset_frames` 用工程帧。`active_take` 从 0 开始，同一 Item 只播放一个 Take，同时叠加请用多个 Item 或轨道。缺省长度随活动 Take。`anchor` 用活动 Take 的绝对原件帧和目标工程帧，计入变速、重采样和偏移，解析后替换位置并设置吸附点。工程 `frames` 缺省取最晚结束位置。负位置、截断 Item 的总时长或重复 GUID 会拒绝。
- `render` 交付工程目录，`export-rpp` 额外生成 `SoundProject.rpp`。两者也能在单文件输入时通过 `stems:true` 或导出 RPP 转成单轨工程。`output.filename` 此时为新目录名。原始选段存为 `Media/Source` 中的浮点 WAV，变速、采样点和频谱操作形成 `Media/Processed`，源和处理版在同一 Item 中可切换。其余效果保留为可编辑的 CLAP Take FX、轨道 FX 或主输出 FX。自动化写成宿主包络。
- 保留整个目录，包含 `project.json`、相对媒体、`Reports/render-manifest.json`、`Renders/Master.wav` 和可选的 `Renders/Stems`。分轨为推子后 float32，分组与返回轨包含上游信号，不能直接全加。移交前核对选段授权。安装匹配的 [CLAP 插件](CLAP.md) 后可在 REAPER 打开、切换 Take、调整参数并另存。没有插件时可听 Master。CLI 用 `--project-file project.json` 重渲染，保留工程倍率与总衰减。REAPER 手工改动只保存在 RPP 中，当前不反向导入任意 RPP。

## 实现与参考

[共享 DSP 引擎](../../crates/audiolib-dsp/src/lib.rs) 用级联多相半带 FIR、积分延迟补偿、拓扑保持状态变量滤波、互补线性 FIR 或 LR4 分频、软拐点增益控制和一阶反导抗混叠饱和。变速用变截止频率的窗化 sinc 插值。保时变调用 [audio-stretch 0.1.0](https://docs.rs/crate/audio-stretch/0.1.0) 的 [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch) Rust 实现，另加瞬态检测与对齐干声混合。

选型参考了 IRCAM 的 [Röbel 瞬态处理研究](https://dafx.de/paper-archive/2003/pdfs/dafx32.pdf) 与 [Röbel、Rodet 谱包络研究](https://dafx.de/paper-archive/details/EDSTSaO17Gd_0LV03iwDfw)。时频操作参考 [RX Spectral Repair 工作流](https://downloads.izotope.com/docs/rx6/35-spectral-repair/index.html)。本实现不调用 SuperVP 或 RX，也没有与商业产品等质的结论。

[工程渲染器](../../crates/audiolib-render/src/lib.rs) 和 [CLAP 适配器](../../crates/audiolib-clap/src/lib.rs) 共用参数和 DSP。插件使用 [Clack](https://github.com/prokopyl/clack) 和宿主参数面板。Windows x64 可在独立的输出目录用 `./tools/package-dsp-clap.ps1 -OutputDirectory dist/my-dsp` 构建含许可证和 SHA256 的插件 ZIP。已存在的同名包会被拒绝。主程序的 GUI 与默认客户端包未增加控件或插件安装步骤。
