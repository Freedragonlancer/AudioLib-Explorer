# DSP 工具与工程

`AudioLibCli agent dsp list` 返回当前构建的工具。目录第 3 版有 29 项，按 `role` 分为 7 组。看清单的 `status`、`action`、`insertable` 和 `writes_files`，再按需从 `describe` 查 `placement`。`clap=true` 表示插件包支持该效果，本机安装情况另查。

## 工具分组

| 角色 | 工具 ID | 用途与调用 |
| --- | --- | --- |
| `generator` | `synth`、`oscillator`、`wavetable`、`modulation`、`resynthesis` | 同一合成引擎的五种请求示例。用 `synth` 提供声音，按需接 `effects`。 |
| `analysis` | `analyze`、`align` | 只读测量、采样与频谱查询，或比较输入与参考的偏移和极性。 |
| `design` | `envelope`、`waveshaper` | 无媒体预览。前者另可插入音量与声像处理。后者的函数或 XY 曲线用于多段饱和，不能单独插入。 |
| `edit` | `sample_edit`、`spectral_edit`、`varispeed` | 逐点、时频选区、变速变调。只放在单输入或 Take 链开头，先于实时效果。 |
| `insert` | `filter`、`eq` | 限带、均衡、相位。全通旋转用 `minimum`。 |
| `insert` | `compressor`、`multiband_compressor`、`expander`、`multiband_expander`、`ott` | 收放动态、门限、分频处理。OTT 为三段上下行压缩。 |
| `insert` | `saturator`、`multiband_saturator`、`soft_clipper`、`maximizer` | 谐波、软硬削峰和真峰值控制。 |
| `insert` | `multiband_transient_shaper`、`bass_drop_shaper`、`pitch_shift` | 分频塑造起音与延续，改变宽带声音各频率的到达时间，或保时变调。 |
| `render` | `render` | 单输入或工程渲染。 |
| `project` | `mix`、`export_rpp` | 混音用 `render` 加 `project`。导出 REAPER 工程的动作是 `export-rpp`。 |

14 个 `insert` 加 `envelope` 支持 CLAP。加上 3 个离线编辑，共 18 项能放进效果链。效果链可以为空。颗粒、卷积和包络转移等[创意方法](../audio-process/references/creative-dsp.md)可另选工具实现。

## 让 Agent 生成可执行请求

- `agent dsp describe --tool <id>` 返回完整模板 `data.call.stdin`。替换实际输入、参考、Take 和输出目录，把对象作为 UTF-8 JSON 传给 `agent dsp --input -`。模板已有 `action`。若使用位置动作如 `agent dsp render --input -`，则 JSON 中省略 `action`。
- 组链时从 `insertable=true` 的工具取 `data.effect`，查看 `placement`、预设、单位、频率上限和 `automation`。可向 `agent dsp describe --tool multiband_saturator --input -` 传 `{"options":{"band":2,"sample_rate":48000}}` 缩小参数表。[包络与函数](envelopes.md)说明如何预览控制点和曲线。
- 本地输入用 `{"path":"source.wav"}`，库内输入用 `{"asset_ref":"<asset_ref>"}` 并在请求顶层指定原 `source`。对渲染和导出，可把请求副本的 `action` 改为 `validate` 预检，实际写入时使用原请求。检查 `success` 与真实输出路径，同名文件会编号。批量 `jobs` 逐项核对，部分失败只重试失败项。

## 离线合成

先看本机构建是否列出 `synth`。用 `agent dsp describe --tool <id>` 取模板。五个 ID 共用 `render` 动作，放在输入位置。可以只用一个振荡器，也可以自由组合。下面是可直接送给 `agent dsp --input -` 的例子，改成 `"action":"validate"` 时只检查。

```json
{
  "action":"render",
  "synth":{"duration":0.85,"seed":42,"frequency_hz":330,
    "generators":[
      {"id":"bell","type":"wavetable","morph":"spectral","frames":[{"harmonics":[1,0.1,0.5]},{"expr":"sin(phase)"}]},
      {"id":"bend","type":"sine","ratio":2.73,"output":false}
    ],
    "modulations":[{"source":"bend","target":"bell.phase","depth":0.12}],
    "envelopes":[
      {"target":"bell.position","points":[[0,0],[0.4,1]]},
      {"target":"bend.level","points":[[0,1],[0.1,0]]},
      {"target":"bell.level","points":[[0,0],[0.004,1],[0.17,0.3],[0.85,0]]}
    ]},
  "effects":[{"type":"saturator","preset":"warm"}],
  "output":{"destination":"Renders","filename":"Bell.wav"}
}
```

- `duration` 为秒。默认 48 kHz、双声道、总增益 −12 dB、首尾淡变 1 ms。每个发生器给唯一 `id`。用 `frequency_hz` 或相对基频的 `ratio`。音高 `pitch` 用半音，`phase` 用周期，公式内的 `phase` 用弧度。Unison 示例为 `"unison":{"voices":5,"detune_cents":9,"spread":0.8,"phase_random":0.3}`。
- `synth.quality` 默认 `"ultra"`，也可选 `"high"` 或 `"preview"`。引擎按调制选择倍率，可用 `synth.oversampling` 指定 4、8、16、32 或 64 倍。外层 `quality.oversampling` 单独控制效果链。实际合成倍率和工作采样率见 `data.synthesis[]`。
- 基础波形有 `sine`、`saw`、`triangle`、`pulse`。可调制 `pulse_width`。`noise` 的 `color` 可为 `white`、`pink`、`brown`、`blue`。`harmonic` 用从基频开始的 `harmonics` 和可选 `phases`。`formula` 的 `expr` 用[受限数学语法](envelopes.md#选择数学函数或-xy)定义单周期。
- `synth.envelopes` 使用 `[秒,值]` 或 `{"ms":40,"value":0.2,"shape":"smooth"}`，也支持 `frame`、`seconds`。`position` 从 0 到 1，`pan` 从 −1 到 1，`level` 是线性振幅。合成器外层的 `envelopes` 仍控制后续效果。
- 路由把源信号乘 `depth` 加到目标。相位调制用 `phase`，线性 FM 用 `frequency_hz`，指数 FM 用 `pitch`，AM 用 `level`，环形调制可将基础 `level` 设为 0。源的包络可改变调制深度。允许前向引用，拒绝环路。`lfo` 和 `random` 默认只调制，后者用 `smooth:true` 平滑随机变化。固定种子和 ID 可复现。
- `wavetable.frames` 每帧可用谐波、公式或 `samples`，也可用 `input` 读取每周期 2048 点的连续波表 WAV。`morph:"linear"` 允许相消，`"spectral"` 分别插值幅度和相位。波表与重合成的 `alignment` 可选 `original`（保留原相位）、`fundamental`（按基频平移整帧）或 `all`（各次谐波从正弦零相位起振）。旧参数 `align:true` 等效于 `fundamental`。
- 录音重合成可用 `{"id":"air","type":"resynthesis","input":{"path":"source.wav"},"frame_count":32,"frequency_hz":220}`。也可用同来源的 `asset_ref` 及源帧选区。默认估计基频并对齐相位。多帧时自动扫表，指定 `position`、位置包络或位置调制即可自行控制。`root_hz` 控制取样周期，`frequency_hz` 控制重放音高。时变音高可分段处理。无稳定音高时可指定取样周期。`follow_level:false` 将各非静音帧归一化。
- 单独导出波表时用 `synth.table_frames` 替代 `duration`，保留一个波形定义，省略重放参数、效果和尾音，输出单声道浮点 WAV。范围 1–256 帧。原始表用于载入振荡器，试听用普通渲染结果。
- `analyze` 配 `options.audio_preview=true` 可在本地预听不超过 12 秒的合成干声。工程 Take 用 `synth` 替代 `input`，导出时生成相对路径 WAV，保留原请求便于改音色。合成成品返回的 `data.search.stdin` 可交给同来源的 [audio_find_similar](cli-api.md#相似音频工具)，也能从命中的 `asset_ref` 和帧区间再次取材。检索完全可选。

## 输入与时间

`agent dsp analyze --input -` 可查一个片段的样本与复数频谱。区间按源帧左闭右开，声道从 0 开始，频谱一次读一个声道。

```json
{"input":{"path":"source.wav","start_frame":0,"end_frame":4096},"options":{"samples":true,"spectrum":true,"fft_size":2048,"rows":4,"bins":256,"channel":0}}
```

- 编辑从所选片段的零帧起算。变长后按当前片段重新定位。逐点精确编辑可用 float64。变速曲线按输出时钟走，保时滑音用 `pitch_shift` 的 `semitones`。
- `align` 的 `offset_frames` 相对两选段起点，以参考帧计。正值表示将输入推迟。强负相关也可能有高 `confidence`，结合 `correlation`、`polarity` 和听感决定是否移动或翻转。

## 单文件示例

下例可分别传给 `agent dsp validate --input -` 和 `agent dsp render --input -`。预设与参数只演示写法。

```json
{"input":{"path":"impact.wav"},"quality":{"oversampling":8},"effects":[{"type":"multiband_transient_shaper","preset":"drum_punch","band2.attack_db":3},{"type":"bass_drop_shaper","preset":"sub_drop"}],"output":{"destination":"Renders","filename":"Drop.wav","tail_ms":400,"attenuation_db":-6}}
```

- `bass_drop_shaper` 把宽频素材分散到不同时间。`linear` 可按 `spread_ms` 控制跨度，`cascade` 通过多级全通塑形。色散不能补出缺失的低频。单文件用 `output.tail_ms` 留尾，多轨检查 `project.frames` 和 Take 所在 Item 的 `length`。
- 外部干轨与最小相位多段湿轨叠加时留意抵消。若有固定真峰值要求，将启用且 `ceiling_db` 固定的 `maximizer` 放在单文件链或工程 `master` 末级。局部削峰不保证最终真峰值。可用 `analyze` 回读成品检查 `true_peak_dbtp`、`integrated_lufs` 和帧数。

## CLI 工程格式与重渲染

下例可用 `agent dsp export-rpp --input -` 导出工程。外部侧链从发送轨指向接收轨，接收效果设 `sidechain:"external"`。

```json
{"project":{"sample_rate":48000,"tracks":[{"id":"body","parent":"bus","items":[{"position":480,"takes":[{"input":{"path":"body.wav"}}]}],"sends":[{"to":"air","sidechain":true}]},{"id":"air","parent":"bus","items":[{"takes":[{"input":{"path":"air.wav"}}]}],"effects":[{"type":"compressor","sidechain":"external","ratio":2}]},{"id":"bus","effects":[{"type":"ott","depth":0.15}]}]},"output":{"destination":"Delivery","filename":"Layered","stems":true}}
```

- 同时发声可分轨，同一 Item 的多个 Take 是备选，`active_take` 从 0 开始。工程按工程帧定位，也可在 Item 用 `"anchor":{"source_frame":120,"project_frame":2400}` 对准原录音中的点。
- 大工程可用 `--project-file project.json`，媒体路径相对此文件。重渲染时配合 `agent dsp render --input -` 和 `{"output":{"destination":"Delivery","filename":"Revision"}}`。REAPER 手改不会回写 JSON。分轨可能包含总线和返回，避免重复相加。
- 离线渲染不依赖宿主。工程包含实时效果时需要匹配的 AudioLibDSP.clap。结构自动化可能导出打印成品与静音分轨，见[自动化](envelopes.md)。需要可编辑工程或宿主复核时见[预混](premix.md)。
