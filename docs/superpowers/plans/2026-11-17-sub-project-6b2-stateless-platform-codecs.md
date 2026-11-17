# Sub-project 6B-2: Stateless platform codecs — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the stateless state machines, the libva and DXVA parameter filling, reference-surface management, the H.264 encoder's bitstream and rate control, the frame feed's pixel maths, the probe rows, every T3 suite), `sonnet` for plumbing (tracker, gates, notices, sandbox rows, e2e, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** Each task also names the **hardware** it needs: `software` (any Linux x86_64 host, CI), `linux-va` (a Linux host with an Intel or AMD GPU and its VA-API driver), `windows-gpu` (Windows 11 x64 with a D3D11 video-capable GPU), `macos` (a macOS arm64 host, for VideoToolbox-made fixtures only). A task marked with hardware is never built blind: its software half lands first, its hardware half on the host.

**Goal:** the stateless hardware decoders and the one hardware proxy encoder that 6B-1 left out (spec §6.1, §6.2, §6.6, §19 row 6B-2), and the analysis frame feed. After 6B-2:
- **Linux decodes H.264, HEVC, VP9 and AV1 on Intel and AMD GPUs through VA-API**, with **libva loaded at run time, never linked**: a binary on a machine without libva starts, and the capability report says what is missing and how to fix it;
- **Linux decodes VP9 in software through libvpx** where VA-API cannot (6B-1 plan Decision 16);
- **Linux encodes H.264 proxies through VA-API** (`gpu` class, `EncodePurpose::Proxy` only, owner decision 9 / F3): `540` and `1080` proxies are H.264 on a VA-API host, as on macOS; export on Linux stays SVT-AV1 or the codec plugin;
- **Windows decodes HEVC (Main, Main10) and H.264 through D3D11VA** where Media Foundation cannot (no HEVC Video Extensions; an N edition without the Media Feature Pack for H.264), on the compositor's adapter;
- **`media.frames`** (spec §3.3, §7.2 `frames` recipe, pl §5) makes analysis frame feeds (`rgb8` or `gray8`, at `maxSide`, at times or a stride) into the media cache, an `item` per chunk, for sub-project 8's analyzers (the plugin host call that copies a feed into a plugin's `in/` ring is 8D's, as `media.pcm` was 8C's).

**Spec:** `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (*spec §n*): §3.2 item 6 (items), **§3.3** (`media.frames` row), §3.4 (rings, the 256 MiB cap), **§3.5 and §3.5.1** (the worker profile's GPU rows, as built by 7C and 6B-1), §5.2 (adapter pin), §5.4 (zero-copy is 6G), **§6.1, §6.2, §6.4 (libvpx row), §6.6**, §7.1 (proxy rules), §7.2 (`frames` recipe, keys with decoder class), §10.1 (tone mapping), §13.1–13.3 and **§13.5** (codec conformance), §14 (proxy budgets), §15, §16 (`cros-codecs`, `cros-libva` rows), §17, §18 (`stateless` backend), §19, **§26** (6B-1 as built: backend choice, vendor classes, `encoder_allowed`, the `ENCODER_HUNG` deadline, the capability probe, avoid sets, the shader cache), §23 risk rows on `cros-codecs` and HEVC on Windows.

**Depends on (spec §19):** 6B-1. As built today: everything but Tasks 6–7 (Media Foundation) and the Windows half of Task 8 (`probe/mf.rs`). So Batches A and E start now; B, C and F after Task 2a's go; Batch D (D3D11VA) waits on Task 2b's go, 6B-1 Task 6 and the Windows probe half.

**Provisional after Batch A (deviation from spec §6.6).** Spec §6.6 says 6B-2's first task is a spike "before the rest is planned". This plan writes Batches B–F now so the owner questions can be answered together, but **Batches B–D and F are provisional until Tasks 2a and 2b record their go**: a spike result that contradicts a decision here (the parser-only use of `cros-codecs`, the thread model of Decision 3a, the bindings of Decision 4, the D3D11VA field set) is written into this plan as a revision before the affected batch starts. Batch E does not depend on the spike. Task 22 records the deviation in spec §6.6.

**Builds on, as built** (read at integration `home/sp4c-edit-breadth` `1be0008d`, 2026-11-17):
- `fin-media::backend` (`backend.rs`): `VendorClass {Os, Gpu, Software, Plugin}`, `EncodePurpose`, `encoder_allowed(class, codec, purpose)` (a `gpu` encoder for anything but `Proxy` is `CODEC_UNAVAILABLE {direction: encode, reason: gpuForDistributed}`), `BACKENDS` (`videotoolbox`, `mf-ms`, `mf-hw`, `dav1d`, `svt-av1`; the doc comment reserves `vaapi` (`gpu`), `libvpx` (`software`)), `BackendEntry::serves_without_answer`.
- `fin-codecs`: `VideoDecoder {send, receive, finish, flush, backend}`, `VideoEncoder {send, receive, finish, config, hardware}` (`traits.rs`); `DecoderBackend`/`EncoderBackend {entry, hw, adapter, decodes|encodes, open}`, `ProbeResult {preferring, avoiding}`, `open_decoder`, `open_encoder` (`registry.rs`: hardware first, then class order, same adapter, policy-filtered `Allowed`); `EncoderSession` with `ENCODER_HUNG` (`hung.rs`: `max(2 s, 120 frame durations)` per call, 300 frames without a packet, fall back to the next allowed candidate, `Restart`); `probe/{mod, clip, guidance, apple, linux, owed}.rs` (`backends()`, `hw_decode`, `gaps`, `audio_gaps` per OS; `DECODE_DEADLINE` 4 s; the 16-frame 540p encoder clip, `intraFps`, `sessionLimit`, `excluded`, `dropped`, `provisional`); `Gap` (`guidance.rs`: one closed table, `LinuxDecodeLater` = `laterBatch` 6B-2, `H264ExportPluginLinux`, `GpuDriverDecode`, `EncoderFailedClip`, `EncoderHungClip`, …); `FrameReader` (random access by presentation index).
- `fin-workers` `media/`: `backends.rs` (`Warm::backends = probe.avoiding(avoid)`), `proxy.rs` (decode → GPU scale to NV12 → encode), `scale.rs`, `open_cache.rs`, `pcm.rs` (the chunked-entry precedent `media.frames` follows), `caps.rs`; `finisherd` `media/caps.ts` (one probe in flight, re-probes of provisional answers, the 6D adapter pin), `media/avoid.ts`, `jobs/kinds/media.*.ts`, `mediaBatchMemory`.
- `fin-sandbox`: `data/linux/gpu.txt` (render nodes `rw`, `/dev/dri`, Vulkan and DRI config, `/usr/lib*`, `/sys/class/drm`, `/sys/dev/char`, `/sys/devices/system/cpu`; **no `/sys/devices/pci*` row**: 6B-1 §26.7 residual 10 says a hardware adapter needs one), the ICD-variable grants (`fin_sandbox::linux::gpu::devices`), the shared Mesa shader cache grants.
- `third_party/runtime.json` and `scripts/check-runtime-libs.mjs` (OS components loaded at run time), `scripts/check-native-deps.mjs`, `scripts/check-notices.mjs`, `scripts/check-encoder-call-sites.mjs`, `scripts/check-crate-deps.mjs`; workspace `windows` 0.62 with `Win32_Graphics_Direct3D11`, `Win32_Media_MediaFoundation`, `Win32_Graphics_Dxgi*`; `libloading` 0.8.9 and **0.9.0** already in `Cargo.lock` (transitively).

**Architecture (6B-2 slice):**
- **`fin-codecs::stateless`** (new, portable, no `unsafe`): Finisher's own stateless decoder state machines for H.264, HEVC, VP9 and AV1 over **`cros-codecs`' parsers only** (the crate with no features: its `codec` module, i.e. parsers, the H.264/HEVC DPB and picture types, the NAL writer and an H.264 synthesizer that writes **SPS and PPS only**: it has no slice-header writer, and the HEVC module has no synthesizer at all). Finisher's own header writers (`stateless/write/`, Task 3b) fill the gap: H.264 slice headers, HEVC VPS/SPS/PPS/slice headers and (test-only) AV1 OBU headers, each tested by parsing back with `cros-codecs`. A `StatelessBackend` trait (surfaces, `begin_picture`, `submit_slice`/`submit_tile_group`, `end_picture`, `download`) is implemented twice: `vaapi` and `d3d11va`. One state machine per codec, two APIs, so VA-API and D3D11VA cannot disagree on reference handling (Decision 2).
- **`fin-codecs::vaapi`** (Linux; `unsafe` allowed in `vaapi/sys/`): the libva loader (`libloading`, `libva.so.2` and `libva-drm.so.2` by name), committed bindings generated from vendored libva headers (Decision 4), the device (render node matched to the pinned adapter), decode buffers per codec, H.264 encode, and the probe's Linux rows.
- **`fin-codecs::d3d11va`** (Windows; `unsafe` allowed in `d3d11va/sys/`): the D3D11 video device on the compositor's adapter (LUID), decoder profiles, the DXVA parameter structures from the `windows` crate, the output array and staging copy.
- **`fin-vpx-sys`** (new, Linux only, target-gated like `fin-aacenc-sys`): libvpx's VP9 decoder built from a pinned submodule with `cc`, behind a small C shim of Finisher's; `fin-codecs::vpx` wraps it.
- **`fin-media`**: `BACKENDS` gains `vaapi` (`gpu`), `libvpx` (`software`), `d3d11va` (`gpu`); `jobs/frames.rs` (`FramesParams`, `FramesResult`, `FramesSample`); `cache.rs` gains the `frames` recipe v1; `frames/` (the deterministic CPU frame-feed pixel path, Decision 13).
- **`fin-workers`**: `media/frames.rs` (the kind), backends through `probe::backends()` as today.
- **`finisherd`**: `jobs/kinds/media.frames.ts`, `media/frames.ts` (request, cache-first, commit), the `media.frames` RPC (read scope, `{job}` or a result); `FAMILY_ENV` gains the libva variables (Decision 11).

**Tech stack:** Rust 1.99.1 (`rust-toolchain.toml`). New crates and sources, all checked by Task 1 at the exact versions (see "Dependency and licence checks"): `cros-codecs` **=0.0.6** (BSD-3-Clause, 2025-06-18; no features); `libloading` **=0.9.0** (ISC, 2025-11-05; 0.9.1 of 2026-11-13 is younger than 7 days and is not used); libva headers at tag **2.24.1** (MIT, 2026-07-08; headers only, vendored for binding generation, never built or linked); libvpx at tag **v1.17.0** (BSD-3-Clause plus its patent grant, 2026-08-21; decoder only).

## Dependency and licence checks

Read on 2026-11-17 from the primary sources (crates.io API, the repositories' LICENSE/COPYING at the tag); Task 1 re-reads each at the pinned version and records it in `TASKS.md` and `third_party/native.json`/`runtime.json`.

| Component | Version, date | Licence | Use | Verdict |
|---|---|---|---|---|
| `cros-codecs` | 0.0.6, 2025-06-18 (newest release; the repository's last code change before an October 2026 one-line commit was 2025-03) | BSD-3-Clause (crates.io and `LICENSE`, "Copyright 2022 The ChromiumOS Authors") | parsers, DPB types, H.264 synthesizer; **no features** | allowed. With no features it builds on Linux in 2 s and pulls only `log` (checked in a scratch crate: `cargo tree` = `cros-codecs → log`). Its `backend` feature (the stateless decoders, `video_frame`, encoders) needs `nix`, `std::os::fd`, epoll and eventfd (Unix only) and `gbm`/`gbm-sys`/`drm` (links libgbm), and `vaapi` adds `cros-libva`: **neither feature is used in shipped code** (Decision 1) |
| `cros-libva` | 0.0.13 (`cros-codecs` 0.0.6 actually depends on 0.0.12) | BSD-3-Clause | **not used**: its `build.rs` runs bindgen against system headers and links `va` and `va-drm` (`cargo:rustc-link-lib=dylib=va`), which spec §6.1 forbids | not a dependency |
| `libloading` | 0.9.0, 2025-11-05 | ISC | load libva at run time | allowed (in the lock already) |
| libva | 2.24.1, 2026-07-08 | MIT (`COPYING`) | headers vendored at the tag for generating bindings; the library itself is the user's OS component, loaded by name | allowed; listed in `third_party/runtime.json` as `provider: os` |
| VA drivers (Intel `iHD`/`i965`, Mesa `radeonsi`) | the user's | MIT (Intel media driver, i965, Mesa) | loaded by libva, never by Finisher | not shipped |
| libvpx | v1.17.0, 2026-08-21 | BSD-3-Clause + `PATENTS` (royalty-free grant) | VP9 decode on Linux | allowed (spec §6.4 row) |
| D3D11 / DXVA | Windows 11 | OS component | `windows` 0.62 (already pinned, MIT OR Apache-2.0) | allowed; `runtime.json` gains `d3d11.dll` |

`cros-codecs` sets `log`'s `release_max_level_debug` feature, which Cargo unifies over the workspace: release builds would compile out every `trace!` in every crate using `log` (wgpu among them). Task 1 records whether any Finisher diagnostic depends on `log` trace output; if one does, the task stops and the owner decides (a `[patch]` of the one-line manifest is the fallback).

**Test data (decided here; Decision 19).** `cros-codecs` ships small streams under `src/codec/*/test_data/`, but their provenance does not meet AGENTS.md: the HEVC README lists only `bbb`, `bear` and `test-25fps` ("same as Chromium's"; `bbb` is Big Buck Bunny, CC-BY-3.0) and never the `64x64-*.h265` files; the H.264 README describes only `16x16-*` streams made with x264enc and not the `64x64-*` ones. **So no `cros-codecs` H.264 or HEVC stream is used.** Used from it: only the VP9 `vp90-2-*` vectors, which its README attributes to libvpx's test suite (BSD-3-Clause). Instead:
- **Finisher's own tiny H.264 and HEVC streams** (`crates/fin-codecs/tests/data/{h264,hevc}/`), encoded by VideoToolbox on a macOS host from `fin-media::testing` frame-id patterns (Task 1b): I, I-P, I-P-B-P structures at 64×64 and 256×144 (some AMD VCN generations refuse sizes below a minimum), Main10 HEVC, each a few KB, committed with **per-frame YUV hashes** of VideoToolbox's decode. They are Finisher's own output (MIT), not footage, so spec §13.3's "never committed" (for real footage) does not apply; the probe's embedded fixtures (Decision 17) are taken from them.
- **Structural streams for the state machines** (MMCO, long-term references, `frame_num` gaps, CRA/BLA with RASL, inter-RPS, AV1 `show_existing_frame`, multiple tile groups) are **written by the tests** with Task 3b's header writers; their slice payloads are placeholders, which the `RecordingBackend` never decodes.
- **Per-fixture T3 hashes are committed** under `crates/fin-codecs/tests/golden/t3/` (hashes, not media). Real footage stays in `FIN_MEDIA_FIXTURES`, never committed.

## Global Constraints

**Code**
- MIT. No GPL/LGPL/AGPL/SSPL/EUPL in shipped code; `pnpm gates` runs cargo-deny, the native, notices, run-time library and encoder call-site gates. Every dependency at least 7 days old at its exact pinned version (above).
- **libva is never linked.** No `-lva`, no `pkg-config` of libva, no `cros-libva`: `check-native-deps` gains a rule that the release `fin-workers` on Linux has no `DT_NEEDED` entry for `libva*`, `libgbm*` or `libdrm*` (read with `readelf -d` in the gate); `check-crate-deps` forbids `cros-libva`, `gbm`, `gbm-sys`, `drm`, `nix` through `cros-codecs` and any `cros-codecs` feature.
- **The encoder policy is unchanged and cannot be bypassed:** VA-API H.264 encode is a `gpu` `EncoderBackend` reached only through `open_encoder`; `check-encoder-call-sites.mjs` gains the VA-API encode primitives (`VAEntrypointEncSlice`, `VAEntrypointEncSliceLP`, `VAEncSequenceParameterBuffer*`, `VAEncPictureParameterBuffer*`, `VAEncSliceParameterBuffer*`, `vaCreateConfig` with an encode entrypoint) allowed only in `vaapi/encode/` and `vaapi/sys/`.
- **`unsafe` only where declared:** `vaapi/sys/` and `d3d11va/sys/` join the `lib.rs` list; every `unsafe` block has `// SAFETY:`. `stateless/` has none.
- **Untrusted bitstreams:** `cros-codecs`' parsers run on hostile input inside the worker. They have `unwrap()`s (H.264 5, HEVC 45, AV1 56 at 0.0.6) and index operations, so every parser call is behind Finisher's limits (sizes and counts checked before parsing, as `fin-container` does for `mp4-atom`) and a `catch_unwind` that turns a panic into `MEDIA_CORRUPT {reason: bitstream}`. A caught panic **poisons** the decoder (its `Rc`/`RefCell` parser and DPB state is no longer trusted): it is dropped and rebuilt at the next keyframe, and frames before it are reported as `DECODE_FAILED`. `catch_unwind` does not stop a stack overflow, an allocation abort or an endless loop: those are bounded by the decoder session's deadline (Decision 9) and, past it, by 5C's crash isolation (the worker dies, the item is retried alone, then `POISON_ITEM`). The release profile unwinds (not `panic = "abort"`), so `catch_unwind` works. Fuzz targets cover parser plus state machine with `-timeout=10 -rss_limit_mb=2048` (Task 6). A finding that the pre-checks cannot prevent is fixed by Finisher's own parser for that syntax element, never by a silent fork.
- **No host names in tracked files.** Hardware is named by class (Intel Gen12 iGPU, AMD RDNA2 dGPU, …).
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500. Re-count with `wc -l` before each edit. `fin-codecs/src/hung.rs` (581) and `probe/mod.rs` (449) are near their limits (`registry.rs` is 301); new code goes in new files.
- **TypeScript model types are generated:** `FramesParams`, `FramesResult` and any new capability field derive `JsonSchema`, are listed in `crates/fin-store/examples/export_schema.rs` and regenerated (`rtk pnpm --filter @finisher/core-types generate`).
- **Errors** are `{code, message, details, fix?}`. New: `DECODER_HUNG {backend, adapter}` (Owner question 3, exit 5), guidance codes in `Gap` (`libvaMissing`, `vaDriverMissing`, `vaCodecDisabled`, `vaapiOtherAdapter`; Task 13). Reused: `CODEC_UNAVAILABLE {reason: interlaced | profile | bitDepth | chroma}`, `DECODE_FAILED`, `MEDIA_CORRUPT {reason: bitstream}`, `ENCODER_HUNG`, `MEDIA_LIMIT {limit: frameFeedBytes | frameFeedFrames}`, `ORIGINALS_MISSING`, `SHM_REFUSED`.

**Determinism** (spec §13.2–13.4)
- Decoding is normative: **T3**. Every VA-API and D3D11VA decode of an 8-bit (and, where both sides have one, 10-bit) fixture must equal the software decoder's planes (dav1d for AV1, libvpx for VP9) or, for H.264 and HEVC, the per-fixture hash committed under `tests/golden/t3/` from VideoToolbox's decode (Task 1b). Spec §13.2's T3 names 8-bit bitstreams; 10-bit rows are measured here (Task 21 row 2) and only a passing 10-bit row extends Decision 13's byte-identity to 10-bit and HDR feeds. A driver that differs is excluded by the probe (its fixture fails) and recorded.
- 6B-2 changes no T0 hash or T1 reference: **no `RENDER_VERSION` bump**. The frame feed's CPU path (Decision 13) is new code with its own T0 goldens.
- Encoded output is never byte-compared across machines (§13.4 as built).

**Testing**
- `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk node scripts/gates.mjs`, `rtk pnpm test:gates`, `rtk pnpm e2e`. GPU tests on lavapipe (`FIN_GPU=software`, `FIN_REQUIRE_GPU=1`).
- **What software proves:** the state machines, against a recording `StatelessBackend` (Decision 3), Finisher's own fixtures (Task 1b) and test-written structural streams (Task 3b); the libva loader, the device logic and every parameter buffer, against **`fin-va-fake`**, a test-only `cdylib` that exports the libva entry points Finisher resolves, records every buffer it is handed, and answers queries from a scripted driver profile (Intel-like, AMD-like, no-driver, a driver that hangs in `vaSyncSurface`). `cargo test` does not build a `cdylib` it does not depend on, so `fin-codecs/tests/support/va_fake.rs` builds it once per run (`cargo build -p fin-va-fake` into the same target directory, under a file lock) and points `FIN_TEST_LIBVA_DIR` at it; `scripts/test-rust.mjs` and CI build it first so the tests find it ready; libvpx VP9 decode; the H.264 encoder's bitstream (parsed back with `cros-codecs`' parser) and rate-control state; the probe rows and guidance; the sandbox grants as lists; `media.frames` end to end.
- **What needs hardware:** that a real driver accepts the buffers and the planes are T3-exact (`linux-va`, `windows-gpu`); encode speed and the proxy floor; real hangs; strace of the files a real driver opens under Landlock. Hardware rows skip with a notice; `FIN_REQUIRE_VAAPI=1` (on `linux-va` hosts) and `FIN_REQUIRE_D3D11VA=1` (on `windows-gpu` hosts) make them fail instead. `FIN_REQUIRE_PLATFORM_CODECS=1` keeps its 6B-1 meaning and now also requires VA-API on Linux.
- The parameter buffers a hardware run proved T3-exact are recorded as golden buffer dumps (`fin-codecs/tests/golden/va/*.json`, our own output, no media) so a later software run catches a regression in what Finisher sends without the hardware.

## Batches

| Batch | Tasks | Needs | Hardware | Branch | Can run beside |
|---|---|---|---|---|---|
| **A** Foundations, fixtures and the spike | 1, 1b, 2a, 2b | integration (now) | 1b `macos` (VideoToolbox), 2a `linux-va`, 2b `windows-gpu` | `sp6b2-a` (1b `sp6b2-fixtures`, 2a `sp6b2-spike-va`, 2b `sp6b2-spike-d3d`) | E |
| **B** The portable stateless core | 3, 3b, 4–6 | A (Tasks 1, 1b; Task 2a's go) | software | `sp6b2-b` | E |
| **C** VA-API and libvpx (Linux) | 7–14 | B; 11 needs only A | 7, 11 software; 8–10, 12–14 software half then `linux-va` | `sp6b2-c` | D, E |
| **D** D3D11VA (Windows) | 15–17 | B; Task 2b's go; **6B-1 Task 6 and the Windows half of Task 8 merged** | `windows-gpu` (16's neutral half software) | `sp6b2-d` | C, E |
| **E** `media.frames` | 18–19 | A (Task 1) | software | `sp6b2-e` | A–D |

Task 21 also runs on the `macos` host (VideoToolbox T3 rows of Task 1b's fixtures and the 10-bit rows).
| **F** Diagnostics, e2e, validation, docs | 20–22 | C, E; D rows when D lands | 21 on all hosts | `sp6b2-f`, `sp6b2-f-linux`, `sp6b2-f-win` | — |

Every batch merges into `sp6b2` (from integration) green on Linux x86_64; `sp6b2` fast-forwards into integration after each batch. **Deviation from owner decision 8** ("each merge green on all three OSes"), as for 6B-1, 6C, 6D, 6E and 6F: Linux batches land first; Batch D lands from the Windows host; Task 21 is the cross-platform checklist (Owner question 7). Inside a batch, tasks marked parallel touch disjoint files and run in their own worktrees and target directories; check `df -h /` before each build (owner rule: keep ≥ 25 GB free). After a batch merges, its worktrees, target directories and branches are removed.

**Shared files (one owner per file per batch):** `crates/fin-media/src/backend.rs` (Task 1 adds the three entries; later tasks only read), `crates/fin-codecs/src/lib.rs` (Tasks 3, 7, 11, 15, in merge order, each re-reading it), `crates/fin-codecs/src/probe/linux.rs` (Task 13 only), `probe/mf.rs` (Task 17 only, after 6B-1's Windows half creates it), `probe/guidance.rs` (Task 13, then Task 17), `crates/fin-sandbox/data/linux/gpu.txt` (Task 14 only), `apps/finisherd/src/jobs/kinds.ts` (`FAMILY_ENV`; Task 14 only), `crates/fin-media/src/cache.rs` (Task 18 only), `crates/fin-store/examples/export_schema.rs` (Task 18), `scripts/check-*.mjs` (Task 1, then Task 12 for the call-site gate), `TASKS.md` (the controller; tasks report their records to it).

**Coordination:**
- **6B-1 Tasks 6–8 (Windows, owed):** Batch D builds on Task 6's D3D11 device on the compositor's adapter (`AdapterBinding` by LUID) and on `probe/mf.rs`. If 6B-1's Windows batch runs on the same host first, D3D11VA follows it there; Task 2b can run before it (it builds its own throwaway device).
- **6D's adapter pin (as built):** the VA-API device is the render node of the **pinned** adapter (Task 8); a run with no pin (software GPU only) opens VA-API on the first render node with a VA driver and reports `adapter` for it, and the compositor keeps its own choice (planes go through the CPU copy either way, spec §5.4).
- **6E (export):** unchanged. A VA-API encoder is `gpu` and refused for `Export`, `QaRender` and `Matte`; Linux H.264 export stays the codec plugin (`H264ExportPluginLinux` guidance kept).
- **6F (preview):** H.264 proxies now exist on Linux VA-API hosts; 6F's codec probe already handles either codec. No 6F change.
- **8C/8D (analysis):** `media.frames` is the kind and recipe; the host call `media.frames` for plugins (copying a feed range into a plugin's `in/` ring, `media:read`) is 8D's, built on Task 19's cache entry exactly as 8C's `media.pcm` copies `pcm16m`. 8C reserved the name for 8D (8C plan, "Interfaces left for 8J and 8I", item 11).
- **6G:** zero-copy (dmabuf/D3D11 shared textures into wgpu), NVDEC/NVENC and the full worker profile stay there.

## Decisions taken here

1. **`cros-codecs` is used for its parsers only, with no features** (Owner question 1). Its stateless decoders live behind the `backend` feature, which needs `nix` epoll/eventfd and `std::os::fd` (Unix only, so not Windows) and links libgbm through `gbm-sys`; its VA-API backend needs `cros-libva`, which links libva. Neither fits spec §6.1 (run-time libva; D3D11VA on Windows). Featureless, the crate gives the H.264, HEVC, VP9 and AV1 parsers, the H.264/HEVC DPB and picture types, the NAL writer and the H.264 SPS/PPS synthesizer, and pulls only `log`. Task 2a confirms on hardware and Task 2b confirms the featureless build on `x86_64-pc-windows-msvc`; if either fails, the plan stops for Owner question 1.
2. **One portable state machine per codec, shared by VA-API and D3D11VA** (`fin-codecs::stateless::{h264, hevc, vp9, av1}`), written by Finisher and **ported from `cros-codecs`' `decoder/stateless/*` logic where it applies** (BSD-3-Clause, attributed in `third_party/NOTICES` and in each ported file's header), minus its fd/epoll plumbing and its `VideoFrame` abstraction. Why: the reference logic (POC, reference list initialisation and modification, MMCO and sliding window, HEVC RPS, CRA/BLA/RASL handling, VP9 refresh flags, AV1 reference map) is where stateless decoders go wrong, and one implementation tested once serves both APIs.
3. **The backend seam** is `StatelessBackend` (frozen below): the state machine owns reference bookkeeping and output order; a backend owns surfaces and fills its API's buffers from a neutral `PictureDesc` (the codec's parsed headers plus the state machine's reference slots). A `RecordingBackend` (test-only) records every `PictureDesc` and slice/tile submission; it is how the state machines are tested in software.
3a. **Thread model: the machine never leaves its thread.** `cros-codecs`' parser keeps `Rc<Sps>`/`Rc<Pps>` (`h264/parser.rs`) and its DPB entries are `Rc<RefCell<PictureData>>` (`h264/dpb.rs`, `h265/dpb.rs`), so the parser, the state machine and the backend are `!Send`, while `VideoDecoder: Send` (`traits.rs`). The `StatelessDecoder` is therefore created **on the `DecoderSession`'s own thread** from a `Send` factory and never moved; `DecoderSession` is the `Send` `VideoDecoder` and talks to that thread over channels, as `EncoderSession` does with `OpenToken` (6B-1 Decision 20). This also gives the hang guard (Decision 9) its thread for free. Task 2a step 3 confirms the types are usable this way.
4. **libva bindings are generated once and committed.** `crates/fin-codecs/src/vaapi/sys/bindings.rs` is generated by `bindgen` (pinned CLI, dev tool only) from the libva 2.24.1 headers vendored under `third_party/libva-headers/` (the `va/*.h` files only, MIT, with `COPYING`), allow-listed to the types and functions Finisher uses, with bindgen's size/alignment tests. `scripts/gen-va-bindings.mjs` regenerates it; `check-va-bindings.mjs` (in `pnpm gates`, no network) checks the committed file's header names the vendored tag and its hash of the headers. Function pointers are resolved with `libloading` from `libva.so.2` and `libva-drm.so.2` into a `VaApi` table (`vaapi/sys/loader.rs`). Why not the 6A C-shim pattern: libva's parameter structures are its API (dozens of fields per codec); a shim would re-declare each field in C anyway, and libva's ABI has been append-only since 2.0 (2017). If a pinned tag (libva 2.24.1, libvpx v1.17.0) is missing or younger than 7 days when Task 1 re-reads it, the newest tag at least 7 days old is used and recorded. The bindings set the floor at **VA-API 1.x from libva 2.x**; `vaInitialize` below 1.0 is `vaapiTooOld` (a `libvaMissing` variant).
5. **Which codecs VA-API serves:** decode H.264 (Constrained Baseline, Main, High; 8-bit 4:2:0, progressive), HEVC (Main, Main10), VP9 (profile 0; profile 2 where the driver lists it) and AV1 (Main 8/10), each only where the driver lists the profile with `VAEntrypointVLD` and the output format (NV12, P010). Encode H.264 only (Owner question 4). Interlaced (field or MBAFF) H.264 and HEVC field SEI streams are `CODEC_UNAVAILABLE {reason: interlaced}` with `codecPlugin` guidance on every stateless backend (Owner question 9: the compositor has no deinterlacer; VideoToolbox and MF keep their 6B-1 behaviour).
6. **Candidate order is 6B-1's, unchanged:** hardware first, then class. On Linux `vaapi` (`gpu`, hw) comes before `dav1d` and `libvpx` (`software`); on Windows `mf-hw`, then `d3d11va` (both `gpu`, hw; MF first because it is stateful and already proven), then `mf-ms`, then software. `d3d11va.decodes(s)` is true only for H.264 and HEVC profiles the device lists, so it serves what MF lacks and nothing else unless MF failed to open (`openFailed` gives way, as built).
7. **Output path: a CPU copy.** VA-API: `vaDeriveImage` when the surface is linear and mappable, else `vaGetImage` into an image of the surface's format; D3D11VA: a copy into a staging texture and `Map`. Planes become 6B-1's NV12/P010 `DecodedFrame`s. `copyPath` in the capability event stays `cpu`; zero-copy is 6G (spec §5.4).
8. **Surface pools are bounded:** DPB size plus the state machine's output queue plus 2, at most 24 surfaces at ≤ 4096 × 2304 and 16 above (a `MEDIA_LIMIT {limit: surfaces}` otherwise); a stream whose SPS/sequence header changes size or bit depth drains and reallocates. Coded sizes above the driver's `VAConfigAttribMaxPictureWidth/Height` (or D3D11's decoder limits) are `CODEC_UNAVAILABLE {reason: size}`.
9. **Decoder hangs** (Owner question 3, recommended default here): a `DecoderSession` (Decision 3a) mirrors `EncoderSession` for hardware decoders: each backend call runs on the session's thread under `max(2 s, 120 frame durations)`; `vaSyncSurface2` with that timeout is used where the loaded libva resolves it (added in VA-API 1.9, libva 2.9; resolved by symbol either way), else the thread deadline alone. A hang detaches the thread, the next candidate opens (the software decoder for AV1 and VP9) and the reader resumes from the last keyframe at or before the frame it wanted; a second hang, or a hang with no candidate left, is `DECODER_HUNG {backend, adapter}` (exit 5). A detached thread may still hold its `VADisplay` (or D3D11 device), so **a worker in which a decoder hung is retired after its job** (5C's retire path for warm workers: `media.look` runs warm and opens VA-API), and the session's drop never waits on a hung thread. Cancel reaches the session thread within 2 s (spec §13.5). The probe's `DECODE_DEADLINE` (4 s) keeps its role for fixtures.
10. **The VA-API device and the compositor's adapter** (Owner question 8, recommended default here): the render node is the pinned adapter's when one matches (`/sys/class/drm/renderD<n>/device/{vendor,device}` against the pinned `GpuAdapter`); when none does (a VA-capable Intel iGPU beside a pinned NVIDIA dGPU, which has no VA-API until 6G's NVDEC), VA-API opens on the first render node with a working VA driver and the report notes it (`vaapiOtherAdapter`, informational). Planes go through a CPU copy until 6G (Decision 7, spec §5.4), so decoding on another GPU costs nothing in correctness; without this, such a host would have no H.264 or HEVC decode at all. While the copy path is CPU only, `VaDecoderBackend::adapter()` answers `None`, so the registry's same-adapter filter (`registry.rs`, `on(d.adapter(), adapter)`) does not drop it; the report still records the node's ids. `FIN_VAAPI_DEVICE=<path>` (forwarded like `FIN_GPU`) overrides the choice on validation hosts.
11. **The libva environment is forwarded like the Vulkan ICD variables** (6B-1 Task 14 precedent): `FAMILY_ENV` (`apps/finisherd/src/jobs/kinds.ts`) gains `LIBVA_DRIVER_NAME` and `LIBVA_DRIVERS_PATH`, taken from `finisherd`'s own environment (never from a client) and passed only to the `media` family by its `env` declaration. libva builds `<dir>/<name>_drv_video.so`, so **`LIBVA_DRIVER_NAME` is passed only when it matches `^[A-Za-z0-9_]{1,32}$`** (no `/`, no `..`), else dropped with a logged warning; the worker profile grants read access to each `*_drv_video.so` directly in each named `LIBVA_DRIVERS_PATH` directory (regular files only, canonical, never the directory), and a bare driver name is covered by the system rows. libva's own messages go through `vaSetErrorCallback`/`vaSetInfoCallback` into the worker's log at debug; nothing calls `std::env::set_var` in the worker (it is `unsafe` in edition 2024 and unsound once threads run).
12. **VA-API H.264 proxy encoder:** `VAEntrypointEncSliceLP` (Intel VDEnc) preferred, else `VAEntrypointEncSlice`; High profile 8-bit 4:2:0 from NV12 surfaces uploaded with `vaPutImage`; **CQP** with a QP per tier (`540`: 30, `1080`: 26, tuned by Task 12 on hardware against the proxy floor, PSNR ≥ 32 dB / SSIM ≥ 0.90; owner 2026-11-14), because ICQ is Intel-only and the proxy contract needs no bitrate target; closed GOP and keyframes per tier (spec §7.1), intra-only for `540` when the probe's `intraFps ≥ 240` (6B-1 Decision 8, as built); no B-frames, one slice per picture; SPS/PPS packed with `cros-codecs`' synthesizer and slice headers with Finisher's own writer (Task 3b) where the driver takes packed headers (`VAConfigAttribEncPackedHeaders`), else driver-written; `avcC` from the SPS/PPS. It runs only inside `EncoderSession` (hang guard, fallback to SVT-AV1 → `Restart`).
13. **The frame feed's pixels are computed on the CPU, deterministically** (Owner question 5, recommended default): from the decoded NV12/P010 planes, a fixed-order integer area-average downscale to the target size (longest side `maxSide`, never upscaled, even dimensions, display aspect and rotation applied, so frames are upright with square pixels), then BT.601/709/2020 matrix per the source's tags into **sRGB-encoded BT.709 full-range `rgb8`**, or `gray8` = full-range BT.709 luma of that `rgb8` (integer weights 54/183/19 per 256). HDR sources are tone-mapped at feed size with a scalar `f32` port (`libm`, fixed order) of **6B-1 Task 10's operator** (`fin-compositor`'s tone-mapping WGSL and its CPU twin in `fin-compositor::reference`), living in `fin-media::frames::tonemap` (`fin-media` cannot depend on `fin-compositor`, spec §18, so the port is checked against the reference from `fin-compositor`'s tests). Why: given T3-exact decoding, the bytes are identical on every OS and adapter, so sub-project 8's bit-exact detectors (pl §8) give the same answers everywhere and the key needs no adapter. **The claim holds for 8-bit sources**, where T3 is the spec's tier; for 10-bit and HDR sources it holds only where Task 21 row 2's 10-bit T3 rows pass, and the key's decoder class keeps feeds from differing decoders apart either way. Cost at `maxSide` 256 is ≈ 1 ms a 1080p frame (measured by Task 18).
14. **The frame feed reads originals only** (Owner question 6, recommended default): `ORIGINALS_MISSING` when the original is gone; the key carries the decoder class (spec §7.2), never a proxy.
15. **`frames` recipe v1:** the entry is `frames-<k>.bin` chunks of whole frames (≤ 16 MiB each, at least one frame), `index.bin` (`FINFRIX\0`, v1: per frame `{originalIndex u32, ptsNum i64, ptsDen u32, chunk u16, offset u32}`) and `meta.json` (`width`, `height`, `format`, `colour: {primaries: bt709, transfer: srgb, range: full}`, `rotationApplied`, `toneMapped`, `decoder {backend, class}`, the source's `MediaInfo`). Key params `{feedVersion: 1, maxSide, format, sample, range?}` plus the decoder class. Limits: `maxSide` 16–1024 (default 256), at most 4 GiB and 200,000 frames an entry (`MEDIA_LIMIT {limit: frameFeedBytes | frameFeedFrames}`; a caller asks a `range` or a stride for longer feeds). Times use `frame_at`'s nearest-frame rule (spec §10.2); duplicates from a stride that lands on one original frame twice are kept (index says so). **Deviation from spec §3.3/§3.4, recorded by Task 22:** §3.3 says `media.frames` writes "into a mapped ring" (≤ 256 MiB, §3.4); 6B-2 writes a cache entry (≤ 4 GiB, chunked), and the ring is the 8D host call's delivery format, which copies a range of the entry into a plugin's `in/` ring under the 256 MiB cap, as 8C's `media.pcm` does for `pcm16m`.
16. **`media.frames` kind:** `normal` priority, **cold**, pools `["gpu"]` when the report's first decoder for the codec is hardware and `["cpu"]` otherwise (the pixel path is CPU; spec §3.3's `gpu` was written for a GPU scale: a deviation Task 22 records), `mediaBatchMemory`; an `item` per chunk, so a crash keeps the finished chunks and retries the one in flight (spec §3.2 item 6, cp §6.5; the "in-flight-item retry of `media.frames`" row of spec §13.1); the host's `onSucceeded` commits the entry through 6B-1's cache (`commit`, BLAKE3 per file, `serve`, `job:<id>` pin). `dedupe` = the cache key. RPC `media.frames {projectId, asset, branch?, sample, maxSide?, format?, range?, wait?}` → `{key, state, cached?, job?, result?}` (`project.read`; the frames themselves are fetched with `media.url`, as thumbnails are). No `fin` command in 6B-2 (agents reach feeds through analyzers; a debug `fin media frames` is a follow-up).
17. **Probe rows on Linux** (Task 13): `vaapi` decoders come from `vaQueryConfigProfiles`/`Entrypoints` on the chosen device; each 8-bit 4:2:0 row decodes a one-frame fixture (H.264 and HEVC: the 256×144 IDR of Task 1b's fixtures, embedded with its committed YUV hash, so AMD VCN minimum sizes cannot drop a row falsely; AV1: one SVT-AV1 frame compared with dav1d; VP9: a libvpx test vector compared with libvpx); a row that fails is dropped from the codec (`dropped`), as 6B-1 does for VideoToolbox. The VA-API H.264 encoder takes the 16-frame clip (`intraFps`, `sessionLimit`, `excluded`), unchanged. Guidance: `libvaMissing` (no `libva.so.2`/`libva-drm.so.2`, or below 1.0), `vaDriverMissing` (libva present, `vaInitialize` fails: no driver for this GPU), `vaCodecDisabled` (the driver lists no H.264/HEVC profile on hardware that has them: distribution builds of Mesa that strip those codecs; the fix names the distribution's full driver package by role, not by distribution name), `vaapiOtherAdapter` (Decision 10, informational), and the existing `gpuDriver` for a dropped row. `LinuxDecodeLater` is deleted.
18. **Sandbox rows** (Task 14): `gpu.txt` gains the rows a real driver opens, measured by strace on each `linux-va` host class under the profile (expected: `/sys/devices/pci*` reads for the adapter's PCI device, `/usr/share/libdrm/amdgpu.ids`, the VA driver directories under `/usr/lib*` already covered, `/etc/libva.conf`); each new row is justified in a comment with the driver that opens it. No write outside render nodes.
19. **Test data** as "Dependency and licence checks" → "Test data": no `cros-codecs` H.264/HEVC stream; Finisher's own VideoToolbox-encoded fixtures with committed hashes; test-written structural streams; libvpx's VP9 vectors.
20. **No version bumps** beyond the new kind (`media.frames` v1), recipe (`frames` v1) and the capability event's new guidance codes (closed enum, additive in `media.capabilities` `kv` 3, readers map an unknown code to `other`). No `RENDER_VERSION`, `SCHEMA_VERSION`, `DB_VERSION`, `AUDIO_VERSION` or `PROBE_VERSION` change. Proxy recipes keep v2: an H.264 proxy made by VA-API keys on `codec: h264` and the decoder class as every proxy does.

## Review focus

1. **libva is never linked and its absence is graceful:** the binary starts and answers `media.capabilities` with guidance on a host without libva or without a driver. → Tasks 1, 7, 13.
2. **One reference logic, two APIs:** the state machines are the only place references and output order are decided; backends never reorder or drop. → Tasks 3–6, 9–10, 16.
3. **T3 is proven, not assumed:** every hardware row compares planes with a software decoder or a committed hash; a deviating driver is dropped by the probe. → Tasks 9, 10, 13, 16, 21.
4. **The encoder policy holds:** VA-API encode is reachable only through `open_encoder` for `Proxy`. → Tasks 12, 1 (gate).
5. **Hostile input:** parser panics caught, limits before parsing, fuzzed. → Tasks 3, 6.
6. **The sandbox stays narrow:** new GPU rows are measured and justified; env-named driver files are files only. → Tasks 11, 14.

## Frozen interfaces

```rust
// fin-codecs/src/stateless/mod.rs
pub(crate) struct SurfaceId(pub u32);

/// What a backend needs to decode one picture: the parsed headers and the state machine's
/// reference slots (codec-specific payload in `CodecPicture`).
pub(crate) struct PictureDesc<'a> {
    pub target: SurfaceId,
    pub coded: (u32, u32),
    pub bit_depth: u8,
    pub codec: CodecPicture<'a>, // H264 { sps, pps, slice0, refs: &[RefSlot], field: false, .. } | Hevc { .. } | Vp9 { .. } | Av1 { .. }
}

/// Not `Send` (Decision 3a): created and used only on its `DecoderSession`'s thread.
pub(crate) trait StatelessBackend {
    fn alloc_surfaces(&mut self, format: SurfaceFormat, size: (u32, u32), count: usize)
        -> Result<Vec<SurfaceId>, CoreError>;
    fn begin_picture(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError>;
    /// One slice (H.264/HEVC: NAL payload and its parsed header), tile group (AV1) or frame (VP9).
    fn submit(&mut self, unit: &Unit<'_>) -> Result<(), CoreError>;
    fn end_picture(&mut self) -> Result<(), CoreError>;
    /// Waits for `s` (under the session deadline) and copies it out as NV12/P010 planes.
    fn download(&mut self, s: SurfaceId, deadline: Duration) -> Result<DecodedFrame, CoreError>;
    fn backend(&self) -> BackendId;
}

/// `StatelessDecoder<M: CodecMachine, B: StatelessBackend>` (not `Send`) implements
/// `LocalDecoder` (the `VideoDecoder` methods without the `Send` bound).

// fin-codecs/src/session_decode.rs
pub struct DecoderSession { /* Send: channels to the session thread */ }
impl DecoderSession {
    /// Builds the decoder on the session's own thread; it never leaves it.
    pub(crate) fn spawn(
        make: Box<dyn FnOnce() -> Result<Box<dyn LocalDecoder>, CoreError> + Send>,
        deadline: DeadlineRule,
    ) -> Result<Self, CoreError>;
}
impl VideoDecoder for DecoderSession { /* forwards; hang → fallback or DECODER_HUNG */ }
```

```rust
// fin-media/src/jobs/frames.rs (JsonSchema; TS generated)
pub struct FramesParams { pub source: FramesSource, pub sample: FramesSample, pub max_side: u16,
    pub format: FeedFormat /* rgb8 | gray8 */, pub range: Option<SourceRange>, pub key: CacheKey }
pub enum FramesSample { Times { times: Vec<Rational> /* ≤ 4,096 */ },
    Stride { every_frames: u32 } /* ≥ 1 */, Rate { fps: Rational } /* ≤ 60 */ }
pub struct FramesResult { pub key: CacheKey, pub width: u16, pub height: u16, pub frames: u32,
    pub chunks: u16, pub decoder: DecoderUsed, pub tone_mapped: bool }
```

## Batch A: foundations and the spike

### Task 1: Tracker, pins, licences and gates — tier: sonnet — A — hardware: software

**Depends on:** nothing.

**Files:**
- Modify: `Cargo.toml` (workspace: `cros-codecs = { version = "=0.0.6", default-features = false }`, `libloading = "=0.9.0"`), `crates/fin-media/src/backend.rs` (`BACKENDS` gains `vaapi` {`gpu`, decode H.264, HEVC, VP9, AV1; encode H.264}, `libvpx` {`software`, decode VP9}, `d3d11va` {`gpu`, decode H.264, HEVC}; `serves_without_answer` false for all three; the reserved-names comment updated), `crates/fin-core/src/events/names_media.rs` (`MEDIA_BACKENDS` gains the three), `deny.toml` (BSD-3-Clause, ISC already allowed: confirm), `scripts/check-crate-deps.mjs` (+ test: `cros-codecs` only in `fin-codecs`, no features; `cros-libva`, `gbm`, `gbm-sys`, `drm`, `nix`-through-`cros-codecs` forbidden; `libloading` only in `fin-codecs` on Linux; `fin-vpx-sys` Linux only), `scripts/check-native-deps.mjs` (+ test: no `DT_NEEDED` `libva*`/`libgbm*`/`libdrm*` in the release Linux `fin-workers`), `third_party/runtime.json` (`libva.so.2`, `libva-drm.so.2`: `provider: os`, loaded by name at run time, absent → guidance; `d3d11.dll`), `third_party/NOTICES` (cros-codecs BSD-3-Clause), `TASKS.md` (the 6B-2 section: this plan, batches, every task unticked, the dependency records below).

**Steps:** re-read each row of "Dependency and licence checks" from the primary source at the pinned version and record `{version, date (CET), licence, source URL}` in `TASKS.md`; record the provenance of the libvpx VP9 vectors used (Decision 19); record whether any Finisher diagnostic relies on `log` `trace!` output in release (`release_max_level_debug`, above) and stop for the owner if one does.

**Failing tests first:** `check-crate-deps.test.mjs` `cros_codecs_features_refused`, `cros_libva_refused`, `gbm_refused`, `libloading_outside_fin_codecs_refused`, `fin_va_fake_never_shipped`; `check-native-deps.test.mjs` `libva_needed_refused` (a fixture ELF with `NEEDED libva.so.2` fails); `fin-media` `backend::tests::stateless_backends_listed` (classes and codec lists), `vaapi_encoder_refused_for_export` (`encoder_allowed(Gpu, H264, Export)` refused, `Proxy` allowed: already true, pinned for the new name).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media`, `rtk node scripts/gates.mjs`, `rtk pnpm test:gates` → PASS. **Commit** `chore(media): 6B-2 pins, backend names, gates and tracker`.

### Task 1b: Finisher's own H.264 and HEVC fixtures — tier: sonnet — A (parallel with 2a, 2b) — hardware: `macos` (VideoToolbox)

**Depends on:** Task 1.

**Files:** Create `crates/fin-codecs/examples/make_stateless_fixtures.rs` (behind `testing`, macOS: frame-id patterns from `fin-media::testing` encoded by VideoToolbox through `EncodePurpose::TestFixture`, 6B-1's HEVC fixture path), `crates/fin-codecs/tests/data/{h264,hevc}/*.{h264,h265}` (Annex B elementary streams: `I`, `I-P`, `I-P-B-P` at 64×64 and 256×144; HEVC Main and Main10; each ≤ 16 KB), `crates/fin-codecs/tests/golden/t3/*.json` (per frame: the frame id and BLAKE3 of the Y, U and V planes from VideoToolbox's decode), `crates/fin-codecs/tests/data/README.md` (how they were made, licence MIT).

**Failing tests first:** `tests/stateless_fixtures.rs` `fixtures_listed_and_hashed` (every stream has a golden; sizes within the cap), `fixtures_parse_with_cros_codecs` (every NAL parses; frame count equals the golden's), and on macOS `videotoolbox_decodes_fixtures_to_golden` (re-decoding reproduces the hashes, so a golden is never stale).

- [ ] Tests → FAIL; generate; → PASS on macOS and (the parse tests) Linux. **Commit** `test(media): own H.264 and HEVC fixtures for stateless decoding`.

### Task 2a: Spike — a stateless decode over run-time libva — tier: opus — A — hardware: `linux-va` (an Intel Gen9+ iGPU; an AMD RDNA-class GPU too if at hand)

**Depends on:** Tasks 1, 1b. Throwaway code lives in `archive/sp6/6b2-spike-va/` (git-ignored); only conclusions land.

**Steps:**
1. Load `libva.so.2`/`libva-drm.so.2` with `libloading`, `vaGetDisplayDRM` on the render node, `vaInitialize`, list profiles, entrypoints and minimum/maximum decode sizes; record per driver.
2. Hand-feed Task 1b's H.264 `I` fixture (IDR only) through `cros-codecs`' featureless parser into hand-filled `VAPictureParameterBufferH264`/`VASliceParameterBufferH264`/`VAIQMatrixBufferH264` (bindgen-generated from the vendored 2.24.1 headers, as Decision 4), decode, `vaDeriveImage`, compare with its committed hash. Then the `I-P` fixture with a minimal reference list (one P frame) to prove the reference-slot shape.
3. Measure what porting `cros-codecs`' `decoder/stateless/{h264,h265,vp9,av1}.rs` logic without `nix`/`VideoFrame` costs (lines, which parts are fd/epoll plumbing); confirm the `codec` module's DPB types are usable from outside the crate (public enough), else list what must be ported too; confirm Decision 3a's thread model (parser, DPB and a VA backend built inside one thread from a `Send` factory; nothing `Rc` crosses it).
4. strace the spike under 7C's worker profile (`FIN_REQUIRE_LANDLOCK=1`): every path the driver opens; list denials (input to Task 14).
5. Check `vaSyncSurface2` presence in the host's libva and its behaviour with a timeout.

**Go criteria** (record in `TASKS.md` and `archive/sp6/6b2-spike.md`; durable conclusions become an "as built" note in spec §6.1 at Task 22): steps 1–2 decode bit-exact on at least one Intel driver; step 3 shows the portable state machine is the smaller path (else Owner question 1 is re-asked with the measurement). **No-go** stops Batches B–C for the owner.

- [ ] Run; record; **Commit** `docs(media): 6B-2 VA-API spike record` (TASKS.md only).

### Task 2b: Spike — D3D11VA feasibility — tier: opus — A (parallel with 2a) — hardware: `windows-gpu`

**Depends on:** Tasks 1, 1b. Throwaway code in `archive/sp6/6b2-spike-d3d/`.

**Steps:** (1) `cargo check` a scratch crate with `cros-codecs` (no features) for `x86_64-pc-windows-msvc`; (2) confirm the `windows` 0.62 crate exposes `DXVA_PicParams_H264`, `DXVA_Slice_H264_Short`, `DXVA_Qmatrix_H264`, `DXVA_PicParams_HEVC`, `DXVA_Slice_HEVC_Short`, `DXVA_Qmatrix_HEVC` and `ID3D11VideoDevice`/`ID3D11VideoContext` under the features already enabled (else name the feature to add); (3) create a D3D11 device on the compositor's adapter, `CheckVideoDecoderFormat` for `D3D11_DECODER_PROFILE_HEVC_VLD_MAIN`/`MAIN10` and `H264_VLD_NOFGT`, on a host **without** the HEVC Video Extensions; (4) decode Task 1b's HEVC `I` fixture and compare with its committed hash.

**Go criteria:** (1)–(4) pass. If (1) fails, Batch D writes its own parsers for H.264 and HEVC only (spec §6.1) and the plan is re-estimated; if (3) shows D3D11VA HEVC is unavailable without the extensions on the tested GPUs, Owner question 2 is re-asked with that evidence.

- [ ] Run; record; **Commit** `docs(media): 6B-2 D3D11VA spike record` (TASKS.md only).

## Batch B: the portable stateless core (software)

### Task 3: The stateless decoder frame, the backend seam and its limits — tier: opus — B — hardware: software

**Depends on:** Task 1, Task 2a's go.

**Files:** Create `crates/fin-codecs/src/stateless/{mod.rs, decoder.rs, surfaces.rs, output.rs, guard.rs, recording.rs (cfg test/testing)}`, `crates/fin-codecs/src/session_decode.rs` (`DecoderSession`, Decision 9; beside `hung.rs`, sharing its clock helpers). Modify `lib.rs`, `registry.rs` (hardware decoders open inside a `DecoderSession`; software decoders unchanged), `crates/fin-core` error codes (`DECODER_HUNG`, exit 5 in `crates/fin/src/output_codes_media.rs`).

**What:** `StatelessDecoder<M: CodecMachine, B: StatelessBackend>` implementing `LocalDecoder` (send = parse + machine step; receive = output queue in presentation order; `finish` drains; `flush` drops references and surfaces' contents); the surface pool (Decision 8); `guard.rs` (limits before parsing: NAL size ≤ the sample, ≤ 16 MiB, parameter-set counts as the spec allows; `catch_unwind` around every parser call → `MEDIA_CORRUPT {reason: bitstream}`, then poisoned and rebuilt at the next keyframe, Global Constraints); `DecoderSession` (Decision 3a: the decoder built on the session thread from a `Send` factory; deadline, detach, fallback with resume from the last keyframe ≤ the wanted frame, `DECODER_HUNG`, cancel, the worker's retire flag after a hang).

**Failing tests first** (`crates/fin-codecs/tests/stateless_core.rs`, with a scripted fake machine and `RecordingBackend`): `output_in_presentation_order`, `flush_drops_references`, `finish_drains_everything`, `surfaces_bounded` (`MEDIA_LIMIT {limit: surfaces}`), `resolution_change_reallocates`, `parser_panic_is_media_corrupt` (a machine that panics), `panic_poisons_until_next_keyframe` (frames after the panic and before the next IDR are `DECODE_FAILED`; from the IDR a fresh machine decodes with ids exact), `oversized_unit_refused_before_parse`; `tests/decoder_session.rs`: `non_send_decoder_runs_on_its_thread` (an `Rc`-holding fake), `hang_falls_back_and_resumes_at_keyframe` (a fake hardware decoder that blocks in `download`, beside a fake software one: the reader gets every frame, ids exact), `second_hang_is_decoder_hung`, `hang_without_candidate_is_decoder_hung`, `cancel_within_2s` (spec §13.5: cancel while blocked in `download`), `drop_never_waits_on_a_hung_thread`, `hang_sets_retire_flag`, `software_decoders_have_no_session` (dav1d path unchanged: 6A/6B-1 suites green); `crates/fin-workers/tests/media_look.rs` `warm_worker_retired_after_decoder_hang` (a test-hooks fake decoder that hangs: the look fails over or fails typed, and the next job gets a fresh worker).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): stateless decoder core and decoder hang guard`.

### Task 3b: Header writers for tests and the encoder — tier: opus — B (parallel with 3) — hardware: software

**Depends on:** Tasks 1, 1b.

**Files:** Create `crates/fin-codecs/src/stateless/write/{mod.rs, h264_slice.rs, hevc_ps.rs, hevc_slice.rs}` (over `cros-codecs`' `nalu_writer`: the H.264 slice header with `ref_pic_list_modification`, `dec_ref_pic_marking` and MMCOs; HEVC VPS, SPS, PPS and slice segment headers with short- and long-term RPS, including inter-RPS prediction), `stateless/write/av1_obu.rs` (behind `testing`: sequence header, frame header with `show_existing_frame`, tile group OBUs), `crates/fin-codecs/src/testing/streams.rs` (builders for structural streams: headers plus placeholder slice payloads).

**What:** the writers `cros-codecs` lacks (its H.264 synthesizer writes SPS and PPS only; HEVC has none). `h264_slice.rs` is shipped code (Task 12's packed slice headers); the HEVC and AV1 writers are test-only.

**Failing tests first** (`tests/header_writers.rs`): every writer's output parses back with `cros-codecs`' parser to the same fields (`h264_slice_round_trip` across P/B slices, MMCO 1–6 and list modification; `hevc_vps_sps_pps_round_trip` Main and Main10; `hevc_slice_rps_round_trip` short, long, inter-RPS; `av1_obu_round_trip` show-existing and two tile groups); `h264_slice_matches_videotoolbox_fixture` (the writer reproduces the slice headers of Task 1b's `I-P` fixture byte for byte from their parsed fields).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): H.264 slice and HEVC header writers`.

### Task 4: The H.264 state machine — tier: opus — B — hardware: software

**Depends on:** Tasks 3, 3b.

**Files:** Create `crates/fin-codecs/src/stateless/h264/{mod.rs, poc.rs, refs.rs, mmco.rs, bump.rs, desc.rs}` (ported from `cros-codecs` 0.0.6 `decoder/stateless/h264.rs` where it applies, with attribution headers), `third_party/NOTICES` entry for the ported files.

**What:** POC types 0–2; `frame_num` gaps (non-existing frames, `gaps_in_frame_num_allowed_flag`); reference list initialisation for P and B, modification (`ref_pic_list_modification`), MMCO 1–6 and sliding window; long-term references; DPB bumping with `max_num_reorder_frames`/`max_dec_frame_buffering` (VUI) else the level limit; IDR and `no_output_of_prior_pics`; MBAFF/field pictures refused (`CODEC_UNAVAILABLE {reason: interlaced}`, Decision 5); profiles outside CB/Main/High 8-bit 4:2:0 refused (`reason: profile | bitDepth | chroma`). `desc.rs` builds `PictureDesc::H264` (SPS, PPS, the first slice header, the 16 reference slots with `frame_idx`, POCs, long-term flags).

**Failing tests first** (`tests/stateless_h264.rs`): over Task 1b's H.264 fixtures (`I`, `I-P`, `I-P-B-P`, 64×64 and 256×144): the recorded output order equals the golden's frame-id order, the per-picture reference lists equal a hand-checked table in the test (derived from the slice headers and spec clause 8.2.4), POC sequence; structural streams written in the test with Task 3b's writers (`testing::streams`): `frame_num_gap_inserts_non_existing`, `mmco5_resets_poc`, `long_term_reference_kept`, `sliding_window_evicts_oldest_short_term`, `bumping_respects_max_num_reorder`, `field_picture_refused_interlaced`, `high10_refused_bitdepth`, `idr_no_output_of_prior_pics`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): stateless H.264 state machine`.

### Task 5: The HEVC state machine — tier: opus — B (parallel with 6 after 3) — hardware: software

**Depends on:** Tasks 3, 3b.

**Files:** Create `crates/fin-codecs/src/stateless/hevc/{mod.rs, poc.rs, rps.rs, irap.rs, bump.rs, desc.rs}` (ported where it applies, attributed).

**What:** POC with `poc_msb`; short- and long-term RPS (including inter-RPS prediction) and the five RPS lists; IRAP handling (IDR, CRA, BLA; RASL skipped after a random access or BLA, `NoRaslOutputFlag`); `pic_output_flag`; bumping per `sps_max_num_reorder_pics`/`sps_max_latency_increase`/DPB size; Main and Main10 only (range extensions, SCC, multilayer refused `reason: profile`); field SEI (`field_seq_flag`) refused `interlaced`. `PictureDesc::Hevc` carries what both VA-API (`VAPictureParameterBufferHEVC`, `RefPicList`) and DXVA (`RefPicSetStCurrBefore/After/LtCurr` indices) need.

**Failing tests first** (`tests/stateless_hevc.rs`): Task 1b's HEVC fixtures (Main and Main10): order and RPS tables (hand-checked against spec clause 8.3.2); structural streams written with Task 3b's writers: `cra_start_skips_rasl`, `bla_resets_and_skips_rasl`, `long_term_rps_kept`, `inter_rps_prediction`, `main10_accepted`, `rext_refused_profile`, `field_seq_refused_interlaced`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): stateless HEVC state machine`.

### Task 6: The VP9 and AV1 state machines, and the fuzz targets — tier: opus — B (parallel with 5) — hardware: software

**Depends on:** Tasks 3, 3b.

**Files:** Create `crates/fin-codecs/src/stateless/vp9/{mod.rs, refs.rs, desc.rs}`, `stateless/av1/{mod.rs, refs.rs, tiles.rs, desc.rs}`, `crates/fin-codecs/fuzz/fuzz_targets/{stateless_h264.rs, stateless_hevc.rs, stateless_vp9.rs, stateless_av1.rs}` (parser + state machine over a `RecordingBackend`), the nightly workflow entry (pinned actions unchanged; the targets join the existing nightly job's list).

**What:** VP9: the eight reference slots and `refresh_frame_flags`, `show_existing_frame`, superframe index splitting, intra-only frames, resolution changes with reference scaling refused (`reason: refScaling`) where the driver cannot (VA-API can: the backend says); profile 0 and 2. AV1: sequence header, temporal units and OBUs, the eight-slot reference map, `show_existing_frame` with key-frame refresh, tile groups (`submit` per group), film grain params passed through (normative), `OperatingPoint` 0 only, Main profile 8/10-bit.

**Failing tests first:** `tests/stateless_vp9.rs` over the recorded libvpx `vp90-2-*` vectors used (Task 1): output order and `show_existing_frame` handling equal the vector's MD5 line count and order; `superframe_split`, `intra_only_refs`. `tests/stateless_av1.rs` over SVT-AV1 clips generated in the test (`fin-codecs::fixture`: `reference_map_follows_refresh`, `film_grain_params_passed`) and OBU streams written with Task 3b's test-only AV1 writer (`show_existing_key_refreshes`, `tile_groups_submitted_in_order` with two tile groups), since SVT-AV1 cannot be relied on to emit those; each fuzz target runs 60 s locally with `-timeout=10 -rss_limit_mb=2048` and no finding (recorded).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs`, fuzz 60 s each → PASS. **Commit** `feat(media): stateless VP9 and AV1 state machines; fuzz targets`.

## Batch C: VA-API and libvpx (Linux)

### Task 7: The libva loader, bindings and the fake driver — tier: opus — C — hardware: software

**Depends on:** Task 1.

**Files:** Create `third_party/libva-headers/` (the `va/*.h` of tag 2.24.1 and `COPYING`), `scripts/gen-va-bindings.mjs`, `scripts/check-va-bindings.mjs` (+ tests; in `pnpm gates`), `crates/fin-codecs/src/vaapi/{mod.rs, sys/mod.rs, sys/bindings.rs (generated), sys/loader.rs, sys/display.rs}`, `crates/fin-va-fake/` (test-only `cdylib`, `publish = false`, not a default member: exports the resolved `va*` symbols, a scripted driver profile from `FIN_VA_FAKE_PROFILE`, records buffers to `FIN_VA_FAKE_LOG`; Linux only). Modify `lib.rs` (`#[cfg(target_os = "linux")] pub mod vaapi;`, `unsafe` list).

**What:** `VaApi::load()` → `Result<VaApi, VaLoadError {missing: libva | libvaDrm | symbol(name) | tooOld(major, minor)}>` (`libloading` by soname; `FIN_TEST_LIBVA_DIR` in test-hooks builds only, so tests load the fake); a `Display` RAII (`vaGetDisplayDRM` on an `O_RDWR | O_CLOEXEC` render-node fd, `vaInitialize`, `vaTerminate` on drop); `vaSetErrorCallback`/`vaSetInfoCallback` routed to the worker's log at debug; `LIBVA_MESSAGING_LEVEL=0` set before load.

**Failing tests first** (`crates/fin-codecs/tests/vaapi_loader.rs`, Linux): `missing_libva_is_typed` (an empty `FIN_TEST_LIBVA_DIR`), `missing_symbol_is_typed` (fake built without `vaCreateContext`), `too_old_is_typed` (fake answers 0.39), `initialise_and_terminate_balanced`, `release_binary_links_no_libva` (the gate, also run here against the test binary's ELF); `scripts/check-va-bindings.test.mjs` `stale_bindings_fail`, `matching_bindings_pass`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs --features testing`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): libva loaded at run time, never linked`.

### Task 8: The VA-API device and surfaces — tier: opus — C — hardware: software, then `linux-va`

**Depends on:** Tasks 3, 7.

**Files:** Create `crates/fin-codecs/src/vaapi/{device.rs, caps.rs, surfaces.rs, image.rs}`.

**What:** render-node choice by the pinned adapter's PCI ids (Decision 10; `FIN_VAAPI_DEVICE` override); profile/entrypoint/attribute queries into a `VaCaps` (per codec and profile: VLD, `RTFormat` 420/420_10, max size; encode: `EncSlice`/`EncSliceLP`, rate-control modes, packed headers, max reference frames); surfaces NV12/P010 with `vaCreateSurfaces`; download (Decision 7) with the session deadline (`vaSyncSurface2` when resolved, else `vaSyncSurface` on the session thread) into `DecodedFrame` planes, stride-correct, P010 MSB-aligned as 6B-1's ingest expects.

**Failing tests first** (`tests/vaapi_device.rs`, the fake): `pinned_adapter_picks_matching_node` (two fake nodes, sysfs ids from a temp tree via a test seam), `no_match_opens_first_working_node_and_notes_it`, `vaapi_adapter_is_none_while_copy_path_is_cpu` (the registry keeps it beside a pinned dGPU), `override_wins`, `caps_from_profile_intel_like`, `caps_from_profile_amd_like`, `download_nv12_strides`, `download_p010_msb`, `sync_timeout_is_hang` (fake profile `hang`). Hardware (`#[ignore]` unless `FIN_REQUIRE_VAAPI=1`, run on each `linux-va` class): `real_device_caps_recorded` (writes the caps to the test output for Task 21).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs --features testing` → PASS; on `linux-va`: `FIN_REQUIRE_VAAPI=1 rtk cargo test -p fin-codecs vaapi_device` → PASS. **Commit** `feat(media): VA-API device on the pinned adapter`.

### Task 9: VA-API decode: H.264 and HEVC — tier: opus — C — hardware: software, then `linux-va`

**Depends on:** Tasks 4, 5, 8.

**Files:** Create `crates/fin-codecs/src/vaapi/decode/{mod.rs, h264.rs, hevc.rs}`, `crates/fin-codecs/tests/golden/va/` (buffer dumps, our own JSON). Modify `probe/linux.rs` only through Task 13 (this task registers no candidate yet).

**What:** `VaDecoderBackend: DecoderBackend` (`entry` = `vaapi`, `hw` true, `adapter` = the device's ids, `decodes` from `VaCaps`), `StatelessBackend` for VA-API: `VAPictureParameterBufferH264` + `VAIQMatrixBufferH264` + `VASliceParameterBufferH264` (with `RefPicList0/1` from the state machine) + slice data; HEVC: `VAPictureParameterBufferHEVC`, `VASliceParameterBufferHEVC` (`RefPicList`), `VAIQMatrixBufferHEVC`; `vaBeginPicture`/`vaRenderPicture`/`vaEndPicture`; buffers destroyed per picture.

**Failing tests first** (`tests/vaapi_decode.rs`, the fake): the buffers recorded for Task 1b's H.264 and HEVC fixtures equal the golden dumps (written first by hand for the IDR picture from the spec's semantics, then **re-blessed from the first hardware run that is T3-exact**, which is the only way a dump changes; `FIN_BLESS_VA=1`), `slice_data_offsets_exact` (emulation-prevention bytes kept, `slice_data_bit_offset` correct), `refs_by_surface_id`; hardware: `t3_h264_fixtures_match_golden`, `t3_hevc_fixtures_match_golden` (Task 1b's committed hashes, 64×64 and 256×144), `t3_real_footage` (`FIN_MEDIA_FIXTURES` clips with per-frame hashes; skipped with a notice when absent), `random_access_through_frame_reader` (`FrameReader` seeks to frames 0, 17, 29 of a 30-frame GOP: ids exact).

- [ ] Tests → FAIL; implement; → PASS (software); on each `linux-va` class: `FIN_REQUIRE_VAAPI=1` → PASS, dumps blessed. **Commit** `feat(media): VA-API decode of H.264 and HEVC`.

### Task 10: VA-API decode: VP9 and AV1 — tier: opus — C (parallel with 9 after 6, 8) — hardware: software, then `linux-va` (Intel Gen12+/AMD RDNA2+ for AV1)

**Depends on:** Tasks 6, 8; T3 rows also need Task 11 (libvpx).

**Files:** Create `crates/fin-codecs/src/vaapi/decode/{vp9.rs, av1.rs}`.

**What:** `VADecPictureParameterBufferVP9` + `VASliceParameterBufferVP9` (segmentation from the parser); `VADecPictureParameterBufferAV1` + `VASliceParameterBufferAV1` per tile, film grain params (driver applies them).

**Failing tests first:** fake: golden dumps for the VP9 vectors and an SVT-AV1 clip; hardware: `t3_vp9_equals_libvpx`, `t3_av1_equals_dav1d` (8-bit; 10-bit where the driver lists it), `t3_av1_film_grain_equals_dav1d` (a grain-on SVT-AV1 clip).

- [ ] Tests → FAIL; implement; → PASS (software, hardware). **Commit** `feat(media): VA-API decode of VP9 and AV1`.

### Task 11: libvpx VP9 decode on Linux — tier: opus — C (parallel with 7–10) — hardware: software

**Depends on:** Task 1.

**Files:** Create submodule `third_party/libvpx` (v1.17.0), `crates/fin-vpx-sys/{Cargo.toml, build.rs, shim/fin_vpx.c, shim/fin_vpx.h, config/<target>/{vpx_config.h, vpx_dsp_rtcd.h, vp9_rtcd.h, vpx_scale_rtcd.h}, src/lib.rs}`, `scripts/gen-vpx-config.mjs` (runs libvpx's `configure --disable-vp8 --disable-vp9-encoder --disable-examples --disable-tools --disable-docs --disable-unit-tests` in `archive/` for each shipped Linux target and copies the generated headers; a developer tool, never run by the build), `crates/fin-codecs/src/vpx/{mod.rs, ffi.rs}`; `third_party/native.json` entry. Modify `crates/fin-codecs/Cargo.toml` (Linux target block), `scripts/check-native-deps.mjs` (the new submodule), `third_party/NOTICES` (libvpx licence and `PATENTS`).

**What:** `fin-vpx-sys` compiles the VP9 decoder sources with `cc` (x86_64: nasm for its `.asm`, as dav1d and SVT-AV1 already need; aarch64: NEON C intrinsics), refusing any other libvpx version until the source lists are re-checked (as `fin-dav1d-sys`); the shim owns every libvpx struct; threads as `DecodeThreads`; `libvpx` `DecoderBackend` (`software`) for profile 0 and 2, 8/10-bit 4:2:0 (4:4:4 profiles 1/3 refused `reason: chroma`). Registered in `probe/linux.rs` by Task 13.

**Failing tests first** (`crates/fin-codecs/tests/vpx.rs`): the VP9 vectors decode to their `.md5`s; `profile1_refused_chroma`; `truncated_frame_is_decode_failed`; `threads_bit_exact_with_one` (as dav1d's suite); `seek_through_frame_reader`; WebM and MP4 VP9 fixtures (muxed in the test from the vectors' frames) decode with ids where the vector has them; a ThreadSanitizer run recorded.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs vpx`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): libvpx VP9 decode on Linux`.

### Task 12: VA-API H.264 encode for proxies — tier: opus — C — hardware: software, then `linux-va`

**Depends on:** Tasks 3b, 7, 8.

**Files:** Create `crates/fin-codecs/src/vaapi/encode/{mod.rs, params.rs, headers.rs, rc.rs, gop.rs}`. Modify `scripts/check-encoder-call-sites.mjs` (+ test: the VA-API encode primitives only in `vaapi/encode/` and `vaapi/sys/`; Global Constraints).

**What:** Decision 12: `VaEncoderBackend: EncoderBackend` (`entry` = `vaapi`, class `gpu`, `hw` true, `adapter`, `encodes(H264, High|Main)`); config with the LP entrypoint first; `VAEncSequenceParameterBufferH264`, `VAEncPictureParameterBufferH264`, `VAEncSliceParameterBufferH264`, `VAEncMiscParameterBufferRateControl`/`FrameRate`, packed SPS/PPS/slice headers through `cros-codecs`' synthesizer when `VA_ENC_PACKED_HEADER_SEQUENCE|PICTURE|SLICE` is offered; coded buffer read out to `EncodedPacket`s (Annex B → length-prefixed for MP4), `config()` = `avcC`; `hardware()` = `Some(true)`.

**Failing tests first** (`tests/vaapi_encode.rs`, the fake): `sps_pps_parse_back` (the packed headers parse with `cros-codecs`' parser to the asked profile, level, size, VUI colour tags), `gop_per_tier` (`540`: keyframe every `0.25 s` or every frame when intra-only; `1080`: ≤ 0.5 s; closed; no B), `cqp_per_tier`, `lp_entrypoint_preferred`, `driver_headers_when_packed_unsupported`, `avcc_matches_sps_pps`, `export_purpose_refused_before_open` (through `open_encoder`: `gpuForDistributed`), `hang_in_sync_restarts_with_svt` (fake `hang` profile: `EncoderSession` falls back, `Restart`); `check-encoder-call-sites.test.mjs` `va_encode_outside_allowed_files_fails`. Hardware: `proxy_floor_540_and_1080` (a proxy of the pattern clip decoded by VA-API, look vs original look: frame ids exact, PSNR ≥ 32 dB, SSIM ≥ 0.90; the QPs of Decision 12 tuned here and recorded), `speed_540_at_least_10x` (recorded; §14), `intra_only_timed`.

- [ ] Tests → FAIL; implement; → PASS (software, hardware). **Commit** `feat(media): VA-API H.264 encode for proxies`.

### Task 13: The Linux probe rows and guidance — tier: opus — C — hardware: software, then `linux-va`

**Depends on:** Tasks 9, 10, 11, 12.

**Files:** Modify `crates/fin-codecs/src/probe/linux.rs` (rewritten; ≤ 600 lines, split into `probe/linux/{mod.rs, fixtures.rs}` if needed), `probe/guidance.rs` (`Gap::LibvaMissing`, `VaDriverMissing`, `VaCodecDisabled`, `VaapiDeviceMismatch`; `LinuxDecodeLater` deleted; texts and closed codes), `crates/fin-media/src/jobs/caps.rs` (the codes in the closed enum, generated TS), `crates/fin-codecs/src/probe/fixtures/` (embedded `64x64-I.h264`, `64x64-I.h265` with their MD5s, a VP9 vector frame; licences noted in `third_party/NOTICES`). Modify `apps/finisherd/src/media/caps.ts` only if a new field needs reading (expected: none; the guidance codes flow through).

**What:** Decision 17 (also update `tests/probe.rs`, which asserts `LinuxDecodeLater` today). `backends()` on Linux: `vaapi` decoders and encoder on the chosen device (when the loader and device succeed) before `dav1d`, `libvpx`, `svt-av1`; `hw_decode` from `VaCaps`; `gaps` as Decision 17; the decode fixtures run under `DECODE_DEADLINE`; a dropped row is in `dropped` and avoided by every job (6B-1's `BackendAvoid`, unchanged); the encoder clip as 6B-1 (so `hwenc` sizes from VA-API's `sessionLimit`, and `media.proxy`/`proxy540` choose H.264 on a VA-API host with no further code).

**Failing tests first** (`crates/fin-codecs/tests/probe.rs` additions, the fake): `no_libva_reports_libva_missing_and_software_rows`, `no_driver_reports_va_driver_missing`, `stripped_driver_reports_codec_disabled` (fake profile lists VP9/AV1 but no H.264/HEVC on a vendor id that has them), `other_adapter_reported_and_vaapi_used`, `fixture_mismatch_drops_row` (fake returns wrong planes for H.264: `dropped {backend: vaapi, codec: h264, reason: failed}`), `hung_fixture_is_provisional`, `vaapi_before_software`, `h264_encoder_listed_with_session_limit`; `crates/fin-workers` `caps.rs` `linux_answer_with_vaapi_serialises` (a JSON fixture for `media-pools.test.ts`); hardware: `#[cfg(target_os = "linux")] report_matches_this_machine` (as 6B-1's macOS test: H.264/HEVC decode on `vaapi`, the encoder passing its clip, no exclusion, not provisional).

- [ ] Tests → FAIL; implement; → PASS (software, hardware). **Commit** `feat(media): VA-API and libvpx in the Linux capability probe`.

### Task 14: The worker profile for VA-API — tier: sonnet — C — hardware: software, then `linux-va`

**Depends on:** Task 13 (and Task 2a's strace record).

**Files:** Modify `crates/fin-sandbox/data/linux/gpu.txt` (Decision 18: each new row with the driver that opens it), `crates/fin-sandbox/src/linux/gpu.rs` (+ tests: the `LIBVA_DRIVERS_PATH` grants, Decision 11), `apps/finisherd/src/jobs/kinds.ts` (`FAMILY_ENV` gains `LIBVA_DRIVER_NAME`, `LIBVA_DRIVERS_PATH`, `FIN_VAAPI_DEVICE`; the `media` family's `env` declaration names them; + tests in its existing test file), `crates/fin-workers/tests/media_sandbox.rs` (VA-API rows).

**Failing tests first:** `gpu::tests::libva_drivers_path_grants_driver_files_only` (a directory with `iHD_drv_video.so`, a sub-directory and a link: only the regular `*_drv_video.so` directly inside is granted, canonical), `relative_or_missing_path_grants_nothing`, `driver_name_with_path_characters_dropped` (`LIBVA_DRIVER_NAME` of `../x`, `a/b`, 33 characters: not passed, warning logged), the kinds test "libva variables are forwarded only to media"; hardware (`FIN_REQUIRE_LANDLOCK=1 FIN_REQUIRE_VAAPI=1`): `media_sandbox.rs` `vaapi_decode_under_profile` (a confined `media.probeDeep` of an H.264 file decodes on `vaapi`), `vaapi_encode_under_profile` (a confined `media.proxy` makes an H.264 proxy), and the escape suite unchanged (7/7, plus `cannot_write_sysfs`).

- [ ] Tests → FAIL; implement; → PASS (software, hardware, per GPU class). **Commit** `feat(sandbox): VA-API rows of the worker profile`.

## Batch D: D3D11VA (Windows)

### Task 15: The D3D11 video device on the compositor's adapter — tier: opus — D — hardware: `windows-gpu`

**Depends on:** Task 3, Task 2b's go, **6B-1 Task 6** (its D3D11 device and `AdapterBinding` by LUID) and the Windows half of 6B-1 Task 8 (`probe/mf.rs`).

**Files:** Create `crates/fin-codecs/src/d3d11va/{mod.rs, sys/mod.rs, sys/device.rs, caps.rs, surfaces.rs, staging.rs}`. Modify `lib.rs` (`#[cfg(windows)] pub mod d3d11va;`, `unsafe` list), the workspace `windows` features if Task 2b named one.

**What:** `ID3D11VideoDevice` from the device on the pinned adapter (6B-1 Task 6's, `D3D11_CREATE_DEVICE_VIDEO_SUPPORT`, multithread-protected), `GetVideoDecoderProfile*`/`CheckVideoDecoderFormat` into `D3dCaps` (H.264 `VLD_NOFGT`, HEVC `VLD_MAIN`/`MAIN10`; NV12/P010; `GetVideoDecoderConfig` with `ConfigBitstreamRaw` 1 or 2 noted), the output texture array (Decision 8 sizes), staging copy and `Map` into `DecodedFrame` (Decision 7) under the session deadline.

**Failing tests first** (`crates/fin-codecs/tests/d3d11va_device.rs`, `#[cfg(windows)]`, `FIN_REQUIRE_D3D11VA=1` to fail instead of skip): `device_on_pinned_adapter` (LUID equals the compositor's), `caps_listed` (recorded for Task 21), `staging_nv12_strides`, `staging_p010_msb`, `warp_has_no_video_decoder_skips_with_notice` (WARP lists no profile: the backend is absent, no error).

- [ ] Tests → FAIL; implement; → PASS on `windows-gpu`. **Commit** `feat(media): D3D11 video device on the pinned adapter`.

### Task 16: D3D11VA decode: H.264 and HEVC — tier: opus — D — hardware: software (the neutral mapping), then `windows-gpu`

**Depends on:** Tasks 4, 5, 15.

**Files:** Create `crates/fin-codecs/src/stateless/dxva_map/{mod.rs, h264.rs, hevc.rs}` (**portable**: maps `PictureDesc` to plain-Rust mirrors of the DXVA fields Finisher fills, `DxvaH264Pic`, `DxvaHevcPic`, slice shorts, quant matrices, as data; tested on Linux), `crates/fin-codecs/src/d3d11va/decode/{mod.rs, h264.rs, hevc.rs}` (Windows: copies the mirrors into the `windows` crate's `DXVA_PicParams_*` structs, `DecoderBeginFrame`/`GetDecoderBuffer`/`SubmitDecoderBuffers`/`DecoderEndFrame`, status reports when the driver offers them).

**What:** reference surfaces by output-array index (`RefFrameList`, `FrameNumList`/`POC` lists; HEVC `RefPicList`, `RefPicSetStCurrBefore/After/LtCurr`), `StatusReportFeedbackNumber`, short slice format (`DXVA_Slice_*_Short`) only, with `ConfigBitstreamRaw` accordingly; `D3d11vaDecoderBackend: DecoderBackend` (`entry` = `d3d11va`, `hw` true, `adapter`).

**Failing tests first:** Linux: `crates/fin-codecs/tests/dxva_map.rs` (the IDR and P pictures of Task 1b's H.264 and HEVC fixtures map to hand-checked field tables from the DXVA specifications' semantics; `ref_indices_follow_output_array`, `hevc_rps_lists_from_machine`); Windows hardware: `t3_hevc_fixtures_match_golden`, `t3_h264_fixtures_match_golden`, `t3_hevc_main10_fixture` (Task 1b), `t3_real_footage` (`FIN_MEDIA_FIXTURES`), `random_access_through_frame_reader`, `hevc_without_extensions_decodes` (on the host without the HEVC Video Extensions).

- [ ] Tests → FAIL; implement; → PASS (Linux, then `windows-gpu`). **Commit** `feat(media): D3D11VA decode of H.264 and HEVC`.

### Task 17: D3D11VA in the Windows probe — tier: opus — D — hardware: `windows-gpu`

**Depends on:** Task 16.

**Files:** Modify `crates/fin-codecs/src/probe/mf.rs` (created by 6B-1; `d3d11va` decoders after `mf-hw`, Decision 6), `probe/guidance.rs` (`HevcExtensions` text: "HEVC decodes through D3D11VA; the HEVC Video Extensions add hardware encode-side support and MF's own path" only when D3D11VA serves HEVC, else the 6B-1 text; `MediaFeaturePack` likewise for H.264).

**Failing tests first** (`tests/probe.rs`, `#[cfg(windows)]`): `hevc_without_extensions_served_by_d3d11va` (the hook that hides MF's HEVC decoder, from 6B-1 Task 7), `d3d11va_fixture_mismatch_drops_row`, `mf_first_when_both`, `report_matches_this_machine` extended.

- [ ] Tests → FAIL; implement; → PASS on `windows-gpu`. **Commit** `feat(media): D3D11VA in the Windows capability probe`.

## Batch E: `media.frames` (software)

### Task 18: The frame feed: types, recipe and the CPU pixel path — tier: opus — E — hardware: software

**Depends on:** Task 1.

**Files:** Create `crates/fin-media/src/jobs/frames.rs`, `crates/fin-media/src/frames/{mod.rs, downscale.rs, convert.rs, tonemap.rs, index_bin.rs}`, `crates/fin-media/tests/frames.rs`, `crates/fin-media/tests/golden/frames.json` (T0 hashes). Modify `crates/fin-media/src/cache.rs` (`FRAMES` recipe v1 in `RECIPES`), `crates/fin-media/src/jobs/mod.rs`, `crates/fin-store/examples/export_schema.rs`, generated TS.

**What:** Decisions 13 and 15: target size (exact integer maths, display aspect and rotation, even, never upscaled, ≥ 16), area-average downscale in integer fixed point per plane, the matrix and transfer to sRGB BT.709 full range, `gray8`, the HDR operator ported from Task 10's shader (`fin-compositor`'s WGSL is the definition; the port is checked against the CPU reference compositor's tone map within T1 and pinned by its own T0 hashes); `index.bin` v1 encode/decode; the sampling (`times`, `stride`, `rate`) through `frame_at`.

**Failing tests first** (`fin-media`; plus `crates/fin-compositor/tests/frames_tonemap.rs` `port_within_t1_of_reference`, where both sides are reachable): `target_size_rules` (portrait, 90°, anamorphic, a source smaller than `maxSide`), `downscale_bit_exact_golden` (T0, also under `wasm32-wasip1` as 6A's goldens), `rgb8_bt709_golden`, `gray8_from_rgb8`, `bt601_and_bt2020_tags_respected`, `hdr_pq_and_hlg_tonemap_golden` (T0 of the port), `index_bin_round_trip`, `index_bin_refuses_bad_magic`, `stride_and_rate_through_frame_at` (VFR with midpoint ties), `limits_refused` (`frameFeedBytes`, `frameFeedFrames`), `key_includes_decoder_class_and_params`, `no_platform_float_calls` (`scripts/check-eval-floats.mjs` gains `fin-media/src/frames/`).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media`, `rtk pnpm --filter @finisher/core-types generate`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): frame feed recipe and deterministic pixel path`.

### Task 19: The `media.frames` kind, commit and RPC — tier: opus — E — hardware: software

**Depends on:** Task 18.

**Files:** Create `crates/fin-workers/src/media/frames.rs` (+ `frames_tests.rs`), `crates/fin-workers/tests/media_frames.rs`, `apps/finisherd/src/jobs/kinds/media.frames.ts`, `apps/finisherd/src/media/frames.ts`, `apps/finisherd/test/media-frames.test.ts`, `packages/contracts/src/media-frames.ts`. Modify `crates/fin-workers/src/media/mod.rs` (dispatch), `apps/finisherd/src/media/wiring.ts`, `apps/finisherd/src/media/avoid.ts` (the kind sends `extra.avoid`), the 7C `KindSpec.reads` (the source file only).

**What:** Decision 16: the worker opens the original (no-follow opener, avoid set), decodes in presentation order with `FrameReader` (seeking only when the next wanted frame is past the next keyframe), writes chunks with `create_output`, one `item` per chunk, `index.bin` and `meta.json` last; the host's commit, `serve`, pin; the RPC cache-first (a hit answers without a job), `wait` as `media.proxy`'s; `job.done.media` filled (`frames`, `backend`, `hw`).

**Failing tests first:** `media_frames.rs` `feed_frame_ids_exact` (an SVT-AV1 frame-id clip at a stride: each feed frame's id read back at feed size equals `frame_at`'s), `feed_depends_only_on_planes_and_tags` (the same `DecodedFrame`s handed out by two fake backends of different names and classes give byte-identical chunks; only `meta.json`'s decoder differs), `crash_in_chunk_retries_only_that_chunk` (5C's test hooks kill the worker after item 2: finished chunks kept, the third retried, final bytes equal an uninterrupted run), `original_missing_is_originals_missing`, `under_landlock_reads_only_its_source` (escape suite row); `media-frames.test.ts` "cache hit answers without a job", "dedupe by key joins a running job", "pools follow the report's first decoder", "reach: another project's asset is NOT_FOUND", "meta and files are checked at commit".

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-workers`, `rtk pnpm --filter finisherd test` → PASS. **Commit** `feat(media): media.frames analysis frame feeds`.

## Batch F: diagnostics, e2e, validation and docs

### Task 20: Diagnostics and e2e — tier: sonnet — F — hardware: software (hardware rows on hosts)

**Depends on:** Tasks 13, 19 (17 for the Windows rows).

**Files:** Modify `crates/fin-workers/src/media/diag.rs` (`render.stats` decode rows for `vaapi`, `libvpx`, `d3d11va`), `scripts/e2e/proxy.mjs` + `proxy-lib.mjs` (on Linux, the H.264 file is **decoded** when the report lists `vaapi` for H.264, else still `CODEC_UNAVAILABLE` with the new guidance code; with `FIN_REQUIRE_PLATFORM_CODECS=1` the VA-API rows must run), create `scripts/e2e/frames.mjs` (a `media.frames` feed of the e2e clip at a stride and at times, fetched through `media.url`, ids checked; a cache hit the second time).

**Failing tests first:** `pnpm test:gates` `proxy-lib` cases `linux_h264_decodes_when_vaapi_listed`, `linux_guidance_code_when_not`; `frames-lib` cases; `diag_test.rs` `stateless_backends_named_in_render_stats`.

- [ ] Tests → FAIL; implement; `rtk pnpm e2e` → PASS (software rows; VA-API rows on `linux-va`). **Commit** `test(media): 6B-2 diagnostics and e2e`.

### Task 21: Cross-platform validation — tier: opus — F — hardware: every host class below

**Depends on:** Tasks 1–20 (Batch D rows when D lands).

Each row on a **Linux x64 Intel iGPU host** (Gen9–11 and Gen12+ if at hand; `iHD`), a **macOS arm64 host** (VideoToolbox reference decodes), a **Linux x64 AMD GPU host** (RDNA2+; Mesa `radeonsi`), a **Linux host without libva** and one **with a codec-stripped Mesa** (a container or VM is enough for these two), **Windows 11 x64** with a discrete GPU **without the HEVC Video Extensions**, and the software adapters. Numbers go to `archive/sp6/6b2-validation.md` by role; durable conclusions to spec §28 (Task 22). 6B-2 is done when every row passes or has an accepted, recorded exception.

- [ ] 1. Full suites green on each host (`FIN_REQUIRE_SERVER=1 cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e`), with `FIN_REQUIRE_VAAPI=1` / `FIN_REQUIRE_D3D11VA=1` / `FIN_REQUIRE_PLATFORM_CODECS=1` where the host has them.
- [ ] 2. T3: per-fixture YUV hashes of H.264, HEVC, VP9 and AV1 fixtures agree between VA-API (each driver), D3D11VA, VideoToolbox, libvpx and dav1d; a backend that differs is dropped by the probe and recorded. **10-bit rows** (HEVC Main10, AV1 10-bit, VP9 profile 2: P010 from VA-API, D3D11VA, VideoToolbox, dav1d, libvpx): recorded; where they agree, Decision 13's byte-identity covers 10-bit and HDR feeds, else the spec records it as 8-bit only.
- [ ] 3. VA-API H.264 proxies: the proxy floor and speed (§14: `540` ≥ 10× real time; record `1080`), the QPs of Decision 12 confirmed or retuned, `intraOnly`/`intraFps`, `sessionLimit` and `hwenc` per driver.
- [ ] 4. Decode throughput: 1080p and 2160p H.264/HEVC through VA-API and D3D11VA vs dav1d/libvpx for AV1/VP9 (record; no budget row exists).
- [ ] 5. `DECODER_HUNG` and `ENCODER_HUNG` on real hardware: a GPU reset during decode (`echo 1 > /sys/kernel/debug/dri/<n>/i915_wedged` or the AMD equivalent, root on the validation host only) falls back or fails typed; nothing hangs past the deadline.
- [ ] 6. Capability reports per host (codes only): `libvaMissing`, `vaDriverMissing`, `vaCodecDisabled`, `vaapiOtherAdapter` (an iGPU+dGPU host if at hand), HEVC on Windows without the extensions served by D3D11VA.
- [ ] 7. The worker profile with VA-API on each GPU class: decode and encode under Landlock, the strace-justified rows, the escape suite; a cold `fin look` of an H.264 original under the profile within the cold budget.
- [ ] 8. `media.frames`: a 10-minute 1080p clip at `maxSide` 256 every frame, time and size recorded; byte-identical feeds on the Linux and Windows hosts for the same AV1 file (dav1d) and for the same H.264 file (VA-API vs D3D11VA), which is what Decision 13 promises.
- [ ] 9. Fuzz: each stateless target 3 × 60 s and one nightly run, no finding.

- [ ] Run; record; **Commit** `docs(media): 6B-2 validation record`.

### Task 22: Spec as built, architecture pointer, notices and tracker — tier: sonnet — F — hardware: software

**Depends on:** Task 21 (or its accepted exceptions).

**Files:** Modify `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (a new "Sub-batch 6B-2 as built" section at the next free number and revision; §6.1, §6.2, §6.4, §6.6 (plan written before the spike: Batches B–F provisional), §3.3 (`media.frames` pools and a cache entry instead of a ring) and §3.4 (the ring is 8D's delivery), §7.2, §13.3 (committed own H.264/HEVC fixtures), §17, §18 as-built notes; the §16 rows for `cros-codecs` (parsers only), `cros-libva` (not used), libva headers, libvpx), `docs/specs/2026-11-01-finisher-architecture-design.md` (§27 pointer), `third_party/NOTICES`, `TASKS.md`.

- [ ] Docs only; `rtk node scripts/gates.mjs` → PASS. **Commit** `docs(media): 6B-2 as built`.

## Needs hardware (recorded, not built blind)

| Task | Software half (CI) | Hardware half |
|---|---|---|
| 2a | — | `linux-va`: the go/no-go for Batches B–C |
| 2b | the featureless `cros-codecs` check could run on any Windows build host | `windows-gpu`: the go/no-go for Batch D |
| 3–7, 11, 18–19 | all | none |
| 8–10, 12–14 | the fake libva: every buffer, every error path | `linux-va`: real drivers, T3, speed, strace |
| 15, 17 | none | `windows-gpu` |
| 16 | the DXVA field mapping | `windows-gpu`: real decode, T3 |
| 20 | software rows | VA-API e2e rows |
| 21 | — | every host class |

## Owner questions

Each has a recommended default (the first option); the plan uses it until the owner answers, and each default sits in one named place.

**1. How Finisher gets stateless decoding out of `cros-codecs`.** `cros-codecs` 0.0.6 (BSD-3-Clause, the newest release, of 2025-06-18; the repository has been nearly idle since March 2025) has three layers: bitstream parsers (portable, no dependencies), stateless decoder state machines (Unix-only: they use file descriptors, epoll and eventfd, and the feature that enables them also links libgbm), and a VA-API backend that goes through `cros-libva`, which links libva at build time. Spec §6.1 requires run-time libva and a D3D11VA backend on Windows, so the second and third layers cannot be used as published. *Where:* Decisions 1–2, Tasks 3–6.
- **(a, recommended)** Use the parsers only and write Finisher's own portable state machines, ported from `cros-codecs`' logic with attribution, shared by VA-API and D3D11VA. Costs about 4 opus tasks of careful porting and testing; gains one reference implementation for both APIs, no fork to maintain and no Unix-only or libgbm dependency. If `cros-codecs` stays idle, Finisher owns the logic either way.
- (b) Maintain forks of `cros-codecs` (state machines made portable, libgbm made optional) and `cros-libva` (FFI resolved with `libloading`), published from Finisher's Git server and pinned by commit. Less code to write now; two forks to rebase forever, and upstream's ChromeOS-first design (its `VideoFrame`, its threading) stays in the hot path.
- (c) Use `cros-codecs`' own VA-API backend on Linux through a `cros-libva` fork with run-time loading (keeping the libgbm link), and write only the D3D11VA side. Fastest on Linux; two different reference implementations, and the binary then needs libgbm to start, which weakens the "starts on any machine" promise.

**2. How much D3D11VA to build on Windows.** Media Foundation already decodes H.264 everywhere except N editions without the Media Feature Pack, and HEVC only with the HEVC Video Extensions (a paid Store item on many machines). D3D11VA is the stateless route that works without them; the spec puts it in 6B-2 for HEVC, with H.264 as a possibility. Spec §6.2's Windows table also lists D3D11VA for AV1 and VP9, but §6.1 sends those through MF (and dav1d decodes AV1 anyway); this plan follows §6.1 and Task 22 corrects the table. Proxies already remove most gaps for editing (a machine that cannot decode an original also cannot make its proxy, though). *Where:* Decision 6, Tasks 15–17.
- **(a, recommended)** HEVC Main/Main10 and H.264 through D3D11VA, after MF in the candidate order. The H.264 path reuses the same state machine and the same Windows code, so it costs one extra parameter-mapping file and covers N editions; HEVC is the main reason.
- (b) HEVC only. Slightly less Windows code and testing; N editions keep "install the Media Feature Pack" guidance for H.264.
- (c) Cut D3D11VA from v1 and keep the guidance ("install the HEVC Video Extensions"). Removes Batch D; Windows users with iPhone HEVC footage and no extensions cannot import it.

**3. What happens when a hardware decoder hangs.** 6B-1 built a hang guard for encoders (`ENCODER_HUNG`: a deadline per call, then the next encoder) but none for decoders, because until now every decoder was software or VideoToolbox. VA-API and D3D11VA wait on the GPU; a driver bug or a GPU reset can block a call for a long time. Without a guard the worker's other threads keep 5C's liveness beat going, so the job just stalls until its timeout. *Where:* Decision 9, Task 3.
- **(a, recommended)** A decoder hang guard like the encoder's: per-call deadline `max(2 s, 120 frame durations)`, fall back to the next decoder (software for AV1 and VP9) and resume from the last keyframe; a second hang, or none left (H.264, HEVC), is a new error `DECODER_HUNG` (exit 5). Costs one new code and one session type; jobs fail fast and say why.
- (b) No guard; rely on 5C's job timeouts and `JOB_STALLED`. No new code; a hung driver costs the whole job timeout and the error does not name the decoder.
- (c) Guard without fallback: a hang is always `DECODER_HUNG`. Simpler (no resume); AV1/VP9 jobs fail where software could have finished them.

**4. Which codecs VA-API serves.** The spec asks for VA-API decode and "VA-API encode for proxies only"; it does not say which encode codecs. Proxies are H.264 where a hardware encoder exists, else SVT-AV1 (spec §7.1). Recent Intel (Arc, Meteor Lake and later) and AMD (RDNA3 and later) GPUs also encode AV1 in hardware, and all four decode codecs have value (H.264/HEVC have no software decoder at all; VP9/AV1 do). *Where:* Decision 5, Tasks 9, 10, 12.
- **(a, recommended)** Decode H.264, HEVC, VP9 and AV1; encode H.264 only. Matches the proxy rule as written and macOS's behaviour; one encoder to tune and validate; AV1 proxies stay SVT-AV1.
- (b) Also encode AV1 proxies through VA-API where the GPU can. Faster AV1 proxies on new GPUs; a second encoder to build, tune and validate, and the proxy-codec rule would need a "hardware AV1 before software" row.
- (c) Decode only H.264 and HEVC (leave VP9 and AV1 to libvpx and dav1d). Saves Task 10; costs CPU on 4K AV1/VP9 footage.

**5. Whether analysis frame feeds are byte-identical across machines.** `media.frames` downscales decoded video for sub-project 8's analyzers (scene detection, embeddings, reframing). Sub-project 8 plans bit-exact detectors, so identical feeds give identical analysis results on every OS. The GPU path the compositor uses is fast but differs slightly between GPUs (within T1), which would make feeds, and therefore analysis results, machine-dependent and would force the GPU into the cache key. *Where:* Decision 13, Task 18.
- **(a, recommended)** Compute feeds on the CPU with fixed-order integer maths (and a scalar port of the HDR tone map). Byte-identical on every OS and GPU given exact decoding; about 1 ms a 1080p frame at 256 px, so a 10-minute clip at every frame costs about 20 s of CPU.
- (b) Use the GPU scale and put the adapter in the cache key. Faster for large feeds (512 px and above); analysis results can differ between machines, and a feed made on one machine is not reused on another.

**6. Whether a frame feed may come from a proxy.** A feed made from the original is exact and keyed by the original's decoder class; a feed made from the `540` proxy would work while the original is offline (an unplugged library drive) and decode faster, but its pixels are the proxy's lossy re-encode, so analyses keyed on it would differ from those made from the original. *Where:* Decision 14, Task 19.
- **(a, recommended)** Originals only; an offline original is `ORIGINALS_MISSING` and the analysis waits. One kind of feed per source, analysis never silently based on a lossy copy.
- (b) Originals first, the `540` proxy when the original is offline, with `source: proxy` in the key and the result, so analyzers can tell. Analysis works offline; two feeds (and two analyses) can exist per asset, and sub-project 8 must decide which one wins.

**7. Landing order and the hosts.** Owner decision 8 asks every 6B merge to be green on all three OSes. 6B-2's Linux half (VA-API, libvpx, `media.frames`) needs a Linux machine with an Intel or AMD GPU and its VA-API driver; none of the hosts that built 6B-1 had one (6B-1's Linux validation ran on a VM without a GPU). The Windows half needs a Windows 11 GPU host without the HEVC Video Extensions, and it also waits for 6B-1's own Windows tasks (6–8). *Where:* "Batches".
- **(a, recommended)** Land the Linux batches as soon as their software half is green and the hardware half has passed on one Linux GPU host (an Intel Gen12 iGPU preferred; AMD next), as 6B-1, 6C–6F did; Batch D lands from the Windows host after 6B-1's Windows tasks; Task 21 records the remaining rows. Needs you to provide (or name) one Linux GPU host now and the Windows host later.
- (b) Hold every 6B-2 merge until the Linux GPU host, the AMD host and the Windows host have all run it. Strictly decision 8; Batch C waits on hardware you may not have soon, and the Linux software work sits unmerged.
- (c) Land the software-provable tasks (Batches B, E and the fake-driver halves of C) now and hold only the hardware-dependent registration (Task 13's probe rows) until a GPU host has run them. Merges early with no hardware claim; VA-API stays invisible to users until the host runs.

**8. Using VA-API on another GPU than the compositor's.** The compositor draws on one pinned GPU (6D's adapter pin). On a Linux machine with an Intel iGPU and an NVIDIA dGPU, the pin is usually the NVIDIA card, which has no VA-API (NVIDIA's decoder is 6G). Until 6G every decoded frame is copied through the CPU anyway, so decoding on the Intel iGPU and compositing on the NVIDIA card is correct, just one more copy than ideal. *Where:* Decision 10, Tasks 8, 13.
- **(a, recommended)** Use VA-API on the pinned GPU when it has a driver, else on the first GPU that has one, and note it in the capability report. Such machines then decode H.264 and HEVC at all; nothing changes when 6G adds zero-copy, except that the rule is revisited.
- (b) Use VA-API only on the pinned GPU; otherwise report a mismatch and decode nothing there. Keeps decode and composite on one GPU; an iGPU + NVIDIA machine has no H.264 or HEVC until 6G.

**9. Interlaced H.264 and HEVC.** Older camcorders (AVCHD 1080i) and broadcast material are interlaced. Finisher's compositor has no deinterlacer, the spec's 6B-2 row does not mention interlacing, and on Linux there is no other H.264 decoder to fall back to. VA-API itself can decode field pictures, so supporting them is a question of reference handling (field pairs) plus a deinterlacing step that does not exist yet. *Where:* Decision 5, Tasks 4, 5.
- **(a, recommended)** Refuse interlaced streams on the stateless backends with `CODEC_UNAVAILABLE {reason: interlaced}` and codec-plugin guidance, and plan field decode plus a deinterlacer as a later batch. Keeps 6B-2 to progressive video, which is what phones and current cameras record.
- (b) Decode field pictures and weave the two fields into frames in 6B-2. Interlaced footage imports; combing artefacts are visible on motion until a real deinterlacer exists, and the field reference logic adds about one opus task to Tasks 4–5 and the hardware rows.

## Review fixes

Reviewer: a fresh Claude Opus 5.5 (codex-o was out of usage until 2026-11-22), on `2c85cc3a`. Every finding was checked against the code and the `cros-codecs` 0.0.6 source before it was taken.
- **B1** `cros-codecs`' H.264 synthesizer writes SPS and PPS only, and HEVC has none: new Task 3b (Finisher's H.264 slice-header writer, shipped; HEVC and AV1 header writers, test-only); Tasks 4, 5, 6 and 12 depend on it; Decision 12 and the architecture say so.
- **B2** the parser's `Rc<Sps>` and the DPB's `Rc<RefCell<…>>` are `!Send`: Decision 3a (the decoder is built and kept on the `DecoderSession` thread; the session is the `Send` `VideoDecoder`), the frozen interfaces, Task 2a step 3 and Task 3's tests.
- **B3** the `64x64-*` H.264/HEVC streams have no stated source in `cros-codecs`' READMEs: none of its H.264/HEVC streams is used; Task 1b makes Finisher's own fixtures with VideoToolbox and commits them with per-frame hashes (Decision 19); structural streams are written by the tests.
- **Should-fix:** Batches B–F provisional until the spikes' go (spec §6.6 deviation); Decision 10 reversed into Owner question 8 (VA-API may decode on another GPU while the copy path is CPU, with the adapter `None` for the registry's filter); Task 19's VP9/AV1 equality test replaced by a planes-only test; 10-bit byte-identity made conditional on Task 21's 10-bit T3 rows; the tone-map source named as 6B-1 Task 10's and its T1 test moved to `fin-compositor`; no `set_var` in the worker (libva callbacks instead); `FAMILY_ENV` path corrected (`jobs/kinds.ts`) and `LIBVA_DRIVER_NAME` validated; warm workers retired after a decoder hang, cancel within 2 s, `vaSyncSurface2` dated to VA-API 1.9; `fin-va-fake` build mechanism and gate; T3 hashes committed; AV1 structural cases from a test-written OBU stream; interlacing made Owner question 9; the §3.3/§3.4 deviations recorded for Task 22; parser panics poison the decoder, fuzz with time and RSS limits; file-size facts corrected. **Optional taken:** 256×144 probe fixtures (AMD minimum sizes), the tag fallback rule, Q2's AV1/VP9 note.
