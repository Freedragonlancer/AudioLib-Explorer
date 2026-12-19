# AudioLib Explorer 1.7.5 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.5) · [更新日志](Rust_Release_Notes.md) · [以声搜声](Rust_Timbre_Search.md)

## 选择索引范围

- 进入「以声搜声 → 管理索引 → 本机启用范围」，点击「+ 路径」浏览目录树。筛选子目录时会显示上级路径。添加父目录会包括所有子目录，即使筛选结果隐藏了其中一部分。
- 「+ 专辑」按素材数量展示有效的专辑标签。只在大小写或空白上有差异的同名项合并计数，添加时保留每个原始专辑 ID。无标签素材可以按路径添加。
- 退出选择器或切换库后会丢弃过期结果。保存范围不会启动建库或改写标签。无需迁移数据库或重建索引。

## 版本与验收

正式发布时间为 2026-12-19 05:27:47 UTC（北京时间 13:27:47）。[功能 #544](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/544) 合入后与开发验收提交 `55830e4` 文件树一致。[版本准备 #545](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/545) 产生候选提交 `916c148151fc5debf0f6a4a2df7f8ef749edb95a`。[晋级 #546](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/546) 合并提交 `389d55bf911acf68db1d896948d8212345cd12dd` 与候选文件树相同，注释标签对象为 `149c31a0f05ac13052febbf43c986ff365828922`。

- 版本准备仅修改版本、内部包锁定版本与升级日志。复用 #544 的 Windows ASIO 严格 Clippy、格式检查、8 项桌面回归及 2 项数据库标签来源回归。复核中文目录树与专辑选择器截图。服务器相对路径交互使用模拟快照测试。标签过滤仅针对明显损坏的值。
- 未变更服务端协议、存储、扫描、设置保存通道和索引格式，相应行为沿用 1.7.4 验证基线。实际 Beta 刷新、提交和根目录探测通过。Windows 冒烟 10/10 通过，139.1 秒同步 909,342 条，配置根内串流抽测 20/20 通过。另有 828,780 条记录位于配置根外，无法经该服务串流，与上一版一致。
- 两端客户端按正式标签打包并通过原生启动验收。Mac 使用临时签名，未经 Apple 公证。Linux ARM64 原生包仅供 Docker 使用，AMD64 在 Apple Silicon 上仿真构建及验收。两种镜像各通过 8 项检查。
- 发布后核对 Windows 固定安装的 923 个文件、两个 EXE 哈希、CLI 版本与隔离启动。独立 CLAP 包核验 15 个效果器及安装哈希。

## 构建与上传

Windows 和 Mac 客户端 Beta 构建分别耗时 1,757.7 秒和 1,360.7 秒，正式标签复用后分别耗时 2.0 秒和 3.5 秒，打包与验收另计。AMD64 构建输入与前一轮收据核对通过。Windows、Mac、Linux AMD64 发布缓存分别保留约 5.30、3.38、0.92 GiB，均在 8 GiB 预算内。

9 对资产共用两个上传通道，未发生断线补传。ARM64 和 AMD64 镜像归档 POST 分别耗时 708.5 秒和 689.2 秒，按起止时间计算重叠 606.8 秒。首个镜像开始上传到最后一个镜像传完共 791.0 秒，校验文件上传和远端核验另计。

## 正式归档

发布前后均核验 18 项资产的名称、大小、上传状态和 SHA256，下载核对 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.7.5-win-x64-clap.zip` | 859851 | `bada2d217bc8bb6bcec2c2953aa275eb0ef1ad74c766fe6dd802e36977e2ffbe` |
| `AudioLibExplorer-v1.7.5-cli-skill.zip` | 74585 | `ad3ea0ae09f6cc936bba0511b4c77526bdbd2ff506ee16595588117295d48c48` |
| `AudioLibExplorer-v1.7.5-macos-arm64.zip` | 48192814 | `a23c44d480417ce5078de09b633c1a855de6f06112b7b0dcf615f066989fde68` |
| `AudioLibExplorer-v1.7.5-win-x64-portable.zip` | 62566989 | `a7ca040752deb9d1dfe7c3a9850cae7a9d2001a55242370ed8de202c5c8573ea` |
| `AudioLibServer-v1.7.5-docker-linux-amd64.tar.gz` | 224283038 | `ac70b32f7b37dcece93ad6039f0072344059045ab9961c62424cb023cac38e8a` |
| `AudioLibServer-v1.7.5-docker-linux-arm64.tar.gz` | 205993642 | `cf50fd3a2550bbb19f068064a487e0e0bce173f1060167e4900a9d233c35137e` |
| `AudioLibServer-v1.7.5-linux-x64.tar.gz` | 18275354 | `91bbcc2cc5b9e583011040e9246e76f2884b4e87f1f6f9c55cb01e1bbee75fe8` |
| `AudioLibServer-v1.7.5-macos-arm64.tar.gz` | 16946494 | `4b9536ee3c10100ec3a297c23edd4c053849456b35a88cd72e799f656bea945b` |
| `AudioLibServer-v1.7.5-win-x64.zip` | 19396560 | `c9406f079176ecdb17d99eb83bd11b230e226bd855bf823dc6c304ca529e9fc7` |
