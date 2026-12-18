# AudioLib Explorer 1.7.3 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.3) · [更新日志](Rust_Release_Notes.md) · [推理设备与服务器共享索引](Rust_Timbre_Search.md#推理设备与服务器共享索引)

## 升级与设备选择

- 在「以声搜声 → 管理索引」选择自动、CUDA 或 CPU。自动模式优先使用可用的 CUDA，显式指定 CUDA 时会直接报告设备错误。切换同代模型的推理设备无需重建索引。
- Windows x64 可复用已有 GPU 运行库。首次完整安装额外下载约 1.68 GB，建议预留至少 4 GB 磁盘空间。切换已加载的运行库可能需要重启。GPU 组件不随应用包分发。
- 新旧模型的向量仍需分开。仅有旧 CUDA 运行库且新版模型缺失时，外部参考自动检索可回退到 DSP。损坏模型或显式要求 Style 时仍会提示错误。
- 服务器模式下总进度表示共享索引覆盖量，速度按本机提交的片段计算，显存为整卡用量。本版无需业务库迁移。

## 版本与验收

正式发布时间为 2026-12-18 17:15:04 UTC（北京时间 2026-12-19 01:15:04）。[功能 #534](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/534) 合入后与开发验收提交 `782a330` 文件树一致。[版本准备 #535](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/535) 产生候选提交 `ac65b54c33d9e856550324e26a9d79212e583862`。[晋级 #536](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/536) 合并提交 `537b94d1a0cf2c1759cc3bfad03bd576e4853f40` 与候选文件树相同，注释标签对象为 `cbfa8945eb2a5ea3153b8dad70c9cc1a1634d67d`。

- 版本准备只修改版本、内部包锁定版本与升级说明。复用 #534 的 Windows 界面交互、严格 Clippy、CLI、GPU 安装和真实推理回归。开发实测第二台客户端续建 48 个向量，重复编码和频谱传输均为零。
- Apple Silicon 原生执行远程模块严格 Clippy、Style 和 HTTP 回归，在隔离环境用公开模型完成 CPU 推理，输出 128 维向量。
- 刷新前无法查询旧 Beta 的扫描状态。刷新后健康、提交和根目录检查通过，本机匿名扫描请求返回 401，局域网复查无活动扫描。Windows 冒烟 10/10 通过，124.3 秒同步 909,342 条，配置根内抽测串流 20/20 通过。另有 828,780 条记录位于配置根外，不能经该服务串流，与上一版一致。
- 两端客户端均按正式标签打包并通过原生启动验收。Mac 使用临时签名，未经 Apple 公证。Linux ARM64 原生包仅供 Docker 使用，AMD64 在 Apple Silicon 上仿真构建和验收。两种镜像各通过 8 项检查。
- 发布后核对 Windows 固定安装 923 个文件、两个 EXE 哈希、CLI 版本与隔离启动。CLAP 包核验 15 个效果器和安装哈希。

## 构建与上传

Windows 和 Mac 客户端 Beta 构建分别耗时 1,846.3 秒和 1,525.2 秒，正式标签复用后分别耗时 2.0 秒和 3.5 秒，打包与验收另计。Windows、Mac 和 Linux AMD64 发布缓存分别保留约 4.29、7.98 和 2.34 GiB，均在 8 GiB 预算内。

9 对资产共用两个上传通道，未发生断线补传。ARM64 和 AMD64 镜像归档 POST 分别耗时 661.6 秒和 720.0 秒，按起止时间计算重叠 588.7 秒。首个镜像开始上传到最后一个镜像传完共 793.0 秒，校验文件上传和远端核验另计。

## 正式归档

发布前后均核验 18 项资产的名称、大小、上传状态和 SHA256，下载核对 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.7.3-win-x64-clap.zip` | 859792 | `8e20200cd1de027793e16578713705fd6382154604d3062eafb60645e1271467` |
| `AudioLibExplorer-v1.7.3-cli-skill.zip` | 74585 | `9ca71e37a9373268124582828e92033553a46853ae51890438e1ac12054507a6` |
| `AudioLibExplorer-v1.7.3-macos-arm64.zip` | 47669715 | `4dbc0747c162e3db71b12c2c164d3f331a79c13ca14762293f8db9d1ec34f557` |
| `AudioLibExplorer-v1.7.3-win-x64-portable.zip` | 61971506 | `241d173de06d1ec052688fa4448615ff7a62580e711a622957e58d93cb1e88de` |
| `AudioLibServer-v1.7.3-docker-linux-amd64.tar.gz` | 224241393 | `17c8d9bbe14600cc17998775c534373614ad7e86224305d521181ee492d879c2` |
| `AudioLibServer-v1.7.3-docker-linux-arm64.tar.gz` | 205944453 | `4f995dc8c20952fa55e42a38b01ae94c05e347d07d45367281fd425ef11f7148` |
| `AudioLibServer-v1.7.3-linux-x64.tar.gz` | 18233614 | `4d662e4fceffb71c784e00cec68499474b040aef833c4096cf713cd03ed0984c` |
| `AudioLibServer-v1.7.3-macos-arm64.tar.gz` | 16908937 | `b1fd45438420d343f4a53849bfd0c98157707303e3987307bb44ac77e0ae4694` |
| `AudioLibServer-v1.7.3-win-x64.zip` | 19353753 | `3e411bf779a5ede9f851739fbdc414b39942caaeeb548b31f7745d6dc8c81d7c` |
