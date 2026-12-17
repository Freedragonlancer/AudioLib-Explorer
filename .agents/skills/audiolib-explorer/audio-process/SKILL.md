---
name: audio-process
description: 从零合成声音或处理 AudioLib 素材与 WAV/BWF。适用于波表与谐波设计、FM、PM、AM、录音重合成、DSP、混音和 REAPER 工程。
---

# Audio Process

想保留什么，想改变什么？由 Agent 决定用剪辑、合成、效果器、宿主或其他合适的方法。可以只改一处，也可以重构声音。预设、分层和效果链都是试验起点。

## 按问题选参考

- [离线合成](../references/dsp.md#离线合成)可直接发声，也可把录音变成能重新演奏的波表。用 `agent dsp describe --tool synth` 取模板，按创作意图选择声源和调制。默认 `ultra`，试音可选 `preview`。效果链超采样单独设置。
- 毛刺、底噪或局部干扰见[修复](references/corrective-dsp.md)。起音、运动感和同步见[构建](references/constructive-dsp.md)。
- 想换发声方式可借鉴[创意 DSP](references/creative-dsp.md) 或[效果链对照](references/effect-chain-recipes.md)。精确塑形见[包络、侧链和函数](../references/envelopes.md)。
- 多层遮挡、动态和峰值见[混音](references/mix-dsp.md)。涉及工程交接见[预混与 REAPER](../references/premix.md)。需要创作方向见[声音设计](../references/sound-design.md)。

## 使用 AudioLib DSP

按 [AudioLib Explorer](../SKILL.md#定位程序) 定位 CLI。`agent dsp list` 查当前工具，`agent dsp describe --tool <id>` 查参数和调用模板。见[工具分组、请求与工程示例](../references/dsp.md)。本地处理可独立运行。库素材沿用原来源和引用，远程处理可能下载原件。

用户未指定 `AUDIOLIB_CLI` 且主程序缺少所需能力时，可查用户级 `$HOME/.agents/skills/audiolib-explorer/audio-process/local-cli.json`。普通 DSP 备用程序用 `dsp_cli_path` 和 `dsp_cli_sha256`，合成专用程序用 `synth_cli_path` 和 `synth_cli_sha256`。只用校验通过的绝对路径，复核能力和工具清单。备用程序仅用于 `agent dsp`，音库查询沿用主程序及原来源。

在授权副本上处理，保留原件和必要的来源、切点与同步信息。按目的核对实际输出，例如变速后的落点、尾音、峰值或循环接缝。比较音色可用等响度旁路对照。只有实际听过才给[听感判断](../references/critical-listening.md)。
