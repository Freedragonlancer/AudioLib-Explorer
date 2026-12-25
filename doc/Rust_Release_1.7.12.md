# AudioLib Explorer 1.7.12 发布记录

[下载客户端和服务端](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.12)

2026-12-25 21:25:37 UTC 发布，正式提交 27fa514d784c90900eb6f5f2ca62c97ba10ca452。API v1、本地写 schema 8、服务端迁移 schema 9、快照兼容 3..=9。已有库和索引无需重建。

## 本次更新

- 点击目录名只选中目录，点击箭头展开或收起。搜索时保留关键词。收起包含当前选中子目录的分支后，列表回到父目录范围。
- 修复 Windows GPU 模式下选中行和重建菜单可能导致的整窗闪白。开发阶段在 RTX 5090 D 上采集的 6403 帧中未出现白帧。详见 [Windows 验证记录](Rust_Validation.md)。
- 服务端更新器可识别后续只发客户端的版本。建议将服务端更新至本版。客户端与服务端可以使用不同补丁版本，连接时按协议与库格式判断兼容性。不兼容时保留本地缓存并提示处理方向。

## 验收

- Windows 与 Mac Beta 均通过技能包隐私检查和 42 项 CLI 导出比对。Windows Beta 便携包通过隔离启动。目录交互、GPU 和兼容性沿用对应 PR 的定向验证。
- 正式标签的 Windows、Mac 客户端和各平台服务端包通过验收。两个 Docker 镜像各通过 8 项隔离检查。Linux AMD64 在 Apple Silicon 上仿真。
- Windows、Mac 和 AMD64 缓存均符合 8 GiB 预算。CLAP 核对了 15 个效果器。
- 线上 9 份归档及校验文件共 18 项，远端大小与 SHA256 均与验收产物一致。Windows 固定安装核对 940 个文件并通过隔离启动，发布后再次比对两个 EXE。
