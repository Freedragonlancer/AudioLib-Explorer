# AudioLib Explorer 1.4.0 发布记录

[GitHub Release](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.4.0) · [DSP 使用指南](dsp/README.md) · [Windows CLAP 安装](dsp/CLAP.md) · [CLI 与 Agent](Rust_Agent_API.md)

程序 1.4.0 | API /api/v1/ | 本地写 schema 8 | 服务端迁移 schema 9 | 快照兼容 3..=9

## 功能与兼容性

相对 1.3.0 升 MINOR。Agent 新增音频编辑、效果链、分层混音和可编辑 REAPER 工程导出。CLI 在 Windows 和 macOS 上均可离线处理，默认无需启动 REAPER。独立 Skill 增加 DSP 参考和 Audio Process 子技能，共 10 个文件。独立 Windows x64 CLAP 插件提供 14 个效果器，下载版本需与工程匹配。此版未改变资料库写入格式。较旧版本升级前请阅读[服务端迁移与回滚](Rust_Schema9_Migration.md)。

## 源码与验收

[开发 PR #477](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/477) 与[版本 PR #478](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/478) 合入后的候选提交为 `4ebacbba1b6ddc27b8aea46c980760df2c39762e`。[PR #479](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/479) 晋级 main，正式提交为 `f470b9a31f8a4f14fef679a1305e7dd402d411a6`，注释标签对象为 `9539ab604effccbd10b7efc52eb0b83e684f72ce`。候选与标签的源码树一致，正式归档均来自正式标签。发布时间为 2026-12-13 06:28:13 UTC（北京时间 2026-12-13 14:28:13）。

- 复用[开发期验证](dsp/Validation.md)中未变更的算法、CLAP 状态、分块和宿主对照用例。DSP 合入后只改工作区版本、发布规则、打包工具和文档。Windows 用 Rust 1.97.1 MSVC 与 ASIO 运行格式、CLI 严格 Clippy 及 17 项 Agent 集成测试。发布资产回归通过 116 项。未改动数据库、播放设备、迁移或桌面交互，复用相应基线。发布管线内的额外源码检查为 `not-requested`。
- 两端候选 CLI 对同一合成 WAV 施加滑音，离线渲染与 RPP 导出返回的 PCM SHA256 均为 `8f6807a53bb83cb8552062e217c0b7daad74322d00fab5070f1ba9426470c08f`。源文件摘要不变。这里只比较 CLI 输出。Windows 的独立加载测试核对了候选和正式 CLAP 的版本、14 个描述符、许可文件和插件摘要。Windows 用户级插件已备份后更新。隔离的 REAPER 7.86 x64 使用 Dummy 音频设备。首次启动在扫描额外的 VST 时超时。将测试实例的 VST 路径限制在空目录后，成功逐个创建全部 14 个 CLAP 效果器并读取参数。测试工程已写出，宿主未按脚本自动退出，超时后仅结束了隔离测试实例。未重做开发期的整曲渲染对比。
- Beta 服务刷新后健康及根目录读取通过。Windows 侧 10 项冒烟全部通过，20 个可用音频流返回有效片段。临时目录强制同步 909,342 条记录，数量与服务端一致。
- Windows x64 客户端按 ASIO 配置通过便携包和隔离启动验收。ZIP 的 910 个文件与验收目录逐一比对，加上两份 EXE 校验文件，固定安装核对 912 个文件。macOS arm64 客户端完成 ad-hoc 签名及原生运行验收，未做 Apple 公证。未进行声卡硬件试听或生产服务部署。
- Windows、macOS 和两种 Linux 架构的无默认特性服务端分别通过本机或目标容器验收。AMD64 运行于 Apple Silicon 模拟环境，ARM64 原生包只用于镜像。两份 Docker 归档各通过 8 项检查，覆盖镜像身份、原生程序、健康、鉴权、音频流、权限、重启和缺库处理。

## 构建与恢复

Windows 和 Mac 客户端 Beta 构建分别用时 1,393.0 秒和 989.3 秒。正式标签在相同工作区和 target 上重复执行构建阶段，分别用时 1.8 秒和 3.5 秒。此处仅列构建阶段，未包含打包、验收及安装。缓存清理遇到并行构建租约时，等占用结束后再单独执行。Windows Release 与 Debug、Mac Release 均满足 8 GiB 预算。

AMD64 在空 target 对照 1.3.0 输入收据检查编译器和所有权。原生验收后先交接镜像打包，再单独执行缓存清理。发布时核验原生归档 SHA256 和清理收据，保留 1,246,469,787 字节，满足 8 GiB 预算。ARM64 清理了 730,954,411 字节中间产物。Docker 构建器及导出临时文件清理成功。两次构建器清理窗口内系统盘可用空间分别增加 364,326,912 字节（AMD64）和 289,796,096 字节（ARM64），磁盘镜像实际占用分别减少 364,933,120 和 341,123,072 字节。采样受同期主机活动影响。打包输出的兼容性提示与 JSON 分开解析，原归档直接送验。

所有归档和 SHA256 在同一草稿按全局两路上限上传。ARM64 Docker 归档 POST 用时 465.1 秒。AMD64 首轮 POST 在 230.5 秒后断线，这段时间与 ARM64 完全重叠。断线至 ARM64 归档 POST 结束间隔约 166.2 秒。之后 ARM64 校验文件上传、远端核验、同草稿回查与单路派发合计约 76.6 秒，AMD64 归档补传用时 373.3 秒。ARM64 未重复上传。该记录未单独测量无断线场景。

## 正式归档

GitHub 核对 18 个资产的名称、上传状态、大小及 SHA256，另下载 9 份校验文件逐字节比对。Windows 固定安装和用户级 CLAP 插件已与已发布文件核对。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| [AudioLibDSP-v1.4.0-win-x64-clap.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibDSP-v1.4.0-win-x64-clap.zip) | 785695 | `481a1344f4499036fb38065dafe1301a81351cf04fee8f5aa64925f15f557879` |
| [AudioLibExplorer-v1.4.0-cli-skill.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibExplorer-v1.4.0-cli-skill.zip) | 25211 | `c40a235d77bca40ba79bb71201a50ef78a2d94feea57910d5ef47ebf9395bbac` |
| [AudioLibExplorer-v1.4.0-macos-arm64.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibExplorer-v1.4.0-macos-arm64.zip) | 43228986 | `60f372fc5bbb96bb9163b8c0dd39cec8b6c3c8f2e58904dcbf788abcc0df2b90` |
| [AudioLibExplorer-v1.4.0-win-x64-portable.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibExplorer-v1.4.0-win-x64-portable.zip) | 55757777 | `c0d7d9992f53357e2ff09724ae7a80c51a72f9d905e68f83b82b47b0dc586273` |
| [AudioLibServer-v1.4.0-docker-linux-amd64.tar.gz](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibServer-v1.4.0-docker-linux-amd64.tar.gz) | 223365253 | `390dda5f12bef75142f3cb4b03c23e86b6ce7e10c9a9cf3da4338c3ff98cd27a` |
| [AudioLibServer-v1.4.0-docker-linux-arm64.tar.gz](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibServer-v1.4.0-docker-linux-arm64.tar.gz) | 205018443 | `030589ec21270e69ce43aefd1e5a3f521b4bf3370950e4a8a34410d919147119` |
| [AudioLibServer-v1.4.0-linux-x64.tar.gz](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibServer-v1.4.0-linux-x64.tar.gz) | 17377797 | `8587a65b9d9915ca913b83393027950d00ac8408283dc86679c243b67997cda2` |
| [AudioLibServer-v1.4.0-macos-arm64.tar.gz](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibServer-v1.4.0-macos-arm64.tar.gz) | 16053229 | `3f89c6c3d6a4fc144201f0a3f75591206b180b55c6a4af21b0f8b70380017fb1` |
| [AudioLibServer-v1.4.0-win-x64.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibServer-v1.4.0-win-x64.zip) | 18370694 | `20af2e2b07da4152375b5102b3a43dfc0c281368b6be0e046a73875f68572726` |
