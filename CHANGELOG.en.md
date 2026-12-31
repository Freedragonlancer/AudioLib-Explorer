[中文](CHANGELOG.md) · **English** · [Back to README](README.en.md) · [GitHub Releases](https://github.com/Freedragonlancer/AudioLib-Explorer/releases)

# Changelog

**[What's new in v1.7.17](doc/Rust_Release_1.7.17.md)** Agents can choose search terms and preview edits. Upgrade the server before submitting remote Agent edits.

**[What's new in v1.7.16](doc/Rust_Release_1.7.16.md)** Add all results to favorites in the background and see how many were saved. Sidebar covers stay visible during refreshes.

**[What's new in v1.7.12](doc/Rust_Release_1.7.12.md)** Click a folder name to select it and its arrow to expand or collapse it. Fixed window flashes with GPU rendering on Windows.

**[What's new in v1.7.11](doc/Rust_Release_1.7.11.md)** Choose software rendering, GPU acceleration or automatic detection on Windows. Software rendering is the default for reliable startup.

**[What's new in v1.7.8](doc/Rust_Release_1.7.8.md)** Open a similarity match in its source folder from the context menu while keeping the original search and references. The CLI skill puts common tasks up front and links to detailed guides.

**[What's new in v1.7.7](doc/Rust_Release_1.7.7.md)** Full-scope searches show results and folder counts faster. Similarity and text searches retain their own selections, filters and scroll positions. This release also fixes Waveform scaling, history refresh and paging.

**[What's new in v1.7.5](doc/Rust_Release_1.7.5.md)** Browse and filter the folder tree when choosing what to index. The album picker groups matching tags, preserves each album ID and excludes names inferred from folders.

**[What's new in v1.7.4](doc/Rust_Release_1.7.4.md)** Index multiple folders and albums in one job without processing overlapping files twice. Updated clients and servers negotiate compressed transfers to reduce network traffic during Style indexing.

**[What's new in v1.7.3](doc/Rust_Release_1.7.3.md)** Choose Auto, CUDA or CPU for Style 128 and track local throughput alongside shared indexing progress. Windows x64 can reuse or install GPU libraries on demand.

**[What's new in v1.7.2](doc/Rust_Release_1.7.2.md)** Drop several reference sounds at once, mark positive and negative examples, and preview batches with the Agent tools. Install the public Style 128 model in the client and build its index on demand. You can keep using your DSP index.

**[What's new in v1.7.1](doc/Rust_Release_1.7.1.md)** Install and verify Style 128 in the client, review index coverage by folder or album, and manage caches and indexing jobs. Configure a model source or import a local file first.

**[What's new in v1.7.0](doc/Rust_Release_1.7.0.md)** [Find similar sounds](doc/Rust_Timbre_Search.md) with DSP 384, Style 128 or hybrid matching. Start with a single folder and a DSP index without an extra model. This release also adds offline synthesis, resynthesis and server updates from the desktop.

**[What's new in v1.6.1](doc/Rust_Release_1.6.1.md)** The desktop redraws fewer rows and renders Waveform images in tiles. Studio scrolling now covers the enlarged player. Agent guides include search and DSP examples, and premixes support custom groups.

**[What's new in v1.6.0](doc/Rust_Release_1.6.0.md)** Narrow searches by folder and album, share ratings, and jump to the playing sound across pages. For shared ratings, upgrade the server and sync again.

**[What's new in v1.5.0](doc/Rust_Release_1.5.0.md)** Organize sounds with favorite labels and save matching results across pages. For shared libraries, upgrade the server and sync again. Scrolling now resumes after dragging files out of the results list.

**[What's new in v1.4.1](doc/Rust_Release_1.4.1.md)** Search now includes indexed folders by default. DSP adds parameter envelopes and custom waveshaping. The [Windows CLAP plug-in](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.1/AudioLibDSP-v1.4.1-win-x64-clap.zip) now has 15 effects. Check saturation and crossover levels on a copy of older projects.

**[What's new in v1.4.0](doc/Rust_Release_1.4.0.md)** Agents can use the [DSP CLI](doc/dsp/README.md) to edit audio offline, mix layers and export REAPER projects. The [Windows x64 CLAP plug-in](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/download/v1.4.0/AudioLibDSP-v1.4.0-win-x64-clap.zip) includes 14 effects.

**[What's new in v1.3.0](doc/Rust_Release_1.3.0.md)** The color Waveform view reads [REAPER `.reapeaks` files](doc/Rust_Spectral_Audition.md#reapeaks) directly. Agents can compare peaks across segments and measure loudness and true peak from the original audio. The server now migrates libraries automatically at startup. [Back up your library and update clients first](doc/Rust_Schema9_Migration.md).
