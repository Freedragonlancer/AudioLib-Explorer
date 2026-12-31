**中文** · [English](CHANGELOG.en.md) · [返回 README](README.md) · [GitHub Releases](https://github.com/Freedragonlancer/AudioLib-Explorer/releases)

# 更新日志

**[v1.7.17 更新](doc/Rust_Release_1.7.17.md)**　Agent 可自主选词检索、预览编辑。提交远程编辑前请先升级服务端。

**[v1.7.16 更新](doc/Rust_Release_1.7.16.md)**　全部收藏时后台处理并反馈实际数量，修复侧栏封面变灰。

**[v1.7.12 更新](doc/Rust_Release_1.7.12.md)**　点击目录名选中，点击箭头展开或收起。修复 Windows GPU 模式下的整窗闪白。

**[v1.7.11 更新](doc/Rust_Release_1.7.11.md)** Windows 可选择软件渲染、GPU 加速或自动检测，默认软件后端保障兼容。

**[v1.7.8 更新](doc/Rust_Release_1.7.8.md)** 从以声搜声结果右键定位到源文件所在目录，保留原搜索和参考音。CLI 技能入口保留常用流程，可按需查阅参考文档。

**[v1.7.7 更新](doc/Rust_Release_1.7.7.md)** 全范围搜索更快显示结果和目录统计。以声搜声与文本任务各自保留选中项、筛选和列表位置。修复缩放后的 Waveform 显示、历史刷新和翻页问题。

**[v1.7.5 更新](doc/Rust_Release_1.7.5.md)** 在目录树中展开和筛选索引路径。专辑选择器合并同名标签，保留各项原始 ID，不再列出由目录名生成的备用项。

**[v1.7.4 更新](doc/Rust_Release_1.7.4.md)** 将多个目录和专辑合并为一个建库任务，重叠文件只计算一次。新版客户端和服务器可协商压缩传输，减少远程 Style 建库流量。

**[v1.7.3 更新](doc/Rust_Release_1.7.3.md)** 为 Style 128 选择自动、CUDA 或 CPU，查看本机速度和共享索引进度。Windows x64 可按需安装或复用 GPU 运行库。

**[v1.7.2 更新](doc/Rust_Release_1.7.2.md)** 批量拖入参考音，快速标记正负参考，使用 Agent 批量试听。客户端可直接下载公开版 Style 128。原 DSP 索引可复用，使用新版模型请主动补建 Style。

**[v1.7.1 更新](doc/Rust_Release_1.7.1.md)** 支持在客户端[安装并验证 Style 128](doc/Rust_Timbre_Search.md#安装与验证模型)，按目录或专辑查看音色索引覆盖量，管理缓存与建库任务。请先配置模型来源或导入本地文件。

**[v1.7.0 更新](doc/Rust_Release_1.7.0.md)** 新增[以声搜声](doc/Rust_Timbre_Search.md)，用 DSP 384、AI 音色 Style 128 或融合模式查找近似片段。首次使用可从一个目录开始，仅建 DSP 无需额外模型。另有离线合成、再合成与桌面服务器升级入口。

**[v1.6.1 更新](doc/Rust_Release_1.6.1.md)** 减少列表重绘，优化 Waveform 绘制和 Studio 缩放布局。Agent 技能补充组合检索与 DSP 示例，预混脚本支持自定义分组。

**[v1.6.0 更新](doc/Rust_Release_1.6.0.md)** 支持按目录和音效库交叉检索、设置[共享评分](doc/Rust_Agent_API.md#评分)，并可一键定位正在播放的音效。共享库请先升级服务器并重新同步。

**[v1.5.0 更新](doc/Rust_Release_1.5.0.md)** 用[收藏标签](doc/Rust_Library_Management.md#收藏标签)分组整理音效，一次收藏跨页搜索结果。使用共享库时，请先升级服务器并重新同步。修复拖出文件后滚轮无法滚动的问题。

**[v1.4.1 更新](doc/Rust_Release_1.4.1.md)** 搜索默认覆盖已索引目录，收藏可查看来源。DSP 支持参数包络和自定义波形塑形。[Windows CLAP 插件](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibDSP-v1.4.1-win-x64-clap.zip) 现含 15 个效果器。旧工程建议先用副本复核饱和度与分频附近的电平。

**[v1.4.0 更新](doc/Rust_Release_1.4.0.md)** Agent 可用 [DSP CLI](doc/dsp/README.md) 离线编辑音频、做分层混音并导出 REAPER 工程。[Windows x64 CLAP 插件](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibDSP-v1.4.0-win-x64-clap.zip) 提供 14 个效果器。

**[v1.3.0 更新](doc/Rust_Release_1.3.0.md)** 彩色 Waveform 可直接读取 [REAPER 的 `.reapeaks` 缓存](doc/Rust_Spectral_Audition.md#reapeaks)。Agent 可比较分段峰值、测量原件响度和真峰值。服务端默认在启动时迁移资料库，升级前请先[备份并更新客户端](doc/Rust_Schema9_Migration.md)。
