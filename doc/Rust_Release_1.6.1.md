# AudioLib Explorer 1.6.1 发布记录

[下载正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.6.1) · [更新日志](Rust_Release_Notes.md) · [绘制对照与测量条件](Rust_Validation.md) · [Agent CLI 使用说明](Rust_Agent_API.md)

## 本版变化

- 桌面按需生成结果行文本和列表 Waveform。数据与顺序稳定时，复用已渲染的行，勾选、标注和缩略图变化只刷新对应内容。目录计数更新时保持列表高度，Studio 放大后可滚动到播放栏。
- Waveform 按块绘制图像与遮罩。在 Windows x64、Ryzen 7 9800X3D 上独立测试 2048×256 双声道频谱与 Studio 遮罩，绘制 P50 从 4.118 ms 降至 3.003 ms，P95 从 4.691 ms 降至 3.790 ms。336 种组合的图像和遮罩逐字节一致。
- 在 1600×900 软件渲染开发构建中，重复提交相同的 200 行或 1,000 行数据时，重绘像素中位数均为 0。整页替换和逐行恢复滚动位置仍会整窗重绘。这些数据来自开发阶段，未测量正式包从输入到屏幕显示的总延迟。
- 精简 Agent 检索与音频处理指南，补充收藏标签、音效库与目录交叉筛选、24 项 DSP 工具示例。预混脚本支持自定义分组。选材时默认忽略 0 分和空值，数据库仍区分两者，搜索排序不变。

## 版本身份

正式发布时间为 2026-12-16 01:25:53 UTC（北京时间 2026-12-16 09:25:53）。[桌面刷新 #502](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/502) 和 [技能更新 #503](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/503) 已合入 Beta。[版本准备 #504](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/504) 产生候选提交 `1b900046096a011d9455d5c7cfd5af55922f9f42`。[晋级 #505](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/505) 的合并提交 `621dac701eba5a2945edbd9bac1faf2e15c1bb87` 与候选文件树相同，注释标签对象为 `0fbd289a1c9299b08fc0a50ed1c05f831c9e2cab`。API 维持 v1，本地写 schema 8、服务端写 schema 9，快照兼容 3..=9。

## 验收范围

- Windows MSVC 与 ASIO 配置下，桌面与 CLI 严格 Clippy 通过。桌面定向 26 项、CLI Agent 26 项通过，桌面测试入口另有 9 项标记为忽略。复测结果行身份与标注、Waveform 采样连线和遮罩、目录更新、快照刷新、窄列与主题交互。复用开发阶段的像素对照、两套界面截图及合成音频验收，不重复运行未变化的数据库、服务端和音频后端测试。
- Beta 服务刷新、健康和根目录探测通过。首次查询库信息用时约 180 秒。Windows 冒烟 10/10，完整同步 909,342 条，配置根内音频抽样 20/20。原有 828,780 条记录位于配置根外，不能串流。隔离数据保护 10 项、静音播放 IPC 21 项通过，未进行设备听审。
- Windows 和 Mac 客户端分别在本机打包及启动验收。Mac 客户端为临时签名，未经 Apple 公证。Linux ARM64 包仅供 Docker 使用，AMD64 在 Apple Silicon 上仿真构建和验收。两个镜像各 8 项检查通过。独立技能归档含 42 个文件。Windows 发布后核验 912 个安装文件、两份 EXE 哈希、CLI 版本和隔离启动，核对独立 CLAP 的 15 个效果器与安装哈希，未复测宿主渲染。

## 构建与上传

Windows 和 Mac 客户端 Beta 构建分别用时 1,766.3 秒和 1,065.3 秒。正式标签复用预编译后，构建阶段分别用时 2.1 秒和 3.4 秒，打包与运行验收另计。Windows、Mac 和 Linux AMD64 的发布缓存均在各自 8 GiB 预算内，Linux ARM64 和 Windows 调试中间文件已清理。

9 对资产共用两个上传通道，未发生断线或补传。ARM64 与 AMD64 的 Docker 归档 POST 分别耗时 715.3 秒和 672.6 秒，实际重叠 630.5 秒。从首个 Docker 归档开始上传到最后一个归档传完共 757.6 秒，后续校验文件上传和远端核验另计。

## 正式归档

发布前后均核对 18 项资产的文件名、状态、大小、SHA256，并下载核验全部 9 份校验文件。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| `AudioLibDSP-v1.6.1-win-x64-clap.zip` | 859603 | `118d47c9b161133cad9cc12f6493c75231c504e148f75dc258e548c1a5834744` |
| `AudioLibExplorer-v1.6.1-cli-skill.zip` | 70041 | `32f7511b364f04db61869e0bcd4ae9ce5f8945d1d34917b3302d230980af176c` |
| `AudioLibExplorer-v1.6.1-macos-arm64.zip` | 44288614 | `289c32846271e0212cef5e1f812d0ff4c387b0adba4c7549f507fb8b72e53966` |
| `AudioLibExplorer-v1.6.1-win-x64-portable.zip` | 57247596 | `b1d4a1bb86020189c2c0588acc547ddfd00d1326226f0bce3f9d856129fe5510` |
| `AudioLibServer-v1.6.1-docker-linux-amd64.tar.gz` | 223463962 | `32a1fcd0dcd92fc0d1c03e99de6597b87b9ec16be08ecabe4fa3464cdb50b371` |
| `AudioLibServer-v1.6.1-docker-linux-arm64.tar.gz` | 205120000 | `6631f669b8b0a9af43e97cc8d5031638b53ae7c24f2bcfadfbe4c17d1f420fef` |
| `AudioLibServer-v1.6.1-linux-x64.tar.gz` | 17474454 | `d4237fa6dd366f0064e7d50bda91dbdab1f23d3b86354ac499a12a87024660d6` |
| `AudioLibServer-v1.6.1-macos-arm64.tar.gz` | 16149338 | `e60d1404805e564a51a477a107d75b2188219f24c008e5a092a07d5765780711` |
| `AudioLibServer-v1.6.1-win-x64.zip` | 18490072 | `c94e388865a74e824e820c0be36cdd3c211c8610e2be4b0ca17eaa03f9cf2d3f` |
