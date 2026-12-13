# AudioLib Explorer 1.4.1 发布记录

[GitHub Release](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.4.1) · [搜索任务](Rust_Search_Tasks.md) · [DSP 使用指南](dsp/README.md) · [CLAP 安装](dsp/CLAP.md)

程序 1.4.1 | API /api/v1/ | 本地写 schema 8 | 服务端迁移 schema 9 | 快照兼容 3..=9

## 更新与升级

桌面新任务、CLI 和 Agent 默认搜索全部字段和已索引目录。已保存的搜索范围保持原有语义。收藏显示来源目录或音效库，完整路径与是否包含子目录可通过悬停查看。

DSP 增加参数包络、可编程波形塑形和 24 个工具的第 2 版调用目录。独立 Skill 有 42 个公开文件。Windows x64 CLAP 增加 envelope，共 15 个效果器。单段饱和器可能只输出干声的问题已经修复，多段效果内部并行混合也已修正分频点相位抵消。升级前保留旧插件和工程副本，重新听辨饱和度和分频附近的电平。较早版本的服务器升级前请先备份并阅读[迁移说明](Rust_Schema9_Migration.md)。

## 版本身份

[搜索 PR #482](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/482)、[DSP PR #483](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/483) 和[版本 PR #484](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/484) 合入后，候选为 `920d30e4fff7c833fc9e7637e8165aec6c7e6f22`。[PR #485](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/485) 只修改测试，最新 Beta 为 `78e13e40143c2b6da557638ee7db682009f38065`。[PR #486](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/486) 晋级后的正式提交为 `0d6acf2690f47886c56cabe2b22cdeae69e5b83d`，注释标签对象为 `6ce2308565c3fc724fbb3622fa76ce9235a18cbb`。最新 Beta 和正式标签源码树一致。所有正式归档均由标签生成。发布于 2026-12-13 21:39:29 UTC（北京时间 2026-12-14 05:39:29）。

## 验收与恢复

- Windows x64 使用 Rust 1.97.1 MSVC。格式和 CLI、桌面、DSP、渲染器、CLAP 严格 Clippy 通过。CLI 和桌面启用 ASIO。CLI Agent 集成 24 项，桌面 search_task 筛选首轮 159 项通过，1 项失败，114 项标记忽略（含由父测试调起的隔离用例）。另以候选便携包运行合成数据安全回归，未访问真实旧库。复用 [DSP 开发期回归](dsp/Validation.md) 和搜索 PR 的配置兼容、交互及中英文截图证据。未改变数据库格式、播放后端和服务端协议。发布管线中的额外源码检查为 `not-requested`。
- 首轮失败来自目录统计和首页缓存的测试前提。目录模型就绪后已能显示精确的 251 条。同页大小的缓存命中也会改变续页游标。改用不同的首页大小验证精确计数，再置换目录索引并保留侧栏统计。定向复测两次通过，包含 ≥201、≥51、连续页不重复、深偏移和精确末页的原有断言。只修改 `cfg(test)` 下的测试，复用未变更的上一步二进制及通过项。
- 最新 Beta 服务端刷新和根目录探测通过。Windows 侧共 10 项通过，隔离同步 909,342 条记录与服务端一致。与 1.4.0 相同，测试环境只有 80,562 条在配置的流式根目录内。其余 828,780 条可同步索引，无法通过这个服务读取音频流。根目录内随机抽样 20 条均成功。未变更访问范围。
- Windows 和 Apple Silicon 候选 CLI 均通过 24 项描述调用。示例包络在半秒处为 7 dB 驱动、−2 半音和 −3 dB 音量。波形整形返回 65 个传递曲线采样和 16 项谐波。合成立体声 WAV 的滑音离线渲染和工程导出得到相同 PCM 摘要，原件未改动。
- Windows 便携包 ZIP 内 910 个文件与验收目录逐一匹配。固定安装核验 912 个文件，含两份 EXE 摘要。Mac 客户端经原生运行验收，采用 ad-hoc 签名，未经 Apple 公证。独立 Windows CLAP 的标识和版本已隔离加载检查。更新前备份用户级插件。REAPER 7.86 x64 在独立 Dummy 配置下实际加载了与正式包同摘要的插件，识别 15 个效果器。用与正式版 SHA256 一致的 CLI 生成 15 轨合成立体声工程，每轨使用一个效果器。48 kHz、4×、32 位浮点总混共 96,000 帧，宿主与 CLI 总混双声道逐样本最大绝对差为 0，峰值约 0.362。宿主退出码为 0。该比较限于此工程和总混。
- Windows、macOS 和两种 Linux 架构的原生服务端包通过启动验收。AMD64 为 Apple Silicon 模拟执行，ARM64 原生包只用于 Docker。两个镜像分别通过 8 项运行检查。未做真实音频设备试听或生产服务部署。

## 构建与上传

Windows 和 Mac Beta 客户端构建分别用时 1,602.0 秒和 937.3 秒。正式标签复用固定工作区和 target，构建阶段分别用时 1.8 秒和 5.0 秒。以上不含打包、验收与安装。Windows Release、Debug 和 Mac Release 均满足各自的 8 GiB 预算。

AMD64 空 target 通过上一版输入对照、编译器与所有权检查。原生验收后先交接 Docker，清理收据与原生归档摘要一致，保留 1,396,231,673 字节。Linux ARM64 清理 730,933,733 字节编译中间产物。Docker 构建器和导出临时文件清理通过。在 AMD64 和 ARM64 构建器清理采样窗口内，Mac 系统盘可用空间分别增加 356,356,096 和 346,619,904 字节，Docker 磁盘镜像实际占用分别减少 356,376,576 和 367,538,176 字节。采样受同一主机上其他活动影响。

GitHub 草稿创建后首次列表查询没有返回唯一记录。重新查询确认同一草稿，未重复创建。两个 Docker 归档首轮 POST 均成功。ARM64 用时 695.2 秒，AMD64 用时 817.9 秒，按两组请求的起止时间计算，实际重叠约 673.1 秒。没有发生单路补传。重叠时间不等于相对单路实测节省的时间。

## 正式归档

9 个归档与 9 份 SHA256 均按名称、上传状态、大小和远端摘要核验。发布后下载全部校验文件，逐字节对照本地副本。

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| [AudioLibDSP-v1.4.1-win-x64-clap.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibDSP-v1.4.1-win-x64-clap.zip) | 859623 | `a7dc5d3fb09b25f34ae90841310f1360b204d8ccfdbe702b63516f10216e812d` |
| [AudioLibExplorer-v1.4.1-cli-skill.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibExplorer-v1.4.1-cli-skill.zip) | 83151 | `7fb648304970d48fe48c01919addaa4f82d3bf29a87f41e1685961daee714e54` |
| [AudioLibExplorer-v1.4.1-macos-arm64.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibExplorer-v1.4.1-macos-arm64.zip) | 43408023 | `ca66e28c39d250aace5df973d75cf4c9e29e3980d1f13d0c943c0e05dd69fee6` |
| [AudioLibExplorer-v1.4.1-win-x64-portable.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibExplorer-v1.4.1-win-x64-portable.zip) | 55961363 | `e5624854cc0686adca7563199d99e7758989a59184383b16505a50e708ccaa7a` |
| [AudioLibServer-v1.4.1-docker-linux-amd64.tar.gz](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibServer-v1.4.1-docker-linux-amd64.tar.gz) | 223364800 | `5ab425dcf822f233eed0353fb2d69c1a81001f62a5d1f00bf2af7aad1e96cc79` |
| [AudioLibServer-v1.4.1-docker-linux-arm64.tar.gz](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibServer-v1.4.1-docker-linux-arm64.tar.gz) | 205018635 | `eb4ad332385b59878401c5d68ebfdf8f7c180d0bd91937df5e8d6ac3e7273531` |
| [AudioLibServer-v1.4.1-linux-x64.tar.gz](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibServer-v1.4.1-linux-x64.tar.gz) | 17377417 | `9ea4965dbd69b4c4706b82e3735810a1107339a85783033a0e375a133e25060a` |
| [AudioLibServer-v1.4.1-macos-arm64.tar.gz](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibServer-v1.4.1-macos-arm64.tar.gz) | 16048362 | `83240edb58df2ff625153bd3b00f96948ddcacf38bb092e6de108b84aa50f103` |
| [AudioLibServer-v1.4.1-win-x64.zip](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibServer-v1.4.1-win-x64.zip) | 18370890 | `b89346b600e501838d1085b535adc014384aa53f9023acda6835577b69e840c5` |
