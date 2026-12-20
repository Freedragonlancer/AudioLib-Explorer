# AudioLib Explorer 1.7.8 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.8) · [更新日志](Rust_Release_Notes.md) · [以声搜声](Rust_Timbre_Search.md)

v1.7.8 于 2026-12-20 07:52:35 UTC 发布。相对 v1.7.7 升 PATCH。相似搜索结果可右键在新页签定位源文件及上级目录，原搜索和参考音保留。独立 CLI 技能精简了入口。API v1、写入 schema 8 和 9、快照读取 3..=9 延续上一版。

## 验收与交付

- [路径定位修复 #559](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/559) 的 3 项数据库测试和 8 项 ASIO 桌面测试沿用原结果。覆盖分页、连续滚动、同名素材、上级目录展开和试听加载。实际声卡出声未测。
- [版本准备 #560](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/560) 产生 Beta 候选 530a052b51d27738293fdbc3f1356ca6ceab508c。[晋级 #561](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/561) 对应正式提交 0721c6e2681bebbcce2047c2e95b6972e0e8db67，文件树与 Beta 一致，注释标签对象为 63fd4d18b017bfe4ca58fbd8df4c0bcf593e0d20。
- Windows 和 macOS 在长编译前通过技能包隐私预检。两个本轮 Beta CLI 各导出 42 份文件。Windows 的差异仅为 CRLF/LF，Mac 逐字节一致。正式技能包从发布标签生成。
- Beta 服务健康、提交和配置根读取通过。Windows 冒烟 10/10，配置根内音频串流 20/20，140.9 秒同步 909,342 条。配置根以外的 828,780 条记录无法通过该测试实例串流，与 v1.7.7 一致。
- Windows 和 Mac Beta 客户端构建分别用时 1981.5 秒、1247.7 秒。正式标签复用后构建分别用时 1.4 秒、3.5 秒。打包与运行验收另计。
- Windows、Mac 和 Linux AMD64 的发布缓存分别保留约 6.62、4.94 和 1.22 GiB，均达到各自 8 GiB 预算。Linux ARM64 原生包作为 Docker 输入，两种镜像各通过 8 项运行验收。Linux AMD64 在 Apple Silicon 上仿真运行。Mac 客户端使用临时签名，未经 Apple 公证。
- Docker 归档 POST 用时 AMD64 658.0 秒、ARM64 743.2 秒，实际重叠 644.4 秒。本轮未触发断线补传。
- 18 项线上资产和 9 份校验文件正文已核验。Windows 固定安装核对 923 个文件、CLI 版本和隔离启动。发布后核对两个 EXE 的 SHA256 与线上归档对应成员一致。独立 CLAP 包的 15 个效果器通过枚举和版本核验。

## 已发布归档

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| AudioLibDSP-v1.7.8-win-x64-clap.zip | 859833 | e35582f249521ad5e389779e37bbc47048270b0bd258dded207f5f5337109318 |
| AudioLibExplorer-v1.7.8-cli-skill.zip | 76182 | 3b2f01dd80c372b5531f48b198c6f2df4c550f75c6eba88112519c2ec53bc803 |
| AudioLibExplorer-v1.7.8-macos-arm64.zip | 48355505 | 294f891d699015418adafd4d1b36a51b5ec842bf9285dd340e6006dee6024337 |
| AudioLibExplorer-v1.7.8-win-x64-portable.zip | 62817791 | 9777fd578bc296c2c7a2dd6353d37f1ffe7ea4cec5ceb0b0afddeb51aee67b21 |
| AudioLibServer-v1.7.8-docker-linux-amd64.tar.gz | 224290192 | 41ceccf28bc0e34e1b31c96b4bb20be4fb4554ac1af648fe4fd65a93197bed9d |
| AudioLibServer-v1.7.8-docker-linux-arm64.tar.gz | 206023642 | a729e4f8627b83c3edd56074d53d68f4dc3f69fd56d5f5b4cf6f8b5cf3a377a9 |
| AudioLibServer-v1.7.8-linux-x64.tar.gz | 18278646 | d139525130a78b79151128e45cbed8261de9102641617895aef6d74ab52b1f81 |
| AudioLibServer-v1.7.8-macos-arm64.tar.gz | 16948799 | e1e802618924dc72db25d8944bdd538cf66c798fdc2b1fa7eab34e6aaa2b72c7 |
| AudioLibServer-v1.7.8-win-x64.zip | 19405755 | 49fbe74c275737e318fed11f7dd2c6c5a5c3668f5d12e5bee9e1e74ae9a370fd |
