# AudioLib Explorer 1.7.0 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.0) · [升级日志](Rust_Release_Notes.md) · [以声搜声指南](Rust_Timbre_Search.md) · [服务器更新](Rust_Auto_Update.md) · [合成与再合成](dsp/README.md)

## 第一次查找近似声音

打开顶部波形放大镜或右键选择「找近似声音」。在「管理索引」中从一个小目录开始，仅建 DSP 即可在 CPU 上使用。建库读取原音，已提交的部分可先检索。升级本身不会开始全库分析。

| 模式 | 适用场景 | 准备工作 |
| --- | --- | --- |
| DSP 384 | 比较包络、音高、频谱运动和瞬态 | 无需额外模型，先建 DSP 索引 |
| AI 音色 · Style 128 | 跨来源寻找接近的音色质感 | 为代表片段生成 Style 向量，承担推理的客户端需配置模型与运行库 |
| 融合 | 把两路候选按排名合并，配合关键词和正负例探索 | 两路索引齐全时可同时使用，只有 DSP 时仍能查找 |

可添加最多 16 条参考音，试听和移除单条参考。结果支持按目录或音效库筛选、变体切换、片段试听、三维星图和收藏标签。REAPER 管道传递 DSP 特征，使用 Style 分析外部声音时请提供 WAV 或选区。

## 升级须知

1. 先备份音效库。API 保持 v1，本地写 schema 8、服务端写 schema 9，快照兼容 3..=9。音色索引与业务库分开存放。旧实验版 304 维特征需要主动重建，现有兼容特征可以继续使用。
2. 普通安装包不包含 Style 模型或 ONNX Runtime。已索引的库内片段可直接复用特征。生成 Style 特征时请按[推理环境说明](Rust_Timbre_Search.md#推理环境)配置客户端。
3. 远程建库需要管理员权限。请先升级服务器并同步快照。对支持原生更新的服务器，可从桌面检查版本、确认部署并跟踪重启与迁移。Docker 请替换镜像。使用可信的客户端和连接处理频谱数据。

## 版本与验收

正式发布时间为 2026-12-17 19:28:24 UTC（北京时间 2026-12-18 03:28:24）。开发 PR #510 至 #519 已合入 Beta。[版本准备 #520](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/520) 产生候选提交 `c37a948633d854c37753bc5bf528545c2cf1815c`。[晋级 #521](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/521) 的合并提交 `0f6efd0b19fe118430fcbab0e28794b331b64668` 与候选文件树相同。注释标签对象为 `46fb4a10bc03d78d5bc94aacfa7116e252c55c42`。

- Windows 八个受影响包在 ASIO 配置下通过严格 Clippy。桌面定向测试通过 8 项，CLI Agent 通过 31 项。另用本地 Style 128 模型和 CPU 通过联合索引复用测试，18 个样本重复执行时未重新读取 DSP 原音或传输频谱。桌面升级确认测试使用 server_release 过滤器，早先未匹配到测试的 server_update 调用不计入结果。
- 打包后的 Windows CLI 在隔离库中扫描 4 个合成 WAV。用 440 Hz 样本查找，三种模式都将原样本排在第一位，各返回 4 条结果和 4 个星图节点，融合收到两路候选。正式与候选 CLI 哈希相同。这个用例验证运行路径和排序，不衡量真实素材的主观相似度。
- Mac 服务端严格 Clippy 和 67 项定向测试通过，覆盖音频、索引、服务端并发、迁移、升级请求、合成及 CLI。数据库测试启用 scanner 后通过 22 项，已含在总数中。渲染包没有匹配的单元测试，合成经 CLI 集成用例验收。未重复开发阶段的 GPU 与真实素材评估。
- Windows 隔离数据保护、播放 IPC 和桌面关闭检查通过。Beta 冒烟 10/10，完整同步 909,342 条，根目录内随机串流 20/20。已有 828,780 条记录位于配置根外，不能串流。未对生产库建索引或执行生产升级。
- 正式标签按平台分别打包验收。Mac 客户端使用临时签名，未经 Apple 公证。Linux ARM64 仅作 Docker 输入，AMD64 在 Apple Silicon 上仿真构建和验收。两个镜像各 8 项通过。独立技能包包含 42 个文件。发布后核对 Windows 安装的 923 个文件、两份 EXE 哈希、CLI 版本与隔离启动，核对 CLAP 的 15 个效果器和安装哈希，未进行 DAW 宿主听审。

## 构建与上传

Windows 和 Mac 客户端 Beta 构建分别用时 1,814.6 秒和 1,218.5 秒。复用预编译后，正式构建分别用时 2.1 秒和 3.4 秒，打包与验收另计。Linux 首次离线检查缺少新增依赖，按锁文件补齐后两架构预检均通过。Windows、Mac 和 Linux AMD64 的发布缓存均在各自 8 GiB 预算内。

9 对资产共用两个上传通道，未发生断线或补传。ARM64 与 AMD64 的 Docker 归档 POST 分别耗时 662.2 秒和 680.4 秒，实际重叠 573.3 秒。从首个 Docker 归档开始上传到最后一个归档传完共 769.5 秒，校验文件上传和远端核验另计。

## 正式归档

发布前后分别核对 18 项资产的名称、大小、上传状态和 SHA256，下载核验 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.7.0-win-x64-clap.zip` | 859819 | `48759137b6fb3410913d72b391028e709fcdef01a308831ab84bb137a8de814a` |
| `AudioLibExplorer-v1.7.0-cli-skill.zip` | 73892 | `eec41322b41501321393de851bc7ddd6899f594ec2f87d4c09f5c7fcd1a29a25` |
| `AudioLibExplorer-v1.7.0-macos-arm64.zip` | 46869280 | `2cf8781d788aca17a4f0c6049cd06f2240b2d0fef1c9fc7a10eca27c3b4a4865` |
| `AudioLibExplorer-v1.7.0-win-x64-portable.zip` | 60698178 | `229ab787858bf3c620be3c43a5fa5f28cd888acac101e5dd38d3aeda51fa88ab` |
| `AudioLibServer-v1.7.0-docker-linux-amd64.tar.gz` | 224224384 | `f27cdf945b9498f87a2baa28e39a71a622c4e13f8de166bba8877c5b8e77be71` |
| `AudioLibServer-v1.7.0-docker-linux-arm64.tar.gz` | 205923690 | `d1209534f87fd4cb70c0fed2b29beaa1cd44a911fb2bcb66af63330f7667a3e0` |
| `AudioLibServer-v1.7.0-linux-x64.tar.gz` | 18210504 | `7083cbb4789ee7500d577d3933f12578e8684c0c3a89b46747b2b5b9966f30d5` |
| `AudioLibServer-v1.7.0-macos-arm64.tar.gz` | 16882510 | `79c9924981d577002453fb80123e44e2d0d23f28e85b8eff593a60cdb47ee409` |
| `AudioLibServer-v1.7.0-win-x64.zip` | 19321957 | `8b5a1c3a229cdd37ba3c458f5b8fadadfee2a563c57ac65a74560e433b14607c` |
