# DSP 工具与工程

`AudioLibCli agent dsp list` 返回当前构建的工具。1.6.0 的 `catalog_revision=2` 有 24 项，按 `role` 分为 6 组。看清单的 `status`、`action`、`insertable` 和 `writes_files`，再按需从 `describe` 查 `placement`。`clap=true` 表示插件包支持该效果，本机安装情况另查。

## 工具分组

| 角色 | 工具 ID | 用途与调用 |
| --- | --- | --- |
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
