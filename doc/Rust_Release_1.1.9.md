# AudioLib Explorer 1.1.9 发布记录

GitHub 于 2026-12-02 18:33:33 UTC（北京时间 2026-12-03 02:33:33）将 `v1.1.9` 发布为 Latest。七份归档和七份 SHA256 文件通过线上核验。 [正式发布](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.1.9)

## 发布范围

1.1.9 相对 [1.1.8](Rust_Release_1.1.8.md) 为 PATCH。Classic 和 Studio 的「音效库」侧栏新增可取消的封面载入。它优先读取本机缓存，再从代表目录的内嵌图片或支持封面的服务器获取封面。离线时仍可使用已缓存封面。大封面选项随布局偏好保存，可独立控制名称和匹配数量。 [音效库封面](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/439) [封面使用指南](Rust_Artwork.md)

Studio 的播放历史入口在窄侧栏按可用宽度换行，并随文字测量结果调整按钮高度。 [Studio 窄侧栏修正](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/440)

复审修正了封面缓存的并发交接。普通搜索遇到缓存锁竞争时，可保留同一资料库、目录和筛选修订的已显示封面，列表发布后再短时重试读取。扫描或重新链接引起的修订变化会丢弃旧封面。迟到的后台结果保留前台已写入的 PNG 和 ETag，封面编辑后的列表也不会应用编辑前的延迟读取结果。 [封面并发回归](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/442) [发布说明](Rust_Release_Notes.md#119-音效库封面与-studio-侧栏)

API `/api/v1/`、普通本地写 schema 8、专用服务端写 schema 9、快照读取 `3..=9` 和完整资料库格式沿用 1.1.8。布局偏好新增可选的大封面字段，旧设置按紧凑封面打开。版本清单仅更新工作区和内部包版本，第三方依赖保持原有身份。 [版本准备](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/441)

## Beta 验收

冻结候选为 `529cdfeab5503ba3bf8fdb5c2221671b426591e2`，Git 源码树为 `9bed3c0eca3e2c0421617a78395a598654846f98`。通过源码检查的复审 PR 提交 `2993f6dd1ad00cabd960ffcbec6ba824daa067ce` 具有相同源码树。 [复审与 Beta 冻结](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/442)

- Windows x64 MSVC 的工作区格式、ASIO 配置下桌面全目标严格 Clippy、33 项封面和 9 项侧栏定向测试通过。真实缓存锁回归检查普通搜索保留封面与资料库修订后丢弃旧封面。延迟响应回归检查后台的缺失及图片结果均保留前台写入的图像和校验标记。
- Windows 隔离 Debug target 按 8 GiB 预算清理，回收 11,585,604,056 逻辑字节，保留 2,228,368,488 字节（约 2.08 GiB）。
- Windows Beta portable 验收 8/8。构建、打包、验收和 Beta 并排安装分别耗时 1,401.5、24.1、19.1 和 10.5 秒。Cargo 重编了 10 个工作区包，外部依赖均复用。
- Windows 原生窗口在 Classic 和 Studio 中各成功载入 1/1 张封面。开启大封面后，两种布局中封面显示区域均从 2,704 像素增至 20,736 像素。正常退出并重启后保留该偏好，源 WAV 的 SHA256 核对一致。Studio 在侧栏宽 198 px、界面字号 24、系统缩放 200% 时，英文标题完整换行，中文标题完整显示，两个入口均可点击打开播放历史。
- Windows 远端 Beta 冒烟 10/10，配置根内音频读取 20/20。隔离同步包含 909,342 条记录的 10,150.7 MiB 快照，耗时 152.0 秒。配置根外仍有 828,780 条记录，与 1.1.8 相同。
- macOS ARM64 Beta 服务端验收 9/9。构建、打包及原生验收分别耗时 71.9、14.4 和 9.3 秒。专用 Beta 实例刷新耗时 264 秒，健康检查及一个配置根内的 4 KiB Range 实读通过。服务端报告 schema 9 和冻结候选提交，Beta 资料库身份及修订值保持一致。
- Mac Beta 客户端使用固定发布 checkout 和 Release target，采用 SDK 27.0 预编译。构建阶段耗时 1,021.5 秒，Cargo 记录 24 条 `Compiling`。
- Linux ARM64 沿用 1.1.8 的源码复用记录及其 1.1.7 原始证据。原始源码提交 `d241e96ac45656b9ccea7ad14b3fb61ddb6c0a76` 通过数据库全目标严格 Clippy、82 项数据库定向测试和 1 项服务端 HTTP 搜索测试。本轮 Linux 服务端、数据库、远端访问、工具链和第三方依赖相关输入沿用原有版本。共享核心的应用行为改动为桌面使用的可选布局字段，清单差异为内部版本号。 [1.1.8 复用记录](Rust_Release_1.1.8.md#beta-验收) [1.1.7 原始证据](Rust_Release_1.1.7.md#beta-验收)
- Linux AMD64 在固定镜像与发布 checkout 中，以 v1.1.8 的 schema 2 收据对 `2993f6d` 执行实机预检。镜像、Rust/Cargo、Cargo 实际使用的 `rustc`、wrapper、Cargo registry 和有序 remap 输入相符。

## 正式源码与平台验收

正式 main/tag 提交为 `e4a7435800a12e37ef0543c6168f55e2e01d54ad`，注释标签对象为 `562a7c2ed407e7c79a27d43cff030c573667e221`。晋升分支通过所需格式检查，正式源码树与冻结 Beta 相同。下列归档均绑定该正式标签，并在上传前完成对应平台验收。 [正式晋升](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/444)

| 平台 | 构建（秒） | 打包（秒） | 验收（秒） | 通过 |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 客户端 | 1.5 | 26.9 | 19.7 | 8/8 |
| Windows x64 服务端 | 107.7 | 15.3 | 9.9 | 9/9 |
| macOS arm64 客户端 | 4.7 | 158.7（含原生验收） | 同打包阶段 | 10/10 |
| macOS arm64 服务端 | 91.8 | 15.2 | 10.2 | 9/9 |
| Linux AMD64 服务端（仿真） | 209.8 | 13.3 | 11.1 | 9/9 |
| Linux ARM64 服务端（Docker 输入） | 174.0 | 15.5 | 7.0 | 9/9 |

Windows 客户端复用 Beta 编译的两个 EXE，正式构建记录 0 次编译，两份 EXE 的 SHA256 与 Beta 逐一匹配。服务端重编 7 个工作区包，单独构建合成资料库生成器耗时 63.6 秒并重编 4 个工作区包。两个命令均复用外部依赖。两份包验收后的 Release 缓存维护耗时 10.9 秒，逻辑体积由 8,951,154,856 降至 7,744,690,213 字节（约 7.21 GiB）。

Mac 正式客户端沿用 Beta 的固定 Release target、Rust 1.97.1 和 SDK 27.0。构建阶段 4.7 秒中 Cargo 用时 0.84 秒，未记录 `Compiling` 或 `dirty` / `stale` 指纹事件，签名前两份二进制的 SHA256 与 Beta 逐一匹配。客户端原生验收结束后构建并验收服务端，记录 19 条 `Compiling`。两份包验收后执行一次 8 GiB 缓存维护，耗时 3.3 秒。保留 8,233,711,370 逻辑字节（约 7.67 GiB），回收 0 字节，主机和 arm64 目标的 `release/deps` 均保留。 [原生发布顺序与缓存](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/418)

Linux AMD64 在 Apple Silicon 仿真环境构建，Cargo 记录 248 条 `Fresh` 和 7 条 `Compiling`。8 GiB 缓存维护耗时 3.5 秒，保留 2,401,709,775 逻辑字节（约 2.24 GiB）。Linux ARM64 使用独立原生容器，记录 254 条 `Compiling`，已验收的服务端归档用作 ARM64 Docker 输入。

| Docker 归档 | 体积（字节） | 构建与导出（秒） | 运行验收（秒） | 通过 |
| --- | ---: | ---: | ---: | ---: |
| linux/amd64 | 240,451,523 | 80.3 | 11.6 | 8/8 |
| linux/arm64 | 221,197,451 | 49.61 | 10.72 | 8/8 |

两份 Docker 归档分别使用同架构已验收的 Linux 原生包，均通过隔离启动、健康检查和停止检查。

## 同一草稿的上传

GitHub 的认证 REST 列表漏列了刚创建的草稿。按标签查询的 GraphQL 和按数字 ID 读取的 REST 响应共同确认草稿 `466688394`。上传工作区的临时修正只在 REST 列表成功返回零项且显式指定草稿 ID 时启用 GraphQL 核对，随后仍走原有的按 ID 验证、校验冲突和资产状态检查。13 项专项模拟与原上传模拟套件通过。协调器使用同一草稿和现有验收归档继续运行。

七份文件对分批进入同一草稿，Docker 和原生包共用两个上传槽位。15 次 POST 中 14 次成功、1 次失败。首个任务启动至最后一对文件核验结束耗时 1,461.433 秒，含等待后续包就绪的时间，比 1.1.8 多 380.871 秒。首个 Docker 任务启动至两份 Docker 文件对核验结束耗时 1,116.963 秒，比 1.1.8 多 264.023 秒。 [上版上传记录](Rust_Release_1.1.8.md#同一草稿的上传)

ARM64 归档首次 POST 在 557.027 秒后失败。协调器等待仍在途的 AMD64 任务结束，回查同一草稿后，以单路补传缺失的 ARM64 归档和校验文件。从失败任务结束到重试开始间隔 162.754 秒，其中约 101.176 秒用于等待 AMD64 任务收尾。ARM64 归档重试 POST 耗时 372.148 秒，其余上传均首次成功。

| 架构 | 上传主机入盘与复验（秒） | 协调器读取与 SHA256 合计（秒） | 成功归档 POST（秒） | 校验文件 POST（秒） | 远端核验合计（秒） |
| --- | ---: | ---: | ---: | ---: | ---: |
| ARM64 | 0.547 | 2.399 | 372.148 | 1.051 | 15.079 |
| AMD64 | 0.553 | 1.517 | 633.112 | 1.372 | 8.810 |

归档 POST 包含文件流读取、网络传输和 GitHub 响应。首轮两架构有重叠，批次耗时按任务起止时间计算。

## 正式资产与固定安装

GitHub 发布后，已核对十四项资产的精确名称、大小、`uploaded` 状态和 SHA256。七份线上校验文件下载后与已验收副本逐字节匹配，公开发布说明与审阅正文一致。 [正式资产](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.1.9)

Windows 在发布前已用验收通过的 portable 包更新固定 `local_release/`。安装阶段耗时 117.3 秒，核验 908 项文件并复制 21 项，CLI 版本和隔离启动通过。

发布后复核于 2026-12-02 18:36:21 UTC（北京时间 2026-12-03 02:36:21）通过。正式 ZIP 的 SHA256 与线上一致，ZIP 内 906 份文件逐一匹配。固定安装核验 908 项文件，包含两份 EXE 的 SHA256 文件，复制 0 项。两份 EXE 的 SHA256 与线上归档一致，`AudioLibCli 1.1.9` 和隔离启动通过。正常资料库和设置继续使用独立数据目录。

| 已验收的归档 | SHA256 |
| --- | --- |
| `AudioLibExplorer-v1.1.9-macos-arm64.zip` | `868a03bd9590280c443c3f30b2ca85cb8b4fc1792b61377228a5bf225cc630c0` |
| `AudioLibExplorer-v1.1.9-win-x64-portable.zip` | `29a86b73c2c563ea1a46ccde63996c9b5c909ab04296c33dbd97b048a495e4cd` |
| `AudioLibServer-v1.1.9-docker-linux-amd64.tar.gz` | `32cd3c347bed2fd6331ba0801fabc3b43055e27d7a30aba3641d79ab135911d2` |
| `AudioLibServer-v1.1.9-docker-linux-arm64.tar.gz` | `3ea637dbedbcdb79e2cf9c3b6d3e25514d9a33382f619619b83d3e70cab89716` |
| `AudioLibServer-v1.1.9-linux-x64.tar.gz` | `97dfec8bbcc4c5ee9a0c581cb2faf196ef3d7ab9fa89a44a0890639ef7f9b7cf` |
| `AudioLibServer-v1.1.9-macos-arm64.tar.gz` | `a4adf57410a1bbe9e8ea7a43183fc249cb24b8b10327d3814ffb778a995f5d4a` |
| `AudioLibServer-v1.1.9-win-x64.zip` | `d1533ea0556f9a86efcc6ed72aacc2eb9af1100f87cb7e1fbddb558a8b46903f` |
