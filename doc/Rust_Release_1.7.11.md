# AudioLib Explorer 1.7.11 发布记录

[正式版](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.11) · [Windows 渲染设置](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/573)

于 12/25/2026 15:17:22 发布。正式提交 634e59370d80f8d5b6ca3f3963bfed3f8f9465e4，注释标签对象 372f9395c05025e353f9001eb742e35f674c6b8a。本次升 PATCH，加入 Windows 软件渲染、GPU 加速与自动检测设置。API v1、本地写 schema 8、服务端写 schema 9、快照兼容 3..=9 沿用 1.7.10。

## Windows 渲染模式

默认使用软件渲染，避免启动依赖 GPU 驱动。设置可选自动、GPU 加速或软件渲染，并显示实际后端。自动检测在隔离的隐藏进程中创建 FemtoVG/OpenGL 上下文、绘制并读回红蓝像素，超时 12 秒、检测失败或缺少上下文时回退到软件渲染。--software-renderer 可对单次启动指定软件后端。

RTX 4080、Windows x64、启用 ASIO 的验收中，自动检测连续 5 次成功读回双色像素，检测窗口没有抢占前台。设置保存失败时下拉框恢复已保存值。渲染性能测量来自加入设置页前的模拟列表，每阶段预热 10 次、采样 100 次。FemtoVG 在 Studio 列表滚动中更快，默认主题整页替换的两轮方向不同。未测真实远程桌面、核显、旧驱动或主窗口崩溃恢复。

## Beta 与正式验收

- [Windows 渲染 PR #573](https://github.com/Freedragonlancer/AudioLib-Explorer/pull/573) 通过 Windows ASIO 严格 Clippy、4 项渲染定向测试和自动检测、GPU、软件渲染及保存失败恢复验收。
- 两端 Beta CLI 均通过技能包隐私检查和 42 项导出对照。Windows Beta 便携包启动验收通过。按本轮要求，没有刷新或测试 Beta 服务器实例。
- Windows、macOS 客户端和三平台服务端包通过发布验收。两个 Docker 镜像各通过 8 项隔离检查，Linux AMD64 在 Apple Silicon 上仿真。
- Windows、macOS 与 Linux AMD64 缓存清理均在 8 GiB 预算内。Windows 固定安装核对 940 个文件和隔离启动。发布后两个 EXE 哈希与下载归档匹配。CLAP 包的 15 个效果器通过核验。
- 18 项线上资产及 9 份下载校验正文通过核验。两路 Docker POST 分别耗时 49.9 秒与 36.1 秒，实际并发重叠 35.0 秒，未发生失败或补传。

## 已发布归档

| 归档 | 字节 | SHA256 |
| --- | ---: | --- |
| AudioLibDSP-v1.7.11-win-x64-clap.zip | 859799 | c97bdc6864cf4a6a73badc4057cc64d3734e7ef9572550efb395306ed9291819 |
| AudioLibExplorer-v1.7.11-cli-skill.zip | 76485 | e53679ea8a90db5d4d367e9c3800c7f36b4870a85b4e3dd32452c7eaae337357 |
| AudioLibExplorer-v1.7.11-macos-arm64.zip | 48313198 | c3b8af9d4b64095654fa6efc36f12fe3a03f49de83069dc4c939c2911c7071c0 |
| AudioLibExplorer-v1.7.11-win-x64-portable.zip | 63095605 | e00fde88b4f4885895514d14bf8448280a4e943b030252c696251022f87d62da |
| AudioLibServer-v1.7.11-docker-linux-amd64.tar.gz | 224289178 | 398f3b2a2db396a3d0caa887f7202cfc25f98ab1eb03f563a5af955a2b055287 |
| AudioLibServer-v1.7.11-docker-linux-arm64.tar.gz | 205994622 | 64b875061f3571f636529d014cb831861504f713a5f28d5ad94a7e2e3d30cef1 |
| AudioLibServer-v1.7.11-linux-x64.tar.gz | 18275643 | 8087c719d841a9ef4ee01d907d0b951defcc8ab075c01ef38e9f02e074cfd024 |
| AudioLibServer-v1.7.11-macos-arm64.tar.gz | 16949514 | 0b35a86e85bf966c4824aa8dd1cc35b90ff8218c3d8e7adfec838e7c18a32fd0 |
| AudioLibServer-v1.7.11-win-x64.zip | 19406775 | 9bf56120d6d85acd12acff4ce9a44091f96d8f0ace0822ad4ddf37f32f42f3aa |
