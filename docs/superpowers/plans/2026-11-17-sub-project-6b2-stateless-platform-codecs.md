# Sub-project 6B-2: Stateless platform codecs — Implementation Plan (revision 5)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the stateless state machines, the DXVA parameter filling, reference-surface management, the frame feed's GPU path and key, the probe rows, every T3 suite), `sonnet` for plumbing (tracker, gates, the vendored copy, guidance, sandbox rows, e2e, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** Each task also names the **hardware** it needs: `software` (any Linux x86_64 host, CI, or a Windows build with no GPU video) or `win-gpu` (the Windows GPU bench, an AMD RDNA4 dGPU, reached through the existing bench access; see "Hardware"). A task marked with hardware is never built blind: its software half lands first, its hardware half on the bench.

**Revision 5 (2026-11-18)** applies Task 4's hardware spike (go: every VP9 vector and AV1 clip bit-exact through D3D11VA on both AMD adapters, also under the AppContainer worker profile): VP9 `interp_filter` and `use_prev_frame_mvs` rules (Tasks 6, 12), no extra surface for AV1 grain and no reallocation on a size decrease (Decision 8), a `!Send` marker and decoder-config choice (Task 11), WARP as the no-DXVA host (Tasks 13, 18), no new sandbox grant (Task 14). See "Revision 5: hardware spike refinements".

**Revision 4 (2026-11-18)** applies Task 3's software spike (go on all three criteria, no decision contradicted): the `PictureDesc` payloads carry per-slot reference sizes and VP9's `use_prev_frame_mvs` (Frozen interfaces), framing checks before the parsers and three recorded patches to the trimmed copy (Task 5), testing-only SVT-AV1 10-bit and grain knobs (Task 7), and the bench checks Task 3 could not make (Task 4). See "Revision 4: spike refinements" below.

**Revision 3 (2026-11-18)** applies the owner's answers of 2026-11-17 to revision 2's five questions (OD10–OD14) and the owner's decision of 2026-11-18 09:15 CET (OD15): **Linux VA-API is deferred** to Gitea issue **#18** (label `MEDIAIO`), and 6B-2 builds the **Windows D3D11VA path** for VP9 and AV1 plus everything software can prove. Revision 2 (`54295682`, `85fffb08`, `e9e943f7`) planned VA-API decode and AV1 encode on Linux and cut D3D11VA; its VA-API tasks are kept as design under "Deferred: Linux VA-API" (full text at `e9e943f7`). Revision 1 (`2c85cc3a`, `8c13da3c`) planned H.264/HEVC, which the owner's royalty-free rule removed.

**Goal:** the royalty-free stateless hardware decoders that 6B-1 left out (spec §6.1, §6.2, §6.6, §19 row 6B-2, as narrowed by the owner), and the analysis frame feed. After 6B-2:
- **Windows decodes VP9 and AV1 through D3D11VA** on the compositor's adapter, with Finisher's own reference logic, proven T3 against libvpx's vector hashes and dav1d, **without needing Microsoft's Store codec extensions** where the GPU has the DXVA profile;
- **Linux decodes VP9 in software through libvpx** (6B-1 plan Decision 16) and AV1 through dav1d as today, so VP9 and AV1 always decode on Linux; **Linux hardware decode and encode wait for issue #18**;
- **H.264 and HEVC get no Finisher code at all.** They stay on the OS decoders (VideoToolbox; Media Foundation). On Linux they decode only through a user-installed codec plugin (8H), and the capability report says so;
- **proxy encoding is unchanged:** no hardware AV1 proxy encoder in 6B-2 (the VA-API one is deferred with #18; D3D11 has no encode API);
- **`media.frames`** (spec §3.3, §7.2 `frames` recipe, pl §5) makes analysis frame feeds (`rgb8` or `gray8`, at `maxSide`, at times or a stride) into the media cache on the **GPU**, keyed by the GPU's identity, an `item` per chunk, for sub-project 8's analyzers (the plugin host call that copies a feed into a plugin's `in/` ring is 8D's, as `media.pcm` was 8C's).

**Spec:** `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (*spec §n*): §3.2 item 6 (items), **§3.3** (`media.frames` row), §3.4 (rings, the 256 MiB cap), **§3.5 and §3.5.1** (the worker profiles, as built by 7C and 6B-1), §5.2 (adapter pin), §5.4 (zero-copy is 6G), **§6.1, §6.2, §6.4 (libvpx row), §6.6**, §7.1 (proxy rules), §7.2 (`frames` recipe), §10.1 (tone mapping), §13.1–13.3 and **§13.5** (codec conformance), §15, **§16.4** (patents), §17, §18 (`stateless` backend), §19, **§26** (6B-1 as built). Where this plan and the spec disagree, the owner's decisions win and Task 19 corrects the spec.

**Depends on (spec §19):** 6B-1 as built, **including its Windows Media Foundation code** (`fin-codecs::mf`, `probe/mf.rs`; Tasks 6–8's Windows halves, landed or in flight on the 6B-1 branches): the D3D11VA device reuses `mf::sys::d3d`'s adapter choice and device creation. Batches A (1–3), B, C and E start now; Batch W's software halves after Task 3; its hardware halves after Task 4 on the Windows GPU bench.

**Provisional after Batch A (deviation from spec §6.6).** Spec §6.6 says 6B-2's first task is a spike "before the rest is planned". Batches B, W and F are written now but stay **provisional until Task 3 (software spike) and, for Batch W's hardware halves, Task 4 (Windows hardware spike) record their go**: a spike result that contradicts a decision here (the trimmed parsers, the thread model of Decision 3a, the DXVA mapping of Decision 7) is written into this plan as a revision before the affected batch starts. Batches C and E do not depend on the spikes. Task 19 records the deviation in spec §6.6.

**Builds on, as built** (read at integration `home/sp4c-edit-breadth` `e324c269`, 2026-11-18):
- `fin-media::backend` (`backend.rs`): `VendorClass {Os, Gpu, Software, Plugin}`, `EncodePurpose`, `encoder_allowed(class, codec, purpose)`, `BACKENDS` (`videotoolbox`, `mf-ms`, `mf-hw`, `dav1d`, `svt-av1`; the doc comment reserves `vaapi`, `libvpx`).
- `fin-codecs`: `VideoDecoder`, `VideoEncoder` (`traits.rs`); `DecoderBackend`/`EncoderBackend`, `ProbeResult {preferring, avoiding}`, `open_decoder` (`registry.rs`: hardware first, then class order, same adapter, policy-filtered); `EncoderSession` with `ENCODER_HUNG` (`hung.rs`); `probe/{mod, clip, guidance, apple, linux, mf, owed}.rs` (`DECODE_DEADLINE` 4 s; one-frame decode fixtures; `excluded`, `dropped`, `provisional`); `Gap` (`guidance.rs`: `LinuxDecodeLater` = `laterBatch` 6B-2 for H.264, HEVC and VP9 on Linux; `Av1Extension`; `HevcExtensions`; `LtscStoreCodecs`; `GpuDriverDecode`; …); `FrameReader`.
- **`fin-codecs::mf`** (Windows): `mf::adapter(luid) -> Option<AdapterBinding>` (`mod.rs:362`), `mf::sys::d3d::{adapters, adapter, device_on}` (DXGI enumeration by LUID; `D3D11CreateDevice` with `D3D11_CREATE_DEVICE_VIDEO_SUPPORT` on the chosen adapter), `mf::sys::device_lost(hr)`, `mf/dxva.rs` (`hardware_decode`: the adapter's DXVA decoder profiles as the probe's hardware-decode answer, including the VP9 profile 0 / 10-bit profile 2 GUIDs). `probe/mf.rs`: Microsoft's decoder MFTs (`mf-ms`) before dav1d; the vendor's H.264 MFT (`mf-hw`) and `mf-ms` H.264 before SVT-AV1.
- `fin-workers` `media/`: `proxy.rs`, **`scale.rs`** (`Compositor::scale_nv12`, the compositor's colour path into NV12: the GPU path the frame feed extends), `pcm.rs` (the chunked-entry precedent), `caps.rs`; `finisherd` `jobs/kinds/media.proxy.ts`, `media/caps.ts`, `media/avoid.ts`.
- `fin-media::jobs::look::GpuAdapter {backend, device_type, name, vendor, device, driver_major, software, driver_id: Option<String>, …}` and `fin_compositor::device::driver_id(driver, driver_info)` (`device.rs:106`): the frame feed's GPU identity reuses them (Decision 14).
- `fin-sandbox`: Windows AppContainer worker profile (`src/windows/{appcontainer, capability, grants, job_grants}.rs`), Linux `data/linux/gpu.txt`.
- `third_party/runtime.json`, `scripts/check-runtime-libs.mjs`, `check-native-deps.mjs` (`DEV_ONLY` at line 27), `check-notices.mjs`, `check-encoder-call-sites.mjs`, `check-crate-deps.mjs`.

**Architecture (6B-2 slice):**
- **`third_party/cros-codecs/`** (OD10): Finisher's **trimmed copy** of `cros-codecs` 0.0.6, with the H.264, HEVC and VP8 modules (and everything not needed by the VP9 and AV1 parsers) deleted, patched in through `[patch.crates-io]`. No H.264/HEVC source is compiled.
- **`fin-codecs::stateless`** (new, portable, no `unsafe`): Finisher's own stateless decoder state machines for **VP9 and AV1** over the trimmed parsers. A `StatelessBackend` trait (surfaces, `begin_picture`, `submit`, `end_picture`, `download`) is implemented by `d3d11va` now and by `vaapi` later (#18).
- **`fin-codecs::d3d11va`** (Windows; `unsafe` allowed in `d3d11va/sys/`): the D3D11 video device on the compositor's adapter, VP9/AV1 decoder profiles only, the DXVA buffer filling (`d3d11va/dxva/{vp9, av1}.rs`: pure Rust, portable, tested on Linux too), the decoder, staging-texture download.
- **`fin-vpx-sys`** (new, Linux only, target-gated like `fin-aacenc-sys`): libvpx's VP9 decoder built from a pinned submodule with `cc`, behind a small C shim; `fin-codecs::vpx` wraps it.
- **`fin-media`**: `BACKENDS` gains `d3d11va` (`gpu`, decode only), `libvpx` (`software`); `jobs/frames.rs`; `cache.rs` gains the `frames` recipe v1.
- **`fin-compositor`**: `Compositor::scale_feed` and its CPU twin `reference::scale_feed`.
- **`fin-workers`**: `media/frames.rs` (the kind). **`finisherd`**: `jobs/kinds/media.frames.ts`, `media/frames.ts`, the `media.frames` RPC.

**Tech stack:** Rust 1.99.1 (`rust-toolchain.toml`). New crates and sources, checked by Task 1 at the exact versions: `cros-codecs` **0.0.6** (BSD-3-Clause, 2025-06-18), vendored trimmed (Task 2); libvpx at tag **v1.17.0** (BSD-3-Clause plus its `PATENTS` grant, 2026-08-21; VP9 decoder only); the `windows` crate stays at the workspace's 0.62 (Task 1 adds the features D3D11 video needs, e.g. `Win32_Media_MediaFoundation` already present for the DXVA profile GUIDs). `libloading` and the libva headers move to #18.

## Owner decisions

### 2026-11-17 (answers to revision 1)

- **OD1 — royalty-free codecs only** (owner: *"if it adds any patenting or licensing we should not add it"*). 6B-2 adds **no H.264 or HEVC code**: no parser, no state machine, no D3D11VA or VA-API path, no H.264 proxy encode. H.264 and HEVC stay on VideoToolbox and Media Foundation; on Linux they come only through a user-installed codec plugin (8H), with guidance in the capability report. **Known risk for counsel:** third-party patent pools (Sisvel's VP9 and AV1 pools since 2019, Avanci Video's streaming-codec programme) claim patents essential to VP9 and AV1 despite Google's and AOMedia's royalty-free grants (see OD12). → Decisions 1, 5, 17; Tasks 1, 2, 10, 13; the gates of Global Constraints.
- **OD2 — `cros-codecs`: parsers only** (VP9 and AV1), plus Finisher's own portable state machines. → Decisions 1–2, Tasks 2, 6–7. Sharpened by OD10.
- **OD3 — decoder hang guard:** with software fallback, resuming from the last keyframe, else `DECODER_HUNG`; the worker is retired after the job. → Decision 9, Task 5.
- **OD4 — `media.frames` on the GPU** (the owner's choice, against revision 1's recommendation of a CPU path), with the GPU's identity in the cache key. **Sub-project 8's bit-exact plans must account for this: analysis results computed from feeds can differ across machines** (within T1 per pixel; a detector's threshold can flip). → Decisions 13–14, Task 15; recorded for sub-project 8 by Tasks 1 and 19.
- **OD5 — frame source: originals only;** an offline original is `ORIGINALS_MISSING`. → Decision 15.
- **OD6 — AV1 proxies through VA-API** on GPUs with an AV1 encoder. **Deferred with #18 (OD15).**
- **OD7 — other-GPU fallback: yes**, noted in the report. Applies to D3D11VA (Decision 10) and, later, VA-API.
- **OD8 — interlaced H.264/HEVC: moot.** VP9 and AV1 have no interlaced coding.
- **OD9 — hardware and landing:** software-provable batches land as they pass; hardware rows land after a host passes them; the agent never installs packages or uses sudo. The Linux GPU host part is **superseded by OD14–OD15**.

### 2026-11-17 (answers to revision 2)

- **OD10 (Q2) — `cros-codecs`: our trimmed copy.** Finisher vendors `cros-codecs` 0.0.6 with the H.264 and HEVC modules deleted, so the source carries none either; **the shipped-binary gate stays as well.** Before vendoring, the crate's licence is checked (BSD-3-Clause expected) and added to `THIRD_PARTY_NOTICES.md`. A task sets the copy up and tracks upstream. → Task 2, Decision 1, Global Constraints.
- **OD11 (Q3) — VP9 on Windows without Microsoft's extension: guidance only.** No libvpx build for Windows. D3D11VA (OD15) decodes VP9 where the GPU has the DXVA profile; elsewhere the report says "install the VP9 Video Extensions". → Task 13.
- **OD12 (Q5) — VP9/AV1 pool claims: accepted** under the licensors' royalty-free grants (Google's VP9 grant and libvpx `PATENTS`; the AOMedia Patent License 1.0), **with the pool claims on counsel's list before release.** → the counsel-before-release Gitea issue (Task 1), spec §16.4 (Task 19).
- **OD13 (Q1) — no AV1-encode host: option (a).** A hardware AV1 proxy encoder lands with its software half but **stays out of the probe until an AV1-encode-capable host passes its hardware rows**. Applies to the VA-API encoder, now deferred to #18 (OD15); 6B-2 builds no hardware encoder.
- **OD14 (Q4) — the GPU host.** The owner named the main Linux development machine as having an Intel iGPU. The read-only check (2026-11-18): it is a **KVM guest** whose only display device is a QXL paravirtual card; `/dev/dri` has `card1` and no `renderD*` node; `intel-media-va-driver` 24.1, `libva2` 2.20 and `mesa-va-drivers` 25.2.8 are installed, `vainfo`/`vulkaninfo` are not; **no package is missing: the iGPU is not passed through.** The Linux GPU worker VM is a Hyper-V guest with no PCI GPU (2026-11-17); Windows 11 Hyper-V offers only GPU partitioning (Mesa `d3d12`), which does not prove `iHD`/`radeonsi`. No Linux host here can run VA-API rows. → OD15.

### 2026-11-18

- **OD15 — defer Linux VA-API** (owner, 09:15 CET). 6B-2 builds **only the Windows D3D11VA path and the parts that can be proven in software.** The owner's Windows PC (AMD RX 9070 XT, RDNA4) is reached through the existing bench access. Linux hardware decode/encode becomes **issue #18** (`MEDIAIO`) and waits for a host with a real GPU; **Linux keeps software decode for VP9 (libvpx) and AV1 (dav1d)** until then. This **reverses revision 2's Decision 6** (D3D11VA cut): D3D11VA is now 6B-2's hardware path, for **VP9 and AV1 only** (OD1). Its value over Media Foundation: VP9/AV1 hardware decode without the Store extensions (LTSC, N editions, an uninstalled package), and one Finisher-owned reference logic per codec, proven T3. → "Deferred: Linux VA-API", Batch W, Decisions 6–10.

## Dependency and licence checks

Read on 2026-11-17 from the primary sources (crates.io API, the repositories' LICENSE/COPYING at the tag); Task 1 re-reads each at the pinned version and records it in the spec and `third_party/native.json`/`runtime.json`.

| Component | Version, date | Licence | Use | Verdict |
|---|---|---|---|---|
| `cros-codecs` | 0.0.6, 2025-06-18 (newest; nearly idle since 2025-03) | BSD-3-Clause (Task 2 re-checks the `LICENSE` file in the crate tarball before vendoring) | **trimmed copy** (OD10): the VP9 and AV1 parsers and the bit readers they use; **no features** | allowed; notices entry and per-file attribution |
| `cros-libva` | 0.0.13 | BSD-3-Clause | **not used** (links libva) | not a dependency |
| libvpx | v1.17.0, 2026-08-21 | BSD-3-Clause + `PATENTS` (royalty-free grant) | VP9 decode on Linux | allowed (spec §6.4 row; OD12) |
| D3D11 video / DXVA | the user's Windows and GPU driver | OS component | VP9/AV1 decode | not shipped; `third_party/runtime.json` `provider: os` (`d3d11.dll`, `dxgi.dll`, already listed for MF) |

`cros-codecs` sets `log`'s `release_max_level_debug` feature, which Cargo unifies over the workspace. The trimmed copy drops that feature line (Task 2), so `log`'s level is Finisher's own; Task 2 records it.

**Test data (Decision 18).** No `cros-codecs` stream of unclear provenance is used.
- **VP9:** libvpx's own test vectors (`vp90-2-*`, `vp91-2-*`, `vp92-2-*`; BSD-3-Clause with libvpx), each verified by Task 1 against libvpx v1.17.0's `test/test-data.sha1` and committed with its `.md5` under `crates/fin-codecs/tests/data/vp9/` (≤ 2 MiB in all): show-existing-frame, intra-only, resize, superframes, odd sizes, profile 2 10-bit, profile 1 4:4:4 (for the refusal). The `.md5` files are the VP9 T3 reference on Windows, where libvpx is not built (OD11).
- **AV1:** SVT-AV1 clips encoded in the test from `fin-media::testing` frame-id patterns (8- and 10-bit, film grain on and off; our own output), and structural OBU streams written by the tests with Finisher's `av1w` test writer (Task 7).
- **Per-fixture T3 hashes** are committed under `crates/fin-codecs/tests/golden/t3/` (hashes, not media). Real footage stays in `FIN_MEDIA_FIXTURES`.

## Global Constraints

**Code**
- MIT. No GPL/LGPL/AGPL/SSPL/EUPL in shipped code; `pnpm gates` runs cargo-deny and the native, notices, run-time library and encoder call-site gates. Every dependency at least 7 days old at its pinned version.
- **No H.264 or HEVC code (OD1, OD10).** Three layers:
  - **the source:** the trimmed `third_party/cros-codecs/` has no `h264`, `h265` or `vp8` module; `scripts/check-cros-codecs-trim.mjs` (Task 2, in `pnpm gates`) fails when the tree differs from the trim script's output over the pinned tarball, or holds any file or `mod` named for those codecs;
  - **Finisher's code:** `scripts/check-royalty-free.mjs` (+ tests, in `pnpm gates`) fails when shipped Rust (not tests) names `cros_codecs::codec::h264`/`h265`, or when **`d3d11va/`** names `D3D11_DECODER_PROFILE_H264_*`, `D3D11_DECODER_PROFILE_HEVC_*`, `DXVA_PicParams_H264`/`HEVC`, `DXVA_Qmatrix_*`, `DXVA_Slice_H264*`/`HEVC*`, or when a decoder backend or probe row of `d3d11va` accepts an H.264 or HEVC profile (a probe test, Task 13). 6B-1's `mf/dxva.rs` names H.264/HEVC GUIDs to ask the OS's own decoder's hardware support; it is Media Foundation's capability query, not a Finisher decode path, and is exempt by path (recorded in the gate). The VA-API rules of revision 2 (`VAProfileH264*`, `VA*BufferH264`, bindings) are kept in the gate, idle until #18;
  - **the shipped binaries:** `scripts/check-release-binaries.mjs` (+ test), run by the CI release job on the shipped artifacts (`--artifact <path>`), **fails when an artifact is missing**, and fails when a symbol whose demangled name mentions `cros_codecs::codec::h264`/`h265` appears **anywhere** (`nm -C` on Linux and macOS; `llvm-pdbutil dump -publics` over the Windows PDB). With the trimmed copy this cannot fire unless the copy regresses; the owner keeps it (OD10).
- **libva is never linked** (kept for #18): `check-release-binaries.mjs` refuses a `DT_NEEDED` for `libva*`, `libgbm*`, `libdrm*` on Linux; `check-crate-deps` forbids `cros-libva`, `gbm`, `gbm-sys`, `drm` and any `cros-codecs` feature.
- **The encoder policy is unchanged:** 6B-2 adds no encoder.
- **`unsafe` only where declared:** `d3d11va/sys/` joins the `lib.rs` list; every `unsafe` block has `// SAFETY:`. `stateless/` and `d3d11va/dxva/` have none.
- **Untrusted bitstreams:** the parsers run on hostile input inside the worker (the AV1 parser has 56 `unwrap()`s at 0.0.6; VP9's declares `clippy::unwrap_used` and has none), so every parser call is behind Finisher's limits (sizes and counts checked before parsing) and a `catch_unwind` that turns a panic into `MEDIA_CORRUPT {reason: bitstream}`. A caught panic **poisons** the decoder: it is dropped and rebuilt at the next keyframe, and frames before it are `DECODE_FAILED`. Stack overflows, allocation aborts and endless loops are bounded by the session deadline (Decision 9) and 5C's crash isolation. The release profile unwinds. Fuzz targets cover parser plus state machine with `-timeout=10 -rss_limit_mb=2048` (Task 8). A fix to the parsers goes into the trimmed copy as a recorded Finisher patch (Task 2's `PATCHES.md`), never silently.
- **No host names in tracked files.** Hardware is named by class (AMD RDNA4 dGPU, …); the owner's Windows PC is "the Windows GPU bench".
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500. Re-count with `wc -l` before each edit. `hung.rs` and `probe/mod.rs` are near their limits; new code goes in new files.
- **TypeScript model types are generated:** `FramesParams`, `FramesResult`, `FeedGpu` and any new capability field derive `JsonSchema`, are listed in `crates/fin-store/examples/export_schema.rs` and regenerated.
- **Errors** are `{code, message, details, fix?}`. New: `DECODER_HUNG {backend, adapter}` (exit 5); `GuidanceCode` variants `vp9Extension`, `otherDecodeAdapter` (informational, OD7); the new `Gap::H26xPluginLinux` maps to the existing `codecPlugin` code. Reused: `CODEC_UNAVAILABLE {reason: profile | bitDepth | chroma | size | refScaling}`, `DECODE_FAILED`, `MEDIA_CORRUPT {reason: bitstream}`, `MEDIA_LIMIT {limit: surfaces | frameFeedBytes | frameFeedFrames}`, `ORIGINALS_MISSING`, `GPU_UNAVAILABLE` (new reasons `adapterChanged`, Decision 17, and `deviceRemoved`, Decision 9).

**Determinism** (spec §13.2–13.4)
- Decoding is normative: **T3**. Every D3D11VA decode of an 8-bit (and, where the GPU has the profile, 10-bit) fixture equals the reference planes (VP9: libvpx's `.md5`; AV1: dav1d). A driver that differs is dropped by the probe (its fixture fails) and recorded.
- **Frame feeds are not cross-machine deterministic (OD4).** **T1** against the CPU reference compositor on every adapter, byte-repeatable on one adapter and driver (Task 15). The cache key carries the GPU's identity (Decision 14).
- 6B-2 changes no T0 hash or T1 reference: **no `RENDER_VERSION` bump**.

**Testing**
- `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk node scripts/gates.mjs`, `rtk pnpm test:gates`, `rtk pnpm e2e`. GPU tests on lavapipe (`FIN_GPU=software`, `FIN_REQUIRE_GPU=1`). Windows code is checked with `cargo check --target x86_64-pc-windows-msvc` (or `-gnu` where the host has no MSVC) before it goes to the bench.
- **What software proves:** the state machines, against a recording `StatelessBackend` (Decision 3), libvpx's vectors and test-written streams; **the DXVA buffer filling** (`d3d11va/dxva/`, pure Rust, compiled and tested on every OS) against golden buffer dumps; libvpx VP9 decode; the probe rows and guidance with fake backends; `media.frames` end to end on lavapipe.
- **What needs hardware** (`win-gpu`): that the AMD driver accepts the buffers and the planes are T3-exact; real hangs and device removal; the AppContainer worker opening a video decoder. Hardware rows skip with a notice; `FIN_REQUIRE_D3D11VA=1` makes them fail instead. `FIN_REQUIRE_PLATFORM_CODECS=1` keeps its 6B-1 meaning and on Windows now also requires D3D11VA VP9/AV1 decode.
- Buffers a hardware run proved T3-exact are recorded as golden dumps (`fin-codecs/tests/golden/dxva/*.json`, our own output), so a later software run catches a regression without the hardware.

## Hardware

- **The Windows GPU bench** (OD15): the owner's Windows 11 PC with an **AMD RDNA4 dGPU** (RX 9070 XT), reached through the existing bench access. Expected DXVA profiles (AMD VCN 5): VP9 profile 0 and profile 2 (10-bit), AV1 Main 8/10-bit; Task 4 records the real list. Its inventory (Task 4 step 0, read-only: OS build, the adapter's PCI ids and driver version, the DXVA decoder profiles `ID3D11VideoDevice::GetVideoDecoderProfile` lists, whether the VP9 and AV1 Video Extensions are installed) is recorded in the spec by GPU class, never by host name. **The agent never installs a driver or Store package and never uses an elevated prompt;** a missing piece is reported to the owner.
- Limits from the owner: at most two heavy builds at once on the bench host's Linux VM; keep about 25 GB free (`df -h` before each build).
- **No Linux GPU host exists** (OD14); the Linux rows of 6B-2 are all software. A Windows machine without VP9/AV1 DXVA profiles (WARP — revision 5: WARP refuses a D3D11 video device, so it is the no-DXVA host for the fallback rows of Tasks 13 and 18 —, a CI runner) proves the fallback rows.

## Batches

| Batch | Tasks | Needs | Hardware | Branch | Can run beside |
|---|---|---|---|---|---|
| **A** Foundations and spikes | 1, 2, 3, 4 | integration (now) | 1–3 software; 4 `win-gpu` | `sp6b2-a` (4: `sp6b2-spike-win`) | C, E |
| **B** The portable stateless core | 5–8 | Tasks 2, 3 | software | `sp6b2-b` | C, E |
| **C** Linux software decode | 9, 10 | Task 1 | software | `sp6b2-c` | A, B, E |
| **W** Windows D3D11VA | 11–14 | B; hardware halves Task 4 | software half, then `win-gpu` | `sp6b2-w` | E |
| **E** `media.frames` | 15, 16 | Task 1 | software (lavapipe) | `sp6b2-e` | A–C, W |
| **F** Diagnostics, e2e, validation, docs | 17–19 | C, W, E | 18 on `win-gpu` | `sp6b2-f` | — |

**Landing:** every batch merges into `sp6b2` (from integration) green on Linux x86_64 (and `cargo check` for Windows), and `sp6b2` fast-forwards into integration after each batch. Software-provable tasks land as they pass. **Hardware-dependent claims land only after the Windows GPU bench passes them (Task 4 first):** Task 13's registration of `d3d11va` rows in the probe (until then the code is present but no candidate is offered, so Windows users keep MF and dav1d). Inside a batch, parallel tasks touch disjoint files and run in their own worktrees and target directories; check `df -h /` before each build (keep ≥ 25 GB free). After a batch merges, its worktrees, target directories and branches are removed.

**Shared files (one owner per file per batch):** `Cargo.toml` (Tasks 1, 2), `crates/fin-media/src/backend.rs` (Task 1), `crates/fin-codecs/src/lib.rs` (Tasks 5, 9, 11, in merge order), `crates/fin-codecs/src/probe/linux.rs` (Task 10 only), `probe/mf.rs` (Task 13 only), `probe/guidance.rs` (Task 10, then Task 13), `crates/fin-sandbox/src/windows/` (Task 14 only), `crates/fin-media/src/cache.rs` (Task 15 only), `crates/fin-compositor/src/` (Task 15 only), `crates/fin-store/examples/export_schema.rs` (Task 15), `scripts/check-*.mjs` (Tasks 1, 2), the branch's `.work/` handoff file (the controller).

**Coordination:**
- **6B-1's Windows half:** D3D11VA reuses `mf::sys::d3d`'s adapter choice and device creation; Task 11 adds a `pub(crate)` entry for a video-capable device without changing MF's behaviour. Task 13 is the only 6B-2 writer of `probe/mf.rs`; if 6B-1's Windows Task 8 is still in flight there, Task 13 rebases on it. The `vp9Extension` guidance (Task 13) replaces revision 2's "input to 6B-1 Task 8".
- **6D's adapter pin:** the D3D11VA device is the pinned adapter's when it has the DXVA profile, else another GPU's (Decision 10).
- **6E (export), 6F (preview):** unchanged; no new encoder.
- **8C/8D (analysis):** `media.frames` is the kind and recipe; the host call for plugins is 8D's. **Sub-project 8's bit-exact detector plans must key analysis results on the feed's key (which carries the GPU identity) or tolerate T1 differences** (OD4).
- **8H (codec plugins):** H.264 and HEVC decode on Linux come only from the codec plugin; the `H26xPluginLinux` gap's `codecPlugin` guidance (Task 10) points there.
- **#18 (Linux VA-API):** reuses `stateless/`, `DecoderSession` (its predicate gains `vaapi`), the trimmed copy and the gates. Nothing in 6B-2 blocks it.
- **6G:** zero-copy, NVDEC/NVENC and the full worker profile stay there.

## Decisions taken here

1. **The trimmed `cros-codecs` copy is used for its VP9 and AV1 parsers only, with no features** (OD2, OD10). Its stateless decoders (behind `backend`: Unix-only `nix`, libgbm) and VA-API backend (`cros-libva`, which links libva) are deleted from the copy with the H.264/HEVC/VP8 modules. Task 3 confirms the trimmed build is enough.
2. **One portable state machine per codec** (`fin-codecs::stateless::{vp9, av1}`), written by Finisher and **ported from `cros-codecs`' `decoder/stateless/{vp9,av1}.rs` logic where it applies** (read from the upstream tarball, not the copy, which no longer holds them; BSD-3-Clause, attributed in `THIRD_PARTY_NOTICES.md` and each ported file's header), minus its fd/epoll plumbing and `VideoFrame`. One implementation, tested once against a recording backend, serves D3D11VA now and VA-API later.
3. **The backend seam** is `StatelessBackend` (frozen below): the state machine owns reference bookkeeping and output order; a backend owns surfaces and fills its API's buffers from a neutral `PictureDesc`. A `RecordingBackend` (test-only) records every `PictureDesc` and submission.
3a. **Thread model: the machine never leaves its thread.** The AV1 parser keeps its sequence header in `Rc` state, and D3D11 objects are used from one thread; the `StatelessDecoder` is created **on the `DecoderSession`'s own thread** from a `Send` factory and never moved; `DecoderSession` is the `Send` `VideoDecoder` and talks to that thread over channels, as `EncoderSession` does (6B-1 Decision 20). This also gives the hang guard its thread.
4. **(Deferred to #18)** revision 2's libva bindings and loader.
5. **Which codecs D3D11VA serves:** **VP9** (`D3D11_DECODER_PROFILE_VP9_VLD_PROFILE0`; `VP9_VLD_10BIT_PROFILE2` where listed) and **AV1** (`D3D11_DECODER_PROFILE_AV1_VLD_PROFILE0`, Main 8/10-bit 4:2:0), each only where `CheckVideoDecoderFormat` accepts the output format (NV12, P010). **H.264, HEVC, VP8, MPEG-2, VC-1 and JPEG decoder profiles are never queried, opened or reported by `d3d11va`** (OD1).
6. **D3D11VA is 6B-2's hardware path** (OD15; revision 2's cut reversed). **Order in the registry:** for VP9 and AV1, `d3d11va` is offered **before** `mf-ms` and dav1d, but only on an adapter whose probe fixture passed T3 (Task 13); `mf-ms` stays as the next candidate, then dav1d for AV1. Why first: its output is proven T3 against the references by Finisher's own fixtures, it needs no Store package, and it carries the hang guard; MF stays the fallback so a D3D11VA failure costs nothing. H.264 and HEVC keep 6B-1's MF order untouched. (Owner question 1 offers the other order.)
7. **DXVA mapping:** VP9 → `DXVA_PicParams_VP9` + `DXVA_Slice_VPx_Short` + the frame's bitstream; AV1 → `DXVA_PicParams_AV1` + `DXVA_Tile_AV1` per tile + the tile group data, film grain parameters in the picture parameters (the driver applies grain into the output picture while the reference stays grain-free, as the DXVA AV1 specification describes; Task 4 confirms on the bench, and a driver that fails the probe's grain fixture is offered only for grain-free streams, dav1d decoding the rest). The structures come from the `windows` crate where it has them (Task 1 checks the 0.62 features), else are declared in `d3d11va/dxva/types.rs` with size/offset tests against the Windows SDK's `dxva.h`. Filling is pure Rust from `PictureDesc` and is tested on every OS.
8. **Surfaces and output:** one `ID3D11Texture2D` array (NV12 or P010, `D3D11_BIND_DECODER`) per decoder, reference slots (8) plus the output queue plus 2, (revision 5: an AV1 grain frame needs no extra surface — the driver writes the grained picture to the target and keeps the grain-free reference itself; the probe's grain fixture still guards other drivers), at most 24 surfaces at ≤ 4096 × 2304 and 16 above (`MEDIA_LIMIT {limit: surfaces}`); a sequence header or frame-size change drains and reallocates (VP9 reference scaling where the driver supports it, else `CODEC_UNAVAILABLE {reason: refScaling}` and the next candidate takes over); sizes above the decoder's configuration limits are `CODEC_UNAVAILABLE {reason: size}`. **Output is a CPU copy** through a staging texture (`CopySubresourceRegion`, `Map` with `D3D11_MAP_READ`), into 6B-1's NV12/P010 `DecodedFrame`s; `copyPath` stays `cpu`; zero-copy is 6G. Revision 5: a frame-size **decrease** decodes into the decoder and array made at the larger size (bench-proven for VP9); only an increase or a sequence change drains and reallocates. A size is within the decoder's limits when `GetVideoDecoderConfigCount` for it is non-zero.
9. **Decoder hangs** (OD3): a `DecoderSession` (Decision 3a) mirrors `EncoderSession` for hardware decoders: each backend call runs on the session thread under `max(2 s, 120 frame durations)`; completion is waited with an `ID3D11Query` (`D3D11_QUERY_EVENT`) polled under that deadline. A `DXGI_ERROR_DEVICE_REMOVED`/`_RESET` (`mf::sys::device_lost`) is treated as a hang. **The session resumes, not the reader:** `VideoDecoder` is push-only, so the session keeps the packets sent since the last keyframe (at most 64 MiB or 600 packets; past either cap it answers a typed `Restart {from: keyframe pts}` that `FrameReader` handles by re-seeking). A hang detaches the thread, the next candidate's factory runs on a fresh session thread (`mf-ms` where installed, dav1d for AV1), the buffered packets are replayed into it, and frames whose pts were already handed out are dropped; a second hang, or a hang with no candidate left (VP9 without the Store extension), is `DECODER_HUNG {backend, adapter}` (exit 5). **A worker in which a decoder hung is retired after its job** (5C's retire path), and the session's drop never waits on a hung thread. Cancel reaches the session thread within 2 s (spec §13.5). **Only `d3d11va` decoders open inside a `DecoderSession`** (one predicate in `session_decode.rs`; #18 adds `vaapi`); VideoToolbox, Media Foundation and the software decoders open exactly as in 6B-1.
10. **The D3D11VA device and the compositor's adapter** (OD7): the device is created on the pinned adapter (`mf::sys::d3d::adapter(luid)`) when it lists the codec's DXVA profile; otherwise on the first hardware adapter that does, and the report notes it (`otherDecodeAdapter`, informational). Planes go through a CPU copy until 6G, so decoding on another GPU costs nothing in correctness. While the copy path is CPU only, `d3d11va`'s `adapter()` answers `None`, so the registry's same-adapter filter does not drop it; the report records the adapter's PCI ids. `FIN_D3D11VA_ADAPTER=<luid hex>` overrides the choice on validation hosts.
11. **(Deferred to #18)** the libva environment.
12. **(Deferred to #18)** the VA-API AV1 proxy encoder (OD6, OD13).
13. **The frame feed's pixels are computed on the GPU** (OD4): `Compositor::scale_feed`, beside 6B-1's `scale_nv12`, takes the same `SourceFrame` through the compositor's colour path (6B-1 Task 10's tone-mapping operator for HDR, gamut conversion) to **sRGB-encoded BT.709 full-range `rgb8`**, or `gray8` = full-range BT.709 luma computed in the same shader; the target size is computed on the CPU with exact integer maths (longest side `maxSide`, never upscaled, even dimensions, display aspect and rotation applied, ≥ 16), the scale is the compositor's filtered downscale, and the readback is tight rows.
14. **The GPU identity in the key** is `FeedGpu {backend, vendor, device, software, driver_id}`, built from the existing identity (`GpuAdapter`, whose `driver_id` is `fin_compositor::device::driver_id`; nothing new is hashed), so a driver update makes a new feed; lavapipe and WARP have identities too. The host takes it from the capability report's `gpu`; a report without `driver_id` is re-probed before any feed is keyed. A run with no GPU at all (`GPU_UNAVAILABLE`) makes no feed.
15. **The frame feed reads originals only** (OD5): `ORIGINALS_MISSING` when the original is gone; the key carries the decoder class (spec §7.2) and the GPU identity, never a proxy.
16. **`frames` recipe v1:** `frames-<k>.bin` chunks of whole frames (≤ 16 MiB each, at least one frame), `index.bin` (`FINFRIX\0`, v1: per frame `{originalIndex u32, ptsNum i64, ptsDen u32, chunk u16, offset u32}`) and `meta.json` (`width`, `height`, `format`, `colour: {primaries: bt709, transfer: srgb, range: full}`, `rotationApplied`, `toneMapped`, `decoder {backend, class}`, `gpu`, the source's `MediaInfo`). Key params `{feedVersion: 1, maxSide, format, sample, range?, gpu}` plus the decoder class. Limits: `maxSide` 16–1024 (default 256), at most 4 GiB and 200,000 frames an entry (`MEDIA_LIMIT {limit: frameFeedBytes | frameFeedFrames}`). Times use `frame_at`'s nearest-frame rule (spec §10.2). **Deviation from spec §3.3/§3.4, recorded by Task 19:** 6B-2 writes a cache entry; the ring is the 8D host call's delivery format.
17. **`media.frames` kind:** `normal` priority, **cold**, pools `["gpu"]`, `mediaBatchMemory`; an `item` per chunk; the host's `onSucceeded` commits through 6B-1's cache (`commit`, BLAKE3 per file, `serve`, `job:<id>` pin). The host computes the key with the report's GPU identity, and the worker checks its own compositor's adapter before writing anything; on a mismatch the worker fails `GPU_UNAVAILABLE {reason: adapterChanged, actual: FeedGpu}` and the host **re-keys once** with `actual`; a second mismatch fails the request, never a loop. `dedupe` = the cache key. RPC `media.frames {projectId, asset, branch?, sample, maxSide?, format?, range?, wait?}` → `{key, state, cached?, job?, result?}` (`project.read`; frames fetched with `media.url`). No `fin` command in 6B-2.
    **Design (2026-11-20):** The frames service remembers the worker's own GPU identity: when a `media.frames` job ends `GPU_UNAVAILABLE {reason: adapterChanged, actual}`, whoever was or was not waiting on it, the service records `actual` under the report identity the job was keyed with (in memory, per server run, one per report identity, the latest job end winning). A request keys with that identity while the capability report still names the same GPU, and with the report's otherwise. A request still submits at most two jobs: its first key (learned or report) and one re-key with a newer `actual`; a second mismatch fails the request, never a loop. A caller that did not wait for the failing job (`wait: false`, or a wait that timed out) sees that job fail and asks again once, and uses the new answer's `key`; the host never submits a job nobody asked for. (Code review blocker: re-keying only inside the RPC's own wait left a `wait: false` client, or one whose wait timed out, keyed with the report's identity for ever.) As built: `FramesService.jobEnded`, called from the wiring's `engine.onDone` for `media.frames` jobs, learns once per job the service submitted (whichever of the waiter and `onDone` sees its end first); an `actual` is kept and retried with as its six `FeedGpu` fields, one that is not a whole `FeedGpu` not at all; a learned identity the plan rejects while the report's plans is forgotten (re-reviews 2026-11-20).
18. **Test data** as "Dependency and licence checks" → "Test data".
19. **Probe rows.** **Linux** (Task 10): `libvpx` VP9 rows (software, no fixture needed), dav1d AV1 as today; **`Gap::H26xPluginLinux`** (code `codecPlugin`) for H.264 and HEVC decode ("Finisher has no built-in H.264 or HEVC decoder on Linux: the codec plugin decodes them"); `LinuxDecodeLater` deleted, and `Batch::B6b2` with it if nothing else uses it. **Windows** (Task 13): `d3d11va` decoders from the adapter's DXVA profiles, **VP9 and AV1 only**; each 8-bit row decodes a one-frame fixture (VP9: a libvpx vector frame compared with its `.md5`; AV1: one embedded SVT-AV1 key frame compared with its committed dav1d hash, and one grain-on frame for the grain row) under `DECODE_DEADLINE`; a failing row is `dropped`; `vp9Extension` guidance when neither `d3d11va` nor `mf-ms` decodes VP9 ("install the VP9 Video Extensions from the Microsoft Store, then restart finisherd"; the LTSC text names VP9 beside HEVC and AV1); `otherDecodeAdapter` (informational).
20. **Sandbox rows on Windows** (Task 14): whatever the AppContainer worker needs to open a D3D11 video decoder on the adapter, measured on the bench (expected: nothing beyond 6B-1's MF grants, since MF already decodes through DXVA in the same worker; any new capability or grant is justified in a comment with the driver that needs it).
21. **No version bumps** beyond the new kind (`media.frames` v1), recipe (`frames` v1) and the capability event's guidance codes (closed `GuidanceCode` enum, additive in `media.capabilities` `kv` 3). `GuidanceCode` has no catch-all variant today, so Task 13 checks every reader of a stored answer and, if an answer written by a newer server can reach an older reader, adds `#[serde(other)] Unknown` there; recorded. No `RENDER_VERSION`, `SCHEMA_VERSION`, `DB_VERSION`, `AUDIO_VERSION` or `PROBE_VERSION` change.

## Review focus

1. **No H.264 or HEVC code anywhere** (OD1, OD10): the trimmed copy, Finisher's sources, the binaries, the probe rows. → Tasks 1, 2, 10, 13.
2. **One reference logic per codec:** the state machines alone decide references and output order. → Tasks 5–7, 12.
3. **T3 is proven, not assumed:** every hardware decode row compares planes with the references; a deviating driver is dropped. → Tasks 12, 13, 18.
4. **Fallback always works:** a D3D11VA failure or hang falls to MF or dav1d, and Windows behaviour without D3D11VA is 6B-1's. → Tasks 5, 13.
5. **Frame feeds never cross machines silently.** → Tasks 15, 16.
6. **Hostile input:** parser panics caught, limits before parsing, fuzzed. → Tasks 5, 8.
7. **The sandbox stays narrow.** → Task 14.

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
    pub codec: CodecPicture<'a>,
    // Vp9 { header, frame: &[u8], refs: [Option<SurfaceId>; 8], ref_sizes: [(u32, u32); 8], use_prev_frame_mvs: bool }
    // Av1 { seq, frame, refs: [Option<SurfaceId>; 8], ref_sizes: [(u32, u32); 8] }  (film grain is in `frame`)
    // (revision 4: the parser keeps reference sizes private, and DXVA takes VP9's raw segmentation, so no derived table)
}

/// Not `Send` (Decision 3a): created and used only on its `DecoderSession`'s thread.
pub(crate) trait StatelessBackend {
    fn alloc_surfaces(&mut self, format: SurfaceFormat, size: (u32, u32), count: usize)
        -> Result<Vec<SurfaceId>, CoreError>;
    fn begin_picture(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError>;
    /// One frame (VP9) or tile group (AV1).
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
    /// `candidates[0]` is the hardware decoder; the rest are fallbacks in registry order.
    pub(crate) fn spawn(
        candidates: Vec<DecoderFactory>, // Box<dyn FnOnce(&DecoderConfig) -> Result<Box<dyn LocalDecoder>, CoreError> + Send>
        config: DecoderConfig,
        deadline: DeadlineRule,
    ) -> Result<Self, CoreError>;
}
impl VideoDecoder for DecoderSession { /* forwards; keeps packets since the last keyframe; hang → replay into the next candidate, or Restart, or DECODER_HUNG */ }

// fin-codecs/src/d3d11va/dxva/mod.rs (portable, no unsafe)
pub(crate) fn vp9_buffers(pic: &PictureDesc<'_>, frame: &[u8]) -> Vp9Buffers;   // DXVA_PicParams_VP9 + DXVA_Slice_VPx_Short
pub(crate) fn av1_buffers(pic: &PictureDesc<'_>, group: &TileGroup<'_>) -> Av1Buffers; // DXVA_PicParams_AV1 + [DXVA_Tile_AV1]
```

```rust
// fin-media/src/jobs/frames.rs (JsonSchema; TS generated)
pub struct FramesParams { pub source: FramesSource, pub sample: FramesSample, pub max_side: u16,
    pub format: FeedFormat /* rgb8 | gray8 */, pub range: Option<SourceRange>,
    pub gpu: FeedGpu, pub key: CacheKey }
pub struct FeedGpu { pub backend: String, pub vendor: u32, pub device: u32,
    pub software: bool, pub driver_id: String /* GpuAdapter::driver_id, Decision 14 */ }
pub enum FramesSample { Times { times: Vec<Rational> /* ≤ 4,096 */ },
    Stride { every_frames: u32 } /* ≥ 1 */, Rate { fps: Rational } /* ≤ 60 */ }
pub struct FramesResult { pub key: CacheKey, pub width: u16, pub height: u16, pub frames: u32,
    pub chunks: u16, pub decoder: DecoderUsed, pub gpu: FeedGpu, pub tone_mapped: bool }

// fin-compositor
impl Compositor {
    /// As `scale_nv12(&mut self, gpu: &Gpu, src, out)`, through `encode_scale(.., Planes::Rgb8 | Planes::Gray8)`,
    /// with the source's rotation applied (`scale_nv12` works in coded orientation).
    pub fn scale_feed(&mut self, gpu: &Gpu, src: &SourceFrame<'_>, out: Size, format: FeedFormat)
        -> Result<Vec<u8>, CoreError>; // tight rows
}
// fin-compositor/src/reference/feed.rs: pub fn scale_feed(src: &SourceFrame, out: Size, format: FeedFormat) -> Vec<u8>
```

## Batch A: foundations and spikes

### Task 1: Tracker, pins, licences and gates — tier: sonnet — A — hardware: software

**Depends on:** nothing.

**Files:**
- Modify: `crates/fin-media/src/backend.rs` (`BACKENDS` gains `d3d11va` {`gpu`, decode VP9, AV1}, `libvpx` {`software`, decode VP9}; `serves_without_answer` false for both; the reserved-names comment keeps `vaapi` for #18), `crates/fin-core/src/events/names_media.rs` (`MEDIA_BACKENDS` gains the two), `Cargo.toml` (`windows` features for D3D11 video if missing), `deny.toml` (BSD-3-Clause: confirm), `scripts/check-crate-deps.mjs` (+ test), create `scripts/check-royalty-free.mjs` (+ test; in `scripts/gates.mjs`) and `scripts/check-release-binaries.mjs` (+ test; wired into the CI release job with SHA-pinned actions unchanged), `crates/fin-codecs/tests/data/vp9/` (the libvpx vectors and `.md5`s, Decision 18; `README.md` with provenance and licence), the branch's `.work/` handoff file (the 6B-2 section: this plan, every task unticked, the dependency records; the counsel item for the VP9/AV1 pool claims, OD12; the sub-project 8 note, OD4; the pointer to #18).

**Steps:** re-read each row of "Dependency and licence checks" at the pinned version and record `{version, date (CET), licence, source URL}`; verify each VP9 vector's SHA-1 against libvpx v1.17.0's `test/test-data.sha1`; record which DXVA VP9/AV1 structures the `windows` 0.62 crate provides (Decision 7).

**Failing tests first:** `check-crate-deps.test.mjs` `cros_codecs_features_refused`, `cros_libva_refused`, `gbm_refused`; `check-royalty-free.test.mjs` `h264_module_reference_refused`, `d3d11va_h264_profile_refused`, `d3d11va_hevc_picparams_refused`, `mf_capability_query_exempt`, `tests_exempt`, `vp9_and_av1_pass`; `check-release-binaries.test.mjs` `libva_needed_refused`, `h26x_symbol_in_binary_refused` and `h26x_generic_instantiation_refused` (fixture `nm` listings), `h26x_symbol_in_pdb_publics_refused` (a fixture `llvm-pdbutil` listing), `missing_artifact_fails`; `fin-media` `backend::tests::stateless_backends_listed`; `crates/fin-codecs/tests/vp9_vectors.rs` `vectors_match_libvpx_sha1`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media -p fin-codecs`, `rtk node scripts/gates.mjs`, `rtk pnpm test:gates` → PASS. **Commit** `chore(media): 6B-2 pins, backend names, royalty-free gates and tracker`.

### Task 2: The trimmed `cros-codecs` copy and its upstream tracking — tier: sonnet — A — hardware: software

**Depends on:** Task 1 (the gates' scripts directory, `deny.toml`).

**Files:** Create `third_party/cros-codecs/` (the trimmed crate: `Cargo.toml` with no features, no `[dev-dependencies]`, `log` without `release_max_level_debug`; `src/lib.rs`, `src/codec/{mod.rs, vp9/, av1/}`, the bit-reader and helper modules the two parsers use; the crate's `LICENSE`), `third_party/cros-codecs/UPSTREAM.md` (crate version, crates.io tarball SHA-256, upstream repository and commit, date read in CET, what was deleted and why: OD1/OD10), `third_party/cros-codecs/PATCHES.md` (empty list: every later Finisher change to the copy is listed here with its reason), `scripts/trim-cros-codecs.mjs` (from the pinned tarball, verified by SHA-256: extracts into `archive/`, keeps an allow-list of paths, rewrites `mod` lines and `Cargo.toml`, writes the result; reproducible), `scripts/check-cros-codecs-trim.mjs` (+ test; in `pnpm gates`; no network: compares the committed tree with a manifest of per-file BLAKE3 hashes the trim script writes, `third_party/cros-codecs/MANIFEST`, plus `PATCHES.md`'s listed files; refuses any path or `mod` named `h264`, `h265`, `hevc`, `vp8`), `scripts/cros-codecs-upstream.mjs` (developer tool: given a newer crates.io version, downloads it into `archive/`, diffs its `codec/{vp9,av1}` and helpers against the copy and prints what a re-trim would change). Modify the workspace `Cargo.toml` (`cros-codecs = { version = "=0.0.6", default-features = false }` plus `[patch.crates-io] cros-codecs = { path = "third_party/cros-codecs" }`), `THIRD_PARTY_NOTICES.md` (cros-codecs: BSD-3-Clause text, "trimmed copy: VP9 and AV1 parsers only"), `scripts/check-notices.mjs` if it needs the path, the branch's `.work/` handoff file (an upstream-tracking line: re-run `cros-codecs-upstream.mjs` at each 6x plan revision and before release; owner of the copy: the media sub-project).

**Steps:** before vendoring, read the crate tarball's `LICENSE` and `Cargo.toml` `license` field and record them; stop for the owner if it is not BSD-style. Run the trim; build `fin-codecs` against it; record the copy's line count and the deleted paths in `UPSTREAM.md`.

**Failing tests first:** `check-cros-codecs-trim.test.mjs` `h264_file_refused`, `h265_mod_line_refused`, `edited_file_without_patch_entry_refused`, `listed_patch_passes`, `matching_tree_passes`; `crates/fin-codecs/tests/cros_trim.rs` `vp9_and_av1_parsers_reachable` (the parser types Finisher uses resolve through the patched crate), `trimmed_crate_has_no_h26x` (walks `third_party/cros-codecs/src`).

- [ ] Tests → FAIL; implement; `rtk cargo build -p fin-codecs`, `rtk node scripts/gates.mjs`, `rtk pnpm test:gates` → PASS. **Commit** `chore(media): vendor a trimmed cros-codecs with VP9 and AV1 parsers only`.

### Task 3: Spike, software half — parsers, thread model, porting cost — tier: opus — A — hardware: software

**Depends on:** Task 2. Throwaway code in `archive/sp6/6b2-spike-sw/` (git-ignored); only conclusions land. Partly answered by the revision-2 review from the 0.0.6 source: the AV1 parser keeps its sequence header in `Rc`, so Decision 3a's thread model is required; the VP9 parser splits superframes itself.

**Steps:** (1) a scratch crate parses every Task 1 VP9 vector and an SVT-AV1 clip through the trimmed parsers, from outside the crate, inside one thread built from a `Send` factory; (2) measure what porting `cros-codecs`' `decoder/stateless/{vp9,av1}.rs` (from the upstream tarball) without `nix`/`VideoFrame` costs (lines; plumbing vs logic); (3) fill `DXVA_PicParams_VP9` and `DXVA_PicParams_AV1` for one key frame each from the parsed headers and record the fields with no direct parser counterpart.

**Go criteria:** (1)–(3) work; else the plan is revised before Batch B. **Commit** `docs(media): 6B-2 software spike record` (the spec only).

- [ ] Run; record; commit.

### Task 4: Spike, hardware half — D3D11VA VP9/AV1 decode on the Windows GPU bench — tier: opus — A — hardware: `win-gpu`

**Depends on:** Task 3. Throwaway code in `archive/sp6/6b2-spike-win/`.

**Steps:**
0. **Inventory, read-only:** OS build, the adapter's PCI ids and driver version (DXGI), the DXVA decoder profiles listed by `ID3D11VideoDevice` (VP9 profile 0/2, AV1 profile 0, and whether NV12/P010 are accepted), whether the VP9 and AV1 Video Extensions are installed (`Get-AppxPackage` read-only). Record by GPU class in the spec. Nothing is installed; a missing piece is reported to the owner.
1. Create the device with `D3D11_CREATE_DEVICE_VIDEO_SUPPORT` on the adapter (6B-1's `device_on`), a decoder for the VP9 profile, a texture array, output views.
2. Hand-feed one libvpx VP9 vector's key frame and first inter frame (trimmed parser → hand-filled `DXVA_PicParams_VP9`/`DXVA_Slice_VPx_Short`), decode, staging copy, compare with the vector's `.md5`. Then an SVT-AV1 key frame and one inter frame (`DXVA_PicParams_AV1`/`DXVA_Tile_AV1`), compared with dav1d; and one grain-on frame (Decision 7's grain output). Revision 4 adds: a VP9 inter frame with a fixed (non-switchable) interpolation filter, to settle `interp_filter`'s encoding (spec type or coded value); an AV1 frame with no quantizer matrix (`qm_*` = 0xFF).
3. Confirm Task 3's thread model with the real device inside the session thread; check `D3D11_QUERY_EVENT` waiting and what a removed device returns.
4. Run the spike inside 6B-1's AppContainer worker profile: does the decoder open? (Input to Task 14.)

**Go criteria** (record in the spec and `archive/sp6/6b2-spike.md`; durable conclusions become an as-built note in spec §6.1 at Task 19): step 2 decodes bit-exact for VP9 and AV1. **No-go** stops Batch W's hardware halves for the owner.

- [ ] Run; record; **Commit** `docs(media): 6B-2 D3D11VA spike record` (the spec only).

## Batch B: the portable stateless core (software)

### Task 5: The stateless decoder frame, the backend seam and the decoder hang guard — tier: opus — B — hardware: software

**Depends on:** Tasks 2, 3's go.

**Files:** Create `crates/fin-codecs/src/stateless/{mod.rs, decoder.rs, surfaces.rs, output.rs, guard.rs, recording.rs (cfg test/testing)}`, `crates/fin-codecs/src/session_decode.rs` (`DecoderSession`, Decision 9; beside `hung.rs`, sharing its clock helpers). Modify `lib.rs`, `registry.rs` (`d3d11va` decoders open inside a `DecoderSession` with the remaining candidates as fallbacks; every other decoder unchanged), `crates/fin-core` error codes (`DECODER_HUNG`, exit 5 in `crates/fin/src/output_codes_media.rs`; `GPU_UNAVAILABLE` reason `deviceRemoved`).

**What:** `StatelessDecoder<M: CodecMachine, B: StatelessBackend>` implementing `LocalDecoder`; the surface pool (Decision 8); `guard.rs` (limits and **framing checks before the parser** (revision 4): a VP9 chunk is non-empty and any superframe index lies inside it; AV1 is low-overhead OBUs only (forbidden and reserved bits 0, `obu_has_size_field` 1, each leb128 size inside the temporal unit); `catch_unwind` around every parser call → `MEDIA_CORRUPT {reason: bitstream}`, then poisoned and rebuilt at the next keyframe); `DecoderSession` (Decisions 3a and 9). **Patches to the trimmed copy** (revision 4, each a `PATCHES.md` entry with its test): the AV1 tile info's `mi_col_start`/`mi_col_end` read `mi_row_starts`; the film grain Y and Cr point counts are not bounds-checked (refuse > 14 and > 10); the AV1 parser probes Annex B on the first OBU (replace with a low-overhead-only constructor). Evidence: a mutation pass in the spike made VP9 panic on 102 of ~1,400 packets and AV1 on ~1,860 of 8,000 units, mostly an OBU size running past the unit.

**Failing tests first** (`tests/stateless_core.rs`, with a scripted fake machine and `RecordingBackend`): `output_in_presentation_order`, `flush_drops_references`, `finish_drains_everything`, `surfaces_bounded`, `resolution_change_reallocates`, `parser_panic_is_media_corrupt`, `panic_poisons_until_next_keyframe`, `oversized_unit_refused_before_parse`; `tests/decoder_session.rs`: `non_send_decoder_runs_on_its_thread`, `hang_falls_back_and_resumes_at_keyframe`, `device_removed_falls_back_like_a_hang`, `replay_buffer_cap_answers_restart`, `second_hang_is_decoder_hung`, `hang_without_candidate_is_decoder_hung`, `cancel_within_2s`, `drop_never_waits_on_a_hung_thread`, `hang_sets_retire_flag`, `software_decoders_have_no_session`, `mf_and_videotoolbox_have_no_session` (the predicate: only `d3d11va`); `crates/fin-workers/tests/media_look.rs` `warm_worker_retired_after_decoder_hang`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): stateless decoder core and decoder hang guard`.

### Task 6: The VP9 state machine — tier: opus — B (parallel with 7 after 5) — hardware: software

**Depends on:** Task 5.

**Files:** Create `crates/fin-codecs/src/stateless/vp9/{mod.rs, refs.rs, desc.rs}` (ported where it applies, attributed).

**What:** the eight reference slots and `refresh_frame_flags`; `show_existing_frame`; superframes (hidden frames decoded, not output); intra-only frames; `frame_size_with_refs` and resolution changes (reference scaling passed through when the backend says it can, else `CODEC_UNAVAILABLE {reason: refScaling}`); profile 0 and 2; profiles 1 and 3 refused `reason: chroma`; segmentation and loop-filter deltas carried across frames; `PictureDesc::Vp9`. Revision 5: `use_prev_frame_mvs` looks at the previous **decoded** frame; show-existing frames are skipped (counting them breaks `vp90-2-10-show-existing-frame` on the bench).

**Failing tests first** (`tests/stateless_vp9.rs`, over Task 1's vectors): output order and count equal each vector's `.md5` line order; `show_existing_frame_outputs_slot`, `superframe_hidden_frame_not_output`, `intra_only_resets_refs`, `resize_vector_refscaling_reported`, `profile2_accepted`, `profile1_refused_chroma`, `refresh_flags_follow_header`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): stateless VP9 state machine`.

### Task 7: The AV1 state machine and test stream builders — tier: opus — B (parallel with 6) — hardware: software

**Depends on:** Task 5.

**Files:** Create `crates/fin-codecs/src/stateless/av1/{mod.rs, refs.rs, tiles.rs, desc.rs}` (ported where it applies, attributed), `crates/fin-codecs/src/testing/av1w/{mod.rs, bits.rs, seq.rs, frame.rs, tile_group.rs}` (behind `testing`: Finisher's restricted AV1 OBU writer for structural test streams, with bit-offset tracking so #18's encoder can promote it to shipped code), `crates/fin-codecs/src/testing/av1_streams.rs`.

**What:** sequence header, temporal units and OBUs; the eight-slot reference map and `refresh_frame_flags`; `show_existing_frame` (including a key frame's refresh); tile groups (`submit` per group, in order); film grain parameters passed through; `OperatingPoint` 0 only; Main profile 8/10-bit 4:2:0 (High and Professional refused `reason: profile | chroma`); `PictureDesc::Av1`.

**Failing tests first** (`tests/stateless_av1.rs`): over SVT-AV1 clips: `reference_map_follows_refresh`, `film_grain_params_passed`, `ten_bit_accepted`, output order equals the frame ids; over builder streams: `show_existing_key_refreshes`, `tile_groups_submitted_in_order`, `operating_point_0_only`, `high_profile_refused`, `grain_update_zero_reuses_reference_params` (a builder stream with `update_grain = 0`: SVT-AV1 never signals it); testing-only SVT-AV1 knobs for 10-bit and film grain on the fixture encoder (revision 4: the workspace encoder does 8-bit without grain only); `av1w` tests: `sequence_header_round_trip`, `frame_header_round_trip`, `bit_offsets_point_at_fields`, `av1_streams_parse_back`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs --features testing` → PASS. **Commit** `feat(media): stateless AV1 state machine`.

### Task 8: Fuzz targets — tier: sonnet — B — hardware: software

**Depends on:** Tasks 6, 7.

**Files:** Create `crates/fin-codecs/fuzz/fuzz_targets/{stateless_vp9.rs, stateless_av1.rs, dxva_fill.rs}` (parser + guard + state machine over a `RecordingBackend`; `dxva_fill` also runs the DXVA filling of Task 12 once it lands), the nightly workflow entry (pinned actions unchanged), seed corpora from Task 1's vectors and Task 7's streams.

**Failing tests first:** `fuzz_targets_listed_in_nightly`; each target runs 60 s locally with `-timeout=10 -rss_limit_mb=2048` and no finding (recorded in the spec).

- [ ] Tests → FAIL; implement; fuzz 60 s each → PASS. **Commit** `test(media): fuzz the VP9 and AV1 stateless decoders`.

## Batch C: Linux software decode

### Task 9: libvpx VP9 decode on Linux — tier: opus — C — hardware: software

**Depends on:** Task 1.

**Files:** Create submodule `third_party/libvpx` (v1.17.0), `crates/fin-vpx-sys/{Cargo.toml, build.rs, shim/fin_vpx.c, shim/fin_vpx.h, config/<target>/{vpx_config.h, vpx_dsp_rtcd.h, vp9_rtcd.h, vpx_scale_rtcd.h}, src/lib.rs}`, `scripts/gen-vpx-config.mjs` (runs libvpx's `configure --disable-vp8 --disable-vp9-encoder --disable-examples --disable-tools --disable-docs --disable-unit-tests` in `archive/` per shipped Linux target and copies the generated headers; a developer tool), `crates/fin-codecs/src/vpx/{mod.rs, ffi.rs}`; `third_party/native.json` entry. Modify `crates/fin-codecs/Cargo.toml` (Linux target block), `scripts/check-native-deps.mjs`, `THIRD_PARTY_NOTICES.md` (libvpx licence and `PATENTS`).

**What:** `fin-vpx-sys` compiles the VP9 decoder sources with `cc` (x86_64: nasm; aarch64: NEON C intrinsics), refusing any other libvpx version until the source lists are re-checked; the shim owns every libvpx struct; threads as `DecodeThreads`; `libvpx` `DecoderBackend` (`software`) for profiles 0 and 2 (profiles 1/3 refused `reason: chroma`). Linux only (OD11).

**Failing tests first** (`tests/vpx.rs`): every committed vector decodes to its `.md5`; `profile1_refused_chroma`; `truncated_frame_is_decode_failed`; `threads_bit_exact_with_one`; `seek_through_frame_reader`; WebM and MP4 VP9 files muxed in the test decode with exact frame order; a ThreadSanitizer run recorded.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs vpx`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): libvpx VP9 decode on Linux`.

**As built (Batch C landing review, 2026-11-20):** every frame's coded size is held to `max_pixels` (and 16384 a side) in Rust before libvpx sees the packet, which allocates context state for a size before any frame buffer: an inter frame's written-out size or its `found_ref` slot's, the 8 slots tracked from `refresh_frame_flags` (keyframes all, intra-only its own, shown existing frames none, emptied on flush); an unreadable header, a reference no frame filled and a superframe index whose sizes reach past its frames are refused, a packet without an index goes to libvpx as a one-frame superframe (libvpx would decode a frame after the first's end), and a picture out is checked before its planes are copied; the shim's pool bound stays as a second line. THIRD_PARTY_NOTICES.md also carries `x86inc.asm`'s own 2005–2019 header notice.
Design (2026-11-20, Batch C landing review): a VP9 packet without a superframe index is one frame; libvpx gets it wrapped in a one-frame index and anything after that frame's end is not decoded (a frame's end is known only by decoding it, and the stateless parser reads such a chunk as one frame too; no muxer produces index-less packed frames).

**As built (#376, 2026-11-23): Linux aarch64.** The Batch C review (S3) had gated libvpx off on Linux aarch64, whose configuration had been generated with the host's gcc as a stand-in. `scripts/gen-vpx-config.mjs` now configures each target with its own GCC (the cross compiler `aarch64-linux-gnu-gcc` through libvpx's `CROSS` off aarch64; no stand-in) and refuses a result without the target's SIMD (configure turns Neon off silently when the compiler rejects `-march=armv8-a`); the real toolchain gives byte-identical files (87 sources, Neon C intrinsics, no dot product, i8mm or SVE), so `SHA256SUMS` stands. The gate is lifted: `fin-vpx-sys` builds libvpx and `fin-codecs` takes `vpx` on Linux x86_64 and aarch64, and the `vp9PluginLinux` guidance row is gone. Cross-built on an x86_64 Linux host (GCC 13.3) and run under qemu-user 8.2: `fin-vpx-sys` and `fin-codecs`' `vpx` and `probe` tests pass (every vector to its `.md5`, threads bit-exact with one); `probe`'s `hung_platform_decoder_dropped_in_time` overran its 16 s bound (~17 s) only with the suite run in parallel under emulation on a loaded host, and passes alone and with the suite serial; since #588 its bound is the deadline plus a healthy probe's time on the same host, and a Linux build on a processor without libvpx (riscv64, …) points VP9 to the codec plugin again (`vp9PluginLinux`). No native aarch64 Linux host has run it yet.

**Design (2026-11-20, Batch C landing review):** libvpx's generated config headers under crates/fin-vpx-sys/config/ are upstream's configure/rtcd output, exempt from the 600-line cap by path beside the vendored cros-codecs copy; the size gate now also caps hand-written C/C++ under crates/.

### Task 10: The Linux probe rows and guidance — tier: opus — C — hardware: software

**Depends on:** Task 9.

**Files:** Modify `crates/fin-codecs/src/probe/linux.rs`, `probe/guidance.rs` (`H26xPluginLinux` (code `codecPlugin`); `LinuxDecodeLater` and an unused `Batch::B6b2` deleted), `crates/fin-media/src/jobs/caps.rs`, `crates/fin-workers/src/media/caps_report.rs` if it still names `laterBatch` 6B-2, generated TS, `scripts/e2e/proxy-lib.mjs` (the Linux H.264 refusal's guidance is `codecPlugin`, not `laterBatch`).

**What:** Decision 19 (Linux). `backends()` on Linux: dav1d, `libvpx`, `svt-av1`; H.264 and HEVC rows carry `h26xPluginLinux` and no built-in backend; VP9 decodes `sw`.

**Failing tests first** (`tests/probe.rs` changes; it asserts `LinuxDecodeLater` today): `vp9_decodes_with_libvpx`, `h264_hevc_point_to_plugin`, `no_later_batch_6b2_left`; `fin-workers` `caps.rs` `linux_answer_with_libvpx_serialises`; `proxy-lib` case `linux_h264_points_to_plugin`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs -p fin-workers`, `rtk pnpm test:gates` → PASS. **Commit** `feat(media): libvpx and codec-plugin guidance in the Linux capability probe`.

## Batch W: Windows D3D11VA

### Task 11: The D3D11VA device, profiles and surfaces — tier: opus — W — hardware: software, then `win-gpu`

**Depends on:** Task 5.

**Files:** Create `crates/fin-codecs/src/d3d11va/{mod.rs, caps.rs, surfaces.rs, download.rs, sys/mod.rs, sys/device.rs}`. Modify `crates/fin-codecs/src/mf/sys/d3d.rs` (a `pub(crate)` video-device entry reusing `device_on`; MF unchanged), `lib.rs` (`#[cfg(windows)] pub mod d3d11va;`, `unsafe` list).

**What:** Decision 10's adapter choice (`FIN_D3D11VA_ADAPTER` override); `D3d11vaCaps` from `GetVideoDecoderProfileCount`/`GetVideoDecoderProfile`/`CheckVideoDecoderFormat`/`GetVideoDecoderConfig` **for the VP9 and AV1 GUIDs only** (Decision 5); the texture-array pool (Decision 8); the staging download (stride-correct, P010 MSB-aligned) under the session deadline with `D3D11_QUERY_EVENT`; device-removed mapping. The caps and pool logic sit behind a small trait so they are tested with a scripted fake on every OS. Revision 5: the `windows` 0.62 D3D11 video interfaces are `Send`, so the backend carries `PhantomData<*const ()>` to enforce Decision 3a (test `d3d11va_backend_is_not_send`); the decoder config chosen is one with `ConfigBitstreamRaw` 1 and no encryption (`guidConfigBitstreamEncryption` = `DXVA_NoEncrypt`); VP9 profile 2 uses P010 only (the bench lists NV12 too; P010 is MSB-aligned, low 6 bits 0); WARP refuses a video device (`DXGI_ERROR_UNSUPPORTED`), which is the no-DXVA answer.

**Failing tests first** (`tests/d3d11va_device.rs`; the fake on every OS): `pinned_adapter_with_profile_chosen`, `pinned_without_profile_falls_back_and_notes_it`, `adapter_is_none_while_copy_path_is_cpu`, `override_wins`, `h264_hevc_profiles_never_queried` (the fake lists them; `D3d11vaCaps` has none, and the fake records no query of their GUIDs), `p010_only_where_format_checked`, `pool_bounded`; Windows hardware (`FIN_REQUIRE_D3D11VA=1`): `real_device_caps_recorded`, `download_nv12_strides`, `download_p010_msb`, `device_removed_is_typed`.

- [ ] Tests → FAIL; implement; → PASS (software, `cargo check` Windows); on `win-gpu` → PASS. **Commit** `feat(media): D3D11VA device for VP9 and AV1`.

### Task 12: D3D11VA decode: VP9 and AV1 — tier: opus — W — hardware: software, then `win-gpu`

**Depends on:** Tasks 6, 7, 11.

**Files:** Create `crates/fin-codecs/src/d3d11va/dxva/{mod.rs, types.rs (if the `windows` crate lacks them), vp9.rs, av1.rs}` (portable, no `unsafe`), `crates/fin-codecs/src/d3d11va/decode.rs`, `crates/fin-codecs/tests/golden/dxva/` (buffer dumps). This task registers no probe candidate (Task 13 does).

**What:** Decision 7: `D3d11vaDecoderBackend: DecoderBackend` (`entry` = `d3d11va`, `hw` true, `adapter` None, `decodes` from `D3d11vaCaps`) and `StatelessBackend` for D3D11VA: `DecoderBeginFrame` (retry on `E_PENDING` under the deadline), `GetDecoderBuffer`/`ReleaseDecoderBuffer` for picture parameters, slice/tile control and bitstream, `SubmitDecoderBuffers`, `DecoderEndFrame`; reference indices from `SurfaceId`s; AV1 film grain per Decision 7. Revision 5 (bench-proven): VP9 `interp_filter` is the spec type (the parser's value), not the coded literal (test `fixed_interp_filter_is_spec_type`); VP9 slice size is the frame's own size; AV1 `qm_*` 0xFF without a matrix; the AV1 bitstream buffer is the tile-group payload and `DataOffset` = its base + the parser's `tile_offset`.

**Failing tests first** (`tests/dxva_fill.rs`, every OS): buffers for the VP9 vectors and an SVT-AV1 clip equal the golden dumps (written first by hand for the key frames from the DXVA specifications' semantics, then **re-blessed only from a bench run that is T3-exact**, `FIN_BLESS_DXVA=1`), `refs_by_surface_index`, `tile_offsets_exact`, `struct_sizes_match_dxva_h` (sizes from the spike: `DXVA_PicParams_VP9` 208 B, `DXVA_Slice_VPx_Short` 10 B, `DXVA_PicParams_AV1` 912 B, `DXVA_PicEntry_AV1` 36 B, `DXVA_Tile_AV1` 16 B; `types.rs` is written from Microsoft's DXVA VP9 and AV1 specifications, never copied from a MinGW/Wine header), `grain_fields_filled`; Windows hardware: `t3_vp9_equals_libvpx_md5` (profile 0; profile 2 where listed), `t3_av1_equals_dav1d` (8-bit; 10-bit where listed), `t3_av1_film_grain_equals_dav1d`, `t3_real_footage` (`FIN_MEDIA_FIXTURES`, skipped with a notice when absent), `random_access_through_frame_reader` (seek to frames 0, 17, 29 of a 30-frame GOP: ids exact).

- [ ] Tests → FAIL; implement; → PASS (software); on `win-gpu`: `FIN_REQUIRE_D3D11VA=1` → PASS, dumps blessed. **Commit** `feat(media): D3D11VA decode of VP9 and AV1`.

### Task 13: The Windows probe rows and guidance — tier: opus — W — hardware: software, then `win-gpu`

**Depends on:** Task 12. **Lands in two steps:** the software half (guidance, every fake test) merges when green; the `d3d11va` rows' registration merges only after the bench passed them. Until then a `d3d11va_rows_enabled()` constant (one place, flipped by the landing commit) keeps them out.

**Files:** Modify `crates/fin-codecs/src/probe/mf.rs` (the `d3d11va` candidates; split into `probe/mf/{mod.rs, d3d11va.rs}` if it nears 600 lines), `probe/guidance.rs` (`Gap::Vp9Extension`, `Gap::OtherDecodeAdapter`; the LTSC text names VP9), `crates/fin-media/src/jobs/caps.rs` (codes, generated TS), `crates/fin-codecs/src/probe/fixtures/` (an embedded VP9 vector key frame with its MD5, an SVT-AV1 key frame and a grain-on frame with their dav1d hashes).

**What:** Decision 19 (Windows) and Decision 6's order: for VP9 and AV1, `d3d11va` (fixture passed) before `mf-ms` before dav1d; H.264/HEVC rows untouched; a dropped row is avoided by every job (6B-1's `BackendAvoid`); `vp9Extension` when no VP9 decoder remains; the `GuidanceCode` reader check of Decision 21.

**Failing tests first** (`tests/probe.rs` additions, fakes): `d3d11va_before_mf_for_vp9_and_av1`, `fixture_mismatch_drops_row`, `hung_fixture_is_provisional`, `grain_fixture_failure_limits_row`, `no_vp9_anywhere_reports_vp9_extension`, `vp9_extension_text_and_code`, `ltsc_names_vp9`, `h264_hevc_rows_unchanged_on_windows` (and no `d3d11va` backend on them, even when the fake lists H.264/HEVC profiles), `other_adapter_reported`; `crates/fin-workers` `caps.rs` `windows_answer_with_d3d11va_serialises`; hardware: `report_matches_this_machine`.

- [ ] Tests → FAIL; implement; → PASS (software; then the bench; then the landing commit flips the rows on). **Commit** `feat(media): D3D11VA rows and VP9 guidance in the Windows capability probe`.

### Task 14: The Windows worker profile for D3D11VA — tier: sonnet — W — hardware: software, then `win-gpu`

**Depends on:** Task 12 (and Task 4 step 4's record). **Lands before Task 13's registration commit.**

**Files:** Modify `crates/fin-sandbox/src/windows/{capability.rs, grants.rs}` only if Task 4 found a missing grant (Decision 20), `crates/fin-workers/tests/media_sandbox.rs` (D3D11VA rows, Windows).

**Failing tests first:** hardware (`FIN_REQUIRE_D3D11VA=1`, the AppContainer profile on): `d3d11va_decode_under_profile` (a confined `media.probeDeep` of a VP9 file and of an AV1 file decodes on `d3d11va`), the escape suite unchanged; software: any new grant has a unit test naming its justification. Revision 5: Task 4 decoded VP9 and AV1 bit-exact under the worker profile with **no grant beyond the worker's** (Decision 20 confirmed); the hardware row must run non-elevated in the console session (an elevated session-0 shell cannot create the worker's private desktop).

- [ ] Tests → FAIL; implement; → PASS (software, bench). **Commit** `feat(sandbox): D3D11VA under the Windows worker profile`.

## Batch E: `media.frames` (software, lavapipe)

### Task 15: The frame feed: types, recipe, the GPU path and its key — tier: opus — E — hardware: software (lavapipe)

**Depends on:** Task 1.

**Files:** Create `crates/fin-media/src/jobs/frames.rs`, `crates/fin-media/src/frames/{mod.rs, size.rs, index_bin.rs}`, `crates/fin-compositor/src/scale/feed.rs` (`scale_feed`: rotation, `Planes::{Rgb8, Gray8}` readback; `scale/gpu.rs` gains the two `Planes` variants and their output stage, re-counted against 600 lines first), `crates/fin-compositor/src/reference/feed.rs`, `crates/fin-media/tests/frames.rs`, `crates/fin-compositor/tests/feed.rs`. Modify `crates/fin-media/src/cache.rs` (`FRAMES` recipe v1), `crates/fin-media/src/jobs/mod.rs`, `crates/fin-store/examples/export_schema.rs`, generated TS.

**What:** Decisions 13, 14 and 16.

**Failing tests first:** `fin-media`: `target_size_rules`, `index_bin_round_trip`, `index_bin_refuses_bad_magic`, `stride_and_rate_through_frame_at`, `limits_refused`, `key_includes_gpu_decoder_class_and_params`; `fin-compositor` (`FIN_GPU=software`, `FIN_REQUIRE_GPU=1`): `feed_rgb8_within_t1_of_reference`, `feed_rotation_applied`, `feed_gray8_is_bt709_luma`, `feed_hdr_pq_and_hlg_within_t1`, `feed_repeatable_on_one_adapter`, `feed_gpu_from_device_driver_id`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media -p fin-compositor`, `rtk pnpm --filter @finisher/core-types generate`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): frame feed recipe on the GPU colour path`.

### Task 16: The `media.frames` kind, commit and RPC — tier: opus — E — hardware: software (lavapipe)

**Depends on:** Task 15.

**Files:** Create `crates/fin-workers/src/media/frames.rs` (+ `frames_tests.rs`), `crates/fin-workers/tests/media_frames.rs`, `apps/finisherd/src/jobs/kinds/media.frames.ts`, `apps/finisherd/src/media/frames.ts`, `apps/finisherd/test/media-frames.test.ts`, `packages/contracts/src/media-frames.ts`. Modify `crates/fin-workers/src/media/mod.rs`, `apps/finisherd/src/media/wiring.ts`, `apps/finisherd/src/media/avoid.ts`, the 7C `KindSpec.reads` (the source file only).

**What:** Decision 17.

**Failing tests first:** `media_frames.rs` `feed_frame_ids_exact`, `adapter_mismatch_returns_actual_identity`, `crash_in_chunk_retries_only_that_chunk`, `original_missing_is_originals_missing`, `under_landlock_reads_only_its_source`; `media-frames.test.ts` "cache hit answers without a job", "dedupe by key joins a running job", "the key carries the pinned adapter's identity", "a different GPU identity misses the cache", "adapterChanged re-keys once, then fails", "an answer without driver_id is re-probed first", "no GPU refuses with GPU_UNAVAILABLE", "reach: another project's asset is NOT_FOUND", "meta and files are checked at commit".

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-workers`, `rtk pnpm --filter finisherd test` → PASS. **Commit** `feat(media): media.frames analysis frame feeds`.

## Batch F: diagnostics, e2e, validation and docs

### Task 17: Diagnostics and e2e — tier: sonnet — F — hardware: software (D3D11VA rows on `win-gpu`)

**Depends on:** Tasks 10, 13, 16.

**Files:** Modify `crates/fin-workers/src/media/diag.rs` (`render.stats` decode rows for `d3d11va`, `libvpx`), `scripts/e2e/proxy.mjs` + `proxy-lib.mjs` (Linux: a VP9 file always decodes, an H.264 file is `CODEC_UNAVAILABLE` with `codecPlugin` guidance; Windows: a VP9 and an AV1 file decode on `d3d11va` when listed; with `FIN_REQUIRE_PLATFORM_CODECS=1` the D3D11VA rows must run), create `scripts/e2e/frames.mjs` (a feed at a stride and at times, fetched through `media.url`, ids checked; a cache hit the second time).

**Failing tests first:** `pnpm test:gates` `proxy-lib` cases `linux_vp9_decodes`, `windows_vp9_av1_on_d3d11va_when_listed`; `frames-lib` cases; `diag_test.rs` `stateless_backends_named_in_render_stats`.

- [ ] Tests → FAIL; implement; `rtk pnpm e2e` → PASS (software rows; D3D11VA rows on the bench). **Commit** `test(media): 6B-2 diagnostics and e2e`.

### Task 18: Validation — tier: opus — F — hardware: the Windows GPU bench, plus software-only hosts

**Depends on:** Tasks 1–17.

Rows run on **the Windows GPU bench**, a **Windows host or VM without VP9/AV1 DXVA** (WARP, for the fallback and guidance rows), **Linux x86_64** (software) and the software adapters. Numbers go to `archive/sp6/6b2-validation.md` by role; durable conclusions to the spec (Task 19). 6B-2 is done when every row passes or has an accepted, recorded exception.

- [ ] 1. Full suites green on Linux (`FIN_REQUIRE_SERVER=1 cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e`) and on the bench with `FIN_REQUIRE_D3D11VA=1` and `FIN_REQUIRE_PLATFORM_CODECS=1`.
- [ ] 2. T3: per-fixture hashes of the VP9 vectors and AV1 clips agree between D3D11VA, libvpx (`.md5`) and dav1d, 8- and 10-bit; a backend that differs is dropped by the probe and recorded.
- [ ] 3. Decode throughput: 1080p and 2160p VP9/AV1 through D3D11VA vs `mf-ms` and dav1d on the bench, libvpx vs dav1d on Linux (record).
- [ ] 4. `DECODER_HUNG` and fallback on real hardware: a GPU reset (TDR) during decode, **forced by the owner** (the agent never changes registry or driver settings and never uses an elevated prompt), falls back to `mf-ms`/dav1d or fails typed; nothing hangs past the deadline.
- [ ] 5. Capability reports (codes only): `vp9Extension` on a host without VP9 DXVA and without the extension, `otherDecodeAdapter` (an iGPU+dGPU Windows host if at hand), `codecPlugin` for H.264/HEVC on Linux.
- [ ] 6. The AppContainer worker profile with D3D11VA: decode under the profile, the escape suite.
- [ ] 7. `media.frames`: a 10-minute 1080p clip at `maxSide` 256 every frame, time recorded (bench and lavapipe); repeatability on the bench's GPU (two runs, identical bytes); the same feed on lavapipe differs only within T1 and has a different key.
- [ ] 8. `check-release-binaries` on the release artifacts of all three OSes: no H.264/HEVC symbol; no libva `DT_NEEDED` on Linux; `check-cros-codecs-trim` green.
- [ ] 9. Fuzz: each target 3 × 60 s and one nightly run, no finding.

- [ ] Run; record; **Commit** `docs(media): 6B-2 validation record`.

### Task 19: Spec as built, architecture pointer, notices and tracker — tier: sonnet — F — hardware: software

**Depends on:** Task 18 (or its accepted exceptions).

**Files:** Modify `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (a new "Sub-batch 6B-2 as built" section at the next free number; the owner's royalty-free decision in §6.1 (no H.264/HEVC code, Linux H.264/HEVC through the codec plugin only, the trimmed `cros-codecs`), the §6.2 decode table (Windows VP9/AV1 through D3D11VA first; Linux VP9/AV1 software; Linux hardware decode deferred to #18), §6.4 (libvpx built, Linux only), §6.6 (plan written before the spike; VA-API deferred), §7.1 (no hardware AV1 proxy encoder yet), §3.3/§3.4 (the cache entry and 8D's ring), §7.2 (the GPU identity in the `frames` key), §13.2 (frame feeds are T1 across machines), §16 rows (`cros-codecs` trimmed copy; `cros-libva` not used; libvpx), **§16.4** (the VP9/AV1 pool claims accepted, on counsel's list), §17, §18), `docs/specs/2026-11-01-finisher-architecture-design.md` (§27 pointer), the sub-project 8 spec's analysis section (frame feeds are GPU-dependent within T1), `THIRD_PARTY_NOTICES.md`.

- [ ] Docs only; `rtk node scripts/gates.mjs` → PASS. **Commit** `docs(media): 6B-2 as built`.

## Revision 4: spike refinements

Task 3 (2026-11-18) went on all three criteria; record in Gitea issue #119 and the merge commit of Batch A. What the implementers must know:
- **Porting:** upstream's `decoder/stateless/{vp9,av1}.rs` are mostly plumbing (≈ 65 and ≈ 150 lines of logic worth porting; `stateless.rs` none). Tasks 6–7 write fresh machines with upstream as a reference (≈ 300 and ≈ 400 lines); its backend hooks map one to one onto `StatelessBackend`.
- **Thread model:** the AV1 parser is `!Send` (`Rc` sequence header), the VP9 parser `Send`; Decision 3a stands.
- **Computed by Finisher, not the parser (Task 12):** surface indices (AV1 `frame_refs[].Index` is the slot, not a texture index); per-slot reference sizes; `ref_frame_update` run by the caller after each frame; VP9 `use_prev_in_find_mv_refs` from the previous frame (libvpx's rule; check around show-existing frames in Task 6), bit depth − 8, the status-report counter; AV1 `width` is the upscaled width, `integer_mv` = `force_integer_mv || FrameIsIntra`, `order_hint_bits` 0 when order hints are off, `log2_restoration_unit_size` from the parser's size, `qm_*` 0xFF without a matrix, CDEF damping − 3 and the secondary strength back to its coded value (DXVA's packing, not VA-API's), film grain `matrix_coeff_is_identity` from the sequence header and raw `ar_coeffs` (+128), tile `DataOffset` rebased onto the bitstream buffer; order hints, sign bias and skip-mode frames are tracked by the driver per surface.

## Revision 5: hardware spike refinements

Task 4 (2026-11-18) went: on the AMD RDNA4 dGPU (PCI 1002:7550) and the AMD iGPU (1002:164E), 15 libvpx 4:2:0 vectors (219 shown frames, incl. intra-only, show-existing, superframes, resize with reference scaling, profile 2) equal their `.md5`, and six SVT-AV1 clips (240 frames: 8/10-bit, film grain, quantizer matrices, hidden and show-existing frames) equal dav1d; also under the AppContainer worker profile. Both adapters list VP9 profile 0 (NV12), VP9 profile 2 (NV12, P010) and AV1 profile 0 (NV12, P010), four configs each (one unencrypted), sizes up to 8192 × 4352. `D3D11_QUERY_EVENT` completes in < 1 ms; `E_PENDING` was not seen. **Not exercised yet** (Tasks 7, 12, 18 and real footage): device removal and real hangs, show-existing key frames, multi-tile AV1, superres, VP9 size increases, the smooth and sharp fixed VP9 filters.

## Needs hardware (recorded, not built blind)

| Task | Software half (CI) | Hardware half (the Windows GPU bench) |
|---|---|---|
| 1–3, 5–10, 15, 16 | all | none |
| 4 | — | inventory, then the go/no-go for Batch W's hardware halves |
| 11, 12 | fakes and the portable DXVA filling: every buffer, every error path | the real driver, T3, device removal; dumps blessed |
| 13 | fakes, guidance | `report_matches_this_machine`; the `d3d11va` registration lands after |
| 14 | grant unit tests | decode under the AppContainer profile |
| 17 | software rows | D3D11VA e2e rows |
| 18 | Linux and WARP rows | everything else |

## Deferred: Linux VA-API (issue #18)

Deferred by OD15 until a Linux host exposes a real Intel or AMD render node (`iHD` or `radeonsi`). The full task text is revision 2's (commit `e9e943f7`): its Task 2b (hardware spike), Task 7 (libva loader, allow-listed bindings from vendored libva 2.24.1 headers, `fin-va-fake`), Task 8 (VA-API device and surfaces), Task 9 (VA-API VP9/AV1 decode), Task 11 (VA-API AV1 proxy encode with the `av1w` header writer promoted from `testing` to shipped code), the `vaapi` half of Task 12 (probe rows; `libvaMissing`, `vaDriverMissing`, other-adapter guidance), Task 13 (Linux worker-profile rows, `LIBVA_*` forwarding) and the VA-API rows of Task 18, with revision 2's Decisions 4, 10–12, 19 (VA-API rows) and 20.

Owner answers that bind the deferred work:
- **OD1:** VP9 and AV1 only; no H.264/HEVC VA profile is queried, offered or bound.
- **OD6 + OD13:** the VA-API AV1 proxy encoder lands with its software half but **stays out of the probe until an AV1-encode-capable host passes its hardware rows.**
- **OD7:** other-GPU fallback, noted in the report.
- **OD14:** neither VM reachable today exposes a GPU; options in #18 (pass the Intel iGPU through to the KVM guest, or bare-metal Linux on the Windows PC, whose RX 9070 XT also encodes AV1).

- **Quality `envId` (#285):** the Linux encoder-quality `envId` has no driver part today. A VA-API encoder adds its driver's version to it (`fin-codecs` `quality_env.rs`), so a driver update makes its verdicts stale.

What 6B-2 leaves ready for it: `stateless/` and `StatelessBackend`, `DecoderSession` (one predicate), the trimmed copy, the gates (VA rules idle), libvpx and dav1d as the fallback candidates.

## Questions for the owner

Revision 2's five questions are answered (OD10–OD14). One new one follows from OD15; the plan uses the default (the first option) until the owner answers, in one named place (Decision 6).

**1. Which Windows decoder comes first for VP9 and AV1: D3D11VA or Media Foundation.** Media Foundation already decodes VP9 and AV1 on the GPU through the same DXVA hardware when Microsoft's free Store extensions are installed. D3D11VA does the same without the extensions, with Finisher's own reference logic proven bit-exact by the probe's fixtures and with the hang guard. *Where:* Decision 6, Task 13.
- **(a, recommended)** D3D11VA first where its fixture passed, Media Foundation next, then dav1d. Every Windows VP9/AV1 decode Finisher makes is one whose output it has checked; a D3D11VA problem falls back to MF automatically.
- (b) Media Foundation first, D3D11VA only where MF has no decoder (no extension). Windows behaviour stays 6B-1's wherever the extensions are installed; D3D11VA is then a gap filler and is used on fewer machines.

## Review fixes

**Revision 1** (reviewer: a fresh Claude Opus 5.5; on `2c85cc3a`): blockers B1–B3 and 16 should-fix items, taken in `8c13da3c`; B1 and B3's H.264/HEVC parts became moot in revision 2.

**Revision 2** (reviewer: a fresh Claude Opus 5.5 on the "o" account, native subagent; on `85fffb08`): B1 (spike split into software and hardware halves), S1 (own AV1 header writer: now `testing`-only until #18), S2 (GPU identity reused), S3 (packet replay in `DecoderSession`), S4 (session predicate: now `d3d11va`), S5 (film grain on a separate output), S6 (`check-release-binaries` in the release job), S7–S11 and the optional items, all taken in `e9e943f7` and carried into revision 3 where they still apply.

**Revision 5** (2026-11-18): Task 4's hardware spike refinements (below); coordinator, not re-reviewed.

**Revision 4** (2026-11-18): Task 3's spike refinements (below); coordinator, not re-reviewed.

**Revision 3** (2026-11-18): owner answers OD10–OD15 applied; VA-API moved to "Deferred" and #18; D3D11VA re-planned for VP9/AV1 (Batch W); the trimmed `cros-codecs` copy added (Task 2); tasks renumbered 1–19. Not re-reviewed.
