# AudioLib Explorer 1.6.0 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.6.0) · [更新日志](Rust_Release_Notes.md) · [按目录和音效库查询](Rust_Agent_API.md#先按目录和音效库缩小范围) · [评分操作](Rust_Agent_API.md#评分)

## 使用与升级

- 通过 `agent index` 查看目录和音效库中匹配关键词的数量。可以把命中的目录或专辑 ID 传给 `agent search`，继续搜索相同范围。
- 每个目录、每个音效库各有一个共享评分，桌面右键菜单与 `agent rate` 使用同一个值。清除后恢复未评分状态，0 分仍是有效评分。请先备份并升级共享服务器，再重新同步客户端快照。旧服务器不接受新的评分写入。
- 播放区定位按钮支持分页和连续滚动，定位时保留播放进度和选中状态。悬停星标可查看音效所属的收藏标签。新建、添加和编辑本地库时如缺少名称，会保留其余草稿并聚焦名称框。
- API 保持 v1，本地写 schema 8、服务端写 schema 9，快照兼容 3..=9。Docker 用户请替换镜像。Mac 客户端采用临时签名，未经 Apple 公证。

## 版本身份

正式发布时间为 2026-12-15 10:28:36 UTC（北京时间 2026-12-15 18:28:36）。[功能更新 #496](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/496) 与 [名称校验 #497](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/497) 已合入 Beta。[版本准备 #498](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/498) 产生候选提交 `976ffd32c0f2b187180007671124f13cae07d370`。[晋级 #499](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/499) 的合并提交 `98e7cc9ad3ba2b62929c02013ca1a73e1605ae95` 与候选文件树一致，注释标签对象为 `fbaa5995a3564453297958ade2641f35af2bc8f1`。

## 验收范围

- Windows 对受影响包执行严格 Clippy，ASIO 桌面 8 项、远程 4 项、CLI Agent 26 项通过。包含连续滚动淘汰页面后重新定位、跨页定位、星标悬停、评分保存和清除、名称框焦点和草稿保留。复核了开发阶段的评分界面及中英文表单截图。复用对应开发提交的格式检查、核心名称规则和百万记录基准，未重跑全工作区。
- Mac 无默认特性服务端严格 Clippy 通过。服务器和数据库 24 项通过，涵盖评分权限和版本冲突、旧评分清除、升级与回滚、专辑 ID 保留、目录汇总、快照和收藏标签。
- Windows 隔离库管理和数据保护各 10 项通过。播放 IPC 首次调用被外层 PowerShell 的退出码处理提前中止。独立运行脚本后，包括桌面未启动时应返回失败在内的 21 项均通过。使用合成静音音频，未测量实际声学延迟。
- Beta 刷新、健康及根目录检查通过。首次读取库信息耗时 210.1 秒。Windows 冒烟 10/10 通过，完整同步 909,342 条，音频抽样 20/20 通过。沿用既有根目录配置，828,780 条记录处于配置根目录外，不能用于串流。
- 正式标签各平台分别打包验收，Linux ARM64 原生包仅作为 Docker 输入。AMD64 在 Apple Silicon 上仿真构建与验收。两个镜像各 8 项通过。Windows 固定安装发布后核验 912 个文件、两份 EXE 哈希、CLI 版本及隔离启动。独立 CLAP 插件核对 15 个效果器和安装哈希，未重复宿主渲染。

## 构建与上传

Windows 和 Mac 候选构建分别用时 1,511.1 秒、1,048.1 秒。正式标签复用同一工作区和编译缓存，构建阶段分别用时 1.9 秒、3.5 秒，另行完成打包与验收。Windows、Mac 和 Linux AMD64 的正式缓存均在各自 8 GiB 预算内，Linux ARM64 中间文件和独立调试缓存已清理。

9 对资产共用两个上传通道，未发生断线或补传。ARM64 与 AMD64 的 Docker 归档 POST 分别耗时 578.1 秒和 678.4 秒，实际重叠 489.4 秒。两个归档从首个 POST 开始到最后一个 POST 结束共 767.2 秒，不含后续校验和上传与远端核验。

## 正式归档

发布前后分别核对全部 18 项资产的文件名、状态、大小和 SHA256，并下载核验 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.6.0-win-x64-clap.zip` | 859631 | `59b740760065dd78dac2d1e247cc0daec37da0753938a165c02c34a747d92eff` |
| `AudioLibExplorer-v1.6.0-cli-skill.zip` | 84469 | `e3d34eb3d2d3fecc06bd8394e7b70a84bb9edb392a503c7672fa65994c2989d7` |
| `AudioLibExplorer-v1.6.0-macos-arm64.zip` | 44283875 | `38f4796ad07147e5750333a4349ba0792af8d054c0555d8c6f2e2d1501dcbf5d` |
| `AudioLibExplorer-v1.6.0-win-x64-portable.zip` | 57236563 | `390ad2fa12e9fa8b774d19e0e31596c67554c3c151e117b457b25c6684bc77da` |
| `AudioLibServer-v1.6.0-docker-linux-amd64.tar.gz` | 223451055 | `eb160fc664d34a61bf80f849ddb72a35e0de9c53be4beebb90c9dd5e43bb43a8` |
| `AudioLibServer-v1.6.0-docker-linux-arm64.tar.gz` | 205112357 | `27c030b2e078900703aca125acfdfff28d3433a5f0952771f1da31d35106cce8` |
| `AudioLibServer-v1.6.0-linux-x64.tar.gz` | 17475868 | `73cc1d313ecd9009e84c43ecdd5df5c84a6f17b9b82d438c13b35840e5602752` |
| `AudioLibServer-v1.6.0-macos-arm64.tar.gz` | 16146332 | `14912f58e39c0e221de82ebf944010a9837784f6f2f48ed5539df106eedf1d25` |
| `AudioLibServer-v1.6.0-win-x64.zip` | 18490333 | `11cb2ec0213d681456f7a3f4dbcaba972b3425669eb9a9874b3bcc7b197ce0bf` |
