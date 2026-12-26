# AudioLib Explorer

<img src="resources/icons/AudioLibExplorer.png" align="right" width="96" height="96" alt="AudioLib Explorer icon">

<!-- BEGIN RELEASE DOWNLOADS -->
**Latest stable releases** [Client v1.7.14](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.14) · [Server v1.7.14](https://github.com/Freedragonlancer/AudioLib-Explorer/releases/tag/v1.7.14)
<!-- END RELEASE DOWNLOADS -->

[中文](README.md) · **English** · [Quick start](#download-and-quick-start) · [Agent CLI](#ai-agents-and-sound-design)

**AudioLib Explorer is an open-source alternative to Soundminer for sound designers, game audio teams and Foley artists.** Search, audition and organize local or server-based sound effects libraries on Windows and macOS.

**AI agents** can use the CLI to search your library, analyze waveforms and retrieve original WAVs or frame-accurate clips. Pair it with an end-to-end audio model such as [GPT-6.3 Astra](https://openai.com/index/introducing-gpt-6-3-astra/) to build a [sound design pipeline](#ai-agents-and-sound-design) from source selection through editing, layering and quality checks.

**[What's new in v1.7.14](doc/Rust_Release_1.7.14.md)** Adjust AI search output limits and reasoning effort. Enjoy steadier cover layouts and clearer feedback when editing favorite tags.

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

![Desktop app with AI search tags, sound effects, Waveform previews and embedded cover art](resources/screenshot-en.png)

## AI agents and sound design

> audio lib, find five recordings of ice cracking. Compare their attacks and pick the crispest one. Export the initial snap and the ice fragments that follow as separate WAVs in the project's `Audio/Ice` folder.

An AI agent can handle this request in three steps. To try the search, install the desktop client, set up a library and add `AudioLibCli` to your PATH.

```sh
AudioLibCli agent capabilities
AudioLibCli agent search --query "ice crack" --query "ice break" --limit 5
```

- **Search.** `agent search` returns JSON and looks for WAV/BWF files by default. For server libraries it searches a local snapshot, so listing candidates requires no audio downloads.
- **Select.** Pass a result's `asset_ref` to `agent waveform` to locate transients. Run `agent resolve --ref <asset_ref>` to get a readable local path to the original. Remote files download on demand.
- **Export.** Send a JSON request to [`agent export --input -`](doc/Rust_Agent_API.md#取得路径和交付片段) to copy originals or write WAV clips from source frame ranges. The default JSON manifest lets you trace each clip to its source and edit points. Source files stay unchanged.

An external agent can pass selected clips to an audio model to compare timbre or check whether the first snap lines up with the crack appearing on screen. A sound designer can then adjust the level and timing of each layer in a DAW. CLI search and export do not send audio to a model.

[Install the Agent Skill](doc/Rust_Agent_API.md#从-release-安装-skill) · [CLI example](doc/Rust_Agent_API.md#从当前库复制第一条匹配素材) · [Layering, loops and quality checks](.agents/skills/audiolib-explorer/references/sound-design.md)

## Features

- **Search** by filename, Metadata or folder. Use Chinese word segmentation, [AI search](#ai-search) and up to 30 independent [search tasks](doc/Rust_Search_Tasks.md). The SQLite FTS5 search target is **P95 latency <500ms for 1M+ records**.
- **Audition** and trim clips in the Waveform and spectral views. Adjust pitch and playback rate independently. Windows supports WASAPI and optional ASIO. macOS uses CoreAudio.
- **Organize** WAV/BWF, MP3, AIFF, FLAC, Ogg Vorbis and Ogg FLAC files. Read [embedded Metadata](doc/Rust_Wav_Metadata.md), import vendor spreadsheets and annotate files in batches. Rescans preserve user annotations.
- **Maintain** libraries with [backup, restore, relinking, integrity checks and JSONL/CSV exchange](doc/Rust_Library_Management.md). Removing records leaves source audio intact.
- **Share** a library through a [self-hosted server](#server). The desktop app supports English and Chinese. `AudioLibCli` also manages libraries and controls desktop playback.

<a name="download--install"></a>

## Download and quick start

Use the client or server release link at the top of the page to find your platform. Both desktop clients include `AudioLibCli`. The optional Agent Skill package provides instructions for your agent. Use the version that matches your client.

> [!IMPORTANT]
> Verify each archive against its `.sha256` file before extracting it. The macOS client is ad-hoc signed unless that release's notes name a Developer ID, and it is not Apple-notarized. Do not commit or print server tokens or provider API keys.

| Package | Asset | Updates |
| --- | --- | --- |
| Windows x64 desktop client | `AudioLibExplorer-<tag>-win-x64-portable.zip` | In-app prompt |
| macOS arm64 desktop client | `AudioLibExplorer-<tag>-macos-arm64.zip` | Manual |
| Windows x64 CLAP plug-in | `AudioLibDSP-<tag>-win-x64-clap.zip` | [Install and rescan](doc/dsp/CLAP.md) |
| Agent Skill | `AudioLibExplorer-<tag>-cli-skill.zip` | [Match the client version](doc/Rust_Agent_API.md#从-release-安装-skill) |
| macOS arm64 server | `AudioLibServer-<tag>-macos-arm64.tar.gz` | Server admin page |
| Windows x64 server | `AudioLibServer-<tag>-win-x64.zip` | Server admin page with a writable program directory |
| Linux x64 server | `AudioLibServer-<tag>-linux-x64.tar.gz` | Server admin page |
| Docker linux/amd64 | `AudioLibServer-<tag>-docker-linux-amd64.tar.gz` | Load a new image and recreate the container |
| Docker linux/arm64 | `AudioLibServer-<tag>-docker-linux-arm64.tar.gz` | Load a new image and recreate the container |

Use the Docker image on Linux arm64. The desktop client and server update separately.

### Windows client

1. Download `AudioLibExplorer-<tag>-win-x64-portable.zip` and its `.sha256` file.
2. Replace `<tag>` with the release tag and compare the ZIP's SHA256 with the checksum file.

   ```powershell
   Get-FileHash .\AudioLibExplorer-<tag>-win-x64-portable.zip -Algorithm SHA256
   ```

3. Extract the ZIP and start `Start-AudioLibExplorer.cmd` or `AudioLibExplorer.exe`. No installer is required.
4. Settings, logs, caches and libraries stay in `%LOCALAPPDATA%\AudioLibExplorer\v1`, outside the program folder. `AUDIOLIB_DATA_DIR` selects another directory. Keep that data when you replace the program files.

Day-to-day use of the portable build is covered in [PORTABLE_README.md](PORTABLE_README.md), currently written in Chinese.

<a name="macos-client-apple-silicon"></a>

### macOS client

The Mac client is an Apple Silicon `AudioLib Explorer.app` for macOS 11 or newer. Playback uses CoreAudio. ASIO is not available on macOS.

Verify `AudioLibExplorer-<tag>-macos-arm64.zip.sha256`, extract the ZIP, and move the app into Applications. Quit the app before replacing the bundle. Libraries and settings stay in `~/Library/Application Support/AudioLibExplorer/v1`, or in `AUDIOLIB_DATA_DIR` when that variable is set. Do not put a library inside the app bundle. Updates are manual. The first-open confirmation is macOS's own prompt for software you choose to trust. Details: [MACOS_README.md](MACOS_README.md).

<a name="server-deployment"></a>
<a name="windows-server"></a>
<a name="macos-server"></a>
<a name="linux-server-and-docker"></a>
<a name="upgrade-health-and-a-client"></a>
<a name="managing-sound-libraries-on-the-server"></a>

## Local and server mode

<a name="usage"></a>
<a name="desktop-client-and-cli"></a>

### Local library

A local library is scanned and searched on that computer. Add a folder from the desktop app, or use `AudioLibCli`. Incremental scans read new and changed files. A clean full scan can also mark files that are gone. A per-file scan error is kept on that scan and stops that full scan from marking other files missing.

Packaged commands:

```powershell
AudioLibCli scan "D:\Sounds" --full
AudioLibCli search "explosion" --format table
AudioLibCli stats
```

From a source checkout, the same commands run through `cargo run -p audiolib-cli --`. Creating a library is explicit: `AudioLibCli db create` or `db import`. Ordinary commands do not create a missing library.

User annotations, favorites and playback history for a local library stay in that database. Backup, restore, relinking and import are documented in [library management](doc/Rust_Library_Management.md). Restore and maintenance validate an owned copy and keep a rollback backup.

### Server

`audiolib-server` publishes one existing library. It does not discover a default configuration and it does not create a library. Start it with `--config <path>` or `AUDIOLIB_SERVER_CONFIG`. There is no port flag; the listen address is `bind` in the config file. Create the database first, for example with `AudioLibCli db create`.

> [!WARNING]
> On the public internet, place the server behind a TLS reverse proxy, require a token, and do not publish `/admin`. A token is at least 32 random visible ASCII characters. It is read from the environment, not written into the config file. `auth_mode = "external"` can omit the token for a LAN-direct client. Requests that arrive through a proxy need the token.

The long install, upgrade and root-management steps are in [Server deployment](doc/Server_Deployment.md), [Managing sound libraries on the server](doc/Server_Library_Guide.md), [server/README.md](server/README.md#server-settings) and [server/deploy/README.md](server/deploy/README.md). AI relay, the compatibility snapshot and list-waveform settings are in [Server settings](doc/Server_Deployment.md#server-settings). Windows-specific packaging is in [Windows server release](doc/Rust_Windows_Server_Release.md). Linux packages and the offline Docker images are in [Linux and Docker delivery](doc/Rust_Linux_Docker_Release.md).

**Windows.** Verify `AudioLibServer-<tag>-win-x64.zip`, then extract it to a writable program directory. The ZIP does not register a Windows service. Create the config directory yourself and copy the example only when that config does not already exist:

```powershell
$serverData = Join-Path $env:ProgramData 'AudioLibServer'
New-Item -ItemType Directory -Path $serverData -Force | Out-Null
$serverConfig = Join-Path $serverData 'config.toml'
if (!(Test-Path -LiteralPath $serverConfig)) {
    Copy-Item -LiteralPath .\server\audiolib-server\config.example.toml -Destination $serverConfig
}
.\audiolib-server.exe --config $serverConfig
```

Run the copy from the extracted package. Before the first start, replace the example `library_db` and each `[[roots]].server_path` with the existing database and the real audio directories. TOML single quotes keep Windows backslashes literal, for example `library_db = 'C:\ProgramData\AudioLibServer\library.db'`. Keep the existing config and database when upgrading. The desktop updater does not update this program.

**macOS and Linux.** Verify the archive, then extract it. `audiolib-server` and `audiolib-migrate` are at the archive root. The macOS launchd example is [`server/deploy/launchd/io.github.audiolib.server.plist.example`](server/deploy/launchd/io.github.audiolib.server.plist.example): `AUDIOLIB_LAUNCHD_LABEL` must equal `Label`, and `KeepAlive` must stay enabled, or an admin-page update will not start the process again. The Linux systemd example is [`server/deploy/systemd/audiolib-server.service`](server/deploy/systemd/audiolib-server.service). Its sandbox writes under `/var/lib/audiolib` and reads `/srv/audiolib/music`; another path needs an override. If the library is on a removable or network volume, grant that access to `audiolib-server`, or to a launcher you build from [server/launcher](server/launcher/README.md).

**Docker.** Verify the image archive, `docker load` it, and recreate the container from [`server/deploy/docker/docker-compose.release.yml`](server/deploy/docker/docker-compose.release.yml). The data volume must already contain `/data/library.db`. The image config uses `auth_mode = "all"`, `trust_lan_peers = false` and `manage_mode = "off"`, so set `AUDIOLIB_SERVER_TOKEN` and mount your own config when clients should scan. In-container binary updates are disabled. Replace the image and keep the data volume.

**Preview transcoding.** `GET /audio/{id}/preview?codec=flac` needs a separate ffmpeg and an absolute `ffmpeg_path`. The example default is the macOS Homebrew path. Without ffmpeg, that endpoint returns 503 `TRANSCODER_UNAVAILABLE`. Direct playback of the supported formats uses the bundled decoder and does not need ffmpeg.

**Health.** `GET /api/v1/health` needs no token and returns HTTP 200 while the process is serving. `"status":"ok"` means the library is open. `"starting"` means other routes return 503 `UNAVAILABLE`. `"error"` means open failed and the process keeps retrying. A request to bare `/health` is 404.

```sh
curl -fsS "http://<server-host>:<port>/api/v1/health"
```

**Client.** In the desktop app open **Manage sound library** (Ctrl+D). Add `http://<server-host>:<port>` or `https://audiolib.example.com`, test the connection, then sync. Search uses the snapshot. The client's local working library is a different database and is left unchanged. Embedded covers are requested separately and are not stored in the snapshot. Playback history stays on each client. Windows stores the server token with DPAPI. Secret handling is documented in [Remote mode](doc/Rust_Remote_Mode.md).

**Libraries on the server.** Add a root in `[[roots]]`, on the LAN admin page, or from the client when `manage_mode` allows it. Removing a root deletes indexed records and leaves the audio files in place. Clients see new rows after the snapshot sync.

**Upgrades.** Drain scans and requested Metadata writes before stopping the process. Keep the config, library, SQLite sidecars, tokens and audio directories. Native Windows, macOS arm64 and Linux x64 servers can update from the admin page once `audiolib-migrate` is already beside `audiolib-server`. Back up the library and update clients first. Local writers stay on schema 8. At startup the server upgrades supported older libraries to schema 8, then automatically migrates to schema 9. Set `AUDIOLIB_DEFER_SCHEMA9=1` before startup to defer the second step. Check the status and start migration during a maintenance window. Administrative pauses, cancellations and rollbacks survive restart. See [migration and rollback](doc/Rust_Schema9_Migration.md).

```sh
audiolib-migrate status --db /path/to/library.db
audiolib-migrate start --db /path/to/library.db
```

The tool keeps `audiolib-rollback-mig9-*.db` beside the library. Replacing the binary does not downgrade schema 9. Client snapshots can read validated schemas 3 through 9. The first successful extended-source write enables `audio_sources:1` and the matching `-af1` format; older clients need to be upgraded before that write. See the [compatibility contract](doc/api/Library_Migration_Compatibility.md) and the [compatibility catalog](crates/audiolib-core/src/compatibility.rs).

<a name="ai-智能搜索"></a>

## AI search

Turn on AI in the desktop search bar, describe a sound and select **Get tags**. For a scene like “ice cracking and shards falling into water,” **Allow layers** can suggest separate searches for the main sound and details such as splashes. The app tests English keywords against the current folder and filters, keeping only tags with matches. Click a tag to search in the current task, **+** to open a new task or **Search all** to open the entire set.

Choose **Local reference (offline)** in **Settings → AI Search…** to work without an account, network or API key. The CLI command `AudioLibCli agent ai-search "ice cracking" --layers` also runs offline by default. Use `--engine configured` to explicitly request the configured model.

Cloud keyword search is optional and the provider may charge for requests. A request includes the description, prompt and a limited reference excerpt. The app does not automatically attach audio, file paths or library Metadata. Server relay is off by default. See [model settings and privacy](doc/Rust_AI_Search.md).

## Agent DSP and REAPER

Run `AudioLibCli agent dsp list` to discover the available tools and `AudioLibCli agent dsp describe --tool compressor` to inspect parameters. Use a local WAV/BWF or an authorized library reference for 4× or 8× processing, sample and spectral edits, pitch, speed and layered mixing. Export a REAPER project with editable tracks, items and takes. Check `agent capabilities` first when using an older build.

Shape attacks and decays with the multiband transient shaper. See the [Bass Drop Shaper guide](doc/dsp/Bass_Drop.md) for cascaded all-pass stages, linear group-delay sweeps and layering examples.

For premixing, try the [8× example](doc/dsp/README.md#预混响度与低频) with per-band soft clipping, a standalone Soft Clipper and a stereo-linked Maximizer with bass-sensitive release and true-peak control.

See the [DSP guide](doc/dsp/README.md), [Agent Skill](.agents/skills/audiolib-explorer/SKILL.md), [Audio Process subskill](.agents/skills/audiolib-explorer/audio-process/SKILL.md), [DSP examples](.agents/skills/audiolib-explorer/references/dsp.md) and [Windows x64 CLAP installation](doc/dsp/CLAP.md).

## Documentation

The [documentation index](doc/INDEX.md) separates current guides from historical design notes. Many guides under `doc/` are written in Chinese, including [architecture](doc/Rust_Architecture.md), [validation notes](doc/Rust_Validation.md) and the [versioning policy](doc/Rust_Versioning.md). Contributor rules are in [AGENTS.md](AGENTS.md).

| Topic | Document |
| --- | --- |
| Portable Windows use | [PORTABLE_README.md](PORTABLE_README.md) |
| Mac client | [MACOS_README.md](MACOS_README.md) |
| AI agents and WAV retrieval | [Agent CLI API](doc/Rust_Agent_API.md) |
| AI search | [doc/Rust_AI_Search.md](doc/Rust_AI_Search.md) |
| Local libraries | [doc/Rust_Library_Management.md](doc/Rust_Library_Management.md) |
| Server mode | [doc/Rust_Remote_Mode.md](doc/Rust_Remote_Mode.md) |
| Server install | [doc/Server_Deployment.md](doc/Server_Deployment.md) |
| HTTP API | [doc/api/README.md](doc/api/README.md) |
| Release history | [doc/Rust_Release_Notes.md](doc/Rust_Release_Notes.md) |

<a name="versioning"></a>
<a name="releases-and-ci"></a>

### Versions and releases

The Windows client and native servers can update after you confirm the prompt. Update the macOS app manually. For Docker, replace the image and keep the data volume. See [automatic updates](doc/Rust_Auto_Update.md) and the [versioning policy](doc/Rust_Versioning.md).

<a name="build"></a>

## Building from source

The desktop app uses Rust 1.97.1 and [Slint](https://slint.dev). Windows desktop builds use the MSVC toolchain. ASIO builds use the SDK prepared by `tools/prepare-asio.ps1`. To omit ASIO, pass `-WithoutAsio` to both build and packaging scripts.

```powershell
./tools/build-release.ps1
./tools/package-portable.ps1 -SkipBuild
```

The server does not need a playback backend. Because this repository's Cargo config defaults to a Windows target, pass the host target explicitly:

```sh
cargo build --release -p audiolib-server --locked --target "$(rustc -vV | sed -n 's/^host: //p')"
```

Select checks for the code you changed, as described in [AGENTS.md](AGENTS.md#development-checks-by-change-scope). Mac packaging is documented in [MACOS_README.md](MACOS_README.md). Release delivery, when someone explicitly requests it, is documented in [the release pipeline](doc/Rust_Release_Pipeline.md) and [build cache maintenance](doc/Rust_Build_Cache.md). A documentation change is reviewed by reading the diff and running `git diff --check`.

## License

AudioLib Explorer is free software licensed GPL-3.0-only, the GNU General Public License, version 3 only. See [LICENSE](LICENSE). Third-party components are listed in [THIRD_PARTY.md](THIRD_PARTY.md).
