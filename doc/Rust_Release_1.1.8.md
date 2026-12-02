# AudioLib Explorer 1.1.8 发布记录

GitHub 于 2026-12-02 11:41:39 UTC（北京时间 19:41:39）将 `v1.1.8` 发布为 Latest。七份归档和七份 SHA256 文件通过线上核验。 [正式发布](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.1.8)

## 发布范围

1.1.8 相对 [1.1.7](Rust_Release_1.1.7.md) 为 PATCH。侧栏使用独立的「目录」「音效库」「收藏」页签，切换时保留已选目录和音效库。Classic 根据可用宽度和字号选择图标加文字、紧凑文字或保留无障碍名称的图标。Classic 与 Studio 的收藏说明按可用空间换行。 [侧栏页签](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/433) [窄栏布局](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/434)

侧栏复审恢复了两个工作区目录页的「更新中…」提示。首页先返回时，只要目录计数仍在计算，提示就保留在目录页。定向回归覆盖 170 px 侧栏中提示的显示、布局和隐藏。 [版本准备与目录计数提示](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/435) [发布说明](Rust_Release_Notes.md#118-音效库侧栏与窄窗口布局)

API `/api/v1/`、普通本地写 schema 8、专用服务端写 schema 9、快照读取 `3..=9` 和完整资料库格式沿用 1.1.7。版本清单只更新工作区及内部包版本，第三方依赖保持原有身份。

## Beta 验收

冻结候选为 `20a810de2c9d8b556d0d57a57d77c49e53e41110`，Git 源码树为 `5daa9ba9dce823221730eb67fb17cc4e39b2919b`。 [Beta 版本准备](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/435)

- Windows x64 MSVC 的格式检查和 ASIO 配置下桌面全目标严格 Clippy 通过。23 项定向测试覆盖 8 项侧栏、14 项响应布局和 1 项异步目录计数生产者。两个工作区在 170 px 侧栏上验证了目录计数提示从出现到隐藏。独立 Debug target 清理回收 34,372,786,208 逻辑字节，保留 1,620,069 字节。
- 200% 系统缩放的隔离 Windows 原生窗口验证了 Default 英文 170 px 侧栏与字号 24 下的图标页签和收藏说明换行，以及中文 198 px 与字号 13 下的紧凑标签和页签切换。Studio 在 198 px、字号 24 可切换三个页签，原有「最近使用」入口在这个极端组合下仍会裁切。
- Windows Beta portable 验收 8/8。构建、打包、验收及并排安装分别耗时 1,515.5、25.7、19.1 和 10.2 秒。Cargo 构建重编 10 个工作区包，外部依赖均复用。
- Windows 远端 Beta 冒烟 10/10，配置根内音频读取 20/20。隔离同步 909,342 条记录和 10,150.7 MiB，耗时 149.5 秒。828,780 条记录在配置根外，与 1.1.7 相同。
- macOS ARM64 的 Beta 服务端构建、打包、原生验收分别耗时 72.6、14.7、9.4 秒，9 项验收全部通过。专用 Beta 实例刷新用时 257 秒，健康检查与配置根的 4 KiB Range 实读通过，服务端提供的提交与冻结候选相符，原 Beta 资料库身份和 revision 核对一致。
- Linux ARM64 复用 1.1.7 在 `d241e96ac45656b9ccea7ad14b3fb61ddb6c0a76` 执行的数据库全目标严格 Clippy、82 项数据库定向测试和 1 项服务端 HTTP 搜索测试。逐项核对了数据库与其他依赖包、服务端、工具链、Cargo 配置、验证工具和第三方依赖。冻结候选在这些范围的差异仅为工作区及内部包版本号。
- Linux AMD64 在固定镜像和原发布 checkout 中用 1.1.7 的 schema 2 收据通过实机预检。Rust/Cargo、Cargo 实际使用的 `rustc`、wrapper、Cargo registry 路径和有序 remap 参数均相符。

## 正式源码与平台验收

正式 main/tag 提交为 `8a1904fe41f7a20ca64c392553121bb8fd66733d`，注释标签对象为 `d0e097c2224c95e0cbe353d5dc645793b460d310`。正式源码树与冻结 Beta 相同，正式归档绑定 `v1.1.8`。 [正式晋升](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/436)

| 平台 | 构建（秒） | 打包（秒） | 验收（秒） | 通过 |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 客户端 | 1.5 | 24.3 | 18.4 | 8/8 |
| Windows x64 服务端 | 91.4 | 13.3 | 9.0 | 9/9 |
| macOS arm64 客户端 | 4.4 | 158.6（含原生验收） | 同打包阶段 | 10/10 |
| macOS arm64 服务端 | 100.8 | 16.5 | 9.7 | 9/9 |
| Linux AMD64 服务端（仿真） | 212.2 | 13.5 | 15.3 | 9/9 |
| Linux ARM64 服务端（Docker 输入） | 172.5 | 16.3 | 9.3 | 9/9 |

Windows 正式客户端两个 EXE 的 SHA256 与 Beta 逐一匹配。服务端重编 7 个工作区包，外部依赖均复用。合成资料库生成器单独构建，耗时 56.7 秒。两份正式包通过后，单次 8 GiB 缓存维护耗时 4.4 秒，保留 8,496,569,260 逻辑字节（约 7.91 GiB），回收 0 字节。

Mac Beta 客户端在固定 checkout 和 Release target 上预编译耗时 999.1 秒，Cargo 记录 24 条 `Compiling`。正式标签沿用同一 Release target、Rust 1.97.1 和 SDK 27.0，先通过客户端原生验收，再构建和验收服务端。正式客户端构建阶段耗时 4.4 秒，其中 Cargo 用时 0.79 秒，无 `Compiling`，两份未签名二进制的 SHA256 与 Beta 逐一相同。服务端构建记录 19 条 `Compiling`。两份包验收后执行一次 8 GiB 缓存维护，耗时 3.1 秒。原有 7,764,935,211 逻辑字节（约 7.23 GiB）低于预算，回收 0 字节，主机和 arm64 目标的 `release/deps` 均保留。 [原生发布顺序与缓存](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/418)

Linux AMD64 在 Apple Silicon 主机仿真中构建。Cargo 记录 248 条 `Fresh` 和 7 条 `Compiling`，与 1.1.7 相同。8 GiB 缓存维护保留 2,254,696,384 逻辑字节（约 2.10 GiB）。Linux ARM64 使用原生容器，其服务端包作为同架构 Docker 归档的输入。

| Docker 归档 | 体积（字节） | 构建与导出（秒） | 运行验收（秒） | 通过 |
| --- | ---: | ---: | ---: | ---: |
| linux/amd64 | 240,421,880 | 91.07 | 11.93 | 8/8 |
| linux/arm64 | 221,186,278 | 63.74 | 10.34 | 8/8 |

两份 Docker 归档分别使用同架构已验收的 Linux 原生包，均通过隔离启动、健康和停止检查。

## 同一草稿的上传

七份已验收的文件对分批进入同一草稿，Docker 和原生包共用两个上传槽位。14 次 POST 全部成功，中断和补传次数均为 0。首个原生任务启动至最后一对文件核验结束耗时 1,080.562 秒，包含等待后续包就绪的时间，比 1.1.7 少 53.497 秒。首个 Docker 任务启动至两份 Docker 文件对核验结束耗时 852.940 秒，比 1.1.7 多 35.063 秒。 [上版上传记录](Rust_Release_1.1.7.md#同一草稿的上传)

| 架构 | 上传主机入盘与复验（秒） | 协调器读取与 SHA256（秒） | 归档 POST（秒） | 校验文件 POST（秒） | 远端核验（秒） |
| --- | ---: | ---: | ---: | ---: | ---: |
| ARM64 | 0.506 | 1.438 | 693.805 | 1.109 | 7.692 |
| AMD64 | 0.552 | 1.511 | 719.494 | 1.117 | 7.600 |

归档 POST 计时包括文件流读取、网络传输和 GitHub 响应。两笔 POST 有重叠，整批耗时使用任务时钟的起止点。

## 正式资产与固定安装

版本契约预检通过。原草稿转为 Latest 后，线上核对十四项资产的精确名称、大小、`uploaded` 状态和 SHA256，并下载七份校验文件与已验收副本逐字节核对。 [正式资产](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.1.8)

Windows 固定 `local_release/` 在发布前使用已验收的 portable 包更新，安装阶段耗时 98.7 秒，核验 908 项文件并复制 21 项。发布后复核于 11:42:33 UTC（北京时间 19:42:33）通过。正式 ZIP 的 SHA256 与线上一致，ZIP 内 906 个文件逐个匹配。固定安装的 908 个包内文件均已匹配，包含本机两份 EXE 的 SHA256 文件，复制 0 项。两个 EXE 的 SHA256 与线上归档一致，`AudioLibCli 1.1.8` 和一次隔离启动通过。正常资料库与设置继续使用独立数据目录。

| 归档 | SHA256 |
| --- | --- |
| `AudioLibExplorer-v1.1.8-macos-arm64.zip` | `37cf7a4f8d384d8fe0773e95258d2d5e40cf58cd4c36361725a64f105eee6d10` |
| `AudioLibExplorer-v1.1.8-win-x64-portable.zip` | `238e93997690aede2b6353601f585e030274c0da39cca4eb4c010ae7f805d137` |
| `AudioLibServer-v1.1.8-docker-linux-amd64.tar.gz` | `f449357cc61965e9c0a6a2760e89d8442fa41cec6338288ed35fc95fda7f6d75` |
| `AudioLibServer-v1.1.8-docker-linux-arm64.tar.gz` | `254942d0f6d8eae8d8117661b25cee3dfdaef7ddf391c730f7da9e21a71d56ad` |
| `AudioLibServer-v1.1.8-linux-x64.tar.gz` | `120a260fb06a6206a08350643419c21b5bfddb0e993ebbad5edfb0ce17b972d1` |
| `AudioLibServer-v1.1.8-macos-arm64.tar.gz` | `89711a14bfff792ef73fa61f0c35e4a8dfa4d2aa804e9f30565a811199f6d521` |
| `AudioLibServer-v1.1.8-win-x64.zip` | `7e55e2e15e7e7f7e36763e938bdd57fc40410f159bdb036de9c27c5d426aa705` |
