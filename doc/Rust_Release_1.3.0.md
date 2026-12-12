# AudioLib Explorer 1.3.0 发布记录

[GitHub Release](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.3.0) · [升级与回滚](Rust_Schema9_Migration.md) · [Agent CLI](Rust_Agent_API.md) · [独立 Skill ZIP](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.3.0/AudioLibExplorer-v1.3.0-cli-skill.zip)

## 版本与交付

程序 1.3.0 | API /api/v1/ | 本地写 schema 8 | 服务端迁移 schema 9 | 快照兼容 3..=9

发布时间为 2026-12-12 20:37:18 UTC（北京时间 2026-12-13 04:37:18）。相对 1.2.0 升 MINOR。[准备版本的 PR #471](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/471) 合入后，候选提交为 `d2ee338d1d008605159f170558849c8db9a6473c`。[PR #472](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/472) 合入 main，正式提交为 `0b047f522b48be69be3d9a7dafe2fa6f7b504986`，注释标签对象为 `b0d2d10daaeeb6860c344a57a8aa5dd6ad69bbc2`。两份源码树一致，所有正式包来自该标签。后续文档记录保留发布身份。

## 迁移和兼容

- **服务端。** 服务进程在就绪前先把受支持的旧库升级到 schema 8，再自动迁移到 9。升级前备份资料库，先更新客户端。启动前设置 `AUDIOLIB_DEFER_SCHEMA9=1` 可延后第二步。管理员的暂停、取消和回滚状态会跨重启保留。兼容客户端仍可收到 schema 8 的 WAV 快照，服务端实时版本以 `/api/v1/capabilities` 为准。
- **Waveform。** 列表预览格式保持不变。详情缓存按需迁移，可直接读取 REAPER 峰值和频谱。共享格式和 AudioLib 私有配套数据各有用途，原件测量从音频计算。Windows 上用 REAPER 7.82 验证双向互操作，Windows 和 Apple Silicon 的 1.3.0 候选 CLI 均成功读取同两份双声道样本，原文件哈希不变。颜色和主频算法由 AudioLib 实现，未验证所有 DAW 版本或硬件。
- **Agent。** `agent waveform` 支持波形筛选与原件测量，`agent reapeaks` 读取现有缓存，`agent build-peaks` 可生成共享缓存。独立 Skill 的 8 个公开文件逐一比对标签内容，排除了用户级绑定。

## 验收范围

沿用 [Rust 验证报告](Rust_Validation.md) 中已通过的波形、缓存、迁移与兼容检查。候选只变更版本、内部包锁定版本和发布说明。发布管线的源码检查项为 `not-requested`。另在 macOS arm64 和 Linux arm64 上运行服务端 `startup_upgrade`，覆盖历史布局、再次启动和回滚。

| 交付平台 | 核验结果 |
| --- | --- |
| Windows x64 | MSVC 和 ASIO 客户端通过便携包与隔离启动验收。906 个 ZIP 文件与目录逐一比对。另核验两份 EXE 摘要文件，固定安装共 908 个文件。服务端使用无默认特性构建。 |
| macOS arm64 | 客户端 ad-hoc 签名，未公证。原生合成验收通过。服务端首次验收遇到临时路径符号链接，改用真实路径后复用相同包，验收通过。 |
| Linux x64 | Apple Silicon 上模拟 AMD64，原生服务端包及 SHA256 验收通过。 |
| Docker | AMD64 与 ARM64 离线镜像分别使用对应的已验收包，各通过 8 项运行检查。Linux ARM64 原生包只作为内部镜像输入。 |

Windows 正式服务端以隔离库演练延后、升级、重启和回滚。备份数依次为 0、1、1、1，schema 依次为 8、9、9、8。再次启动没有重复备份，回滚后的重启保留管理员选择。以上验证未迁移生产库，未做实际声卡播放验收。

Windows 和 Linux ARM64 已清理构建中间文件。Mac 与 Linux AMD64 的发布缓存均在各自的 8 GiB 逻辑预算内。

## 发布资产

实际发布的 8 个归档及其 8 个校验文件已核对名称、状态、字节数与远端 SHA256。另下载 8 个校验文件比对原始字节及声明的归档名和摘要。

| 文件 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibExplorer-v1.3.0-cli-skill.zip` | 14410 | `a2d214db5558cef823dd62e119c118dcdf0359e113bd3cbc87663a6e883e9500` |
| `AudioLibExplorer-v1.3.0-macos-arm64.zip` | 42742096 | `91fb2d31f77379205d16ddfd564616fd206539cdf0ca3cee868efc6e3e1f84ce` |
| `AudioLibExplorer-v1.3.0-win-x64-portable.zip` | 55028340 | `5f6ac1ab8f04bab29481254d951fc312ba393cad19861b41e1ca12c518074ac3` |
| `AudioLibServer-v1.3.0-docker-linux-amd64.tar.gz` | 223366951 | `d07ba51669f61b3db28a9484b1585ba2540315a9117cb97dc33592bb8f0246fa` |
| `AudioLibServer-v1.3.0-docker-linux-arm64.tar.gz` | 205019899 | `574ff03c7efd69541781eb4ca9591156898cdca7db3ffd785cde6a96988dee50` |
| `AudioLibServer-v1.3.0-linux-x64.tar.gz` | 17377263 | `c9d9ae7ec2f827f690aa4a44d9c353c27fed73f303e4d7ffebf8a6d20862ae57` |
| `AudioLibServer-v1.3.0-macos-arm64.tar.gz` | 16057675 | `018e2a438bc3e171cb8e1a34cb99cfe42892eb94e659e51aa880b736d21fcc26` |
| `AudioLibServer-v1.3.0-win-x64.zip` | 18368829 | `4f7d7288ff754b29b13ecbe1faaa0713a9204624bd07574255c0e8a08f654f25` |
