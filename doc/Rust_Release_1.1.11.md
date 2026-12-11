# AudioLib Explorer 1.1.11 发布记录

GitHub 于2026-12-11 17:52:25 UTC（北京时间 2026-12-12 01:52:25） 发布，并将该版本标为 Latest。同一草稿的 14 个资产全部通过线上验收。 [正式发布](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.1.11)

## 发布范围

1.1.11 相对 [1.1.10](Rust_Release_1.1.10.md) 为 PATCH。Classic 和 Studio 的列表 Waveform 支持点击比例位置试听。当前音源可直接跳转，切换记录时加载新音源后定位。「列选项」集中管理 Waveform 列、单击播放、定位试听、全选、列宽及排序，并保存独立的定位试听偏好。 [列表 Waveform 与列选项](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/455)

Docker 发布为每次新建镜像使用独占 BuildKit 构建器，构建后回收该构建器及缓存。归档完成校验后清理本次导出的临时 tar、压缩副本及构建上下文，保留已校验归档、SHA256 和私有诊断记录。 [Docker 发布清理](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/456)

API `/api/v1/`、本地写入 schema 8、专用服务端写入 schema 9 和快照读取 `3..=9` 沿用 1.1.10。版本准备更新工作区与内部包版本和发布说明，第三方依赖无变更。 [版本准备](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/457) [发布说明](Rust_Release_Notes.md#1111-列表-waveform-定位试听)

## Beta 验收

本轮从 main 的 `888fc3e069673b8c23309095d97b3306329607d2` 启动，Docker 清理合入 Beta 后的提交为 `9d2ea3e4b8a9af9169d3252d8a4307c0ae956d79`。冻结 Beta 为 `e042316ec04a1e2488ebc4f16da6870e776d07f8`，源码树为 `c09828f0396feed6acdd9326205f2652c7f4cf1b`。 [清理 PR](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/456) [晋升 PR](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/458)

- 复用受测提交 `b0a4f8e` 的 Windows x64 MSVC/ASIO 证据。工作区格式、桌面及 core 全目标严格 Clippy、11 项定向回归和隔离播放 IPC 通过。Classic 与 Studio 覆盖指针位置、跨行光标和中英文菜单交互。实际音频引擎用自有静音 WAV 复现当前行约 1.95 秒定位及切换行后约 2.10 秒起播。受测提交至冻结候选之间的差异为发布清理、内部版本及相关说明。 [Waveform 定向回归](Rust_Validation.md#列表-waveform-定位试听与列选项2026-12-11)
- Windows Beta portable 验收 8/8，构建、目录打包、验收及隔离安装分别耗时 1,473.0、23.6、19.1 和 10.9 秒。原生 Classic 观察确认两条自有样本及「列选项」中的 Waveform、单击播放和定位试听开关。冻结 Beta 的原生指针试听及 Studio 观察未完成，相应行为有上述源码、真实音频引擎和 IPC 证据。
- Windows 远端 Beta 冒烟 10/10，配置根内音频读取 20/20。下载并同步 909,342 条记录的 10,150.7 MiB 隔离快照耗时 166.5 秒，整套冒烟耗时 366.8 秒。
- macOS arm64 服务端原生验收 9/9。构建、打包和验收分别耗时 63.8、13.7 和 9.1 秒。专用 Beta 实例刷新用时 178.6 秒，健康、资料库身份和修订以及一个配置根内读取均通过。Mac 客户端在固定发布 checkout、Release target 和工具链预编译，构建阶段耗时 851.0 秒。
- Linux AMD64 按 v1.1.10 基线收据完成冻结候选实机 Plan，镜像和 Cargo 编译输入核对通过。本轮使用新注册的独立 target 卷，预算为 8 GiB。

## 正式源码与平台验收

晋升时的 main 和正式注释标签 `v1.1.11` 指向 `727c2bbc73f3ec693a6b7c1099995c75ea5a930c`，标签对象为 `065c17ecc8c289630c9e416c6004e3fbfbf43d70`，源码树与冻结 Beta 一致。 [晋升 PR](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/458)

| 平台 | 构建（秒） | 打包（秒） | 验收（秒） | 通过 |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 客户端 | 2.0 | 26.5 | 19.2 | 8/8 |
| Windows x64 服务端 | 123.6 | 13.4 | 9.3 | 9/9 |
| macOS arm64 客户端 | 3.2 | 125.9（含原生验收） | 同打包阶段 | 10/10 |
| macOS arm64 服务端 | 102.7 | 16.0 | 10.5 | 9/9 |
| Linux AMD64 服务端（仿真） | 359.5 | 11.3 | 9.3 | 9/9 |
| Linux ARM64 服务端（Docker 输入） | 157.4 | 17.9 | 7.5 | 9/9 |

Windows 和 Mac 客户端的正式构建均复用 Beta 产物，Windows 两份 EXE 和 Mac 签名前两份二进制的 SHA256 分别与各自的 Beta 一致。Windows 正式编译日志记录 0 条 `Compiling`，构建阶段较 Beta 少 1,471.0 秒。Mac Cargo 实际耗时 0.60 秒，未记录 `Compiling` 或指纹失效，构建阶段较 Beta 少 847.8 秒。

Windows 服务端的合成资料库辅助程序构建用时 76.2 秒，服务端验收以终止自有测试进程收尾，优雅排空未覆盖。两个 Windows 正式包验收后，8 GiB 缓存维护耗时 12.8 秒，逻辑体积由 9,346,616,416 降至 7,686,272,884 字节，回收 1,660,343,532 字节。Mac 客户端验收后才开始服务端构建，最后一次 8 GiB 缓存维护耗时 2.9 秒，保留原有的 8,431,885,065 逻辑字节，预算达标。

Linux AMD64 新注册的独立卷为冷构建，Cargo 记录 255 条 `Compiling`、0 条 `Fresh`。首次维护缺少 Cargo 编译器缓存证据。用同一个固定编译器的完整 Rustup 工具链名称执行离线 `cargo metadata`，在已核对 wrapper 不存在的条件下生成 Cargo 自身的 `.rustc_info.json`。将恢复时误建在 target 内的诊断锁目录移至私有记录后，沿用原生构建、打包和验收收据续跑清理。维护 2.2 秒，8 GiB 预算内保留 800,655,299 逻辑字节，回收 0 字节。Linux ARM64 清理耗时 1.8 秒，零预算清除 728,332,571 逻辑字节，保留 38,238,174 字节的输出。

| Docker 归档 | 体积（字节） | 成功打包尝试（秒） | 运行验收（秒） | 通过 |
| --- | ---: | ---: | ---: | ---: |
| linux/amd64 | 223,292,855 | 94.46 | 10.30 | 8/8 |
| linux/arm64 | 204,974,752 | 14.65（复用已构建镜像导出） | 9.98 | 8/8 |

ARM64 首次启动独占 BuildKit 时遇到镜像仓库 TLS 超时，清理了对应尝试的构建器。通过同一仓库拉取 BuildKit 镜像后，镜像构建通过。导出中发现两处相同的 DiffID 引用了同一个 Docker layer blob。单独修订导出工具，只允许同一 blob 对应相同 DiffID，保留各层顺序、独立规范化条目和哈希验证。71 项模拟通过。两个架构均使用经过核对的导出工具 `d606dccdb61fc839aa30d8b0a43653a4339e1bfa`，SHA256 为 `b6ec874cd445058ab5bd7b41d757029df6b1f166e6b810e20e8759ed05e9d16f`。ARM64 从原已载入的镜像续导。两个镜像绑定原正式标签、原生归档和镜像配置身份。

宿主复查确认本轮两架构的发布专用 BuildKit 构建器、容器、状态卷和成功导出的临时文件均已移除。ARM64 首次失败的大型导出诊断位于外置存储。Mac 系统盘实测可用空间 35.98 → 34.20 GiB，记录的是并行发布期间的整体变化。共享 Docker 构建缓存的统计为 30.19 GB，前后相同。

## 同一草稿的上传

本轮使用固定草稿 ID `478565978`，交付七份归档与七份 SHA256。草稿创建后 REST 列表短暂未返回它，再查时认证 REST、按标签 GraphQL 和按数字 ID 查询均确认同一草稿。Docker 和原生包共享双路额度。

从首份归档派发到末份远端核验完成共 1666.3 秒，含准备和派发间隔。两个 Docker 包从首次派发到全部核验完成共 762.7 秒。七份归档各派发一次，共执行 14 次资产 POST，失败 0 次。双路上传期间未触发单路恢复。AMD64 归档就绪晚于 ARM64，两个上传进程实际重叠 52.0 秒。

就绪用协调端确认归档和 SHA256 的时间，派发用上传子进程命令记录的落盘时间。读取与哈希为子进程计时。Windows 发布脚本的首次调用因 Bash 路径分隔符导致本地哈希解析失败。将参数统一为正斜线后重新核验并发布同一草稿。

| 归档 | 就绪到派发（秒） | 读取与哈希（秒） | 归档 POST（秒） | SHA256 POST（秒） | 远端核验（秒） |
| --- | ---: | ---: | ---: | ---: | ---: |
| macOS 客户端 | 7.9 | 0.5 | 72.6 | 1.1 | 7.2 |
| Windows 客户端 | 0.7 | 0.6 | 221.7 | 1.2 | 7.7 |
| macOS 服务端 | 0.7 | 0.4 | 36.7 | 1.2 | 7.5 |
| Windows 服务端 | 8.4 | 0.4 | 39.4 | 1.2 | 7.7 |
| Linux x64 服务端 | 9.2 | 0.4 | 29.3 | 1.1 | 7.6 |
| Docker ARM64 | 8.2 | 1.3 | 368.8 | 1.3 | 8.0 |
| Docker AMD64 | 0.8 | 1.4 | 417.6 | 1.2 | 7.9 |

## 正式资产与固定安装

Windows 正式客户端通过 portable 验收后，更新固定 `local_release/` 耗时 81.4 秒，合计核验 908 项文件，复制 21 项。两份 EXE 的 SHA256、`AudioLibCli 1.1.11` 和隔离数据目录下的桌面启动通过。Windows portable ZIP 的 SHA256 为 **1b4def5f95e18a88e9358efeca9bc7fff5be414afff22807656cbd70806c8e12**。

线上 14 项资产的精确名称、字节数、上传状态和 SHA256 与已验收文件一致。下载核对七个 SHA256 文件的内容，发布正文与受审版本一致。现有发布核验脚本通过。北京时间 2026-12-12 01:53:24，Windows 固定安装复核通过。将 SHA256 与线上一致的 ZIP 中 906 项文件逐一核对至验收目录，固定安装脚本核验 908 项文件并复制 0 项。两份 EXE SHA256、AudioLibCli 1.1.11 和隔离桌面启动通过。

| 归档 | 字节数 | SHA256 |
| --- | ---: | --- |
| macOS 客户端 | 40766856 | `b30334da59461ee2a817d3e70d437afd7298eadd2f9a5a662a1fcf22c033177e` |
| Windows 客户端 | 52679443 | `1b4def5f95e18a88e9358efeca9bc7fff5be414afff22807656cbd70806c8e12` |
| Docker AMD64 | 223292855 | `fc77999f5ef1824562fcd01aca5e60194194c5065d508411769f541f42336623` |
| Docker ARM64 | 204974752 | `aafc6984dc92d72d6cf000e1d93dadb89b3e5381a4cffd57eaf6f14ca0c1028e` |
| Linux x64 服务端 | 17322169 | `0e62c4950e3bca8e0fb3a284de5319f3f3221bfeb4149683e1ad5421507ab719` |
| macOS 服务端 | 16009579 | `665058cf1bcd21744ae219c6a1863217a88eefccd6ee1c5fff9bf718999c34c4` |
| Windows 服务端 | 18314997 | `c2c14bdd6880a903e503ee31e54f9dcafa93ddac4b0e42a4e5cf385d2abce287` |

- `AudioLibExplorer.exe` `1b9a96b9ce65b7362788c5b3e63aa3659a4e740c44036ded417b62c7a03f5740`
- `AudioLibCli.exe` `b8e843f61e53c4755becb0ba033f5e7d97e74d82df9119b9d9c2fa815ff8a748`
