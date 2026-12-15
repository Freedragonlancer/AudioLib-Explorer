# AudioLib Explorer 1.5.0 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.5.0) · [更新日志](Rust_Release_Notes.md) · [收藏标签用法](Rust_Library_Management.md#收藏标签) · [CLI](Rust_Agent_API.md#收藏标签)

## 升级与兼容

这个版本把音效星标扩展为按音效库保存的收藏标签。已收藏的音效自动进入 `Default`，可同时加入多个标签。删除自定义标签时只属于它的音效会回到 `Default`。完整备份保留标签归属，标注 CSV 和 JSONL 仅保留是否收藏。个人搜索任务仍独立保存在每台客户端。

使用共享库时，请先备份并升级服务器，再同步客户端快照。服务端以库身份和版本校验写入。快照已变更时请重新同步并确认选择。API 保持 v1，本地写 schema 8、服务端写 schema 9，兼容快照 3..=9。Docker 请替换镜像。macOS 客户端使用临时签名，未经 Apple 公证。

## 版本与验收

- 正式发布时间为 2026-12-15 01:49:45 UTC（北京时间 2026-12-15 09:49:45）。[#489](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/489) 与 [#490](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/490) 引入收藏标签与快捷菜单。[#491](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/491) 修复从结果列表拖出文件后无法滚轮滚动的问题。[#492](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/492) 更新版本及说明。
- Beta 提交 `ccf575d6620785a0e93a908dccb0dbc8824d2253` 通过 [#493](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/493) 晋级。主分支合并提交 `e2733f8ec1340ed657debd68e53b0a95a9a326a3` 与 Beta 文件树相同。注释标签对象为 `b677b73301b76764208807713d741cea145d310d`。
- Windows 桌面 ASIO 格式、严格 Clippy 和拖放回归通过。首轮 13 项通过、2 项失败、1 项忽略。测试窗口过窄导致分隔条不可见，静音按钮的查找又依赖英文系统环境。加宽测试窗口并按实际语言查找按钮后 15 项通过、1 项忽略。滚轮测试模拟窗口外释放鼠标，没有用真实 DAW 拖放。
- Windows 数据库 4 项与 CLI Agent 25 项通过，库管理及合成数据保护各 10 项通过。复用开发阶段收藏标签界面交互记录，复核中文截图。Mac 无默认特性服务端严格 Clippy 通过，服务端 API、兼容性、快照与收藏标签共 8 项通过。涵盖旧星标迁移、备份恢复、过期快照拒写及跨页批量操作。
- Windows 和 Mac 客户端候选构建来自 `bdf4462`，与 Beta 仅差上述两个测试文件。Mac Beta 服务以最终 Beta 提交刷新，健康和根目录探测通过。早期库信息请求在 20 秒和 150 秒超时，随后标准冒烟 10/10 通过。完整同步 909,342 条，音频抽样 20/20 通过。沿用上版的根目录配置，828,780 条记录在配置根目录外，无法通过服务器串流。
- 正式标签在各自原生计划中打包验收。发布后核验 Windows 固定安装 912 个文件、两份 EXE 哈希、CLI 版本和隔离启动，并同步核对独立插件。CLAP 载入检查覆盖 15 个效果器。未重复上一版真实宿主渲染或设备试听。Linux ARM64 包仅作为镜像输入，AMD64 在 Apple Silicon Docker 环境中仿真构建和验收，两个镜像各 8 项检查通过。

## 构建与上传

Windows 和 Mac 客户端预编译分别用时 1,621.8 秒和 986.9 秒，正式标签构建阶段分别用时 1.4 秒和 3.5 秒，另行完成打包、启动和验收。Windows 与 Mac 调试缓存清理受并行构建保护锁阻挡，编译结束后重试成功。Windows、Mac、Linux AMD64 正式缓存均在 8 GiB 预算内，Linux ARM64 中间文件已清理。

9 对资产共用两个上传通道，18 次 POST 均一次成功。Docker ARM64 和 AMD64 归档 POST 分别用时 661.4 秒和 793.6 秒，按起止时间交叠 603.2 秒。首个归档开始至最后一个归档结束的窗口为 851.8 秒，仅统计两个 Docker 归档，不含校验文件和远端核验。

## 正式归档

归档和同名 `.sha256` 共 18 个资产。发布前后均核对完整清单、大小、远端摘要，并下载验证每份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.5.0-win-x64-clap.zip` | 859654 | `af3321e105ccc1691dee32da262de6a5a7a3cc7e1208554f63db21ca74912167` |
| `AudioLibExplorer-v1.5.0-cli-skill.zip` | 83556 | `c208e3b03aaee10d71402b7f9ccb85b06bc9cb8b4d3c1be21aa26bea73a7349b` |
| `AudioLibExplorer-v1.5.0-macos-arm64.zip` | 43947004 | `b82d4e21627ba9486de3ddae97513028db677f93eb28ff6d32199f0414174f9f` |
| `AudioLibExplorer-v1.5.0-win-x64-portable.zip` | 56758218 | `24188a88c68af872d1111696a4b936dfc803a1960704b2c6a835a261eb94632e` |
| `AudioLibServer-v1.5.0-docker-linux-amd64.tar.gz` | 223442196 | `b1110b9805bff4ac07e92c052e75ff6ec5892f2008321f6923e1c04bd8e5e722` |
| `AudioLibServer-v1.5.0-docker-linux-arm64.tar.gz` | 205094712 | `59b7e3d1eba7cb8d9e853d21626b1d99228d2eb3733052fd8d61ca79c5e136f6` |
| `AudioLibServer-v1.5.0-linux-x64.tar.gz` | 17453942 | `c50d7b05c655ed9ad38afdf709b4ffbdee1adb03cff678dce111c4812cb50555` |
| `AudioLibServer-v1.5.0-macos-arm64.tar.gz` | 16126106 | `77c508cbda3e1392f2fbaa1f7cc9ecc8b52818c7a9bba343d5419669a14baa24` |
| `AudioLibServer-v1.5.0-win-x64.zip` | 18464282 | `d52fc110b0c85968fd046bb1aeb96e79783e0caef515ed5d51168d5ee93b7698` |
