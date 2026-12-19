# AudioLib Explorer 1.7.4 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.4) · [更新日志](Rust_Release_Notes.md) · [以声搜声](Rust_Timbre_Search.md) · [传输与兼容性实测](Rust_Validation.md)

## 升级与建库

- 「以声搜声 → 管理索引 → 本机启用范围」支持添加目录和专辑。统一建库合并 1–256 个有效范围，重叠文件只计算一次。续建可复用已有向量。没有启用范围时不会启动全库任务，全库建库需要单独确认。
- 新客户端与新服务器可协商二进制传输、Zstd 频谱压缩和自适应批量。与旧端连接时自动使用 JSON。旧服务器仍支持逐个范围续建。模型、索引格式、向量精度与主库格式未变。
- 在 Windows CPU 隔离测试中，对 128 个 WAV 样本额外施加 80 ms 往返延迟。联合建库三轮中位数相比 1.7.2 开发构建，双向流量减少 46.0%，耗时缩短 13.9%。129 个代表段向量逐字节相同。近零延迟下单独补建 Style 未显示稳定提速。没有在生产 NAS 或 GPU 上测速。

## 版本与验收

正式发布时间为 2026-12-19 02:52:29 UTC（北京时间 10:52:29）。[功能 #539](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/539) 合入后与开发验收提交 `4372bd8` 文件树一致。[版本准备 #540](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/540) 产生候选提交 `c9f904ee7f44c75e843204f49e2ff7ccc4732378`。[晋级 #541](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/541) 合并提交 `cdfa8b568fa3b94be8a180be968dd4a52518ecc8` 与候选文件树相同，注释标签对象为 `c7d07a5d27025b361723e04b8ecd1611337f7392`。

- 版本准备仅修改版本、内部包锁定版本与升级日志。复用 #539 的 Windows 严格 Clippy、桌面交互、CLI、编解码、重叠范围与混合版本回归。Apple Silicon 原生执行服务端严格 Clippy、音频、数据库、HTTP 和真实 CPU 模型测试，覆盖预取取消和暂停恢复。
- 首轮 Beta 健康检查超时，自动回滚后旧版也无法启动。处理主机权限弹窗后，重试通过健康、提交和根目录检查。Windows 冒烟 10/10 通过，143.6 秒同步 909,342 条，配置根内串流抽测 20/20 通过。另有 828,780 条记录位于配置根外，不能经该服务串流，与上一版一致。
- 两端客户端按正式标签打包并通过原生启动验收。Mac 使用临时签名，未经 Apple 公证。Linux ARM64 原生包仅供 Docker 使用，AMD64 在 Apple Silicon 上仿真构建及验收。两种镜像各通过 8 项检查。
- 发布后核对 Windows 固定安装的 923 个文件、两个 EXE 哈希、CLI 版本与隔离启动。独立 CLAP 包核验 15 个效果器及安装哈希。

## 构建与上传

Windows 和 Mac 客户端 Beta 构建分别耗时 1,895.3 秒和 1,874.2 秒，正式标签复用后分别耗时 2.2 秒和 3.8 秒，打包与验收另计。Linux 重新准备了空缓存，AMD64 构建输入与前一轮收据核对通过。Windows、Mac、Linux AMD64 发布缓存分别保留约 4.80、0.24、0.76 GiB，均在 8 GiB 预算内。

9 对资产共用两个上传通道，未发生断线补传。ARM64 和 AMD64 镜像归档 POST 分别耗时 727.9 秒和 726.2 秒，按起止时间计算重叠 567.7 秒。首个镜像开始上传到最后一个镜像传完共 886.5 秒，校验文件上传和远端核验另计。

## 正式归档

发布前后均核验 18 项资产的名称、大小、上传状态和 SHA256，下载核对 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.7.4-win-x64-clap.zip` | 859842 | `8e2f9539c33d9f459756c81f1de3c8d29f00d433b48a9b8412315bd1f9b989bb` |
| `AudioLibExplorer-v1.7.4-cli-skill.zip` | 74585 | `4d0073a5cb7b22abe3b9304b4d5f2a638ddc1c0ff5d37b605cc398f00aff602a` |
| `AudioLibExplorer-v1.7.4-macos-arm64.zip` | 48155541 | `7566825c4a14e2a31366b30568c1a52bf39d215d8c99c5f638587ac8b054b527` |
| `AudioLibExplorer-v1.7.4-win-x64-portable.zip` | 62528568 | `b632ea02cf586daa277760c31f3b5d263f9be81663e89cd583014b2ae6dfed8d` |
| `AudioLibServer-v1.7.4-docker-linux-amd64.tar.gz` | 224296437 | `dbfdf6de1d0edd62d41f4b73f67cd261a6bba98dcfe6f1207380d70e6f9fc4ad` |
| `AudioLibServer-v1.7.4-docker-linux-arm64.tar.gz` | 205993872 | `a56126854bb0c306bc127b6b9885170963febdf74007b26086b2cfc0d2d706cc` |
| `AudioLibServer-v1.7.4-linux-x64.tar.gz` | 18273691 | `1ee9c6d3ad0d2a16379f128051fc3964cd7247c35a339d1c5eff7788f7a857e5` |
| `AudioLibServer-v1.7.4-macos-arm64.tar.gz` | 16945365 | `557bd51e819bddc109f138c20492f50486215a0f9f56ff3f2fe6fdc8c6d4e3dd` |
| `AudioLibServer-v1.7.4-win-x64.zip` | 19396484 | `a8c1b261c046d0cdfff962056b31ed06d3276f65bc4af4ee5359040962a88313` |
