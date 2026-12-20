# AudioLib Explorer 1.7.7 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.7) · [更新日志](Rust_Release_Notes.md) · [以声搜声](Rust_Timbre_Search.md) · [Agent 接口](Rust_Agent_API.md)

## 从 1.7.5 升级

1.7.6 仅保留 [Git 标签](https://github.com/Freedragonlancer/AudioLib-Explorer/tree/v1.7.6)，没有 GitHub Release。该标签中的 WAV 路径示例触发了技能包的本机路径检查。1.7.7 改用 `<authorized-wav-path>`，示例应替换为获准读取的 WAV 文件路径。原有打包器和隐私检查保持不变。无需迁移业务库或重建音色索引。

- 全范围搜索复用排名计算目录统计。路径索引尚未就绪时，结果和目录统计都回退到主字段。批量收藏更新合并刷新，Studio 星图缩小连线绘制区域。
- 以声搜声和文本任务分别保留选中项、筛选和列表位置。切换视图时继续当前试听。批量修改和移除操作需先切回文本任务，核对勾选对象。
- 相似检索排除库内参考和负例的来源文件。纯音高模式要求片段具有稳定谱峰。选定范围失效后，重新选择有效范围或主动取消限制再提交。
- 显示缩放变化后刷新列表 Waveform。同页历史刷新不再先清空列表，延迟计数不会重置翻页位置。Agent 可读取当前活动视图及匹配结果的筛选条件。

## 搜索验证

Windows x64、Ryzen 7 9800X3D、100 万条隔离合成记录。目标为 **P95 latency <500ms for 1M+ records**。以下为 [#551](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/551) 开发阶段的[基准记录](Rust_Validation.md)，未清空系统页缓存。

| 测试 | 条件 | P95 |
| --- | --- | ---: |
| 桌面首屏与目录模型就绪 | `metal` 命中全库，优化前后各 10 个独立进程 | 1,169.15 ms → 230.96 ms |
| 数据库全范围取页与目录统计 | 4 个查询词循环共 100 次，前 200 条，无排名缓存命中，不含打开库 | 234.37 ms |

后续变更没有修改排名或搜索任务执行代码。未在生产音效库测速。真实库规模、查询分布和设备都会影响结果。

## 版本与验收

正式发布时间为 2026-12-19 21:33:06 UTC（北京时间 2026-12-20 05:33:06）。[修复与版本准备 #555](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/555) 产生候选提交 `2c90aa32c74f04be767f4219aa09b86adac308e3`。[晋级 #556](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/556) 提交 `ed4c74d8fda35b40d53ed98c63f05d253b6cdfd8` 与候选文件树一致，注释标签对象为 `b8404f735cd6f2f36772bcf3bafa904dde99545d`。

- [#549](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/549) 至 [#552](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/552) 已覆盖 Windows ASIO 严格 Clippy、检索、界面交互、数据保护、库管理和播放 IPC。本轮沿用这些结果。缩放变化通过 Slint 事件验证，未使用实体多屏或测试真实 ASIO 设备延迟。
- 1.7.7 相对 1.7.6 仅调整技能文档示例、版本与升级日志。复用 `2d3fcd2` 的 Mac 服务端严格 Clippy、数据库范围搜索、相似检索、HTTP 及真实 Style 128 CPU 推理回归。两端客户端重新编译，按 1.7.7 标签分别打包并通过原生启动验收。
- 独立 Git 测试库使用相同技能树完成打包，发布资产回归 116 项通过。Windows 重新核对 39 个 Agent 操作描述和 10 个音频工具。Windows、Mac CLI 导出和独立技能包的 42 份文件均与标签内容相符。
- 1.7.7 Beta 服务刷新、提交、根目录探测通过。Windows 冒烟 10/10，119.9 秒同步 909,342 条。配置根内串流抽测 20/20，另有 828,780 条记录位于配置根外，无法经该测试服务串流，与 1.7.5 一致。
- Mac 使用临时签名，未经 Apple 公证。Linux ARM64 原生包仅供 Docker 使用，AMD64 在 Apple Silicon 上仿真构建和验收。两种镜像各通过 8 项检查。
- 发布后核对 Windows 固定安装的 923 个文件、两个 EXE 哈希、CLI 版本与隔离启动。独立 CLAP 包通过 15 个效果器的核验，安装后比对了插件哈希。

## 构建与上传

Windows 和 Mac 客户端 Beta 构建分别用时 1,883.7 秒和 1,339.9 秒，正式标签复用后分别用时 1.7 秒和 3.8 秒，打包与验收另计。AMD64 使用上一次公开版 1.7.5 的输入收据核对工具链。Windows、Mac、Linux AMD64 发布缓存分别保留约 6.11、4.42、1.07 GiB，均在各自 8 GiB 预算内。

9 对资产共用两个上传通道，未发生断线补传。ARM64 和 AMD64 镜像归档 POST 分别耗时 613.6 秒和 768.6 秒，按起止时间计算重叠 474.5 秒。从首个镜像开始上传到最后一个镜像传完共 907.8 秒，校验文件和远端核验另计。

## 正式归档

发布前后核验 18 项资产的名称、大小、上传状态和 SHA256，下载核对 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.7.7-win-x64-clap.zip` | 859843 | `ce933a6ec6f95b0a1559f44fbfe2a66db4c47e6a542ea056ab288a138afb87a3` |
| `AudioLibExplorer-v1.7.7-cli-skill.zip` | 76831 | `ac4f4aa62b128d9ab138a3e1f51379974f39ff8a2e24002d8b82b002430ce779` |
| `AudioLibExplorer-v1.7.7-macos-arm64.zip` | 48340232 | `e935d6e71345864bac949605915e3b14595077a646c390c78b4ab8828ce3488d` |
| `AudioLibExplorer-v1.7.7-win-x64-portable.zip` | 62798657 | `09c8be9968843848bb3e3dab885efd516bc1abd30f871fec1a5db9e798a07516` |
| `AudioLibServer-v1.7.7-docker-linux-amd64.tar.gz` | 224291649 | `872d9c5965daaf371dcf47cbe15a7e7ef29690a2e9444ecb0b56c7b84abf6b58` |
| `AudioLibServer-v1.7.7-docker-linux-arm64.tar.gz` | 205997103 | `d4753a44770ff35c6c49d992f6ffd3575d4ac075d975432d44b12e521008c462` |
| `AudioLibServer-v1.7.7-linux-x64.tar.gz` | 18278738 | `7462b91e7a44af68781f2e24438f0eb6529ae0292d6c46066143a78f5fc3a995` |
| `AudioLibServer-v1.7.7-macos-arm64.tar.gz` | 16952726 | `45e37a2ba771f9afb56fc0374547652b65f7d8dd18c3141f8f6776e88335c2cc` |
| `AudioLibServer-v1.7.7-win-x64.zip` | 19404347 | `a3d3c54204acf8061da75e4315fb13bf92b695457f5dc6bd460a4c4d898a2f4b` |
