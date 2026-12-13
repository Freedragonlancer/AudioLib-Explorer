# 包络、侧链和自定义塑形

## 从听觉意图到控制点

先用 `agent dsp list` 确认 `envelope` 和 `waveshaper`。用 `agent dsp describe --tool <id>` 获取每个参数的单位、范围、选项和 `automation`。所有命令接受 UTF-8 JSON 标准输入。默认在本地完成，不启动 REAPER。

若 `catalog_revision >= 2`，对插入效果可按工作采样率和单个频段缩小参数表。向 `agent dsp describe --tool multiband_saturator --input -` 传 `{"options":{"band":2,"sample_rate":48000}}`。用 `data.effect` 作为链中片段。对 `envelope` 和 `waveshaper` 的无媒体预览，用 `data.call.stdin` 配合 `agent dsp --input -`，避免重复传动作。旧版本按实际字段与预设操作。

将下例传给 `agent dsp envelope --input -`。它只检查控制方案，返回可执行的 effects、所需侧链以及各探针处平滑前的目标值，不打开素材。在 48 kHz 的 0.5 秒位置应读到 7 dB 驱动、−2 半音和 −3 dB 音量。

```json
{
  "sample_rate":48000,
  "quality":{"oversampling":8},
  "effects":[{"type":"multiband_saturator","preset":"body"}],
  "envelopes":[
    {"target":"fx.0.band2.drive_db","points":[{"ms":0,"value":3},{"ms":1000,"value":11}]},
    {"target":"pitch","points":[{"seconds":0,"value":4,"shape":"smooth"},{"seconds":1,"value":-8}]},
    {"target":"volume_db","points":[{"frame":0,"value":-6},{"frame":48000,"value":0}]}
  ],
  "probe_frames":[0,24000,48000]
}
```

实际处理用 `agent dsp validate --input -`，再用同一份请求调用 `agent dsp render --input -` 或 `agent dsp export-rpp --input -`。将上面的 sample_rate 和 probe_frames 换成 input 和 output，保留 effects、quality 和 envelopes。也可只使用返回的规范化 effects，切勿再叠加同一组 envelopes。相对素材位置由调用进程或 project_file 决定。

- 目标 `fx.0.band2.drive_db` 指原效果链的第一台效果器、第二段的驱动。效果从 0 开始，分段从 1 开始。可用 `fx.0.rate` 控制 varispeed，或在 gain 模式下用 `fx.0.gain_db` 控制 sample_edit 和 spectral_edit。采样编辑逐帧取值，频谱编辑按 STFT 窗中心取值。选区、源文件和 FFT 尺寸属于编辑指令。
- 简写 `pitch`（半音，保持时长）和 `volume_db`、`pan`（立体声平衡 −1 到 +1）依次在显式效果后追加 pitch_shift 和 envelope 插件。要保留末级限制器，在效果链中显式放入这两个处理器，改用 `fx.0.semitones`、`fx.1.volume_db` 等目标。单声道保留原声道数，要听声像移动请建双声道工程。
- 单输入请求的 envelopes 与 effects 同级。工程中可写在 Take、track 或 project 对象内，project 的 fx 索引指向 master。源选段从 0 起计，Take 上的离线编辑和变速采用源采样率，其他 Take 效果从 Item 起点按工程采样率计时，轨道和主输出从工程 0 起计。变速曲线按输出时钟积分。
- 每个点只能给 frame、ms 或 seconds 其中一个。换算为整帧后须严格递增。首点前保持静态值，末点后保持最后一个值。shape 控制通往下一点的曲线，可选 linear、smooth、step。单个作用域最多 256 条 lane，每条最多 4096 点，导出内嵌轨道滑音最多 3800 点。每次可查 256 个探针。
- `continuous` 为工程单位插值，`log` 对频率和变速作几何插值。离散 `step` 可用选项名、数值索引或二态布尔值。结构参数用 `offline_step`，例如分频点、频段数、相位、斜率、预读或 4×/8× 超采样。线性相位滤波器的系数也用 step。每台最多 16 个状态，同时刻变更一起校验。不同切换点至少间隔 5 ms。整段各自预热和补偿延迟，再用 5 ms 余弦交叉淡化。检查低频抵消，避免在强起音切换。
- 含结构切换时，离线渲染占用更多内存和时间。导出的 RPP 以成品为活动轨，附静音、对齐的推子后分轨，防止重复混入总线。收到 `printed_automation:true` 时应告诉用户，调整原始效果用 project.json 重渲染。普通轨道的实时参数同时写入插件状态和原生包络。默认逐帧计算，改成 `automation_source=host`（Pitch 用 `glide_source`）才听手动包络。单轨道插件状态不得超过 64 KiB，单条内嵌包络最多 3800 点。Take 和 Master FX 的宿主自动化仍受分块精度影响。

## 选择数学函数或 XY

快速试听可选 multiband_saturator 的 `valve_xy` 或 `prism_fold` 预设。想降低模型上下文消耗，用 `agent dsp describe --tool multiband_saturator --input -` 传入 `{"options":{"band":2}}`，只读取全局参数和第二段。具体可用段数由当前配方决定。

两者任选其一。先调用 `agent dsp waveshaper --input -` 检查设计，不需要素材。transfer 是施加驱动与偏置、减去静态零点后的映射。harmonics_dbfs 按基频至第 16 次谐波排列，dc 是测试正弦的平均值。这里只测静态函数，最终要再听带滤波、分频、抗混叠与动态控制的真音频。

```json
{
  "options":{
    "function":{"expr":"tanh(a*x)","to":"0.74*fold(b*x+0.27*x^2)+0.26*cheby(3,x)","vars":{"a":1.6,"b":2.65}},
    "curve_mix":0.6,"drive_db":4,"bias":0.02,"amplitude":0.5,"samples":65
  }
}
```

- 自变量 x 在 −1 到 1 间。支持小数、pi、tau、常量 a 至 d（绝对值 ≤128）、括号、+ − * / ^。乘法写明星号，幂右结合。可用 sin、cos、atan、tanh、abs、sqrt、log、exp、clip、softsign、fold、min、max、spow(x,p)、cheby(n,x)、mix(a,b,t)。fold 为三角折叠，spow 保留符号，cheby 允许 1–32 整数阶，第二个参数限制在 ±1。
- 每个表达式限 512 ASCII 字节、128 条指令、20 层嵌套。仅允许上述算术语法。初始化时计算 8193 个等距点，峰值超过 1 的端点函数独立缩小，比例见 peak_divisors。拒绝非有限值和抽检中无法分辨的尖锐变化。超出 x 范围采用常量尾段。表达式不会在音频回调中运行。
- 也可以改用 `"xy":[[-1,-0.92],[-0.22,-0.47],[0,0],[0.31,0.66],[1,0.95]]`。每段 2–64 个点，两个轴都在 ±1 内，横坐标从 −1 到 1 递增，最小间隔 0.0001。纵坐标可以反向，用于折叠。
- 把 function 或 xy 放入 multiband_saturator 的 band 内，自动选 custom。两个函数时 curve_mix 从 expr 变到 to。仅一个函数或 XY 时从 tanh 变到目标，默认 1。常量和节点是静态设计，用 curve_mix、drive_db、bias、tone_db、trim_db、mix 等参数的包络实现动态演奏。曲线用保形三次插值，端点斜率归零。分段解析积分结合一阶 ADAA 和 4× 或 8× 超采样。极陡折叠仍应检查混叠。

## 用独立触发层控制多段饱和

以下配方交给 validate 和 render。触发轨在推子前发送控制信号，推子衰减 160 dB，不要静音触发轨。将两个文件替换为已获授权的 WAV/BWF。

```json
{
  "project":{"sample_rate":48000,"oversampling":8,"tracks":[
    {"id":"key","gain_db":-160,"sends":[{"to":"body","tap":"pre_fx","sidechain":true}],
     "items":[{"takes":[{"input":{"path":"trigger.wav"}}]}]},
    {"id":"body","items":[{"takes":[{"input":{"path":"body.wav"}}]}],
     "effects":[{"type":"multiband_saturator","sidechain":"external","key_mode":"wide",
       "crossovers_hz":[120,2200],"bands":[
         {"drive_db":2,"mix":0.12},
         {"function":{"expr":"tanh(1.6*x)","to":"0.74*fold(2.65*x+0.27*x^2)+0.26*cheby(3,x)"},
          "mix":0.5,"sc_attack_ms":8,"sc_release_ms":95,"sc_threshold_db":-36,"sc_range_db":24,
          "sc_drive_db":4,"sc_curve_mix":0.3,"sc_trim_db":-1.2},
         {"mode":"tape","mix":0.2,"sc_mix":-0.1}]}],
      "envelopes":[{"target":"fx.0.band2.curve_mix","points":[{"ms":0,"value":0.1},{"ms":300,"value":0.6,"shape":"smooth"},{"ms":1200,"value":0.15}]}]}
  ]},
  "output":{"destination":"Renders","filename":"Modulated","stems":true}
}
```

内部检测用 sidechain internal，外部用 external。key_mode band 各段独立检测，wide 用同一个宽频源，允许低频撞击触发中高频变化。立体声取两侧较大峰值，以各段 attack/release 平滑。检测电平从 sc_threshold_db 上升 sc_range_db 时，权重从 0 增到 1。sc_drive_db、sc_bias、sc_mix、sc_curve_mix、sc_trim_db 分别给对应包络值叠加有符号深度，并限制在目标范围内。tone_db 调整约 900 Hz 以上的倾斜。先听干声，再听效果，最后检查单声道、峰值和尾音。

## GPT-6.3 Astra 与其他音频模型

1. 先用 analyze 找到片段，用 `input.start_frame`、`input.end_frame` 选择最多 12 秒，显式设置 `options.audio_preview=true`。结果 `data.audio_preview.input` 是一个 Responses API 的 input_audio 内容项，含内联 PCM16 WAV，保留声道，采样率最高 48 kHz。检查 source_start_frame、source_sample_rate、gain_db 和 transient_ms_from_selection。默认关闭，不联网。只在音频获准发送给模型时传出，不要将 Base64 写入对话正文或日志。
2. 由调用方把音频项和简短的 input_text 一起送入支持音频的模型。说明听觉目标、时间零点、可选参数、允许范围与单位。传入 `describe --tool envelope` 或 `describe --tool waveshaper` 返回的 `data.model_tool`。函数工具使用严格 JSON 结构，模型只提议参数。宿主保留媒体、目标目录和执行权限。
3. 将 propose_audio_envelopes 的结果与固定效果链和 sample_rate 合并后调用 envelope。把 propose_waveshaper 的结果放入 options.function 再调用 waveshaper。探针和静态曲线通过后，validate 同一份渲染配方，试渲染，再取同一时间窗作等响度 A/B。需要完整工程时把选择内的时间加上素材定位偏移。不要让模型根据转写猜测瞬态。
