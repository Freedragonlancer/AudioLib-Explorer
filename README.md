# AudioLib Explorer

<img src="resources/icons/AudioLibExplorer.png" align="right" width="96" height="96" alt="AudioLib Explorer 图标">

<!-- BEGIN RELEASE DOWNLOADS -->
**最新正式版**　[客户端 v1.7.13](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.13) · [服务端 v1.7.13](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.13)
<!-- END RELEASE DOWNLOADS -->

**中文** · [English](README.en.md) · [快速开始](#下载与快速开始) · [Agent CLI](#ai-agent-与声音制作管线)

**AudioLib Explorer 是一款开源音效库管理工具**，面向声音设计、游戏音频和影视拟音，可作为 Soundminer 的替代方案。你可以在 Windows 和 macOS 上搜索、试听和整理本地或服务器上的音效。

**AI Agent** 可通过 CLI 查询音效库、分析波形、获取 WAV 原件或按帧截取的片段。配合 [GPT-6.3 Astra](https://openai.com/index/introducing-gpt-6-3-astra/) 等端到端音频模型，可搭建覆盖选材、剪辑、分层混音和质检的[工程化声音制作管线](#ai-agent-与声音制作管线)。

**[v1.7.13 更新](doc/Rust_Release_1.7.13.md)**　切换音效时保留波形预览，修复远程重试后的选区和 Windows GPU 窗框问题。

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

![中文桌面上的 AI 搜索标签、音效列表、Waveform 和内嵌封面](resources/screenshot-zh-CN.png)

## AI Agent 与声音制作管线

> audio lib，找 5 条冰面开裂的录音。比较起音，选出最干脆的一条，把第一声脆响和后面的碎冰声分别导出为 WAV，放进项目的 `Audio/Ice` 目录。

AI Agent 可以把这样的请求拆成检索、选材和交付三步。安装客户端并配置音效库后，将 `AudioLibCli` 加入 PATH，即可从当前库查询候选。

```sh
AudioLibCli agent capabilities
AudioLibCli agent search --query "ice crack" --query "ice break" --limit 5
```

- **检索**　`agent search` 返回 JSON，默认查找 WAV/BWF。服务器音效库使用本地快照，列出候选无需下载原件。
- **选材**　将结果中的 `asset_ref` 传给 `agent waveform` 定位瞬态，再用 `agent resolve --ref <asset_ref>` 获取本机可读的原件路径。远端素材会按需下载。
- **交付**　向 [`agent export --input -`](doc/Rust_Agent_API.md#取得路径和交付片段) 提交 JSON 请求，复制原件或按源帧区间导出 WAV。默认生成 JSON 清单，便于回查素材和切点，源文件保持不变。

外部 Agent 可以将选定的片段交给音频模型比较音色，结合画面检查起音是否对齐冰面开裂的瞬间。声音设计师随后可以在 DAW 中分别调整脆响和碎冰声的音量与时序。CLI 查库和导出本身不会把音频发给模型。

[安装 Agent Skill](doc/Rust_Agent_API.md#从-release-安装-skill) · [CLI 调用示例](doc/Rust_Agent_API.md#从当前库复制第一条匹配素材) · [分层、循环与质检](.agents/skills/audiolib-explorer/references/sound-design.md)

## 功能

- **搜索**　按文件名、Metadata 或目录检索，支持中文分词和 [AI 智能搜索](#ai-智能搜索)，可同时保留最多 30 个[搜索任务](doc/Rust_Search_Tasks.md)。SQLite FTS5 的搜索性能目标为 **P95 latency <500ms for 1M+ records**。
- **试听**　在 Waveform 和频谱视图中定位、试听和截取片段，可独立调整音高与速度。Windows 支持 WASAPI 和可选的 ASIO，macOS 使用 CoreAudio。
- **整理**　扫描 WAV/BWF、MP3、AIFF、FLAC、Ogg Vorbis 和 Ogg FLAC，读取[内嵌 Metadata](doc/Rust_Wav_Metadata.md)，支持厂商表格导入和批量标注。重新扫描保留用户标注。
- **管理**　[备份与恢复、重新链接、完整性检查和 JSONL/CSV 交换](doc/Rust_Library_Management.md)。移除记录不会删除源音频。
- **协作**　桌面端支持中英文切换，可连接[自托管服务器](#服务器)。`AudioLibCli` 还可管理资料库和控制桌面播放。

<a name="下载与安装"></a>

## 下载与快速开始

从页首对应的客户端或服务端入口下载程序包。桌面客户端已包含 `AudioLibCli`。同版本的可选 Skill 包为 Agent 提供操作指南和参数示例。

> [!IMPORTANT]
> 解压前用对应的 `.sha256` 文件核对每个归档。macOS 客户端采用 ad-hoc 签名，除非该版本的发布说明写明了 Developer ID；它没有经过 Apple 公证。不要把服务器令牌或供应商 API Key 提交到仓库，也不要把它打印出来。

| 程序包 | 文件 | 更新方式 |
| --- | --- | --- |
| Windows x64 桌面客户端 | `AudioLibExplorer-<tag>-win-x64-portable.zip` | 程序内提示 |
| macOS arm64 桌面客户端 | `AudioLibExplorer-<tag>-macos-arm64.zip` | 手动 |
| Agent Skill | `AudioLibExplorer-<tag>-cli-skill.zip` | [与客户端版本匹配](doc/Rust_Agent_API.md#从-release-安装-skill) |
| Windows x64 CLAP 插件 | `AudioLibDSP-<tag>-win-x64-clap.zip` | [手动安装并重新扫描](doc/dsp/CLAP.md) |
| macOS arm64 服务端 | `AudioLibServer-<tag>-macos-arm64.tar.gz` | 服务端管理页 |
| Windows x64 服务端 | `AudioLibServer-<tag>-win-x64.zip` | 服务端管理页，程序目录须可写 |
| Linux x64 服务端 | `AudioLibServer-<tag>-linux-x64.tar.gz` | 服务端管理页 |
| Docker linux/amd64 | `AudioLibServer-<tag>-docker-linux-amd64.tar.gz` | 导入新镜像并重建容器 |
| Docker linux/arm64 | `AudioLibServer-<tag>-docker-linux-arm64.tar.gz` | 导入新镜像并重建容器 |

Linux arm64 请使用 Docker 镜像。客户端与服务端分别更新。

### Windows 客户端

1. 下载 `AudioLibExplorer-<tag>-win-x64-portable.zip` 及其 `.sha256` 文件。
2. 计算 ZIP 的 SHA256，与校验文件中的值对照。将 `<tag>` 换成下载的版本号。

   ```powershell
   Get-FileHash .\AudioLibExplorer-<tag>-win-x64-portable.zip -Algorithm SHA256
   ```

3. 解压 ZIP，启动 `Start-AudioLibExplorer.cmd` 或 `AudioLibExplorer.exe`。不需要安装程序。
4. 设置、日志、缓存和资料库位于程序目录之外的 `%LOCALAPPDATA%\AudioLibExplorer\v1`。`AUDIOLIB_DATA_DIR` 用来选择另一个目录。替换程序文件时保留这些数据。

便携版的日常使用见 [PORTABLE_README.md](PORTABLE_README.md)，目前为中文。

### macOS 客户端

Mac 客户端是适用于 macOS 11 或更新版本的 Apple Silicon 应用 `AudioLib Explorer.app`。播放使用 CoreAudio。macOS 上没有 ASIO。

核对 `AudioLibExplorer-<tag>-macos-arm64.zip.sha256`，解压 ZIP，再把 app 移到“应用程序”。替换应用包之前先退出。资料库和设置位于 `~/Library/Application Support/AudioLibExplorer/v1`；设置了 `AUDIOLIB_DATA_DIR` 时使用该目录。不要把资料库放进 app 包内。更新是手动的。首次打开时的确认是 macOS 对你选择信任的软件给出的提示。详见 [MACOS_README.md](MACOS_README.md)。

<a name="使用"></a>
<a name="桌面客户端与-cli"></a>

## 本地与服务器模式

### 本地资料库

本地资料库在这台电脑上扫描和搜索。从桌面端添加文件夹，或使用 `AudioLibCli`。增量扫描读取新增和已更改的文件。一次干净完成的全量扫描还可以把已经不在的文件标为缺失。扫描中的单个文件错误会留在该次扫描上，并使这次全量扫描不再把其他文件标为缺失。

安装包中的命令：

```powershell
AudioLibCli scan "D:\Sounds" --full
AudioLibCli search "explosion" --format table
AudioLibCli stats
```

桌面端和 CLI 的搜索字段范围默认是“全部”，可同时匹配文件名、Metadata 和已索引的目录名。桌面端在 **检索 → 搜索字段范围** 中修改，CLI 在查询时可指定 `--scope main`、`--scope filename`、`--scope path` 或 `--scope all`。目录索引未就绪时，默认搜索仍可匹配主字段。

在源码目录中，同样的命令通过 `cargo run -p audiolib-cli --` 运行。创建资料库必须显式执行：`AudioLibCli db create` 或 `db import`。普通命令不会创建缺失的资料库。

本地资料库的用户标注、收藏和播放历史保存在该数据库中。备份、恢复、重新链接和导入见[资料库管理](doc/Rust_Library_Management.md)。恢复和维护会校验自有副本并保留回滚备份。

<a name="服务端"></a>
<a name="linux-服务docker升级与健康检查"></a>
<a name="服务端音效库管理"></a>

### 服务器

`audiolib-server` 发布一个已经存在的资料库。它不会发现默认配置，也不会创建资料库。用 `--config <路径>` 或 `AUDIOLIB_SERVER_CONFIG` 启动。没有端口参数；监听地址是配置文件中的 `bind`。先创建数据库，例如使用 `AudioLibCli db create`。

> [!WARNING]
> 面向公网时，把服务端放在带 TLS 的反向代理之后，要求提供令牌，并且不要公开 `/admin`。令牌至少为 32 个随机的可见 ASCII 字符。它从环境变量读取，不写入配置文件。`auth_mode = "external"` 时，局域网直连的客户端可以不填令牌。经过代理到达的请求需要令牌。

完整的安装、升级和根目录管理步骤见[服务端部署](doc/Server_Deployment.md)、[服务端音效库管理](doc/Server_Library_Guide.md)、[server/README.zh-CN.md](server/README.zh-CN.md#服务端设置) 和 [server/deploy/README.md](server/deploy/README.md)。AI 请求转发、兼容快照和列表波形设置见[服务端设置](doc/Server_Deployment.md#server-settings)。Windows 打包见 [Windows 服务端发布](doc/Rust_Windows_Server_Release.md)。Linux 包和离线 Docker 镜像见 [Linux 与 Docker 交付](doc/Rust_Linux_Docker_Release.md)。

**Windows。** 核对 `AudioLibServer-<tag>-win-x64.zip`，再解压到可写的程序目录。这个 ZIP 不会注册 Windows 服务。配置目录需要自己创建；只有配置尚不存在时才复制示例：

```powershell
$serverData = Join-Path $env:ProgramData 'AudioLibServer'
New-Item -ItemType Directory -Path $serverData -Force | Out-Null
$serverConfig = Join-Path $serverData 'config.toml'
if (!(Test-Path -LiteralPath $serverConfig)) {
    Copy-Item -LiteralPath .\server\audiolib-server\config.example.toml -Destination $serverConfig
}
.\audiolib-server.exe --config $serverConfig
```

在解压后的程序包目录中执行复制。首次启动前，把示例里的 `library_db` 和每个 `[[roots]].server_path` 换成已有数据库和真实音频目录。TOML 单引号会按字面保留 Windows 反斜杠，例如 `library_db = 'C:\ProgramData\AudioLibServer\library.db'`。升级时保留现有配置和数据库。桌面端更新器不会更新这个程序。

**macOS 与 Linux。** 核对归档后解压。`audiolib-server` 和 `audiolib-migrate` 位于归档根目录。macOS 的 launchd 示例是 [`server/deploy/launchd/io.github.audiolib.server.plist.example`](server/deploy/launchd/io.github.audiolib.server.plist.example)：`AUDIOLIB_LAUNCHD_LABEL` 必须与 `Label` 相同，并且 `KeepAlive` 必须保持启用，否则管理页更新之后进程不会再次启动。Linux 的 systemd 示例是 [`server/deploy/systemd/audiolib-server.service`](server/deploy/systemd/audiolib-server.service)。它的沙箱可写 `/var/lib/audiolib`，并以只读方式访问 `/srv/audiolib/music`；其他路径需要 override。资料库若在可移动磁盘或网络卷上，把访问权限授给 `audiolib-server`，或授给按 [server/launcher](server/launcher/README.md) 自行构建的 launcher。

**Docker。** 核对镜像归档，执行 `docker load`，再按 [`server/deploy/docker/docker-compose.release.yml`](server/deploy/docker/docker-compose.release.yml) 重建容器。数据卷中必须已经有 `/data/library.db`。镜像配置使用 `auth_mode = "all"`、`trust_lan_peers = false` 和 `manage_mode = "off"`，因此要设置 `AUDIOLIB_SERVER_TOKEN`；若希望客户端扫描，请挂载自己的配置。容器内的二进制更新已关闭。替换镜像并保留数据卷。

**预览转码。** `GET /audio/{id}/preview?codec=flac` 需要另行安装 ffmpeg，并设置绝对路径 `ffmpeg_path`。示例中的默认值是 macOS Homebrew 路径。没有 ffmpeg 时，该端点返回 503 `TRANSCODER_UNAVAILABLE`。受支持格式的直接播放使用内置解码器，不需要 ffmpeg。

**健康检查。** 进程在提供服务时，`GET /api/v1/health` 不需要令牌，并返回 HTTP 200。`"status":"ok"` 表示资料库已打开。`"starting"` 时其他接口返回 503 `UNAVAILABLE`。`"error"` 表示打开失败，进程会继续重试。请求裸路径 `/health` 会得到 404。

```sh
curl -fsS "http://<server-host>:<port>/api/v1/health"
```

**客户端。** 在桌面端打开**音效库管理**（Ctrl+D）。添加 `http://<server-host>:<port>` 或 `https://audiolib.example.com`，测试连接，然后同步。搜索使用快照。客户端自己的本地工作库是另一个数据库，不会被改动。内嵌封面单独请求，不写入快照。播放历史留在每个客户端上。Windows 用 DPAPI 保存服务器令牌。凭据处理见[远程模式](doc/Rust_Remote_Mode.md)。

**服务器上的资料库。** 根目录可以写在 `[[roots]]` 中，也可以在局域网管理页添加，或在 `manage_mode` 允许时从客户端添加。删除根目录会删除已索引的记录，磁盘上的音频文件保留。客户端在快照同步之后看到新记录。

**升级。** 停止进程前，先排空扫描和已请求的 Metadata 写入。保留配置、资料库、SQLite 附属文件、令牌和音频目录。原生 Windows、macOS arm64 和 Linux x64 服务端在 `audiolib-migrate` 已经与 `audiolib-server` 放在一起之后，可以从管理页更新。升级前先备份资料库并更新客户端。普通本地写入保持 schema 8。服务端在启动时将受支持的旧库升级到 schema 8，再自动迁移到 9。需要延后 8→9 时，在启动前设置 `AUDIOLIB_DEFER_SCHEMA9=1`，在维护窗口检查状态后手动启动。管理员的暂停、取消和回滚决定会跨重启保留。详见[服务端迁移与回滚](doc/Rust_Schema9_Migration.md)。

```sh
audiolib-migrate status --db /path/to/library.db
audiolib-migrate start --db /path/to/library.db
```

工具会在资料库旁边保留 `audiolib-rollback-mig9-*.db`。只替换二进制不能把 schema 9 降回去。客户端快照可以读取经过校验的 schema 3 到 9。首次成功写入扩展来源时，会启用 `audio_sources:1` 和对应的 `-af1` 格式；进行该写入之前需要先升级旧客户端。见[兼容契约](doc/api/Library_Migration_Compatibility.md)和[兼容目录](crates/audiolib-core/src/compatibility.rs)。

## AI 智能搜索

在桌面搜索栏打开 AI，输入声音描述并点击**生成标签**。例如，输入“冰面裂开，碎冰落水”，可用**允许分层**分别寻找主声音和水花等素材。应用在当前目录和筛选条件下验证英文关键词，只显示实际命中的标签。点击标签在当前任务中搜索，点击 **+** 新建任务，或用**查询全部**打开整组结果。

在**设置 → AI 智能搜索**中可选择离线词表，无需账号、网络或 API Key。CLI 也能按描述检索，`AudioLibCli agent ai-search "冰面裂开" --layers` 默认离线运行，只有显式指定 `--engine configured` 才使用已配置的模型。

云端关键词搜索可选，供应商可能收费。请求包含描述、提示词和有限的参考摘录。应用不会自动附带音频、文件路径或资料库 Metadata。服务端转发默认关闭。详见[模型配置与隐私说明](doc/Rust_AI_Search.md)。

## Agent DSP 与 REAPER

执行 `AudioLibCli agent dsp list` 查看可用工具及 CLAP 支持，再用 `AudioLibCli agent dsp describe --tool compressor` 查询参数。通过 CLI 可以对授权的库内原件或本地 WAV/BWF 做 4× 或 8× 渲染、精确采样点和频谱编辑、变调与变速、分层混音，并导出含 Track、Item、Take 的 REAPER 工程。

使用[多段瞬态塑形](doc/dsp/README.md#多段瞬态塑形与-bass-drop)分别调节鼓头与尾音。[Bass Drop Shaper 指南](doc/dsp/Bass_Drop.md)介绍多次全通、线性群延迟、音效分层和可复现的参数设置。

[预混示例](doc/dsp/README.md#预混响度与低频) 演示多段压缩的分段软削波、独立 Soft Clipper 和带低频保护的真峰值 Maximizer。

参阅 [工具状态与调用 README](doc/dsp/README.md)、[Agent Skill](.agents/skills/audiolib-explorer/SKILL.md)、[Audio Process 子技能](.agents/skills/audiolib-explorer/audio-process/SKILL.md)、[DSP 调用参考](.agents/skills/audiolib-explorer/references/dsp.md) 和 [Windows x64 CLAP 说明](doc/dsp/CLAP.md)。使用前先检查当前 CLI 的 `agent capabilities`，已有发行版可能缺少这些工具。

## 文档

[文档索引](doc/INDEX.md)区分当前指南和历史设计说明。`doc/` 下的许多指南目前是中文，包括[架构](doc/Rust_Architecture.md)、[验证记录](doc/Rust_Validation.md)和[版本规范](doc/Rust_Versioning.md)。贡献者规则见 [AGENTS.md](AGENTS.md)。

| 主题 | 文档 |
| --- | --- |
| Windows 便携版使用 | [PORTABLE_README.md](PORTABLE_README.md) |
| Mac 客户端 | [MACOS_README.md](MACOS_README.md) |
| AI Agent 与 WAV 获取 | [Agent CLI API](doc/Rust_Agent_API.md) |
| AI 智能搜索 | [doc/Rust_AI_Search.md](doc/Rust_AI_Search.md) |
| 本地资料库 | [doc/Rust_Library_Management.md](doc/Rust_Library_Management.md) |
| 服务器模式 | [doc/Rust_Remote_Mode.md](doc/Rust_Remote_Mode.md) |
| 服务端安装 | [doc/Server_Deployment.md](doc/Server_Deployment.md) |
| HTTP API | [doc/api/README.md](doc/api/README.md) |
| 发布历史 | [doc/Rust_Release_Notes.md](doc/Rust_Release_Notes.md) |

<a name="版本规范"></a>
<a name="发布与-ci"></a>

### 版本与发布

Windows 客户端和原生服务端可在确认后自动更新。macOS 客户端需手动替换应用，Docker 需替换镜像并保留数据卷。详见[自动更新](doc/Rust_Auto_Update.md)和[版本规范](doc/Rust_Versioning.md)。

<a name="构建"></a>

## 从源码构建

桌面端使用 Rust 1.97.1 和 [Slint](https://slint.dev)。Windows 桌面端构建使用 MSVC 工具链。ASIO 构建使用 `tools/prepare-asio.ps1` 准备的 SDK。如需省略 ASIO，构建和打包时均传入 `-WithoutAsio`。

```powershell
./tools/build-release.ps1
./tools/package-portable.ps1 -SkipBuild
```

服务端不需要播放后端。本仓库的 Cargo 配置默认目标是 Windows，因此需要显式传入主机目标：

```sh
cargo build --release -p audiolib-server --locked --target "$(rustc -vV | sed -n 's/^host: //p')"
```

按所改代码选择检查，见 [AGENTS.md](AGENTS.md#development-checks-by-change-scope)。Mac 打包见 [MACOS_README.md](MACOS_README.md)。只有有人明确要求交付时，才按[发布管线](doc/Rust_Release_Pipeline.md)和[编译缓存维护](doc/Rust_Build_Cache.md)进行。文档改动通过阅读差异并运行 `git diff --check` 来检查。

## 许可证

AudioLib Explorer 是自由软件，许可证标识为 GPL-3.0-only，即 GNU 通用公共许可证第 3 版。见 [LICENSE](LICENSE)。第三方组件见 [THIRD_PARTY.md](THIRD_PARTY.md)。
