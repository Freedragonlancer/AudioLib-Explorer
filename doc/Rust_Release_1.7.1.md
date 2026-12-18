# AudioLib Explorer 1.7.1 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.1) · [更新日志](Rust_Release_Notes.md) · [安装与验证模型](Rust_Timbre_Search.md#安装与验证模型)

## 升级与配置

- 在「以声搜声 → 管理索引」或音效库管理的音色特征索引卡片中选择「下载并安装」。安装后用「验证模型」查看实际推理设备。安装不会自动开始建库，已有运行库与 GPU 设置保留。
- 安装包不含模型和推理运行库。管理员可配置 `AUDIOLIB_STYLE_SERVER_MODEL_FILE` 提供获准分发的原版模型，默认关闭。也可在客户端配置可信 HTTPS 直链或导入本地模型。自动部署使用 CPU 运行库。Mac 需要 Apple Silicon 及 macOS 14 或更新版本。只用 DSP 无需模型。
- 管理页可按目录或音效库专辑查看有效覆盖。父目录包含子目录，不能逐行累加。可查看缓存估算和磁盘占用，空闲时释放向量内存。下次检索会重新加载磁盘索引。远程管理需要相应权限和新版服务端。
- 业务库和快照格式均未变化。API v1、本地写 schema 8、服务端写 schema 9、快照兼容 3..=9。服务端升级和模型镜像配置需另行安排。

## 版本与验收

正式发布时间为 2026-12-18 02:33:53 UTC（北京时间 2026-12-18 10:33:53）。[功能 PR #524](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/524) 合入后的文件树与开发验收提交 `eb4466c` 一致。[版本准备 #525](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/525) 产生候选提交 `56dba5d81e0a8289d3e3fc1a2039b3266d24874b`。[晋级 #526](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/526) 合并提交 `2f45d7140134c5dbe5fd376908f96564f976db57` 与候选文件树相同，注释标签对象为 `45f95f824a0663b5e323da8ea39c3f4e807fd677`。

- Windows 复用 #524 在隔离环境中的 ASIO 桌面、CLI、数据库、HTTP、CUDA 联合建库与模型安装验收。应用和测试代码未变化，版本准备只修改版本、锁文件内部包版本与升级说明。
- 在 Apple Silicon 原生环境运行安装校验、22 项数据库回归及 4 项常规 HTTP 测试。首次并行运行有一项在领取 Style 任务时收到 BUSY，单例连续 3 次及原并行组复测均通过。另以隔离 HTTP 服务提供模型并下载固定版本 CPU 运行库，验证重复安装复用和 128 维推理。未对生产服务启用镜像。
- Beta 服务刷新和音频根目录探测通过。首轮健康请求返回 HTTP 408，前两轮均因服务器仍在准备快照未完成同步。快照生成后直连复测 10/10 通过，完整同步 909,342 条，用时 66.7 秒。配置根内串流抽样 20/20 通过，另有 828,780 条记录位于配置根目录外，不能串流。
- Windows 和 Mac 客户端分别按正式标签打包验收，核查模型、推理运行库和个人配置未进入客户端归档。Mac 使用临时签名，未经 Apple 公证。Linux ARM64 原生包仅供 Docker 使用，AMD64 在 Apple Silicon 上仿真构建与验收。两种镜像各通过 8 项检查。发布后核对 Windows 安装的 923 个文件、EXE 哈希、CLI 版本和隔离启动，另核对 CLAP 的 15 个效果器和安装哈希。

## 构建与上传

Windows 和 Mac 客户端 Beta 构建分别用时 1,712.5 秒和 1,453.5 秒。复用预编译后，正式构建分别用时 2.0 秒和 3.7 秒，打包与验收另计。Windows、Mac 和 Linux AMD64 的发布缓存均在各自 8 GiB 预算内。

9 对资产共用两个上传通道，未发生断线或补传。ARM64 与 AMD64 的 Docker 归档 POST 分别耗时 742.3 秒和 665.5 秒，实际重叠 602.5 秒。从首个 Docker 归档开始上传到最后一个归档传完共 805.5 秒，校验文件上传和远端核验另计。

## 正式归档

发布前后分别核对 18 项资产的名称、大小、上传状态和 SHA256，下载核验 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.7.1-win-x64-clap.zip` | 859922 | `3f61f3f3721783a202f57c524ed5647702dc552604fa93b6892f6f883b1f1a27` |
| `AudioLibExplorer-v1.7.1-cli-skill.zip` | 73892 | `5ce6582f6bcb4c9756b17a44f3fae9e5fe5c70f6488447b960dd8f797b805eaf` |
| `AudioLibExplorer-v1.7.1-macos-arm64.zip` | 47209712 | `60a9e90092c010bec5640634c32a5d746b932ae127075beb115624dd1488ee50` |
| `AudioLibExplorer-v1.7.1-win-x64-portable.zip` | 61211803 | `6f075e7ec70f8911617e19fb10d16d2f4b17516859460da927af5304a38fbbb8` |
| `AudioLibServer-v1.7.1-docker-linux-amd64.tar.gz` | 224253931 | `68e025b3cc30d02eda48fb155635bbb738e57679329846947d4fcac33552c8c6` |
| `AudioLibServer-v1.7.1-docker-linux-arm64.tar.gz` | 205946217 | `7b2161d07ce4164ab0c05cdd055e94df15091fbf717ff6712019403f68bb8c13` |
| `AudioLibServer-v1.7.1-linux-x64.tar.gz` | 18229584 | `1d673cff27e5c031a8e9a07851157f3bb3881c3660c46faa9cea636b9700b702` |
| `AudioLibServer-v1.7.1-macos-arm64.tar.gz` | 16911030 | `462f576721064966d691dbb96b3613a74803d68c2cbfa9b04b03bf2f709b4dcb` |
| `AudioLibServer-v1.7.1-win-x64.zip` | 19350885 | `05addef0c7172377e2bd3b03168a074159fe686dce728440846658bf5c17c6ef` |
