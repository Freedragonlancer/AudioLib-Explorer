# AudioLib DSP for REAPER · Windows x64

解压后将 `AudioLibDSP.clap` 放进 REAPER 已配置的 CLAP 插件目录，或将解压目录加入 REAPER 的 CLAP 搜索路径。重新扫描并搜索 AudioLib。一个文件提供 15 个效果器。包内包含 GPL-3.0 许可证及依赖声明。请将匹配的工程和插件版本一起归档。

使用 REAPER 默认参数面板。参数名以 band1、band2 等开头表示分段参数。先设置 bands 和 crossover，再设置各段。频率单位 Hz，电平 dB，时间 ms，mix、link 和 depth 范围 0–1。oversampling 选择 4 或 8，改变倍率、分段数、分频点、线性相位模式、预读会触发宿主重新激活，建议在停止播放时调整。线性相位 EQ 只支持静态立体声参数。全通滤波必须使用 minimum。保时变调会报告较长延迟。高采样率请先测试实际 CPU 余量。

新增 `multiband_transient_shaper` 和 `bass_drop_shaper`。瞬态塑形每段用 attack_db、sustain_db 调整起音和衰减，solo 可独听多段，交付前取消所有独听。Bass Drop 的 linear 模式用 low_hz、high_hz、spread_ms 和 direction，cascade 模式用 frequency_hz、q 和 stages。以全湿开始。预留尾音，开启延迟补偿。Bass Drop 为两种模式预留相同处理延迟，48 kHz 约 143 ms，适合音效设计和离线制作。切换结构参数后等待宿主重新激活。

单段饱和器通过全局 mix 控制干湿。多段压缩、扩展、饱和、瞬态以及 OTT 在最小相位模式下先匹配内部并行干路的相位再混合，避免分频点处抵消。全干或旁通走延迟对齐的直接路径。与外部干轨并行时先听单声道，按需改用线性分频。旧工程若曾依赖旧版单段饱和器的意外干声或分频凹陷，请用副本匹配电平后复核。

预混时可在轨道或 Take 使用 `soft_clipper`，在 `multiband_compressor` 参数列表末尾为每段设置 `mode` 和 `clip_*`。默认 `compress` 保持旧工程设置。总线上使用 `maximizer`，从小幅 drive 开始，结合 `bass_protect` 保护持续低音。为兼容 REAPER 激活后再加载工程参数的顺序，插件会在首块音频开始前接收预先准备的处理器。插件向宿主报告的延迟包含倍率补偿和预读余量，Maximizer 预留 20 ms 预读，动态类最多 30 ms，另有滤波和真峰值保护延迟。启用宿主延迟补偿，尤其在多轨并行处理时。真峰值保护在干湿混合后运行，旁通才完全绕过。宿主在插件后的增益、自动化或格式转换会改变真峰值，交付前请单独测量成品。

外部侧链将键控音频发送到接收轨的 3/4 通道，将 dynamics 插件的 sidechain 设为 external。请勿再把同一键控信号并入 1/2。项目中的原始选段通常在备用 Take，按 T 可切换。缺少插件请先试听工程内的 Renders/Master.wav。

For Windows x64, add the extracted folder to REAPER's CLAP search paths and rescan. Use the host parameter panel. Inputs 1/2 carry stereo audio, 3/4 carry the external sidechain. Use 4× or 8× oversampling. Keep this build with your project. Plugin parameters are stored in the RPP. Offline edits remain editable as alternate media takes.

## 参数包络和函数曲线

`envelope` 提供音量和声像控制。用 Agent 生成多段饱和器的 XY 或函数，随 CLAP 状态保存，加载时重新校验并预计算。宿主可调整 curve_mix 和各段 sc_* 深度。缺少曲线的旧预设仍使用原有模式。使用 custom 前先通过配方提供曲线。会重新分配处理器的控制点采用离线多次渲染和淡化，导出的 RPP 包含成品、静音推子后分轨及单独保存的工程配方。

普通轨道的参数关键帧会同时写入插件状态和 REAPER 包络。默认按工程采样时钟回放。需要直接听手绘包络时将 automation_source 切为 host，Pitch 插件沿用 glide_source 名称。单条包络最多 3800 点，每个插件的状态块合计最多 64 KiB。Take 和 Master 的自动化仍由宿主驱动。

## 轨道滑音

新版 `agent dsp export-rpp` 把轨道 `pitch_shift` 的 semitones 关键帧同时写入原生包络和插件状态。每个滑音最多 3800 个关键帧。使用配套插件加载。旧工程从 project.json 导出到新目录，避免覆盖人工编辑。旧 ALD1 状态保持宿主驱动。

- `glide_source = project if present` 是默认值。存在内嵌曲线时，插件按宿主输入时间逐帧求值。重放不依赖宿主按块发送半音参数。调整 JSON 并重新导出可更新内嵌曲线。
- 要直接拖动 REAPER 的 semitones 包络并听取结果，将 `glide_source` 设为 `host`。保存工程会保留选择。该模式的采样精度取决于宿主。未带曲线的插件、Take FX 和 Master FX 继续接受宿主事件。
- 保持项目采样率、延迟补偿及 64 位处理。新导出的异采样率媒体在进入实时链前已转换为工程采样率，原始选段仍可切换。用零帧起播并渲染完整时间范围作抵消测试。中途跳转无法恢复此前的相位分析历史。

For an exported track pitch glide, keep **glide_source** on **project if present** for sample-clock playback. Switch to **host** to hear manual edits to the REAPER semitone envelope. Re-export older sessions from their original recipes to include the curve. Compare a full bounce from zero at the project rate with PDC on.
