# 声音设计

谁在听，什么变化值得被听见？可以从一个动作、一块有趣的材质、节奏或留白开始。以下思路可独立使用。

- **找方向**　用[艺术方向](art-direction.md)和[事件示例](event-classification.md)探索辨识度。比如同样是[能量释放](design-guides/magic-energy.md)，既可以让共振突然解体，也可以让背景瞬间安静。
- **找声音**　[录音与其他声源](source-selection.md)、[音效库](semantic-search.md)、[获授权的生成音频](ai-audio-generation.md) 都可单独使用。记录实际采用的来源与片段，区分检索、生成和合成。
- **塑造变化**　[分层](layer-design.md)、[时域、频域和空间](temporal-spectral-spatial.md)、[DSP](../audio-process/SKILL.md) 可以解决具体问题。单段表演成立时也可直接使用。剪辑或变速后核对动作锚点。
- **判断效果**　在目标语境中[试听](critical-listening.md)。持续声可查[循环与退出](design-guides/loop.md)，重复触发可查[变体](variation-design.md)。根据真实播放间隔判断是否掩盖下一次动作。

## 游戏音效交付与验收

按用户要求和项目规范决定交付内容。

- 要音频时，核对约定事件、变体、格式、同步点、尾音和循环边界。需要可编辑工程时，按独立修改需求保留[分轨、自动化和相对路径媒体](premix.md)。
- 涉及接入时，核对资源映射、触发条件与播放参数。需要[游戏内验收](in-game-review.md)时，在目标场景验证，说明触发方式和实际结果。分别说明已导出、已接入和已实机验证的范围。
