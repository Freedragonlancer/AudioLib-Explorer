# Bass Drop Shaper · 全通色散与低频扫落

工具 ID 为 `bass_drop_shaper`。适用于鼓、落地、转场、机械冲击和短促的合成音效。先查 `AudioLibCli agent dsp describe --tool bass_drop_shaper`。工具作用于输入中已有的频率。要让单一正弦持续下滑，用 `pitch_shift` 的半音曲线，或用 `varispeed` 同时改变速度和音高。

## 听到的是哪些频率先到

宽频冲击中的不同频率原本几乎同时出现。高频先到，中频和低频依次落后，就能听出向下的扫落。决定到达时间的是群延迟，即负相位对角频率的导数。线性相位通常给所有频率相同的延迟。这里的 `linear` 指**群延迟随 Hz 呈直线变化**，对应带内二次相位。

| 模式 | 参数 | 适用场景 |
| --- | --- | --- |
| `linear` | `low_hz`、`high_hz`、`spread_ms`、`direction` | 让特定频率按画面帧、节拍或另一层的起音抵达 |
| `cascade` | `frequency_hz`、`q`、`stages` | 反复迭代二阶全通。需要弯曲、聚焦的鼓身或短促弹跳感时使用 |

单次请求只写所选模式的参数。CLAP 会同时显示两个模式的控件，只有当前模式对应的控件生效。默认全湿。全局 `mix`、`input_db` 和 `output_db` 支持关键帧。其余参数决定滤波器或卷积核结构，请停播后改动，或将不同设置做成独立 Take 比较。

### 从目标时间反推设置

`direction:"down"` 在频带内部采用 `delay_ms = spread_ms × (high_hz − f) / (high_hz − low_hz)`。`up` 用 `spread_ms − delay_ms`。频带外保持端点延迟。频带宽度至少 100 Hz，上界低于原始 Nyquist 频率。时间跨度 0–600 ms。为了降低端点振铃，两个拐角会在不超过左右各 16 Hz 的范围内圆滑过渡。窄频带时端点偏差占比更大。若需对准画面，尽量将目标频率放到带内。

例如想让 140 Hz 比 740 Hz 晚 150 ms。选 40–840 Hz，跨度填 `150 × 800 / 600 = 200` ms。以下为 48 kHz 脉冲测试数据，已扣除处理器统一延迟。数值是各频率邻域的群延迟，不能直接当作整段波形的峰值位置。

| 频率 | sub_drop，向下 | up 方向，沿用同一组频率和跨度 | phase_thump，32 级 |
| ---: | ---: | ---: | ---: |
| 40 Hz | 199.00 ms | 1.00 ms | 123.22 ms |
| 140 Hz | 175.00 ms | 25.00 ms | — |
| 155 Hz | — | — | 65.72 ms |
| 440 Hz | 100.00 ms | 100.00 ms | 14.51 ms |
| 740 Hz | 25.00 ms | 175.00 ms | — |
| 840 Hz | 1.00 ms | 199.00 ms | — |

### 经典多次全通

`cascade` 模式使用 1–128 个独立状态的二阶全通串联。级数加倍时，同一频率的群延迟也加倍。先定 `frequency_hz`，再定 `q`，最后调整 `stages`。低 Q 形成较宽的延迟分布，高 Q 把延迟集中在中心频率附近，容易出现带音高的尾巴。提高 Q 后，曲线可能在带内出现峰值，两侧不再是单向扫落。全湿、固定参数时，各级理论幅度均为 1。实际波形峰值、真峰值和响度仍会变化。

| 预设 | 起点 | 制作建议 |
| --- | --- | --- |
| `tight_kick` | 45–455 Hz，48 ms 下落 | 鼓身略落后于击打。快速节奏从这里开始 |
| `sub_drop` | 40–840 Hz，200 ms 下落 | 低频冲击、转场。让中低频在干声起音后展开 |
| `reverse_rise` | 60–2060 Hz，250 ms 上行 | 倒吸感、UI 蓄力。保持原件正向播放 |
| `phase_thump` | 155 Hz，Q 0.5，32 级 | 先试 8、16、32 级，观察低频是否挤到下一拍 |
| `laser` | 1450 Hz，Q 1.8，80 级 | 处理短噪声、卡扣和合成脉冲，另留较干的点击层 |

## 公开制作经验与本工具的用法

- [Richard Veenstra 在 Ableton 的电影预告音效教程](https://www.ableton.com/en/blog/learn-how-to-make-high-impact-sounds-for-movies-and-trailers/)展示了分别处理高频打击、低频、空间和质感层的方法。这里建议把画面同步点留给干声，色散主要放在另一条有中低频的轨道上。避免两条轨同时保留相同的超低频。
- [Taika Sound Design 的全通实验](https://avarethtaika.com/2021/09/13/allpass-filters/)用扫频噪声、低频冲击和有音高运动的合成音说明相位处理的用途。先用短促宽频信号辨认延迟方向。若已有长下滑音，先缩短 `spread_ms`，再判断是否还需要音高曲线。
- [Protostar 的鼓声设计教程](https://kilohearts.com/blog/phase_plant_sound_design_with_protostar_part_2)把音高和音量包络、采样叠层与色散放进同一工作流。可以先用多段瞬态塑形突出鼓头再色散，或先色散再收短低频尾音。前者可使进入色散的短脉冲更突出，后者会改变已经展开的包络。
- [Kilohearts Disperser 官方手册](https://kilohearts.com/docs/disperser)介绍了级数、频率、Q 和波峰因数的关系。本项目使用独立算法和参数范围。多个同频全通串联会放大一条已有的群延迟曲线。需要指定频率到达时间时用 `linear`。

以上预设数值、层次安排和对照测试均为本项目设计，未对商业插件做参数映射。

## Agent 调用

下例在已创建的输出目录或新目录生成新文件。换成授权 WAV、BWF 或库内引用，先 `validate`，再 `render`。同一请求用 `export-rpp` 时将文件名换成目录名。

```json
{"input":{"path":"impact.wav"},"quality":{"oversampling":8},"effects":[{"type":"multiband_transient_shaper","preset":"drum_punch","band2.attack_db":3},{"type":"bass_drop_shaper","preset":"sub_drop"}],"output":{"destination":"Renders","filename":"Drop.wav","tail_ms":400,"attenuation_db":-6}}
```

比较级联版本时只替换第二个效果器。

```json
{"type":"bass_drop_shaper","mode":"cascade","frequency_hz":155,"q":0.5,"stages":32}
```

1. 在源起音前尽量保留约 150 ms 空白，便于保留卷积前沿。单文件 `output.tail_ms` 默认 0，可设到 10000。渲染器在离线编辑后、实时效果链前补零。默认不会增加文件时长。线性模式先留 `spread_ms + 150` ms，级联模式先留 500 ms 并检查末端能量。低频、高 Q 和多级串联可能需要更长的尾音。
2. 单输入直接导出 RPP 会同步延长非循环 Item。显式多轨工程改用 `project.frames` 留出轨道和总线的尾音。Take FX 还需延长对应 Item 的 `length`。切换不同设置可使用备用 Take，叠层需要独立轨道。
3. 同一信号的原件和色散版并行混合时可能梳状抵消。先独听全湿，再与单独的干声起音混合。检查单声道、测量低频能量及 `true_peak_dbtp`，按综合响度匹配后对照。要控制最终峰值，在总线最后设置固定上限的 `maximizer`。
4. 4× 或 8× 处理。Windows x64 CLAP 向宿主报告卷积保护区、分块及升降采样延迟，保留创作性频率延迟。两种模式共享宿主延迟以支持工程恢复。高采样率或长扫落优先离线渲染。频繁切换结构参数可能触发宿主重启处理器。

## 实现依据与边界

[Canfield-Dafilou 和 Abel，DAFx 2018](https://www.dafx.de/paper-archive/2018/papers/DAFx2018_paper_22.pdf#page=1)讨论了从群延迟轨迹积分得到相位并用于声音合成的方法。[Abel 和 Smith，DAFx 2006](https://www.dafx.de/paper-archive/2006/papers/p_013.pdf#page=1)讨论了用高阶全通逼近色散的方法。本项目的线性模式直接对目标曲线积分，构造共轭对称单位模频响，通过带保护区的有限脉冲响应和分块卷积实现。有限截断会引入幅度误差。级联模式采用预畸变状态变量全通节。详见[实测记录](Validation.md)、[调用说明](README.md)。
