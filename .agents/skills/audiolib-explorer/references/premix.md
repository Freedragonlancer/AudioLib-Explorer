# 预混与可编辑工程

按后续想独立修改的声音分轨，例如保留一个触点推子，或让几层共同控制远近。保持共同零点、相对增益、同步锚点与尾音。总线和返回只计入一次。可按[混音问题](../audio-process/references/mix-dsp.md)比较旁路、实际增益与连续触发的效果。

需要保留实时效果和路由时可用 [DSP 工程导出](dsp.md#cli-工程格式与重渲染)。已有对齐音频时，也可直接在 DAW 编辑，或用下方脚本合轨。

## 可选合轨工具

[prepare_premix.py](../audio-process/scripts/prepare_premix.py) 把对齐的 WAV/BWF 浮点求和，生成带相对路径的 `Premix.rpp`、`Layers/` 和 `Layout.json`。不加效果或归一化。使用 Python 3.10+、NumPy 和 SoundFile，从技能根目录运行，输出目录须为新目录。

```powershell
python audio-process/scripts/prepare_premix.py "Session/layout.json" "Session/Premix"
```

`layout.json` 用 UTF-8 保存。`groups` 的键为推子名称，值为该组接受的自定义职责。每个事件可用不同的组，整份清单至少一个推子，每组至少用一次。下面的两个推子仅为示例。

```json
{
  "groups": {"Touch":["contact","grain"],"Space":["echo"]},
  "events": [{
    "name":"Release 01",
    "tracks":{
      "Touch":[{"path":"prints/body.wav","role":"contact"},{"path":"prints/detail.wav","role":"grain"}],
      "Space":[{"path":"prints/space.wav","role":"echo"}]
    }
  }]
}
```

- 使用清单所在目录内的相对路径。全工程采样率和声道布局一致，支持单声道、立体声。同一事件的所有输入帧数相同，避免重复引用。不同事件可有不同长度，`gap_ms` 设置分区间隔。
- 可沿用[常见分层标识](layer-design.md)。若任一组声明了 `main`，每个事件都要包含主组，使用带职责的对象时还检查所有 `main` 输入求和非静音。旧式路径字符串与对象按事件二选一。未指定主职责或使用旧式路径时，`main_source_check` 为 `unverified`。整段求和始终检查静音和回读误差。
- 报告包含帧位置、采样峰值和求和残差。需要交接时检查工程搬迁后的媒体、分区与实际可编辑性。初始工程只证明已打包，宿主预混、渲染和[游戏内验收](sound-design.md#游戏音效交付与验收)分别按实际完成情况说明。

## 宿主验证

仅在任务需要时启动 REAPER。使用独立配置、工程副本和合适的测试设备，避免干扰当前会话。Windows 后台实例可用 `Start-Process -WindowStyle Hidden` 和 `-newinst -nosplash -cfgfile`，离线渲染可用 `-renderproject`。只验证 AudioLib CLAP 时可用 Dummy 设备和独立空 VST 路径，完成后核对输出和本次进程退出情况。

要求相位对照时，从零帧连续渲染相同长度、采样率和声道的浮点 WAV，启用延迟补偿，关闭归一化、抖动和额外尾音。直接逐样本相减，报告峰值、RMS、帧数与声道。若不一致，检查插件版本、工程时钟、上游延迟与[自动化来源](envelopes.md)。
