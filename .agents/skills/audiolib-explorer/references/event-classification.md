# 事件与播放行为

先问“如果玩家只听懂一件事，应该是哪件”。据此决定主要事件，确有不同任务时再加辅助类型。主要事件决定先查哪份指南，辅助类型用于补具体缺口。世界观、声源材质、层职责、播放行为分别判断。遇到新类型用可听动词描述，允许新增类别。

| 主要事件 | 玩家需要听懂什么 | 设计指南 |
| --- | --- | --- |
| Impact | 接触、阻力、轻重差异 | [命中](design-guides/impact.md) |
| Movement / Whoosh | 速度、方向、最近点 | [运动](design-guides/whoosh.md) |
| Magic / Energy | 超现实状态、能量变化、流派身份 | [魔法与能量](design-guides/magic-energy.md) |
| Mechanical | 哪个部件运动、传动是否完成 | [机械](design-guides/mechanical.md) |
| Organic / Gore | 有机形变、受力和释放 | [有机材质](design-guides/organic-gore.md) |
| Destruction | 一件东西怎样失去结构 | [破坏](design-guides/destruction.md) |
| Explosion | 突然释放的规模、介质与距离 | [爆发](design-guides/explosion.md) |
| Creature | 生命、意图、体型和状态 | [生物](design-guides/creature.md) |
| Foley | 表演、接触和材质的可信度 | [拟音](design-guides/foley.md) |
| Ambience | 地点、时间、环境状态、景深 | [环境](design-guides/ambience.md) |
| UI / Feedback | 操作结果、信息等级 | [交互反馈](design-guides/ui.md) |
| Tonal / Musical SFX | 调性、音程、节奏传递的含义 | [调性声音](design-guides/tonal.md) |

## 再确定时间归谁控制

- One Shot 的长度由动作与混音窗口决定。Rapid Repetition 可以叠加到单次事件上，用实际最密间隔听尾音、节拍和疲劳。
- Loop 关注重复与接缝。Start / Sustain / End 还需覆盖提前退出、重入和跨段连接。两者读[持续与循环](design-guides/loop.md)。
- Sequence 固定节奏可整体设计。受玩家、网络或动画分支影响时，分开可取消的阶段，逐段声明锚点及谁负责停止前段。
- Parameter Driven 明确速度、距离、能量等驱动量的端点、变化方式与切换过渡。听最低、中间、最高与快速反转，避免同一变化在音频和引擎重复执行。

## 冲突与拆分

魔法命中若关键在“打中了”，以 Impact 为主，Magic 负责来历。吸收命中后转化为护盾，若关键在“转化成功”，可交换主次。角色动作里同时有可独立取消的蓄力、发射、可变飞行与可能缺席的命中时，分别建事件。瞬发与持续声可以共享身份，不能共享整段固定时序。

同一块碎裂声在近景可表达结构坍塌，在远景可能只是环境。拿掉它，先问丢失的是事件含义、材质、空间还是信息优先级，再选[分层职责](layer-design.md)。
