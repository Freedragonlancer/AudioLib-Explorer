# AudioLib Explorer 1.7.10 发布记录

[正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.10) · [更新日志](Rust_Release_Notes.md)

发布于 12/22/2026 10:59:10，正式提交 bccd317b8807af1466bb3b2df02fa4080c2e5d7e。本次升 PATCH，改善休眠 NAS 的音频读取和 Agent 等待提示。API v1、本地写 schema 8、服务端写 schema 9、快照兼容 3..=9。

## 验收

- [开发 PR #568](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/568) 的隔离回环测试覆盖慢唤醒、取消及原音完整性，真实休眠 NAS 尚未实测。
- [版本准备](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/569)和[正式晋级](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/570)完成。Windows 和 Mac 的 Beta 技能隐私预检与 CLI 导出比对通过。
- 正式客户端、服务端、独立 CLAP 及两种 Docker 镜像通过对应验收。Windows 固定安装核对 923 个文件及隔离启动，两个 EXE 与发布归档一致。
- 18 项线上资产及 9 份 SHA256 文件正文核验通过。Mac 使用临时签名，未经 Apple 公证。

## 归档

| 文件 | 字节 | SHA256 |
| --- | ---: | --- |
| AudioLibDSP-v1.7.10-win-x64-clap.zip | 859865 | 538c7c156feeff9f84f10beaebdca2e412c0b9ed5dfffa63b9d0365df64398cb |
| AudioLibExplorer-v1.7.10-cli-skill.zip | 76485 | deb1004070d517fb25401ff9654e62f21b713662c8acca009a3c0f40384e03f2 |
| AudioLibExplorer-v1.7.10-macos-arm64.zip | 48303145 | b762e8a2084f3d0ed8d5a7b2cc30bf87bd25383c39e745547ff8623981ed0d62 |
| AudioLibExplorer-v1.7.10-win-x64-portable.zip | 62752096 | 51577f4b439d8f7e748371fd9e856f5efd2ddd453afcf3dcba09c3d061698703 |
| AudioLibServer-v1.7.10-docker-linux-amd64.tar.gz | 224297915 | f80476de3b3790ec301c2fda80595595fb8b39e42a1b9d531ed0ac041bbab1aa |
| AudioLibServer-v1.7.10-docker-linux-arm64.tar.gz | 206005043 | 34eed225ac9ab77dc7ffd6004bd768fd16dbdc6461aa862328253712bb7b6775 |
| AudioLibServer-v1.7.10-linux-x64.tar.gz | 18275048 | 06bcf8afbf44b885c7a17084ec1c7675f6f0f51c2c4cd0fab30e89c6a74129c3 |
| AudioLibServer-v1.7.10-macos-arm64.tar.gz | 16937631 | 2736e3b31d60fe4d9ac7faca9ffd3f4046a212aa8a8df916fe393b4d45b42f2c |
| AudioLibServer-v1.7.10-win-x64.zip | 19407140 | bb440c6e1af7ced83d19a0669700b0638ae32d5653160363848e21f2dedc4945 |
