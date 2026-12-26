# AudioLib Explorer

[Rust workspace](Cargo.toml) · Slint · SQLite FTS5 · [Architecture](doc/Rust_Architecture.md) · [Guides](doc/INDEX.md)

- Leave files and settings untouched for review or diagnosis alone. When implementing, preserve existing edits and verify the user-visible result.
- If the checkout differs from the requested revision, use that revision's code, scripts and release rules.
- Ordinary work ends after [affected checks](#development-checks-by-change-scope). Run [delivery](#mandatory-local-application-delivery-and-release-installation), [beta testing](#beta-testing-flow), promotion or publication only as required by the user's request.
- Feature and fix PRs target `beta`. Only tested `beta` or hotfix PRs go to `main`. Both branches require `Linux (fmt)`. Never force-push or delete them.

## Protect user data

- Preserve `%LOCALAPPDATA%/AudioLibExplorer/v1`, any `AUDIOLIB_DATA_DIR` override, configured libraries, settings, history and SQLite sidecars. Keep `config/audiolib_config.yaml` and `data/audiolib.db` read-only for migration.
- Use owned temporary test data and explicit settings to prevent accidental library discovery. Restore the environment afterward. Restrict ACL tests to verified temporary subtrees and restore permissions in `finally`.
- Remove records only from the database. Never modify or delete source audio. Validate real file targets against configured roots before relinking. Preserve Metadata, user annotations and unknown extensions through imports, migrations and rescans.
- Keep build outputs, private server addresses and credentials out of Git. Exclude local state and logs from packages. Never log or export secrets.

## Development checks by change scope

Run the smallest checks covering the changed behavior and its callers. Hosted CI only checks formatting. Run functional tests locally.

| Change | Verification |
| --- | --- |
| Documentation or process rules only | Inspect the diff, links and command examples. Run `git diff --check`. Skip Cargo, cleanup and installation. |
| Workflows or scripts | Check syntax and affected routing or smoke tests. Run synthetic packaging regressions when package rules change. |
| Rust behavior, dependencies or lockfile | Run `cargo fmt --all -- --check` once, strict Clippy (`--all-targets --locked -- -D warnings`) and targeted tests. Cover affected packages and direct consumers of changed contracts. |
| UI text, layout or resources | Compile and inspect the affected view or interaction in isolation. Clippy or a required build counts. Test behavior without asserting literal strings or coordinates. |
| View switching or flicker | After switching back, check selection, scroll and action targets when pending results arrive. For flicker, confirm the active renderer and inspect frames during the action. |
| Persistence, concurrency, paths, playback, rendering or packaging | Apply the [regression table](doc/Testing_Strategy.md#重型回归的触发条件), including data-safety and cross-process checks. Build the smallest current payload needed for a regression without deploying it. |
| Performance changes or explicit benchmarks | Measure the affected path. For search run release `search-benchmark --records 1000000 --queries 100`. Report conditions and measurements separately from targets. |

Targets are **P95 latency <500ms for 1M+ records**, P50 <100ms, UI <100ms, SSD scan >100 files/s and playback <50ms from click to sound. Driver estimates alone cannot establish playback latency.

Choose a [check-local](tools/check-local.ps1) target or package with pwsh 7.3+. Use `-Workspace` for global toolchain/build changes, broad refactors or uncertain impact. Each example covers a separate change.

```powershell
./tools/check-local.ps1 -Package audiolib-db -Test search_fragments
./tools/check-local.ps1 -Package audiolib-desktop -Bin AudioLibExplorer -TestFilter controller::search_tasks::tests:: -Asio
./tools/check-local.ps1 -Package audiolib-server -NoDefaultFeatures -Target x86_64-unknown-linux-gnu
```

- Match the platform and features in one pass. Standard Windows desktop checks use MSVC and `-Asio`. Test other configurations only when affected. Driver/backend changes need real device acceptance. For manual ASIO builds dot-source `tools/prepare-asio.ps1` first. Never allow implicit SDK downloads.
- [Reuse passing evidence](doc/Testing_Strategy.md#稳定模块的回归精简) while relevant inputs and environment match. Rerun failures and invalidated checks. Use `-Stage Tests` for extra targets with valid static checks. Retain formal tests. Zero matches and skipped stages never count as passes.
- Managed scripts [clean owned intermediates](doc/Rust_Build_Cache.md) once after successful Rust work. For multiple runs use `-CleanBuildArtifacts:$false` until the last. Direct Cargo runs use `tools/build-cache.ps1` for environment, leases and cleanup. Preserve failed caches, final binaries, SDKs and active processes.
- Report checks run, evidence reused with its identity and rationale, unverified coverage and installation status. Flag blocked cleanup or unmet budgets. Summarize logs and give their paths.

### GUI review without interrupting the user

- For development, tests and visual reviews, prefer headless or offscreen checks when they cover the behavior. When a visible project window is needed, detect the current displays and place it on a secondary display **before the first visible frame**. Keep startup windows, dialogs and test helpers within that display's usable area, accounting for DPI and negative coordinates. Do not open on the primary display and move it afterward.
- Launch without activation by default. Preserve the user's foreground window, keyboard focus and pointer, especially while they may be gaming. Avoid topmost windows, forced foreground changes and global input. Target only the isolated test window. Check its placement and focus at startup. If it unexpectedly takes focus, close it gracefully and continue on an isolated background desktop or offscreen.
- If no secondary display is available, use hidden or offscreen validation where possible. If visible primary-screen use or a focus change is unavoidable, coordinate a suitable time with the user first. Keep placement and renderer overrides local to the test session and leave normal desktop preferences unchanged.

## Implementation contracts

- Use Rust and owned `audiolib-core` contracts. Keep legacy Python out of the runtime. Document public interfaces and `unsafe` invariants, keep FFI narrow and start modules with a source path comment.
- Access library data via `DataProvider`. Validate inputs in core, cap queries at 500 characters, bind SQL values and allowlist sort fields. Preserve `resources/audio_terms.txt`.
- Support runtime English/Chinese switching and hide unimplemented entry points. Preserve playlist and project references. Follow [Appendix A](doc/Technical_Architecture.md#appendix-a-glossary-and-terminology-guide) for Waveform, Metadata, FTS5 and DAW.
- Acquire the desktop instance lease before database initialization. Return UI updates to Slint's event loop and reject cancelled or stale results. Bind Metadata drafts to the displayed file ID and edit revision. Order saves and drain requested writes before close.
- Keep playback and [Agent](doc/Rust_Agent_API.md) IPC local, bounded and scoped to the data directory. Use Windows named pipes or private macOS sockets. Keep PCM off the control channel.
- Audio callbacks must avoid file and database I/O, logging, allocation and blocking synchronization. Record successful sessions in [client-local history](crates/audiolib-db/src/local_play_history.rs). Play after Stop/Ended starts a new session. Resume, seek, transforms and repeat retain it.

### Library writes and snapshots

- [Local writers](doc/Rust_Library_Management.md#本地与服务端写入边界) target schema 8. Ordinary CLI commands validate existing libraries. Only `db create` and `db import` may create missing explicit or non-default libraries.
- Scans take the per-database OS lock, leave its sidecar in place and allow annotations. Restore and maintenance require schema 8 and an exclusive administration lease against all library writes. Drain writes and scans, validate an owned snapshot, back up for rollback and invalidate stale readers and UI generations. Adapt page size only in restore staging.
- Local directory indexing retains the format ID. Use built-in SQL triggers for older writers. Pending changes invalidate reuse. Update index, queue and generation atomically. Annotations leave membership clean. Verify tracker ownership and definitions before installation or removal, including rollback.
- Schema 9 requires explicit [server migration](doc/Rust_Schema9_Migration.md) and a dedicated writer, including for root relinking. [Clients](doc/Rust_Remote_Mode.md) open validated schema 3–9 snapshots read-only. Check format and features. Upgrade derived state only in owned copies. Never apply v8 repair to v9.
- Validate directory FTS5, membership and run coverage before publishing staged v9 caches. Route remote writes through the [API](doc/api/README.md) with identity, format and permission checks. Fetch remote audio by record ID. Keep sync isolated from the working library and retain valid caches on incompatibility.

## Mandatory local application delivery and release installation

Windows client tryout, delivery or publication requires verified installation. Server-only delivery uses its own native plan.

- **Local tryout** — After affected checks, preview `pwsh tools/release-pipeline.ps1 -PlanFile tools/release-plans/windows-local.json -Tag vX.Y.Z` using the committed workspace version, then add `-Action Run`. No Git tag is needed. This replaces the latest output and removes the previous ZIP and checksum. For uncommitted changes use the [manual sequence](doc/Rust_Release_Pipeline.md#本地快速验收).
- **Release archive** — Use the tagged `windows-client` plan. Both plans run license preflight, current build, packaging, one full `tools/validate-portable.ps1 -BinaryDirectory dist/latest/portable` acceptance and `tools/install-local-release.ps1` in order. Keep ASIO selection consistent. Use `-LegacyImport` only for affected legacy imports with the fixture available.
- **Installation** — Close only instances using the original checkout's fixed `local_release/`. Let writes and scans drain. Stop on locks or failures without killing processes. Copy only accepted package files and never purge the directory. Match each installed package file to its SHA256, including both EXEs. Verify CLI version and one isolated desktop startup. Report version or commit and path. Launch via `local_release/Start-AudioLibExplorer.cmd`.

### Published release synchronization

After publication verify installed version and EXE hashes against the published Windows payload. Reuse local files only on a hash match. For downloads, verify the archive checksum and run `tools/validate-portable.ps1 -BinaryDirectory <path> -CleanCheckout -PublishedReleaseReport <report> -ExpectedTag <tag> -ExpectedCommit <full-sha>` once. Install with `-Source <path>` and verify as above. Report publication and installation separately if either fails.

## Beta testing flow

For beta testing or promotion to `main`, require both scripts to exit 0. Explain warnings and verify affected UI before promotion. Request human observation only for specific remaining risks. Documentation-only changes may reuse valid evidence.

For [CLI Skill releases](doc/Rust_Release_Pipeline.md#beta-技能包验收), freeze the candidate and pass `skill-privacy` before costly work on any host. Before promotion or tagging, verify both Windows and macOS Beta plans and their matching `skill-export` receipts against private previews. Package the public Skill from the final tag without local bindings.

1. **Mac** — Run [beta-refresh.sh](tools/beta-refresh.sh) only against beta and its configured database. Require the `origin/beta` commit, healthy service and reads under every root. Prebuilt server and migrator need a trusted native acceptance receipt. With `--with-db`, use read-only SQLite online backup of production and replace only the drained, backed-up beta library. Migration timeout fails acceptance. Keep matching backups for schema-safe rollback.
2. **Windows** — Use `tools/install-beta.ps1` with `-Development` only for untagged stable candidates. Launch via `beta_release/AudioLibExplorer-beta.cmd`, isolated from stable `v1` and `local_release/`. Run [beta-smoke.ps1](tools/beta-smoke.ps1) with `AUDIOLIB_BETA_URL`, `-ExpectedCommit`, `-MinEntries`, `-ReleaseDir` and `-ExpectedExeSha256`. Require read-only probes, full sync into fresh temporary data and binary identity checks.

Fix failures via PR to `beta` and rerun from refresh. Never restart services or kill clients to clear smoke failures.

## Release

- Decide [release scope](doc/Rust_Release_Pipeline.md#选择是否发布服务端) before preparation. Client-only releases require compatibility with the retained server and still ship both clients, CLI Skill and CLAP. Use the frozen tag scope through verification.
- Follow [versioning](doc/Rust_Versioning.md). Complete affected checks and packaged startup acceptance before tagging. Build and accept each final payload once from the tag on its platform. Report emulation.
- For authorized publication, start one [draft coordinator](doc/Rust_Release_Pipeline.md#同一草稿的上传协调器) before dispatch. Share `-HandoffDirectory` with tagged plans and the Skill packager. Hand off CLAP and Docker packages individually on acceptance.
- Resume the same [native plan](doc/Rust_Release_Pipeline.md) after failure. Parallelize independent targets, serialize shared outputs and separate Unix run directories. Outside plans run `tools/check-release-licenses.ps1` for the matching profile and target before compilation.
- Windows Beta and tagged plans protect Release dependencies with a 12 GiB default budget. Keep Cargo timing and fingerprint logs private. Build `search-benchmark` explicitly for [Windows server acceptance](doc/Rust_Windows_Server_Release.md).
- Launch [Linux container jobs](doc/Rust_Release_Pipeline.md#linux-发布容器的生命周期) via `tools/run-release-container.ps1` on the Docker host. Use [validated Linux packages](doc/Rust_Linux_Docker_Release.md) and isolated fixtures. Verify cleanup for both architectures and preserve resume inputs. Never restart shared containers.
- Require all in-scope acceptance, installation and cleanup receipts before publishing via `tools/release-create.sh`. Verify with `pwsh tools/check-release.ps1 -Tag <tag> -CheckGitHubRelease`, complete [Windows synchronization](#published-release-synchronization) and refresh both client and server links in the release record PR.
