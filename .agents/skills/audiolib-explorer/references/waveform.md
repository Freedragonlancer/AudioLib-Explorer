# 用 Waveform 选材与定位

先看 `agent capabilities` 的 `data.operations`，按操作逐项确认。优先用主 CLI。只有查询 REAPER 文件时，无需配置音库。

若主 CLI 缺少某个波形操作，且没有显式设置 `AUDIOLIB_CLI`，用户级 `local-cli.json` 可为该操作单独提供 `waveform_cli_path` 和 `waveform_cli_sha256`。仅接受用户目录中与主绑定同一文件里的绝对路径和完整 SHA256。先校验文件哈希，再检查备用 CLI 的 capabilities 支持 API v1 和所需操作。查询库素材须沿用主 CLI 的来源和原始 asset_ref。此绑定只用于 `waveform` 和 `reapeaks`。主程序升级后逐项优先用主程序，其他操作始终用主程序。

没有可用的波形操作、备用文件失效或校验失败时，说明限制。旧版仍可用 `probe`、`resolve` 或 `export` 取得已筛选的 WAV，在本地计算同类指标。服务器原件可能较大。不要声称已读取新版波形，也不要自动换安装或同步。

## 从摘要到源帧

以下命令均接在 AudioLibCli 后，参数由进程参数数组传入。用实际素材引用替换占位符，沿用搜索的来源。

1. 对入围候选运行 `agent waveform --ref <asset_ref> --buckets 128 --colors false --summary-only`。从每声道的 `summary` 找电平、峰值所在帧区间和起伏。保留颜色时，`peak_spectrum` 也给出该桶的主频、音调性及 RGB。服务器模式直接请求服务端波形。一次一个引用，保留候选与结果的映射。
2. 用 `agent waveform --ref <asset_ref> --buckets 128` 查看全貌。一次有多个动作时，按 RMS 上升和峰值之间的低谷分段，分别试听。全局峰值可能在第二次或更晚的动作。
3. 对目标加前后余量，用 `agent waveform --input -` 传入例如 `{"ref":"<asset_ref>","start_seconds":0.15,"end_seconds":0.65,"buckets":256}`。也可换成成对的 `start_frame`、`end_frame`。只传一组。用 `agent describe waveform` 查看约束。每声道 64–2048 个目标桶，总预算 32768。缩小区间比盲目增加桶数更有用。
4. 以 `data.columns` 解读 `peaks[声道][桶]`。第 i 桶的左端为 `start_frame + i * bucket_frames`，右端为该值加桶宽并截到 `end_frame`，含左不含右。除以 `sample_rate` 得源秒数。若要样本级定位，将峰值桶再查询至 `bucket_frames=1` 或核对 PCM。用源帧交给 [导出](asset-export.md)。保留前奏、尾音和交叉淡化余量。时间轴以原件为准，试听变速和移调不改变源帧。

## 读数与判断

- `min/max/rms` 为原始线性幅度，满刻度为 1，逐文件归一化会破坏跨素材比较。峰值取两端绝对值的最大值。`peak_dbfs` 是样本峰值，`peak_range` 是最早最强桶。整体 `rms_dbfs` 按实际帧数计算。`crest_db` 是峰值相对 RMS 的差。静音的对数值用 null 表示。
- `nonzero_rms_p95_p10_db` 描述非零桶的电平起伏。仅比较近似相同桶时长与截取范围。它和峰均比都不能代替真峰值、LUFS 或 LRA。脉冲层看起音速度和峰均比，循环层看持续性、局部电平及罕见突发。
- `dominant_hz`、`tonality`、`rgb` 表示频谱特征和配色。优先参考持续且音调性高的片段。宽带噪声、静音、过短窗口或相邻重复色值无法证明音高。主频可能是泛音。关颜色或无数据时相关列为 null。最终调音、相位和循环仍应检查 PCM 并试听。
- 整份 JSON 留在本地。给模型汇总声道、关键时间点和少数异常桶即可。需要人看时才画 Waveform，按峰值包络绘制并保留统一幅度刻度。

## REAPER 缓存

仅对用户指定或已核实的本地缓存路径，若支持，运行 `agent reapeaks --path <file.reapeaks> --buckets 128`。不需要库。RPKN/RPKL 使用相同列，按照最细缓存桶向外对齐，返回的是覆盖范围上界。每个输出桶取最强原桶的频谱特征，缺失保留 null。RGB 来自 AudioLib 配色。缓存没有可还原的逐桶 RMS，相关统计为 null。

散列缓存名、低 32 位大小和时间戳不能证明关联。保留 `source_verified=false`，禁止按猜测自动绑定库素材。精确裁切、剪接与导出前回到原始素材核实。
