# AudioLib Explorer 1.1.10 发布记录

GitHub 于 2026-12-04 13:28:03 UTC（北京时间 21:28:03）将 `v1.1.10` 发布为 Latest。七份归档与七份 SHA256 文件完成线上核验，Windows 固定安装通过发布后复核。 [正式发布](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.1.10)

## 发布范围

1.1.10 相对 [1.1.9](Rust_Release_1.1.9.md) 为 PATCH。全局设置重新组织主题预设，外观页集中提供语言、界面缩放和封面显示。主题卡片区分键盘焦点与选中状态，切片导出区域和快速导出字号修复。切换页面或关闭设置时，清理缓存的确认状态会复位。失焦停止选项仅在系统支持时显示。 [全局设置与音效库管理](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/448)

音效库管理标题栏可切换本地与服务器设置，本地库和服务器缓存分别按任务分组。入口可直接打开扫描历史或最近播放。服务器 Waveform 任务保持现有操作权限及重建二次确认，任务发起和暂停、继续、停止改用两行，避免高缩放下控件被裁切。 [高缩放 Waveform 控件修正](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/449)

服务器连接页修复「完整地址」模式的多行帮助裁切，也修复「域名 + 端口」模式的输入行异常拉伸。空间不足时，端口与路径前缀移至第二行，调整布局时保留输入草稿和键盘焦点。 [服务器连接页复审](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/452) [发布说明](Rust_Release_Notes.md#1110-全局设置与音效库管理)

API `/api/v1/`、本地写入 schema 8、专用服务端写入 schema 9、快照读取 `3..=9` 和完整资料库格式沿用 1.1.9。版本准备只更新工作区及内部包版本和发布说明，第三方依赖无变更。 [版本准备](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/450)

## Beta 验收

冻结候选为 `a352462a6e9e9526b83012184aef13c8cb0377a9`，Git 源码树为 `d60270a8cbec44ef6ea44ebcec72d594132b91ff`，与复审修正 PR 的受测提交 `59a8fab325cc7c9257237c50e6d089622941101c` 一致。晋升 PR 在候选更新和复验期间保留为草稿。 [连接页复审](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/452) [晋升 PR](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/451)

- Windows x64 MSVC 的工作区格式及正式 ASIO 配置下的桌面全目标严格 Clippy 通过。17 项桌面 UI 复审测试和 8 项连接与资料库管理定向回归均通过。新增用例测量「完整地址」和「域名 + 端口」模式下的多行帮助，验证 200% 时端口及前缀可点击编辑，以及恢复宽布局后的焦点与草稿。
- Linux ARM64 沿用上一版的源码验收记录。此次行为变更限于桌面界面及其构建输入。服务端、资料库实现、远端访问、工具链和第三方依赖相关输入沿用上一版。原始证据包括数据库全目标严格 Clippy、82 项数据库定向测试和 1 项服务端 HTTP 搜索测试。 [1.1.9 验收复用记录](Rust_Release_1.1.9.md#beta-验收)

- Windows Beta portable 验收 8/8。构建、打包、验收及隔离安装分别耗时 1,215.5、22.2、18.3 和 9.6 秒。Cargo 记录 1 条桌面包 `Compiling`，外部依赖 0 条。另一次源码检查后的 Debug target 清理回收 18.38 GiB，保留 2.77 GiB。
- Windows 原生客户端大小为 2,880 × 1,800 像素，Win32 DPI 192（系统 200%，逻辑视区 1,440 × 900）。应用缩放 200% 时，「完整地址」英文 4 行、中文 3 行帮助内容完整。中英文「域名 + 端口」的端口与前缀排在第二行，各通过指针聚焦端口并输入 `8791`。应用缩放 100% 时，英文表单四个字段在同一行并可输入端口。实际指针还能打开英文外观设置与中文资料库历史。在隔离回环服务上，应用缩放 200% 时 Waveform 两行控件均可见，打开全部重建确认时未提交任务。
- Windows 远端冒烟 9/9，配置根内音频读取 20/20。CLI SHA256 与首轮一致，核验并复用了同一隔离快照夹具。首次完整同步的 909,342 条记录和 155.7 秒仍以首轮记录为准。
- macOS arm64 服务端原生验收 9/9。构建、打包和验收分别耗时 81.7、14.4 和 9.6 秒。专用 Beta 实例刷新耗时 246 秒，资料库身份、修订值和配置根内 4 KiB Range 实读核验通过。Mac 客户端固定发布 checkout 的 Release 预编译耗时 972.7 秒，Cargo 记录 20 条 `Compiling`。
- Linux AMD64 在新冻结候选上重新执行实机 Plan，与首轮使用相同的 v1.1.9 schema 2 收据基线，输入校验通过。

### 首轮候选与复审

首轮冻结候选为 `0dddf77c617efadeba394f988b2ca2b50e3c2e80`，源码树为 `73ff3a57e9748eda8aac80418b91edceb0c443ae`。晋升 PR 最初在原生 Beta 验收期间开始检查，提交 PR 后 4 秒生成 workflow run，作业运行 18 秒，在 PR 创建后 24 秒通过。Windows 原生窗口随后在系统缩放 200% 的环境发现两项缺陷。应用缩放 100% 时，「完整地址」英文帮助文字已出现裁切。应用缩放 200% 时，「域名 + 端口」的端口和路径前缀移出可见区域。复审修正后，使用新冻结候选重新验收。 [首轮格式检查](https://github.com/Freedragonlancer/AudioLib-Explorer/actions/runs/47329295129) [连接页复审](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/452)

- Windows x64 MSVC 在 `85ddbda5161eabbd86714014b2fffd8588e301b4` 上通过工作区格式、ASIO 桌面全目标严格 Clippy 和 51 项定向测试。该提交至首轮候选的差异是内部版本和发布说明。Waveform 回归在英文 1,080 px／150% 以及中文 1,440 px／200% 的测试窗口中以指针触发暂停、停止和继续。
- Windows 独立 Debug target 按 8 GiB 预算清理。逻辑体积由 13,315,697,620 字节降至 2,219,921,168 字节（约 2.07 GiB），回收 11,095,776,452 字节。
- Linux AMD64 在固定镜像与发布 checkout 中对首轮候选完成实机 Plan。镜像、Rust/Cargo、Cargo 实际使用的 `rustc`、wrapper、Cargo registry 和有序 remap 与 v1.1.9 schema 2 收据相符。基线收据 SHA256 为 `ef9671ad90e9337a5984aa49e728e37c8b76aabd34d7f694205b8b88f9350051`。
- 首轮 Windows Beta portable 验收 8/8。构建、打包、验收和隔离安装分别耗时 1,313.9、21.6、17.9 和 9.8 秒。Cargo 记录 386 条 `Compiling`，其中 11 条来自工作区包，375 条来自外部依赖。构建日志记录了依赖指纹过期。
- 首轮 macOS arm64 服务端原生验收 9/9。构建、打包和成功验收分别耗时 72.2、14.5 和 9.7 秒。首轮验收因临时路径包含链接而退出，切换到自有的无链接临时目录后续跑验收，复用通过的构建和打包。专用 Beta 实例刷新耗时 258 秒，健康检查和配置根的一次 4 KiB Range 实读通过，资料库身份及修订值保持一致。
- 首轮 Windows 远端 Beta 冒烟 10/10，配置根内音频读取 20/20。隔离同步包含 909,342 条记录的 10,150.7 MiB 快照，耗时 155.7 秒。配置根外有 828,780 条记录。
- 首轮 Mac 客户端在固定发布 checkout 和 Release target 上完成 Beta 预编译，构建阶段耗时 976.8 秒，Cargo 记录 24 条 `Compiling`。

## 正式源码与平台验收

晋升 PR 将已验收的 Beta 源码树合入 main。正式 main 和注释标签 `v1.1.10` 均指向 `78338647f49578bc4ebe36c4a588e7cfa1dbe81d`，标签对象为 `26f6d7c2bff4334fb601057ea7620a7f8a00638e`。正式 Git 源码树为 `d60270a8cbec44ef6ea44ebcec72d594132b91ff`，与冻结 Beta 一致。 [晋升 PR](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/451)

正式标签的六份原生包均通过对应平台验收。Linux ARM64 原生服务端归档用作同架构 Docker 构建输入，其余五份进入发布清单。

| 平台 | 构建（秒） | 打包（秒） | 验收（秒） | 通过 |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 客户端 | 1.5 | 24.3 | 18.3 | 8/8 |
| Windows x64 服务端 | 107.1 | 13.4 | 8.8 | 9/9 |
| macOS arm64 客户端 | 4.9 | 160.1（含原生验收） | 同打包阶段 | 10/10 |
| macOS arm64 服务端 | 99.8 | 18.0 | 11.1 | 9/9 |
| Linux AMD64 服务端（仿真） | 210.4 | 14.6 | 11.7 | 9/9 |
| Linux ARM64 服务端（Docker 输入） | 173.8 | 15.6 | 7.1 | 9/9 |

Windows 客户端正式构建记录 0 条 `Compiling`，两份 EXE 的 SHA256 均与新版 Beta 匹配。服务端构建记录 98 条 `Compiling`。生成合成资料库的独立辅助程序构建耗时 67.2 秒，记录 81 条 `Compiling`。服务端验收以终止自有测试进程收尾，优雅排空未覆盖。两份包验收后，Release target 执行一次 8 GiB 清理，耗时 10.9 秒，回收 842,216,828 逻辑字节，保留 8,560,805,045 逻辑字节。

Mac 正式客户端的 Cargo 用时 0.85 秒，未记录 `Compiling`、`dirty` 或 `stale`，签名前两份二进制 SHA256 与新版 Beta 匹配。客户端原生验收后进入服务端流程，服务端记录 19 条 `Compiling`。最后一次按 8 GiB 清理耗时 3.5 秒，逻辑体积由 8,705,609,933 降至 7,960,002,961 字节，主机和 arm64 目标的 Release 依赖目录均保留。

Linux AMD64 Cargo 记录 248 条 `Fresh` 和 7 条 `Compiling`，缓存维护耗时 3.4 秒，保留 2,548,716,441 逻辑字节。Linux ARM64 原生构建记录 254 条 `Compiling`。

| Docker 归档 | 体积（字节） | 构建与导出（秒） | 运行验收（秒） | 通过 |
| --- | ---: | ---: | ---: | ---: |
| linux/amd64 | 240,442,654 | 97.89 | 10.86 | 8/8 |
| linux/arm64 | 221,164,870 | 69.25 | 12.09 | 8/8 |

两份 Docker 镜像分别使用对应架构已验收的 Linux 原生服务端包。两份归档均通过隔离运行验收。

## 同一草稿的上传

七份正式归档均生成就绪收据，其中记录正式提交、归档 SHA256 和验收收据 SHA256。上传协调器使用固定草稿 ID `469174823`。认证 REST 列表、按标签查询的 GraphQL 和按 ID 读取的 REST 响应均读到该草稿。

Docker 与原生包共用同一草稿的双路上传额度。14 次 POST 全部成功，重试 0 次。从首个文件对上传开始到最后一对完成远端核验耗时 1,150.430 秒，含等待后续包就绪，较 1.1.9 缩短 311.003 秒。两份 Docker 文件对从首个任务开始到最终核验结束耗时 893.216 秒，较 1.1.9 缩短 223.747 秒。 [1.1.9 上传记录](Rust_Release_1.1.9.md#同一草稿的上传)

| Docker 架构 | 接收归档时读取与哈希（秒） | 上传前本地读取与哈希（秒） | 归档 POST（秒） | SHA256 文件 POST（秒） | 远端核验（秒） |
| --- | ---: | ---: | ---: | ---: | ---: |
| linux/arm64 | 0.496 | 1.421 | 749.843 | 1.046 | 7.621 |
| linux/amd64 | 0.584 | 1.558 | 738.031 | 1.108 | 7.541 |

## 正式资产与固定安装

Windows 正式包通过 portable 验收后，更新固定 `local_release/` 耗时 101.1 秒。两份 EXE 的 SHA256、CLI 版本及隔离数据目录下的桌面启动均通过。

线上 14 项资产的精确名称、大小、`uploaded` 状态和 SHA256 均通过核验。下载的七份校验文件与已验收副本逐字节匹配，公开发布说明与审阅正文一致。 [正式资产](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.1.10)

发布后于 2026-12-04 13:29:12 UTC（北京时间 21:29:12）复核 Windows 固定安装。线上 ZIP 的 SHA256 为 `e00e08f6b4c62dae9db44932b081566e6e9489af46df00a6a6f4251185b76941`。ZIP 中 906 项文件逐一匹配验收包，固定安装的 908 项文件全部通过核验，含两份 EXE 的独立校验文件。本次复核复制 0 项，两个 EXE 的 SHA256、`AudioLibCli 1.1.10` 版本与隔离数据目录下的桌面启动均通过。
