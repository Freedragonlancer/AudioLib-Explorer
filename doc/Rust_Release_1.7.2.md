# AudioLib Explorer 1.7.2 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.2) · [更新日志](Rust_Release_Notes.md) · [以声搜声](Rust_Timbre_Search.md) · [Agent 工具](Rust_Agent_API.md)

## 升级选择

在「添加音频」中可以拖入多个参考音，也可以一次多选文件。点击 ＋ 或 − 标记希望靠近或避开的声音，重复点击可恢复普通参考。Agent 和 CLI 支持逐项设置角色与片段，Agent 还可批量试听、查询索引和验证模型。

- 只用 DSP 384 时，原索引可直接复用，无需安装模型。
- 使用[公开模型](https://github.com/Freedragonlancer/AudioLib-Models/releases/tag/style128-cc0-v1.0.0)时，请先升级客户端与服务端。1.7.1 不接受新版模型。安装后请主动补建 Style 128。原索引保留，新旧 Style 向量不能混用，升级不会自动重建用户库。
- 需要沿用旧模型和旧索引时，在两端启动前都设置 `AUDIOLIB_STYLE_LEGACY=1`。模型与推理运行库独立分发，已有 GPU 配置保留。
- 本版无需业务库迁移。API v1、本地写 schema 8、服务端写 schema 9、快照兼容 3..=9。

## 版本与验收

正式发布时间为 2026-12-18 09:15:06 UTC（北京时间 17:15:06）。[功能 #529](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/529) 合并后的代码树与开发验收提交 `8d01b7e` 一致。[版本准备 #530](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/530) 产生候选提交 `59de363daeaf837e38776adf159c978c8199cd42`。[晋级 #531](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/531) 合并提交 `bbfde355f50e8a3de12c8af6db8ed7eb45d27713` 与候选文件树相同，注释标签对象为 `54cad7c72689669102396e346c94872b8d838cca`。

- 版本准备仅修改工作区版本、内部包锁定版本与更新日志。复用 #529 的 Windows 参考编辑界面、严格 Clippy、CLI、数据库、HTTP、CPU/CUDA、隔离联合建库和旧索引兼容回归。
- Apple Silicon 原生执行服务端严格 Clippy、音色检索 HTTP、数据库与模型安装测试。使用 SHA256 对应公开版本的模型，在隔离环境验证 CPU 推理，输出 128 维向量。
- Beta 服务健康和根目录探测通过。Windows Beta 冒烟 10/10 通过，142.3 秒同步 909,342 条，与服务端一致。配置根内串流抽测 20/20 通过。另有 828,780 条记录位于配置根外，不能经该服务串流，与上一版一致。
- 正式标签分别完成两端客户端打包和启动验收。Mac 使用临时签名，未经 Apple 公证。Linux ARM64 原生包仅供 Docker 使用，AMD64 在 Apple Silicon 上仿真构建与验收。两种镜像各通过 8 项检查。
- 发布后核对 Windows 固定安装的 923 个文件、两个 EXE 的哈希、CLI 版本及隔离启动。独立 CLAP 包核验 15 个效果器及安装哈希。

## 构建与上传

Windows 和 Mac 客户端的 Beta 构建分别耗时 1,799.8 秒和 1,304.3 秒。正式标签复用后分别耗时 1.8 秒和 3.5 秒，打包与验收另计。Windows、Mac、Linux AMD64 的发布缓存分别保留约 0.26、7.53、2.18 GiB，均在 8 GiB 预算内。

9 对资产共用两个上传通道，未发生断线补传。ARM64 与 AMD64 镜像归档的 POST 耗时分别为 652.7 秒和 755.4 秒，按起止时间计算重叠 563.3 秒。首个镜像开始上传到最后一个镜像传完共 844.9 秒，校验文件上传和远端核验另计。

## 正式归档

发布前后分别核对 18 项资产的名称、大小、上传状态和 SHA256，下载核验 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.7.2-win-x64-clap.zip` | 859853 | `cbb8b392caa15b9048cc088867a7f1c42cf15d69d52b10bee3bbc4ad9e4c8a35` |
| `AudioLibExplorer-v1.7.2-cli-skill.zip` | 74502 | `6e516f54bb31737a60d7ed51b5f318563f602d7dee3486310ea26bd2e2d4b85b` |
| `AudioLibExplorer-v1.7.2-macos-arm64.zip` | 47571615 | `15d697826170f09f2c1fe054c1db1569fec2cb2e431e6714213f8bb86da5e5ca` |
| `AudioLibExplorer-v1.7.2-win-x64-portable.zip` | 61753783 | `9eb76ecd630548b73a49f4610ffc64350d9242cc184b55283287707601f60ec1` |
| `AudioLibServer-v1.7.2-docker-linux-amd64.tar.gz` | 224241451 | `debedb00122188a3495908e4762f3274d226e83272f9f81247d23b0c5adac448` |
| `AudioLibServer-v1.7.2-docker-linux-arm64.tar.gz` | 205937563 | `48af0b336b6641839d6b1f1e3b5b7b5fff6685c403f181668a35749d39facffe` |
| `AudioLibServer-v1.7.2-linux-x64.tar.gz` | 18233974 | `5699ef3bc57479ca728dda5a00b63685ce559bc089d481773b7a577a1db4cc3e` |
| `AudioLibServer-v1.7.2-macos-arm64.tar.gz` | 16912135 | `6c89d916a32e154fa704a6e01dc3c6296ecdf09bd3b22aa5c95d1f0b8b998225` |
| `AudioLibServer-v1.7.2-win-x64.zip` | 19353474 | `a90c121a9de092575c96a7e7901a7e4b8930edec6da888924595c78652b95760` |
