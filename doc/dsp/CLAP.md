# AudioLib DSP for REAPER · Windows x64

解压后将 `AudioLibDSP.clap` 放进 REAPER 已配置的 CLAP 插件目录，或将解压目录加入 REAPER 的 CLAP 搜索路径。重新扫描并搜索 AudioLib。一个文件提供 14 个效果器。包内包含 GPL-3.0 许可证及依赖声明。请将匹配的工程和插件版本一起归档。

使用 REAPER 默认参数面板。参数名以 band1、band2 等开头表示分段参数。先设置 bands 和 crossover，再设置各段。频率单位 Hz，电平 dB，时间 ms，mix、link 和 depth 范围 0–1。oversampling 选择 4 或 8，改变倍率、分段数、分频点、线性相位模式、预读会触发宿主重新激活，建议在停止播放时调整。线性相位 EQ 只支持静态立体声参数。保时变调会报告较长延迟。高采样率请先测试实际 CPU 余量。

新增 `multiband_transient_shaper` 和 `bass_drop_shaper`。瞬态塑形每段用 attack_db、sustain_db 调整起音和衰减，solo 可独听多段，交付前取消所有独听。Bass Drop 的 linear 模式用 low_hz、high_hz、spread_ms 和 direction，cascade 模式用 frequency_hz、q 和 stages。以全湿开始。预留尾音，开启延迟补偿。Bass Drop 为两种模式预留相同处理延迟，48 kHz 约 143 ms，适合音效设计和离线制作。切换结构参数后等待宿主重新激活。

预混时可在轨道或 Take 使用 `soft_clipper`，在 `multiband_compressor` 参数列表末尾为每段设置 `mode` 和 `clip_*`。默认 `compress` 保持旧工程设置。总线上使用 `maximizer`，从小幅 drive 开始，结合 `bass_protect` 保护持续低音。为兼容 REAPER 激活后再加载工程参数的顺序，插件会在首块音频开始前接收预先准备的处理器。插件向宿主报告的延迟包含倍率补偿和预读余量，Maximizer 预留 20 ms 预读，动态类最多 30 ms，另有滤波和真峰值保护延迟。启用宿主延迟补偿，尤其在多轨并行处理时。真峰值保护在干湿混合后运行，旁通才完全绕过。宿主在插件后的增益、自动化或格式转换会改变真峰值，交付前请单独测量成品。

外部侧链将键控音频发送到接收轨的 3/4 通道，将 dynamics 插件的 sidechain 设为 external。请勿再把同一键控信号并入 1/2。项目中的原始选段通常在备用 Take，按 T 可切换。缺少插件请先试听工程内的 Renders/Master.wav。

For Windows x64, add the extracted folder to REAPER's CLAP search paths and rescan. Use the host parameter panel. Inputs 1/2 carry stereo audio, 3/4 carry the external sidechain. Use 4× or 8× oversampling. Keep this build with your project. Plugin parameters are stored in the RPP. Offline edits remain editable as alternate media takes.
