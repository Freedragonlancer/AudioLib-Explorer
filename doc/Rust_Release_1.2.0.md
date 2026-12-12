# AudioLib Explorer 1.2.0 发布记录

## 版本及源码

[正式发布](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.2.0) · [Agent CLI 接入](Rust_Agent_API.md) · [版本规则](Rust_Versioning.md)

程序 1.2.0 | API /api/v1/ | 本地写 schema 8 | 服务端迁移 schema 9 | 快照兼容 3..=9

新增 Agent CLI v1 和可独立安装的 `audiolib-explorer` Skill。用 `audio lib` 描述声音，Agent 可以组织关键词、查找素材、提取 WAV 及片段、定位和控制桌面试听。有意使用配置的 AI 服务时才选择 `configured`。

- [功能与审查](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/461) 和 [版本准备](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/462) 合入的应用候选为 `b0bbfee03f1d224ba04f4aa88ca84d7e8ffa1bca`。
- [发布预检](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/463) 和 [Skill 打包与 AMD64 探测修复](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/464) 只改变发布工具、流程和文档。核对应用、依赖和内嵌 Skill 文件没有变化，保留前述候选的应用验证。
- [正式晋升](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/465) 从 `2a69eee52b064235576c11327e9b11a0e1b24690` 合入 main。最终提交为 `923296f740f40e07e7f87086ff0f9b6241df9a55`，与晋升前 beta 共用源码树 `024f55209a3d7a3cc361baab64cd39afcff1f5f9`。注释标签对象为 `83198a2be2fe4ac9ed7b88fe069b6eb7398544fc`。

## 验证

1. 复用 [Agent 专项验证](Rust_Agent_API.md#验证范围) 的格式、严格 Clippy、定向测试、原生桌面 IPC 及数据安全记录。审查修正后，Windows ASIO 和 macOS 原生 CLI 各通过六项 Agent 集成测试。未改动的驱动和编解码器沿用已有验证。没有执行收费模型调用或新的实机 ASIO 驱动验收。
2. Mac 专用 beta 服务通过健康、提交和配置根读取。Windows 便携包通过 8 项检查。跨主机冒烟 10/10，隔离同步 909,342 条记录，快照 10,150.7 MiB。根内流式抽样 20/20。测试库有 828,780 条记录在服务端配置的音频根目录之外，按原有访问规则无法通过流接口读取。
3. Cargo 1.97.1 在 Linux 上把空字符串包装程序当成了文件路径，导致探测缺少编译器指纹。保留配置检查和固定编译器路径，从子进程环境移除两个包装变量后，真实 AMD64 空目标探测、指纹核验、所有权清理和合成回归通过。流水线、离线草稿上传、并行分包和恢复回归通过。
4. 资产验证 90 项通过，包括旧版本文件清单、遗漏校验文件、误跟踪的本地绑定、错误标签及路径泄露拦截。正式 ZIP 解压后检查六个文件和 Skill 结构。用户级发现测试从无关项目读取已启用的 Skill。

## 最终标签的平台验收

| 平台 | 构建秒数 | 打包秒数 | 验收秒数 | 结果 |
| --- | ---: | ---: | ---: | --- |
| Windows x64 客户端，ASIO | 3.4 | 36.1 | 26.6 | 8/8 |
| Windows x64 服务端 | 142.3 | 20.9 | 14.8 | 9/9 |
| Mac arm64 客户端 | 3.6 | 147.5 | 含于打包 | 原生启动及 ad-hoc 签名通过 |
| Mac arm64 服务端 | 83.5 | 15.9 | 9.5 | 9/9 |
| Linux x64 服务端 | 155.6 | 14.5 | 10.1 | 9/9 |
| Linux arm64 服务端，仅供镜像使用 | 140.1 | 17.9 | 8.3 | 9/9 |

客户端正式构建复用同一工作目录的 beta 编译缓存，打包与验收使用最终标签。Mac 应用未做 Apple 公证。两种 Linux 目标均在 Apple Silicon 上的 Docker 环境运行，AMD64 使用仿真。两个离线镜像均使用对应已验收的原生包，各通过 8 项检查。只刷新了专用 beta 服务。没有部署生产服务。

## 发布资产和安装

于 2026-12-12 10:39:46 UTC（北京时间 18:39:46） 正式发布。核对 Release ID `479371231`、Latest 状态、说明正文、标签对象、提交和 16 个远端资产的名称、状态、大小与 SHA256。八份校验文件下载后与已验收的公开副本逐字节一致。[单独下载 CLI Skill](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.2.0/AudioLibExplorer-v1.2.0-cli-skill.zip) · [校验文件](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.2.0/AudioLibExplorer-v1.2.0-cli-skill.zip.sha256)

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibExplorer-v1.2.0-cli-skill.zip` | 7129 | `35036f9fddfddc7d0526d65275cc4a9e33e2db564c8aa228f3b1a8cf9aff1bcc` |
| `AudioLibExplorer-v1.2.0-macos-arm64.zip` | 42394767 | `09a36688841c772ad374fa4085b9379cb0c92733a6d50e084c34183b13367e16` |
| `AudioLibExplorer-v1.2.0-win-x64-portable.zip` | 54388182 | `78d0714536eddceb0a2a1066f76eb73eeafe112b35753e359255a7f089152e5c` |
| `AudioLibServer-v1.2.0-docker-linux-amd64.tar.gz` | 223309722 | `2b00437990fbc37ba08c9e2669e909db7ce7bc702af87b84957828510cba54e6` |
| `AudioLibServer-v1.2.0-docker-linux-arm64.tar.gz` | 204993505 | `8a77f6426bc342a0fdb7196e03bc218ba1415a5a766d0192c1848dcc5fa09997` |
| `AudioLibServer-v1.2.0-linux-x64.tar.gz` | 17329685 | `d88644f63cba360198763534cce6367667d45cddd9ad03097ea69a1ff290bbc4` |
| `AudioLibServer-v1.2.0-macos-arm64.tar.gz` | 16015532 | `bc9d2da60bf1cc54c1dc9ab52135652a07c2c9eb1a8d833b31b538f1862f9ee3` |
| `AudioLibServer-v1.2.0-win-x64.zip` | 18320551 | `85a56a451472e52b390f2d0f33775f5eb1937adaff53338c3e89bf2ac1071ec4` |

Windows 项目固定安装目录已核对 908 个包内文件，CLI 版本为 1.2.0，桌面端隔离启动通过。发布后核对实际安装的两个 EXE 与正式便携 ZIP 内同名文件的 SHA256。另从独立项目通过用户级绑定验证 20 个 CLI 操作可发现。在合成音库中，关键词命中 1 条、离线语义命中 3 条，交付的 WAV 与源样本字节一致。再次导出绑定版 Skill，六个通用文件和一份本地路径配置分别与用户安装一致。

发布流水线清理通过。Windows 保留最终文件，Mac 和 Linux AMD64 的登记目标均在各自的 8 GiB 逻辑预算内，Linux ARM64 已清理编译中间文件。早期失败的 AMD64 探测目录缺少 Cargo 证据，保留供诊断，未计入正式缓存结果。
