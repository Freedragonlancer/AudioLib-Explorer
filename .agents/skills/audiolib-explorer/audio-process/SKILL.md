---
name: audio-process
description: 处理 AudioLib 素材或本地 WAV/BWF。适用于声音设计、剪辑修复、创意 DSP、包络与变调、混音、干湿对照和 REAPER 工程。
---

# Audio Process

想保留什么，想改变什么？由 Agent 决定用剪辑、合成、效果器、宿主或其他合适的方法。可以只改一处，也可以重构声音。预设、分层和效果链都是试验起点。

## 按问题选参考

- 毛刺、底噪或局部干扰见[修复](references/corrective-dsp.md)。起音、运动感和同步见[构建](references/constructive-dsp.md)。
- 想换发声方式可借鉴[创意 DSP](references/creative-dsp.md) 或[效果链对照](references/effect-chain-recipes.md)。精确塑形见[包络、侧链和函数](../references/envelopes.md)。
- 多层遮挡、动态和峰值见[混音](references/mix-dsp.md)。涉及工程交接见[预混与 REAPER](../references/premix.md)。需要创作方向见[声音设计](../references/sound-design.md)。

## 使用 AudioLib DSP

按 [AudioLib Explorer](../SKILL.md#定位程序) 定位 CLI。`agent dsp list` 查当前工具，`agent dsp describe --tool <id>` 查参数和调用模板。见[工具分组、请求与工程示例](../references/dsp.md)。本地处理可独立运行。库素材沿用原来源和引用，远程处理可能下载原件。

仅当主程序缺少 DSP 且用户未指定 `AUDIOLIB_CLI` 时，可用用户级 `$HOME/.agents/skills/audiolib-explorer/audio-process/local-cli.json` 的绝对路径 `dsp_cli_path`。核对 `dsp_cli_sha256` 和能力后，仅用于 `agent dsp`。

在授权副本上处理，保留原件和必要的来源、切点与同步信息。按目的核对实际输出，例如变速后的落点、尾音、峰值或循环接缝。比较音色可用等响度旁路对照。只有实际听过才给[听感判断](../references/critical-listening.md)。
