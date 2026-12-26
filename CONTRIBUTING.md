# Contributing

Contributions are welcome via pull requests. Small, concise PRs focused on a
single change are preferred over large, elaborate PRs. Briefly explain what
changed, why, and how you tested it.

Bug-fix PRs are always welcome. Feature PRs are welcome too, but please open an
issue to discuss your idea with the author before starting work. This helps avoid
spending time on a feature that may not be accepted.

See [README.md](./README.md) for setup, and the
[GitHub repository](https://github.com/bart6114/loofah) for
issues.

## Release build caching

The macOS jobs in `desktop-release` and artifact-only `desktop-build` share
`release-v3`, Xcode 26.6 on `macos-26`, the pinned Rust compiler and a single
CI-only `CARGO_TARGET_DIR`. The CLI runs first. The desktop reuses compatible
Cargo units. Local development, Windows, Intel CLI, and test profiles keep their
own layouts. The workflow checkout supplies the cache helpers when building tags.

| Layer | Reuse boundary | On a miss |
| --- | --- | --- |
| Cargo registry, git, dependencies and workspace libraries | OS/CPU, Rust compiler, compiler environment, selected Xcode, SDK build, Clang and Swift. Cargo manifests, configuration and external pins determine the exact key. | rust-cache can restore an earlier compatible dependency graph. Cargo checks units and rebuilds changed inputs. |
| Workspace source times | The same Cargo archive contains a per-path SHA-256 and checkout time for tracked Rust sources in `crates/` and `plugins/`. | Changed, new or missing files retain normal checkout behavior. No app, version, generated, frontend or vendored files are backdated. |
| Soniqo final products | Exact target, release profile/configuration, toolchain including Metal, deployment config, Swift package and lock, source paths and contents, Cargo build helper and swift-rs pins. No prefix fallback. | Resolve SwiftPM, build once, compile Metal, then reuse the results within the job via `native_outputs.rs`. |
| SwiftPM scratch | Job-local only. | Discard `out/swift-rs` after measuring and before Cargo cache cleanup. SDK file metadata can invalidate a SwiftPM database even across images with identical compiler versions. |

Image revisions are recorded for diagnosis. They no longer partition compatible
builds. Legacy layouts and older tags without the verified native path retain
image isolation and dependency-only caching. Use a fresh namespace to invalidate
immutable archives. Keep the setup and Rust actions as siblings because
[nested post actions can lose their inputs](https://github.com/actions/runner/issues/2009).

The native cache holds one copy of `libsoniqo-swift.a`, `mlx.metallib` and,
when emitted by FluidAudio, `libtext_processing_rs.a`. The workflow checks the
input identity, complete SHA-256 manifest, ARM64 archives and Metal header.
The build script verifies hashes again when restoring to each Cargo output
directory. A changed package lock during the build fails validation. The app
and CLI still build and link. The root package version feeds the CLI build
script, and Tauri embeds the current frontend. Normal signing, notarization,
bundle, CLI version, entitlement and updater gates still apply.

GitHub [scopes caches by ref](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching).
Pull requests use their merge ref. Main cannot read PR or branch seeds.
On main, an explicit source ref for an artifact build must resolve to an ancestor
of the workflow commit. Never run untrusted source on a trusted signing ref.
The separate `release-cache-check` uses tiny ARM64 and Metal fixtures and a
per-run namespace to test retention across two runners with different image labels.

### Measurements and tradeoffs

The last ten macOS release jobs through v0.51.0 had **0/10** Cargo restores.
The last ten desktop-build jobs had **1/10**, including two early required-cache
failures. The [one hit](https://github.com/bart6114/loofah/actions/runs/40889369555)
restored 5.47 GB in 97 seconds and still compiled 37 CLI and 97 desktop package
versions. Job durations below exclude queues and other platforms. Compile times
come from Cargo's release profile log. Save includes post-action cleanup.
Sizes are decimal GB.

| Release | Job | CLI | Desktop | Restore lookup | Save | GB | Image date | Rust key suffix |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| [0.48.0](https://github.com/bart6114/loofah/actions/runs/44776548616) | 63:11 | 31:37 | 22:01 | 0.2s | 99s | 3.97 | Nov 2 | 36ed5634-b4fa51c9 |
| [0.48.1](https://github.com/bart6114/loofah/actions/runs/46036155633) | 67:21 | 32:17 | 24:15 | 0.3s | 176s | 4.01 | Nov 17 | 7a1dee38-80d329a0 |
| [0.49.0](https://github.com/bart6114/loofah/actions/runs/46642284295) | 70:37 | 31:48 | 28:14 | 0.2s | 152s | 4.01 | Nov 23 | 3d75f46b-80d329a0 |
| [0.50.0](https://github.com/bart6114/loofah/actions/runs/48080446762) | 49:58 | 21:56 | 18:31 | 0.3s | 119s | 4.12 | Nov 30 | b93cb7a3-80d329a0 |
| [0.51.0](https://github.com/bart6114/loofah/actions/runs/48780715971) | 60:49 | 30:53 | 20:35 | 0.3s | 118s | 4.13 | Dec 7 | 35c7ee71-80d329a0 |

The median job took 63:11. Both the 0.48.1 → 0.49.0 and 0.50.0 → 0.51.0
pairs had unchanged native source digests and dependency suffixes. The image
changed the restore prefix. The old 14-day timing artifacts expired. For
0.51.0 the first Swift archive and Metal library timestamps were 288 seconds
apart, an interval that includes work outside the Metal compiler.

1. **Highest impact, moderate complexity.** Recover compatible Cargo hits
   across images. v0.51.0 had 652 CLI and 781 desktop package versions compiled,
   with 386 in both logs. These are package counts, not identical build units.
   A locked ARM64 Cargo tree comparison found 61 of 638 common package versions
   had different feature sets, including Tokio process and signal support.
   Forcing feature unification could change the binaries.
2. **High impact, moderate risk.** Persist final native products independently.
   Avoid reusing SwiftPM databases, and let Cargo check per-crate dependencies.
   The staleness risk of source timestamp restoration is limited by matching
   both path and content against the accompanying archive.
3. **Lower priority.** Whisper.cpp runs in the desktop graph only. Its vendored
   path is excluded from workspace membership and the build script recopies
   sources when rerun. Raw CMake outputs depend on flags, bindings, compiler
   and CPU capabilities. No separate unverified CMake reuse. [sccache](https://github.com/mozilla/sccache/blob/main/docs/Rust.md)
   cannot cache final linker invocations and would add a second storage backend.
   Keep the existing optimized delivery profile.

The repository reported a 50 GiB limit, seven-day maximum retention and
16.7 GiB active usage during investigation. No evidence of capacity eviction
explains the changing prefixes. Entries can still expire after inactivity.
A scheduled full seed after every quiet week would consume a cold macOS build
even if no release followed. No scheduled builds or billing changes are needed.
Use a trusted default-branch artifact build to seed on demand.

### Hosted benchmarks on December 26, 2026

**56:35 cold → 16:44 warm** on the same commit, a 70.4% reduction.
The simulated image change took 16:34. The small Rust edit and CSS edit
finished under 15 minutes. The identical build missed that goal by 1:44.
No job met the 10-minute stretch goal or the 8-minute frontend target.

Each row used a fresh standard GitHub-hosted ARM64 runner on image
`20261215.0569.1`, [commit 2b4c12c52](https://github.com/bart6114/loofah/commit/2b4c12c5270ca1653528275146a40309bfac88df)
and namespace `bench-v3-1226`. These are single signed artifact jobs with
real verification and notarization. They exclude queue time and production
publication. Several attempts timed out before GitHub assigned a runner.
Only staging omits the separate DMG notarization. The CSS probe held the
version constant. A real release also changes the CLI version.

Job and Cargo compile times are minutes and seconds. Unit counts come from
the two Cargo HTML reports. Cache columns show Cargo / Soniqo respectively.
Restore measures the Cargo archive lookup through extraction and the native
cache action. Save includes post-action cleanup on writes. A zero can indicate
a sub-second lookup. Bundle includes app signing and notarization.

| Change | Job | CLI | Desktop | CLI / desktop units | Cache | Restore (s) | Save (s) | Bundle / DMG notarization (s) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| [Cold](https://github.com/bart6114/loofah/actions/runs/51957521007) | 56:35 | 27:31 | 21:50 | 883 / 1067 | miss / miss | 0.2 / 0 | 73 / 3 | 111 / 65 |
| [Identical](https://github.com/bart6114/loofah/actions/runs/51965273577) | 16:44 | 1:59 | 7:22 | 18 / 91 | hit / hit | 74.2 / 5 | 0 / 0 | 103 / 65 |
| [CSS](https://github.com/bart6114/loofah/actions/runs/51969103568) | 12:53 | 1:13 | 5:19 | 18 / 91 | hit / hit | 59.0 / 4 | 0 / 0 | 114 / 67 |
| [Desktop Rust](https://github.com/bart6114/loofah/actions/runs/51965296045) | 14:59 | 1:44 | 6:32 | 18 / 91 | hit / hit | 45.1 / 2 | 0 / 0 | 105 / 66 |
| [Swift source](https://github.com/bart6114/loofah/actions/runs/51969090799) | 31:23 | 16:52 | 6:59 | 18 / 91 | hit / miss | 79.6 / 1 | 0 / 4 | 105 / 63 |
| [Image label](https://github.com/bart6114/loofah/actions/runs/51965308563) | 16:34 | 2:07 | 7:13 | 18 / 91 | hit / hit | 49.6 / 3 | 0 / 0 | 117 / 65 |
| [Staging](https://github.com/bart6114/loofah/actions/runs/51967633402) | 15:40 | 1:53 | 7:42 | 18 / 110 | hit / hit | 46.1 / 3 | 0 / 0 | 118 / 0 |

- After the cold seed, Cargo hit **6/6** times and Soniqo **5/6**. Each
  Cargo restore transferred 2,530,221,878 bytes. The native seed was
  84,380,761 bytes and the changed native archive was 84,392,041 bytes.
  Together the original pair was 36.7% smaller than the v0.51.0 archive.
  Staging restored the stable seed with 19 additional desktop units.
- The identical run spent 121 seconds in the CLI stage and 480 seconds in
  the desktop stage including frontend work. The native phases on cold took
  156 seconds resolving packages, 532 compiling Swift and 294 compiling Metal.
  Warm native restores took 3.3 and 4.2 seconds. Both restore and post-build
  manifests matched the cold SHA-256 values on all five native hits.
  The seed did not contain the optional FluidAudio archive. The
  [cross-runner fixture](https://github.com/bart6114/loofah/actions/runs/51954066369)
  covered all three products, scratch exclusion and both image labels.
- Editing the local Swift dependency left the Cargo key unchanged. It changed
  the native key and Swift archive digest. Soniqo spent 166 seconds resolving,
  502 building and 246 recompiling Metal. The Metal digest stayed identical.
  Splitting the Metal library could save that last interval on Swift-only
  edits, provided the key covers the MLX revision, headers, flags and tools.
  Ordinary warm runs already skip all three phases.
- On the identical run the desktop library took 186 seconds, the Whisper
  build script 81, listener-core 67 and the `tauri-plugin-windows` build
  script 54. Units overlap. The final CLI binary took 45 seconds. Reusing an
  old executable would risk a stale version or embedded frontend. On the CSS
  run alone, Cargo took 392 seconds and bundling plus DMG notarization took
  181 more. Even eliminating cache transfer would leave that run over 8 minutes.
- All successful runs used one real image. On the next image rollout compare
  the actual toolchain, key pair, restored hashes and unit counts against this
  baseline. The simulated label proves key independence only. Main needs its
  own seed after merge.

### Reproducing a benchmark

Dispatch `desktop-build` with `flavor=stable` and a unique `bench-*` cache
namespace. Use the same workflow branch and source commit throughout.
Start with `scenario=unchanged`. After both post steps save, repeat with
`require-native-cache=true`. Keep that requirement for `frontend` (CSS),
`rust` (desktop source) and `image` (simulated ImageVersion). Use
`require-native-cache=false` for `native` (Swift dependency source).
These changes apply only to the runner checkout. The workflow uploads
artifacts and does not update releases or feeds. For an older baseline,
`legacy-layout=true` restores separate target directories.

The 14-day `macos-*-timings` artifacts contain stage durations, Cargo HTML
reports, toolchain, image, inventory, native hashes, build-script logs and
`native.tsv` phase milliseconds when the script runs. Use job logs for restore
and post-save timings, including upload size. Count hits separately for each
layer. Compare actual image revisions as they roll out. Artifact builds exclude
production capture-profile handling and release uploads.

### Windows verification

Windows ARM64 runs Rust and signing verification alongside the installer build
and installed-app smoke test. Both jobs must succeed when native Windows CI is
required. The ARM64 verification job has its own Rust cache, so it can retain
debug outputs alongside the installer job's release outputs. The `bundle-only`
dispatch still runs the installer and Whisper smoke tests on both architectures.

Linux and Intel macOS CLI builds run alongside the desktop build. The desktop
supplies the Apple Silicon CLI archive. CLI feed publication waits for all required
builds and verifies archive checksums. Standalone `cli-release` continues to build
all missing platforms and publish its feed. Release retries reuse complete assets.

## iPhone capture release

The native iPhone app uses the existing `io.loofah.notes` App Store record on team
`L8GUHT98B4`. The Mac receiver uses `io.loofah.stable`. Enable iCloud Documents for
both identifiers in Apple Developer and associate both with the private
`iCloud.io.loofah.capture` container. Create a Developer ID provisioning profile
for the Mac app with the production container and store its base64 representation
in the `MACOS_CAPTURE_PROFILE_BASE64` Actions secret. The stable Mac workflow
embeds the profile and checks the signed entitlements.
[Apple provisioning profile reference](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles)

In `apps/mobile`, run `xcodegen generate` and open `Loofah.xcodeproj`. For a
signed device test, the team’s iOS provisioning profile must include the same
container. The TestFlight workflow exports the App Store build with the repository’s
App Store Connect credentials and checks the signed entitlements before upload.

Ship the signed Mac receiver first through the desktop release workflow. Verify
the published receiver has production iCloud signing. Use that release tag and an
unused iOS build number to dispatch
`mobile-testflight`. Run the following checks on the release-signed Mac app and
the TestFlight build before submitting the store listing in `apps/mobile/app-store`.

| Scenario | Verify |
| --- | --- |
| Audio and notes, audio only, text only, and an empty draft | Intact captures and original dates, one vault session per finished capture, and no session for an empty draft |
| Offline capture, phone reconnects while Mac sleeps | The phone retains the capture. After opening Loofah on Mac, the vault receives it, then the phone and iCloud inbox clear |
| Quota exhausted, partial download, unavailable vault | The phone retains the capture and the Mac waits for a complete download and writable vault |
| Apple Account changes | A pending capture stays on the phone and is sent only through its originating account |
| Two Macs on one account | Only the designated Mac imports. Explicitly change the receiver and verify pending captures go to the selected vault |
| Mac quits during download, after vault commit, or during cleanup | Restart produces one intact vault session, no duplicate saved transcript or summary, and eventual removal of the capture and receipt |
| Intelligence off, local summary model, hosted summary model | Compare to a Mac audio import with identical settings. Verify both responses to the hosted sharing prompt and that title generation follows the Mac settings |
