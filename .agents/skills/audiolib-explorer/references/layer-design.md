# 制作层归类与取舍

**按静音后最先丢失的听觉信息确定主职责。** 先把候选放回完整事件，匹配对照响度，再判断去掉它的损失。允许一层兼任多个功能，给它一个主要归属、可选的辅助说明和一个可听的保留理由。不要因复合功能重复叠加同一信号，也无需建满所有层。

| 一级职责与合轨标识 | 可用的内部职责 | 优先监听 |
| --- | --- | --- |
| Main Design · `main` | Signature 身份、Tonal Body 调性主体、Physical Body 实体动作、Designed Body 重构主体、Evolution 核心变化 | 主体或主体组合独奏，动作和风格是否成立 |
| Whoosh · `whoosh` | Air Movement 位移、Pressure 空气压缩、Pass-by 掠过、Swish 轻扫、Turbulence 扰流、Reverse / Suction 吸入 | 最快、最近、停下是否各在正确时刻 |
| Power and Texture · `power_texture` | **Power** 下潜、重量、Punch、身体支撑、规模感。**Texture** 有机、湿润、颗粒、摩擦、金属、空气、谐波、电流 | 分别听重量和材料，减重时材质应可辨，去纹理时力度应可判断 |
| Transient or Sweetener · `transient_sweetener` | **Transient** Attack、Snap、Crack、Contact。**Sweetener** Accent、特征细节、反差或点睛 | 前者定位时刻，后者增加个性，可以出现在任何阶段 |
| Tail · `tail` | Natural Decay、Resonance、Reverb、Delay、Debris、能量消散、环境回应 | 分辨物体自身的余振和环境回应，判断留白、距离及下一次触发 |

Power 与 Texture、Transient 与 Sweetener 分开做决定。内部命名可用中文或项目词汇，合轨脚本只使用上表一级标识。以声音功能为单位，可以由多个来源共同完成，也允许一条完整表演独立成立。

## 归类冲突

- 一段气流消失后，法术失去身份，就让它承担 Main，运动为辅。若只损失了掠过速度，把它归 Whoosh。抽掉后一切照旧，先试删除。安静层要连同低音量、远近和叠加场景一起判断。
- 空气压力沿着运动改变距离感时属 Whoosh，支撑重量时属 Power。身体受力本身是辨认事件的关键时可以归 Main。高频不天然属于 Transient，低频也不天然属于 Power。
- 一声细响若负责点准接触，归 Transient。若只增加趣味，归 Sweetener。若是唯一能识别成功与失败的提示，归 Main。拖得长的主体仍可归 Main。
- 动作沿途的细碎声属于 Texture。主体停下后的碎片回应可归 Tail。两个成分需要相反的推子或时序调整时，优先用独立录音、分段或可逆处理拆开。

## 从制作层到推子

先按[时频与空间](temporal-spectral-spatial.md)解决碰撞。判断独立修改时最常用的动作，例如“保留落点，换掉湿度”“缩短远场，保留体积”。在工程备份中分开需要独立控制的内容，始终跟随主体的细节可并入主体。内部子类可以分属不同推子，同一份音频只计入一次。检索标签、模型来源、频段、轨道数均不能证明艺术职责成立。
