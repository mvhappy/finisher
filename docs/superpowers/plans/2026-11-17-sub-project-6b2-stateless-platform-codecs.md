# Sub-project 6B-2: Stateless platform codecs — Implementation Plan (revision 2)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the stateless state machines, the libva parameter filling, reference-surface management, the AV1 encoder's headers and rate control, the frame feed's GPU path and key, the probe rows, every T3 suite), `sonnet` for plumbing (tracker, gates, guidance, sandbox rows, e2e, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** Each task also names the **hardware** it needs: `software` (any Linux x86_64 host, CI) or `linux-va` (a Linux host with an Intel or AMD GPU and its VA-API driver; the owner's Linux GPU worker, see "Hardware"). A task marked with hardware is never built blind: its software half lands first, its hardware half on the host.

**Revision 2 (2026-11-17)** applies the owner's answers to revision 1's nine questions ("Owner decisions" below). Revision 1 (`2c85cc3a`, `8c13da3c`) planned H.264 and HEVC stateless decoding, D3D11VA and an H.264 VA-API proxy encoder; **all three are removed** by the owner's royalty-free rule, and the plan is rewritten around VP9 and AV1.

**Goal:** the royalty-free stateless hardware decoders and hardware proxy encoder that 6B-1 left out (spec §6.1, §6.2, §6.6, §19 row 6B-2, as narrowed by the owner), and the analysis frame feed. After 6B-2:
- **Linux decodes VP9 and AV1 on Intel and AMD GPUs through VA-API**, with **libva loaded at run time, never linked**: a binary on a machine without libva starts, and the capability report says what is missing and how to fix it;
- **Linux decodes VP9 in software through libvpx** wherever VA-API cannot (6B-1 plan Decision 16), and AV1 through dav1d as today, so VP9 and AV1 always decode on Linux;
- **Linux encodes AV1 proxies through VA-API** on GPUs with an AV1 encoder (`gpu` class, `EncodePurpose::Proxy` only, owner decision 9 / F3); every other machine keeps SVT-AV1 for proxies, and export is unchanged;
- **H.264 and HEVC get no Finisher code at all.** They stay on the OS decoders (VideoToolbox; Media Foundation). On Linux they decode only through a user-installed codec plugin (8H, "codec backends as plugins"), and the capability report says so;
- **No D3D11VA in v1** (Decision 6: Media Foundation already decodes VP9 and AV1 with Microsoft's free extensions, and dav1d decodes AV1 on every Windows machine);
- **`media.frames`** (spec §3.3, §7.2 `frames` recipe, pl §5) makes analysis frame feeds (`rgb8` or `gray8`, at `maxSide`, at times or a stride) into the media cache on the **GPU**, keyed by the GPU's identity, an `item` per chunk, for sub-project 8's analyzers (the plugin host call that copies a feed into a plugin's `in/` ring is 8D's, as `media.pcm` was 8C's).

**Spec:** `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (*spec §n*): §3.2 item 6 (items), **§3.3** (`media.frames` row), §3.4 (rings, the 256 MiB cap), **§3.5 and §3.5.1** (the worker profile's GPU rows, as built by 7C and 6B-1), §5.2 (adapter pin), §5.4 (zero-copy is 6G), **§6.1, §6.2, §6.4 (libvpx row), §6.6**, §7.1 (proxy rules), §7.2 (`frames` recipe), §10.1 (tone mapping), §13.1–13.3 and **§13.5** (codec conformance), §14 (proxy budgets), §15, **§16.4** (patents), §17, §18 (`stateless` backend), §19, **§26** (6B-1 as built). Where this plan and the spec disagree, the owner's decisions of 2026-11-17 win and Task 19 corrects the spec.

**Depends on (spec §19):** 6B-1 (as built, except its Windows Tasks 6–8, which 6B-2 no longer needs). Batches A, D and E start now; B and the software halves of C after Task 2a (software, now); the hardware halves of C after Task 2b on a GPU host (Owner question 4).

**Provisional after Batch A (deviation from spec §6.6).** Spec §6.6 says 6B-2's first task is a spike "before the rest is planned". Batches B, C and F are written now but stay **provisional until Task 2a (software) and, for their hardware halves, Task 2b record their go**: a spike result that contradicts a decision here (parser-only `cros-codecs`, the thread model of Decision 3a, the bindings of Decision 4, the AV1 encoder's header path of Decision 12) is written into this plan as a revision before the affected batch starts. Batch E does not depend on the spike. Task 19 records the deviation in spec §6.6.

**Builds on, as built** (read at integration `home/sp4c-edit-breadth` `d94f141f`, 2026-11-17):
- `fin-media::backend` (`backend.rs`): `VendorClass {Os, Gpu, Software, Plugin}`, `EncodePurpose`, `encoder_allowed(class, codec, purpose)` (a `gpu` encoder for anything but `Proxy` is `CODEC_UNAVAILABLE {direction: encode, reason: gpuForDistributed}`), `BACKENDS` (`videotoolbox`, `mf-ms`, `mf-hw`, `dav1d`, `svt-av1`; the doc comment reserves `vaapi` (`gpu`), `libvpx` (`software`)).
- `fin-codecs`: `VideoDecoder`, `VideoEncoder` (`traits.rs`); `DecoderBackend`/`EncoderBackend`, `ProbeResult {preferring, avoiding}`, `open_decoder`, `open_encoder` (`registry.rs`: hardware first, then class order, same adapter, policy-filtered); `EncoderSession` with `ENCODER_HUNG` (`hung.rs`, 581 lines); `probe/{mod, clip, guidance, apple, linux, owed}.rs` (`DECODE_DEADLINE` 4 s; the 16-frame 540p encoder clip, `intraFps`, `sessionLimit`, `excluded`, `dropped`, `provisional`); `Gap` (`guidance.rs`: `LinuxDecodeLater` = `laterBatch` 6B-2 for H.264, HEVC and VP9 on Linux; `Av1Extension`; `H264ExportPluginLinux`; `GpuDriverDecode`; …); `FrameReader`.
- `fin-workers` `media/`: `proxy.rs`, **`scale.rs`** (`Compositor::scale_nv12`: the compositor's colour path, tone-mapped to BT.709 SDR, into tight NV12: the GPU path the frame feed extends), `pcm.rs` (the chunked-entry precedent), `caps.rs`; `finisherd` `jobs/kinds/media.proxy.ts` (`proxyCodec(report)` = `h264` when the report has a hardware H.264 encoder, else `av1`; `proxyResources` = `hwenc` when the report has a hardware encoder of the codec), `media/caps.ts` (`hwencSize`, the 6D adapter pin), `media/avoid.ts`.
- `fin-media::jobs::look::GpuAdapter {backend, device_type, name, vendor, device, driver_major, software, driver_id: Option<String>, …}` and `fin_compositor::device::driver_id(driver, driver_info)` (16 hex digits of BLAKE3 over the driver's name and version text; `None` in answers from before it existed): the frame feed's GPU identity reuses them (Decision 14).
- `fin-sandbox`: `data/linux/gpu.txt` (no `/sys/devices/pci*` row: 6B-1 §26.7 residual 10), the ICD-variable grants, the shared Mesa shader cache grants.
- `third_party/runtime.json`, `scripts/check-runtime-libs.mjs`, `check-native-deps.mjs`, `check-notices.mjs`, `check-encoder-call-sites.mjs`, `check-crate-deps.mjs`; `libloading` 0.9.0 already in `Cargo.lock` (transitively).

**Architecture (6B-2 slice):**
- **`fin-codecs::stateless`** (new, portable, no `unsafe`): Finisher's own stateless decoder state machines for **VP9 and AV1** over **`cros-codecs`' VP9 and AV1 parsers only** (the crate with no features). A `StatelessBackend` trait (surfaces, `begin_picture`, `submit`, `end_picture`, `download`) is implemented once, by `vaapi`; the seam stays so a later backend (6G's NVDEC, or a D3D11VA if ever wanted) reuses the machines.
- **`fin-codecs::vaapi`** (Linux; `unsafe` allowed in `vaapi/sys/`): the libva loader (`libloading`, `libva.so.2` and `libva-drm.so.2` by name), committed bindings generated from vendored libva headers and allow-listed to VP9, AV1 and the core API (Decision 4), the device, decode buffers for VP9 and AV1, the AV1 proxy encoder, and the probe's Linux rows.
- **`fin-vpx-sys`** (new, Linux only, target-gated like `fin-aacenc-sys`): libvpx's VP9 decoder built from a pinned submodule with `cc`, behind a small C shim; `fin-codecs::vpx` wraps it.
- **`fin-media`**: `BACKENDS` gains `vaapi` (`gpu`), `libvpx` (`software`); `jobs/frames.rs` (`FramesParams`, `FramesResult`, `FramesSample`, `FeedGpu`); `cache.rs` gains the `frames` recipe v1.
- **`fin-compositor`**: `Compositor::scale_feed` (beside `scale_nv12` in `scale/gpu.rs`: the same `encode_scale` colour path with new `Planes::{Rgb8, Gray8}` outputs, plus the source's rotation) and its CPU twin `reference::scale_feed`.
- **`fin-workers`**: `media/frames.rs` (the kind).
- **`finisherd`**: `jobs/kinds/media.frames.ts`, `media/frames.ts`, the `media.frames` RPC; `FAMILY_ENV` gains the libva variables (Decision 11).

**Tech stack:** Rust 1.99.1 (`rust-toolchain.toml`). New crates and sources, checked by Task 1 at the exact versions: `cros-codecs` **=0.0.6** (BSD-3-Clause, 2025-06-18; no features); `libloading` **=0.9.0** (ISC, 2025-11-05; 0.9.1 of 2026-11-13 is younger than 7 days); libva headers at tag **2.24.1** (MIT, 2026-07-08; headers only, never built or linked); libvpx at tag **v1.17.0** (BSD-3-Clause plus its `PATENTS` grant, 2026-08-21; VP9 decoder only).

## Owner decisions (2026-11-17)

The owner answered revision 1's questions. Each is recorded here with where it lands; the decision numbers below refer to "Decisions taken here".

- **OD1 — royalty-free codecs only** (owner: *"if it adds any patenting or licensing we should not add it"*). 6B-2 adds **no H.264 or HEVC code**: no parser use, no state machine, no VA-API or D3D11VA path, no H.264 proxy encode. H.264 and HEVC stay on VideoToolbox and Media Foundation; on Linux they come only through a user-installed codec plugin (8H), with guidance in the capability report. 6B-2 covers VP9 and AV1 through VA-API. D3D11VA only if it adds royalty-free value over Media Foundation (VP9/AV1 where MF lacks them), else cut: decided with evidence in Decision 6 (**cut**). → Decisions 1, 5, 6, 17; Tasks 1, 12, 14; the gate of Global Constraints. **Known risk for counsel:** third-party patent pools (Sisvel's VP9 and AV1 pools since 2019, and Avanci Video's streaming-codec programme) claim patents essential to VP9 and AV1 despite Google's and AOMedia's royalty-free grants; recorded in spec §16.4 by Task 19 and added to the counsel list in `TASKS.md` by Task 1.
- **OD2 — `cros-codecs`: parsers only** (VP9 and AV1 parsers now), plus Finisher's own portable state machines. → Decisions 1–2, Tasks 4–5.
- **OD3 — decoder hang guard:** with software fallback, resuming from the last keyframe, else `DECODER_HUNG`; the worker is retired after the job. → Decision 9, Task 3.
- **OD4 — `media.frames` on the GPU** (the owner's choice, against revision 1's recommendation of a CPU path): faster, machine-dependent, with the GPU's identity in the cache key. **Sub-project 8's bit-exact plans must account for this: analysis results computed from feeds can differ across machines** (within T1 per pixel; a detector's threshold can flip). → Decisions 13–14, Task 15; recorded for sub-project 8 by Tasks 1 and 19.
- **OD5 — frame source: originals only;** an offline original is `ORIGINALS_MISSING`. → Decision 15.
- **OD6 — proxy encode: AV1 proxies through VA-API** on GPUs with an AV1 encoder; the others keep software encoding (SVT-AV1). → Decision 12, Task 11.
- **OD7 — other-GPU fallback: yes.** VA-API on another GPU than the pinned one, noted in the report. → Decision 10, Task 8.
- **OD8 — interlaced H.264/HEVC: moot** (no H.264/HEVC in 6B-2); the question is dropped. VP9 and AV1 have no interlaced coding.
- **OD9 — hardware and landing:** the owner's Linux GPU worker (an Intel or AMD GPU) runs Task 2b's hardware spike and every `linux-va` row, on the Claude "m" account. Its `vainfo` and driver are checked first; installing a driver package needs the owner's sudo, so the agent asks and never installs. Software-provable batches land as they pass; the VA-API hardware rows (Task 12's probe registration, and each hardware-dependent claim) land after that host passes them. → "Batches", "Hardware".

## Dependency and licence checks

Read on 2026-11-17 from the primary sources (crates.io API, the repositories' LICENSE/COPYING at the tag); Task 1 re-reads each at the pinned version and records it in `TASKS.md` and `third_party/native.json`/`runtime.json`.

| Component | Version, date | Licence | Use | Verdict |
|---|---|---|---|---|
| `cros-codecs` | 0.0.6, 2025-06-18 (newest; nearly idle since 2025-03) | BSD-3-Clause | the **VP9 and AV1** parsers only (its AV1 synthesizer is not used: Decision 12); **no features** | allowed. Featureless it pulls only `log`. Its `backend` and `vaapi` features (Unix-only state machines, libgbm, `cros-libva`) are never enabled (Decision 1). The crate has no per-codec features, so its H.264/HEVC modules are compiled into its rlib; **Finisher references none of them and a gate proves the shipped binaries contain none of their code** (Global Constraints; Owner question 2) |
| `cros-libva` | 0.0.13 | BSD-3-Clause | **not used** (links libva at build time) | not a dependency |
| `libloading` | 0.9.0, 2025-11-05 | ISC | load libva at run time | allowed |
| libva | 2.24.1, 2026-07-08 | MIT (`COPYING`) | headers vendored for generating bindings; the library is the user's OS component | allowed; `third_party/runtime.json` `provider: os` |
| VA drivers (Intel `iHD`, Mesa `radeonsi`) | the user's | MIT | loaded by libva, never by Finisher | not shipped |
| libvpx | v1.17.0, 2026-08-21 | BSD-3-Clause + `PATENTS` (royalty-free grant) | VP9 decode on Linux | allowed (spec §6.4 row) |

`cros-codecs` sets `log`'s `release_max_level_debug` feature, which Cargo unifies over the workspace. Task 1 records whether any Finisher diagnostic depends on `log` `trace!` output in release; if one does, the task stops and the owner decides (a `[patch]` of the one-line manifest is the fallback).

**Test data (Decision 18).** No `cros-codecs` stream of unclear provenance is used (its H.264/HEVC streams are irrelevant now; its `test-25fps.*` and `resolution_change_500frames` are "same as Chromium's" with no licence; its AV1 directory has no README).
- **VP9:** libvpx's own test vectors (`vp90-2-*`, `vp91-2-*`, `vp92-2-*`; BSD-3-Clause with libvpx), each verified by Task 1 against libvpx v1.17.0's `test/test-data.sha1` and committed with its `.md5` under `crates/fin-codecs/tests/data/vp9/` (≤ 2 MiB in all): show-existing-frame, intra-only, resize, superframes (`vp90-2-22-svc_1280x720_3.ivf` or the smallest vector that has one), odd sizes, profile 2 10-bit, profile 1 4:4:4 (for the refusal).
- **AV1:** SVT-AV1 clips encoded in the test from `fin-media::testing` frame-id patterns (8- and 10-bit, film grain on and off; our own output), and structural OBU streams written by the tests with Finisher's `av1w` writer (Task 5).
- **Per-fixture T3 hashes** are committed under `crates/fin-codecs/tests/golden/t3/` (hashes, not media). Real footage stays in `FIN_MEDIA_FIXTURES`.

## Global Constraints

**Code**
- MIT. No GPL/LGPL/AGPL/SSPL/EUPL in shipped code; `pnpm gates` runs cargo-deny and the native, notices, run-time library and encoder call-site gates. Every dependency at least 7 days old at its pinned version.
- **No H.264 or HEVC code (OD1).** A new gate, `scripts/check-royalty-free.mjs` (+ tests, in `pnpm gates`), fails when:
  - shipped Rust (not tests, not `fin-va-fake`, which names H.264 profiles only as raw integers in its scripted driver lists) outside `vaapi/sys/bindings.rs` names `cros_codecs::codec::h264`, `cros_codecs::codec::h265`, `VAProfileH264*`, `VAProfileHEVC*`, or any `VA*BufferH264`/`VA*BufferHEVC` type;
  - the generated `bindings.rs` contains any `H264`/`HEVC`/`JPEG`/`VC1`/`MPEG2`/`VP8` **struct** or function (the bindgen allow-list leaves them out; only the `VAProfile` enum's constants remain, since bindgen emits an enum whole);
  - the shipped release binaries on Linux contain a symbol whose demangled name mentions `cros_codecs::codec::h264` or `cros_codecs::codec::h265` **anywhere** (so generic instantiations such as `drop_in_place<…h264…>` count). `pnpm gates` builds nothing, so this rule and the `DT_NEEDED` rule below live in `scripts/check-release-binaries.mjs`, run by the CI release job on the shipped artifacts (`--artifact <path>`), which **fails when an artifact is missing** rather than passing vacuously. The release profile keeps symbols (no `strip`), Rust links with function sections and `--gc-sections`, and LTO or inlining only removes symbols; code can only be inlined into Finisher if Finisher references it, which the first rule refuses;
  - the VA-API probe reports or a decoder backend accepts an H.264 or HEVC profile (a probe test, Task 12).
- **libva is never linked.** No `-lva`, no `pkg-config` of libva, no `cros-libva`: `check-release-binaries.mjs` (above) refuses a `DT_NEEDED` entry for `libva*`, `libgbm*` or `libdrm*` in the shipped Linux binaries (`readelf -d`); `check-crate-deps` forbids `cros-libva`, `gbm`, `gbm-sys`, `drm`, `nix`-through-`cros-codecs` and any `cros-codecs` feature.
- **The encoder policy is unchanged and cannot be bypassed:** VA-API AV1 encode is a `gpu` `EncoderBackend` reached only through `open_encoder`; `check-encoder-call-sites.mjs` gains the VA-API encode primitives (`VAEntrypointEncSlice`, `VAEntrypointEncSliceLP`, `VAEncSequenceParameterBufferAV1`, `VAEncPictureParameterBufferAV1`, `VAEncTileGroupBufferAV1`, `vaCreateConfig` with an encode entrypoint) allowed only in `vaapi/encode/` and `vaapi/sys/`.
- **`unsafe` only where declared:** `vaapi/sys/` joins the `lib.rs` list; every `unsafe` block has `// SAFETY:`. `stateless/` has none.
- **Untrusted bitstreams:** `cros-codecs`' parsers run on hostile input inside the worker (the AV1 parser has 56 `unwrap()`s at 0.0.6; VP9's declares `clippy::unwrap_used` and has none), so every parser call is behind Finisher's limits (sizes and counts checked before parsing, as `fin-container` does for `mp4-atom`) and a `catch_unwind` that turns a panic into `MEDIA_CORRUPT {reason: bitstream}`. A caught panic **poisons** the decoder: it is dropped and rebuilt at the next keyframe, and frames before it are `DECODE_FAILED`. Stack overflows, allocation aborts and endless loops are bounded by the session deadline (Decision 9) and 5C's crash isolation. The release profile unwinds. Fuzz targets cover parser plus state machine with `-timeout=10 -rss_limit_mb=2048` (Task 6). A finding the pre-checks cannot prevent is fixed by Finisher's own parser for that syntax element, never by a silent fork.
- **No host names in tracked files.** Hardware is named by class (Intel Gen12 iGPU, AMD RDNA3 dGPU, …); the owner's Linux GPU worker is "the Linux GPU host".
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500. Re-count with `wc -l` before each edit. `hung.rs` (581) and `probe/mod.rs` (449) are near their limits; new code goes in new files.
- **TypeScript model types are generated:** `FramesParams`, `FramesResult`, `FeedGpu` and any new capability field derive `JsonSchema`, are listed in `crates/fin-store/examples/export_schema.rs` and regenerated.
- **Errors** are `{code, message, details, fix?}`. New: `DECODER_HUNG {backend, adapter}` (exit 5); `GuidanceCode` variants `libvaMissing`, `vaDriverMissing`, `vaapiOtherAdapter`, `vp9Extension` (Tasks 12, 14); the new `Gap::H26xPluginLinux` maps to the existing `codecPlugin` code, as every plugin gap does. Reused: `CODEC_UNAVAILABLE {reason: profile | bitDepth | chroma | size | refScaling}`, `DECODE_FAILED`, `MEDIA_CORRUPT {reason: bitstream}`, `ENCODER_HUNG`, `MEDIA_LIMIT {limit: surfaces | frameFeedBytes | frameFeedFrames}`, `ORIGINALS_MISSING`, `GPU_UNAVAILABLE` (new reason `adapterChanged`, Decision 17).

**Determinism** (spec §13.2–13.4)
- Decoding is normative: **T3**. Every VA-API decode of an 8-bit (and, where both sides have one, 10-bit) fixture equals the software decoder's planes (dav1d for AV1, libvpx for VP9). A driver that differs is dropped by the probe (its fixture fails) and recorded.
- **Frame feeds are not cross-machine deterministic (OD4).** They are the compositor's GPU colour path: **T1** against the CPU reference compositor on every adapter, and byte-repeatable on one adapter and driver (Task 15 proves repeatability; an adapter that is not repeatable is recorded and its feeds are still keyed by it). The cache key carries the GPU's identity (Decision 14), so a feed made on one machine is never served as another's.
- 6B-2 changes no T0 hash or T1 reference: **no `RENDER_VERSION` bump**. Encoded output is never byte-compared across machines (§13.4 as built).

**Testing**
- `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk node scripts/gates.mjs`, `rtk pnpm test:gates`, `rtk pnpm e2e`. GPU tests on lavapipe (`FIN_GPU=software`, `FIN_REQUIRE_GPU=1`).
- **What software proves:** the state machines, against a recording `StatelessBackend` (Decision 3), libvpx's vectors and test-written streams; the libva loader, device logic and every parameter buffer, against **`fin-va-fake`**, a test-only `cdylib` that exports the libva entry points Finisher resolves, records every buffer and answers from a scripted driver profile (Intel-like, AMD-like, no-driver, AV1-encode-capable, a driver that hangs in `vaSyncSurface`). `cargo test` does not build a `cdylib` it does not depend on, so `fin-codecs/tests/support/va_fake.rs` builds it once per run (`cargo build -p fin-va-fake --target-dir <target>/va-fake`, a separate target directory so the running `cargo test` never waits on its own build lock, under a file lock) and points `FIN_TEST_LIBVA_DIR` at it; CI's Rust test step builds it first. Also: libvpx VP9 decode; the AV1 encoder's headers (parsed back with `cros-codecs`' AV1 parser) and rate-control state; the probe rows and guidance; the sandbox grants as lists; `media.frames` end to end on lavapipe.
- **What needs hardware** (`linux-va`): that a real driver accepts the buffers and the planes are T3-exact; AV1 encode speed and the proxy floor; real hangs; strace of the files a real driver opens under Landlock. Hardware rows skip with a notice; `FIN_REQUIRE_VAAPI=1` makes them fail instead (and `FIN_REQUIRE_VAAPI_AV1ENC=1` for the encoder rows). `FIN_REQUIRE_PLATFORM_CODECS=1` keeps its 6B-1 meaning and now also requires VA-API VP9/AV1 decode on Linux.
- Parameter buffers a hardware run proved T3-exact are recorded as golden buffer dumps (`fin-codecs/tests/golden/va/*.json`, our own output), so a later software run catches a regression without the hardware.

## Hardware

- **The Linux GPU host** (OD9): the owner's Linux GPU worker, reached through T3 Code as a linked environment, agent on the Claude "m" account. Its inventory (Task 2b step 0, read-only: `lspci`, render nodes, libva and driver packages, `vainfo` per render node) is recorded in `TASKS.md` by GPU class, never by host name. **A missing driver package or tool is reported to the owner with its package name; the agent never installs and never uses sudo.**
- **Inventory of 2026-11-17 (read-only, Claude "m" account): the host as reached has no usable GPU.** It is a Hyper-V virtual machine: `lspci` lists no PCI devices, the only DRM device is the Hyper-V synthetic framebuffer (`hyperv_drm`, vendor `0x1414`) with no `renderD*` node, and there is no `/dev/dxg`. The user-space stack is complete (libva 2.20, Intel `iHD` 24.1 and `i965`, Mesa 25.2.8 VA drivers; `strace` present; Landlock enabled); `vainfo` is not installed (Ubuntu package `vainfo`) but would find no device. **No driver package is missing: the physical GPU is not visible to the VM.** Free disk was 22 GB, below the owner's 25 GB rule. Batch B and every software half go ahead meanwhile (Task 2a). Task 2b and every `linux-va` row are therefore **blocked until the owner makes a GPU visible** (Owner question 4); Task 2a and every software-provable task are not blocked.
- What each GPU class can prove: VP9 profile 0 decode (Intel Gen9+, AMD VCN parts: Raven APUs, Navi and later; the Vega 10 dGPU's UVD has none), VP9 profile 2 (Intel Gen9.5+/Kaby Lake+, the same AMD VCN parts where Mesa lists it), AV1 decode (Intel Gen12+/Tiger Lake+, AMD RDNA2+), **AV1 encode (Intel Arc/DG2 and Meteor Lake or later through `iHD`'s low-power entrypoint; AMD RDNA3 or later through `radeonsi`)**. A row the host's GPU cannot run stays unproven: its code lands with its software half, and its probe registration waits for a host that can (Owner question 1 if no such host exists).
- No Windows or macOS host is needed by 6B-2 (Decision 6). Task 14's Windows guidance row is checked on Windows by 6B-1's own Windows validation.

## Batches

| Batch | Tasks | Needs | Hardware | Branch | Can run beside |
|---|---|---|---|---|---|
| **A** Foundations and the spike | 1, 2a, 2b | integration (now) | 2a software; 2b `linux-va` | `sp6b2-a` (2b `sp6b2-spike-va`) | E |
| **B** The portable stateless core | 3–6 | Tasks 1, 2a | software | `sp6b2-b` | E |
| **C** VA-API and libvpx | 7–13 | B (10 needs only Task 1); hardware halves Task 2b | 7, 10 software; 8, 9, 11–13 software half then `linux-va` | `sp6b2-c` | E |
| **D** Windows guidance | 14 | Task 1 | software | `sp6b2-d` | any |
| **E** `media.frames` | 15–16 | Task 1 | software (lavapipe) | `sp6b2-e` | A–D |
| **F** Diagnostics, e2e, validation, docs | 17–19 | C, E | 18 on `linux-va` | `sp6b2-f`, `sp6b2-f-linux` | — |

**Landing (OD9):** every batch merges into `sp6b2` (from integration) green on Linux x86_64 and `sp6b2` fast-forwards into integration after each batch. Software-provable tasks land as they pass. **Hardware-dependent claims land only after the Linux GPU host passes them (Task 2b first):** Task 12's registration of `vaapi` rows in the probe (until then the VA-API code is present but no candidate is offered, so users see libvpx and dav1d), and the encoder row separately from the decoder rows (Task 12 registers the AV1 encoder only once Task 11's hardware rows passed on an AV1-encode-capable GPU). This replaces owner decision 8's "green on all three OSes" for 6B-2: there is no Windows or macOS code in 6B-2 except Task 14's guidance text. Inside a batch, parallel tasks touch disjoint files and run in their own worktrees and target directories; check `df -h /` before each build (owner rule: keep ≥ 25 GB free). After a batch merges, its worktrees, target directories and branches are removed.

**Shared files (one owner per file per batch):** `crates/fin-media/src/backend.rs` (Task 1), `crates/fin-codecs/src/lib.rs` (Tasks 3, 7, 10, in merge order), `crates/fin-codecs/src/probe/linux.rs` (Task 12 only), `probe/guidance.rs` (Task 12, then Task 14), `crates/fin-sandbox/data/linux/gpu.txt` (Task 13 only), `apps/finisherd/src/jobs/kinds.ts` (`FAMILY_ENV`; Task 13 only), `crates/fin-media/src/cache.rs` (Task 15 only), `crates/fin-compositor/src/` (Task 15 only), `crates/fin-store/examples/export_schema.rs` (Task 15), `scripts/check-*.mjs` (Task 1, then Task 11 for the call-site gate), `TASKS.md` (the controller).

**Coordination:**
- **6B-1 Tasks 6–8 (Windows, owed):** 6B-2 no longer builds on them. Task 14 adds the `Vp9Extension` guidance; wiring it into `probe/mf.rs` (which 6B-1's Windows half creates) is recorded as an input to 6B-1 Task 8 in `TASKS.md`.
- **6D's adapter pin:** the VA-API device is the pinned adapter's render node when it has a VA driver, else another GPU's (Decision 10).
- **6E (export):** unchanged. A VA-API encoder is `gpu` and refused for `Export`, `QaRender` and `Matte`.
- **6F (preview):** proxies on a VA-API AV1-encode host are still AV1; 6F's codec probe already handles AV1. No 6F change.
- **8C/8D (analysis):** `media.frames` is the kind and recipe; the host call for plugins is 8D's, built on Task 16's cache entry as 8C's `media.pcm` copies `pcm16m`. **Sub-project 8's bit-exact detector plans must key analysis results on the feed's key (which carries the GPU identity) or tolerate T1 differences** (OD4; Tasks 1 and 19 record it in `TASKS.md` and the spec).
- **8H (codec plugins):** H.264 and HEVC decode on Linux come only from the codec plugin; the `H26xPluginLinux` gap's `codecPlugin` guidance (Task 12) points there.
- **6G:** zero-copy, NVDEC/NVENC and the full worker profile stay there.

## Decisions taken here

1. **`cros-codecs` is used for its VP9 and AV1 parsers only, with no features** (OD2). Its stateless decoders live behind the `backend` feature (Unix-only `nix` epoll/eventfd, libgbm through `gbm-sys`); its VA-API backend needs `cros-libva`, which links libva. Neither fits spec §6.1. The crate has no per-codec features: its H.264/HEVC parser modules compile into its rlib but are never referenced, and `check-royalty-free` proves no symbol of theirs reaches a shipped binary (Global Constraints; Owner question 2 offers a stricter option). Task 2a confirms the featureless build is enough.
2. **One portable state machine per codec** (`fin-codecs::stateless::{vp9, av1}`), written by Finisher and **ported from `cros-codecs`' `decoder/stateless/{vp9,av1}.rs` logic where it applies** (BSD-3-Clause, attributed in `THIRD_PARTY_NOTICES.md` and each ported file's header), minus its fd/epoll plumbing and `VideoFrame`. Why: reference logic (VP9 refresh flags and frame-size-with-refs, AV1 reference map, `show_existing_frame`, tile groups) is where stateless decoders go wrong; one implementation, tested once against a recording backend, serves VA-API now and a later API.
3. **The backend seam** is `StatelessBackend` (frozen below): the state machine owns reference bookkeeping and output order; a backend owns surfaces and fills its API's buffers from a neutral `PictureDesc`. A `RecordingBackend` (test-only) records every `PictureDesc` and submission.
3a. **Thread model: the machine never leaves its thread.** The AV1 parser keeps its sequence header in `Rc` state and the machines keep reference slots that point at backend surfaces; rather than prove `Send` for each, the `StatelessDecoder` is created **on the `DecoderSession`'s own thread** from a `Send` factory and never moved; `DecoderSession` is the `Send` `VideoDecoder` and talks to that thread over channels, as `EncoderSession` does (6B-1 Decision 20). This also gives the hang guard its thread. Task 2a confirms the parsers' types are usable this way (the review found the AV1 parser's `Rc` state in the 0.0.6 source).
4. **libva bindings are generated once and committed.** `crates/fin-codecs/src/vaapi/sys/bindings.rs` is generated by `bindgen` (pinned CLI, dev tool only) from the libva 2.24.1 headers vendored under `third_party/libva-headers/` (`va/*.h`, MIT, with `COPYING`; the headers also declare H.264/HEVC structures, which the allow-list leaves out), **allow-listed** to the core API (display, config, context, surfaces, images, buffers, sync), VP9 and AV1 decode buffers and AV1 encode buffers, with bindgen's size/alignment tests. `scripts/gen-va-bindings.mjs` regenerates it; `check-va-bindings.mjs` (in `pnpm gates`, no network) checks the header tag and hash. Function pointers are resolved with `libloading` from `libva.so.2` and `libva-drm.so.2` into a `VaApi` table. The floor is **VA-API 1.x from libva 2.x**; AV1 decode needs **VA-API 1.8** (libva 2.8) and AV1 encode **VA-API 1.14** (libva 2.14, which added `va_enc_av1.h`), each checked from `vaInitialize`'s version and otherwise not offered. A pinned tag missing or younger than 7 days when Task 1 re-reads it falls back to the newest tag at least 7 days old, recorded.
5. **Which codecs VA-API serves:** decode **VP9** (profile 0; profile 2 where the driver lists it) and **AV1** (Main, 8- and 10-bit 4:2:0), each only where the driver lists the profile with `VAEntrypointVLD` and the output format (NV12, P010). Encode **AV1 only** (OD6). **H.264, HEVC, VP8, MPEG-2, VC-1 and JPEG are never queried for use, offered or reported as VA-API rows** (OD1), even where the driver lists them.
6. **No D3D11VA in v1** (OD1, decided with evidence). D3D11VA would add value over Media Foundation only for VP9/AV1 where MF lacks a decoder. The evidence:
   - **AV1:** dav1d decodes AV1 on every Windows machine already (6A); MF decodes it in hardware with Microsoft's free AV1 Video Extension, and 6B-1 already reports `av1Extension` guidance when it is missing (`probe/guidance.rs`). D3D11VA would only add hardware AV1 speed on machines without that free extension.
   - **VP9:** MF decodes VP9 through Microsoft's VP9 Video Extensions (free; preinstalled on consumer Windows 10/11 editions as a Store package; Mozilla's bug tracker (bug 1764200 and related reports) describes its MFT as having a software fallback when installed from the Store; both points are second-hand and are confirmed by 6B-1's Windows validation, Task 14). Without the extension (LTSC, N editions, or an uninstalled package) Windows has no VP9 decoder: that gap is real, but D3D11VA would fill it only on GPUs with VP9 hardware, while a guidance line to the same free extension fills it everywhere.
   - **Cost:** D3D11VA was three tasks on a Windows GPU host, a DXVA parameter mapping per codec, and a dependency on 6B-1's unbuilt Windows Tasks 6 and 8.
   So D3D11VA is **cut from v1**; Task 14 adds `vp9Extension` guidance (and the existing `av1Extension` stays). Owner question 3 asks whether Windows should also get libvpx (royalty-free software VP9) so VP9 decodes without the extension. The unverified pieces (whether the VP9 extension is preinstalled on every consumer edition; its software fallback) are recorded for 6B-1's Windows validation, which already probes MF's decoders.
7. **Output path: a CPU copy.** `vaDeriveImage` when the surface is linear and mappable, else `vaGetImage`; planes become 6B-1's NV12/P010 `DecodedFrame`s. `copyPath` stays `cpu`; zero-copy is 6G.
8. **Surface pools are bounded:** reference slots (8) plus the output queue plus 2, plus one display surface per queued AV1 frame with film grain, at most 24 surfaces at ≤ 4096 × 2304 and 16 above (`MEDIA_LIMIT {limit: surfaces}`); a sequence header or frame-size change drains and reallocates (VP9 reference scaling is passed to the driver when it supports it, else `CODEC_UNAVAILABLE {reason: refScaling}` and the software decoder takes over). Sizes above `VAConfigAttribMaxPictureWidth/Height` are `CODEC_UNAVAILABLE {reason: size}`.
9. **Decoder hangs** (OD3): a `DecoderSession` (Decision 3a) mirrors `EncoderSession` for hardware decoders: each backend call runs on the session thread under `max(2 s, 120 frame durations)`; `vaSyncSurface2` with that timeout where the loaded libva resolves it (VA-API 1.9, libva 2.9), else the thread deadline alone. **The session resumes, not the reader:** `VideoDecoder` is push-only, so the session keeps the packets sent since the last keyframe (at most 64 MiB or 600 packets; past either cap it drops the buffer and answers a typed `Restart {from: keyframe pts}` that `FrameReader` handles by re-seeking, as `EncoderSession`'s `Restart` is handled). A hang detaches the thread, the next candidate's factory runs on a fresh session thread (libvpx for VP9, dav1d for AV1, so on Linux there always is one unless the avoid set removed it), the buffered packets are replayed into it, and frames whose pts were already handed out are dropped; a second hang, or a hang with no candidate left, is `DECODER_HUNG {backend, adapter}` (exit 5). A detached thread may still hold its `VADisplay`, so **a worker in which a decoder hung is retired after its job** (5C's retire path for warm workers), and the session's drop never waits on a hung thread. Cancel reaches the session thread within 2 s (spec §13.5). The probe's `DECODE_DEADLINE` (4 s) keeps its role for fixtures. **Only `vaapi` decoders open inside a `DecoderSession`** (one predicate in `session_decode.rs`); VideoToolbox, Media Foundation and the software decoders open exactly as in 6B-1, so 6B-2 changes no macOS or Windows behaviour.
10. **The VA-API device and the compositor's adapter** (OD7): the render node is the pinned adapter's when it has a working VA driver (`/sys/class/drm/renderD<n>/device/{vendor,device}` against the pinned `GpuAdapter`); otherwise VA-API opens on the first render node with a working VA driver and the report notes it (`vaapiOtherAdapter`, informational). Planes go through a CPU copy until 6G, so decoding on another GPU costs nothing in correctness. While the copy path is CPU only, the VA-API backends' `adapter()` answers `None`, so the registry's same-adapter filter does not drop them; the report still records the node's ids. The encoder follows the same rule (frames are uploaded from CPU NV12). `FIN_VAAPI_DEVICE=<path>` (forwarded like `FIN_GPU`) overrides the choice on validation hosts.
11. **The libva environment is forwarded like the Vulkan ICD variables** (6B-1 Task 14 precedent): `FAMILY_ENV` gains `LIBVA_DRIVER_NAME` and `LIBVA_DRIVERS_PATH` from `finisherd`'s own environment, passed only to the `media` family. **`LIBVA_DRIVER_NAME` is passed only when it matches `^[A-Za-z0-9_]{1,32}$`**, else dropped with a logged warning; the worker profile grants read access to each regular `*_drv_video.so` directly inside each `LIBVA_DRIVERS_PATH` directory (canonical, never the directory). libva's messages go through `vaSetErrorCallback`/`vaSetInfoCallback` into the worker's log at debug; nothing calls `std::env::set_var` in the worker.
12. **VA-API AV1 proxy encoder** (OD6): `VAEntrypointEncSliceLP` (Intel's low-power AV1 encoder) preferred, else `VAEntrypointEncSlice` (AMD); Main profile 8-bit 4:2:0 from NV12 surfaces uploaded with `vaPutImage`; **CQP** with a `base_qindex` per tier (starting points `540`: 160, `1080`: 128, tuned by Task 11 on hardware against the proxy floor, PSNR ≥ 32 dB / SSIM ≥ 0.90); low delay: a key frame per tier interval (spec §7.1), every other frame an inter frame from the previous one (`LAST` only), no hidden or alt-ref frames, `show_frame` on every frame, so each packet is one temporal unit of one shown frame; intra-only for `540` when the probe's `intraFps ≥ 240` (6B-1 Decision 8, as built); one tile unless the driver's minimum asks more. Sequence header and frame header OBUs are written by **Finisher's own restricted AV1 header writer** (`fin-codecs::av1w`, Task 5; shipped), which records the bit offsets the picture buffer needs (`bit_offset_qindex`, `bit_offset_segmentation`, `bit_offset_loopfilter_params`, `bit_offset_cdef_params`, `size_in_bits_lf_params`, `size_in_bits_cdef_params`, `size_in_bits_frame_hdr_obu`), and are sent packed whenever the driver offers packed headers (`VAConfigAttribEncPackedHeaders`; `iHD` and `radeonsi` are expected to need them, Task 2b records it). Why not `cros-codecs`' synthesizer: it records no offsets (its writer is private and `synthesize` returns `()`; `cros-codecs`' own VA-API AV1 encoder sends every offset as 0 with "TODO: use packed header"), and it refuses non-uniform or multi-tile layouts, `frame_size_with_refs`, `apply_grain` and global motion. The writer covers exactly what the proxy encoder emits (Main profile, key and inter frames, uniform tiling with any tile count the driver needs, no grain) and is checked by parsing back with `cros-codecs`' parser. `av1C` comes from the sequence header (6A's writer). It runs only inside `EncoderSession` (hang guard, fallback to SVT-AV1 → `Restart`). **No proxy-codec rule changes:** `proxyCodec(report)` already answers `av1` on Linux (no hardware H.264 encoder exists there), and `proxyResources` already takes `hwenc` when the report lists a hardware AV1 encoder; the registry's hardware-first order puts `vaapi` before `svt-av1`. Task 19 adds spec §7.1's as-built note ("AV1 proxies use a hardware AV1 encoder where the probe passed one").
13. **The frame feed's pixels are computed on the GPU** (OD4): `Compositor::scale_feed`, beside 6B-1's `scale_nv12`, takes the same `SourceFrame` (the container's colour tags over the bitstream's, HDR metadata) through the compositor's colour path (6B-1 Task 10's tone-mapping operator for HDR, gamut conversion) to **sRGB-encoded BT.709 full-range `rgb8`**, or `gray8` = full-range BT.709 luma computed in the same shader; the target size is computed on the CPU with exact integer maths (longest side `maxSide`, never upscaled, even dimensions, display aspect and rotation applied, ≥ 16), the scale is the compositor's filtered downscale, and the readback is tight rows. Why (owner): speed on large feeds, and one colour path shared with the proxies. Accepted cost: feeds differ between GPUs within T1, so the key carries the GPU's identity and analyses can differ between machines (OD4).
14. **The GPU identity in the key** is `FeedGpu {backend, vendor, device, software, driver_id}`, built from the existing identity (`GpuAdapter`, whose `driver_id` is `fin_compositor::device::driver_id`; nothing new is hashed), so a driver update makes a new feed; lavapipe and WARP have identities too. The host takes it from the capability report's `gpu`; a report without `driver_id` (an older answer) is re-probed before any feed is keyed. A run with no GPU at all (`GPU_UNAVAILABLE`) makes no feed: the frame feed has no CPU path.
15. **The frame feed reads originals only** (OD5): `ORIGINALS_MISSING` when the original is gone; the key carries the decoder class (spec §7.2) and the GPU identity, never a proxy.
16. **`frames` recipe v1:** `frames-<k>.bin` chunks of whole frames (≤ 16 MiB each, at least one frame), `index.bin` (`FINFRIX\0`, v1: per frame `{originalIndex u32, ptsNum i64, ptsDen u32, chunk u16, offset u32}`) and `meta.json` (`width`, `height`, `format`, `colour: {primaries: bt709, transfer: srgb, range: full}`, `rotationApplied`, `toneMapped`, `decoder {backend, class}`, `gpu` (the `FeedGpu`), the source's `MediaInfo`). Key params `{feedVersion: 1, maxSide, format, sample, range?, gpu}` plus the decoder class. Limits: `maxSide` 16–1024 (default 256), at most 4 GiB and 200,000 frames an entry (`MEDIA_LIMIT {limit: frameFeedBytes | frameFeedFrames}`). Times use `frame_at`'s nearest-frame rule (spec §10.2); duplicates from a stride are kept. **Deviation from spec §3.3/§3.4, recorded by Task 19:** 6B-2 writes a cache entry (≤ 4 GiB, chunked); the ring is the 8D host call's delivery format, which copies a range of the entry into a plugin's `in/` ring under the 256 MiB cap.
17. **`media.frames` kind:** `normal` priority, **cold**, pools `["gpu"]` (spec §3.3 as written), `mediaBatchMemory`; an `item` per chunk, so a crash keeps finished chunks and retries the one in flight (spec §3.2 item 6, §13.1); the host's `onSucceeded` commits through 6B-1's cache (`commit`, BLAKE3 per file, `serve`, `job:<id>` pin). The host computes the key with the report's GPU identity, and the worker checks its own compositor's adapter before writing anything. The two can differ (a driver update between probe and job; an unpinned machine, since software adapters are never pinned and `FIN_GPU_ADAPTER=none` turns pinning off, so a job's worker may open another adapter than the probe's): the worker then fails `GPU_UNAVAILABLE {reason: adapterChanged, actual: FeedGpu}` and the host **re-keys once** with `actual` (cache-first again, then a new job pinned to that identity); a second mismatch fails the request with that error, never a loop. `dedupe` = the cache key. RPC `media.frames {projectId, asset, branch?, sample, maxSide?, format?, range?, wait?}` → `{key, state, cached?, job?, result?}` (`project.read`; frames fetched with `media.url`). No `fin` command in 6B-2.
18. **Test data** as "Dependency and licence checks" → "Test data".
19. **Probe rows on Linux** (Task 12): `vaapi` decoders come from `vaQueryConfigProfiles`/`Entrypoints` on the chosen device, **VP9 and AV1 profiles only**; each 8-bit row decodes a one-frame fixture (VP9: a libvpx vector frame compared with its `.md5`; AV1: one embedded SVT-AV1 key frame compared with its committed dav1d hash, and one grain-on frame for the grain row) under `DECODE_DEADLINE`; a failing row is `dropped`. The AV1 encoder takes the 16-frame clip (`intraFps`, `sessionLimit`, `excluded`), unchanged. Guidance: `libvaMissing` (no `libva.so.2`/`libva-drm.so.2`, or below VA-API 1.0), `vaDriverMissing` (`vaInitialize` fails: no driver for this GPU; the fix names the vendor's VA driver package by role), `vaapiOtherAdapter` (informational), the existing `gpuDriver` for a dropped row, and **`Gap::H26xPluginLinux`** (code `codecPlugin`) for H.264 and HEVC decode on Linux ("Finisher has no built-in H.264 or HEVC decoder on Linux: the codec plugin decodes them"). `LinuxDecodeLater` is deleted (VP9 always decodes through libvpx now), and `Batch::B6b2` with it if nothing else uses it.
20. **Sandbox rows** (Task 13): `gpu.txt` gains the rows a real driver opens, measured by strace on each `linux-va` GPU class under the profile (expected: `/sys/devices/pci*` reads for the adapter's PCI device, `/usr/share/libdrm/amdgpu.ids`, `/etc/libva.conf`); each row is justified in a comment with the driver that opens it. No write outside render nodes.
21. **No version bumps** beyond the new kind (`media.frames` v1), recipe (`frames` v1) and the capability event's guidance codes (closed `GuidanceCode` enum, additive in `media.capabilities` `kv` 3). `GuidanceCode` has no catch-all variant today, so Task 12 checks every reader of a stored answer (the `kv` 3 reader, `caps.ts`, the generated TS) and, if an answer written by a newer server can reach an older reader, adds `#[serde(other)] Unknown` there; recorded. No `RENDER_VERSION`, `SCHEMA_VERSION`, `DB_VERSION`, `AUDIO_VERSION` or `PROBE_VERSION` change. Proxy recipes keep v2: a VA-API AV1 proxy keys on `codec: av1` and the encoder class as every proxy does.

## Review focus

1. **No H.264 or HEVC code anywhere** (OD1): sources, bindings, binaries, probe rows. → Tasks 1, 7, 12.
2. **libva is never linked and its absence is graceful.** → Tasks 1, 7, 12.
3. **One reference logic per codec:** the state machines alone decide references and output order. → Tasks 3–5, 9.
4. **T3 is proven, not assumed:** every hardware decode row compares planes with libvpx or dav1d; a deviating driver is dropped. → Tasks 9, 12, 18.
5. **The encoder policy holds:** VA-API AV1 encode only through `open_encoder` for `Proxy`. → Tasks 1, 11.
6. **Frame feeds never cross machines silently:** the key carries the GPU identity; the worker checks it. → Tasks 15, 16.
7. **Hostile input:** parser panics caught, limits before parsing, fuzzed. → Tasks 3, 6.
8. **The sandbox stays narrow:** new GPU rows measured and justified. → Tasks 13.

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
    pub codec: CodecPicture<'a>, // Vp9 { header, refs: [Option<SurfaceId>; 8], segmentation, .. } | Av1 { seq, frame, refs: [Option<SurfaceId>; 8], film_grain, .. }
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
// FeedGpu comes from the `Gpu`'s device info (`device.rs`: backend, vendor, device, software, driver_id).
// fin-compositor/src/reference/feed.rs: pub fn scale_feed(src: &SourceFrame, out: Size, format: FeedFormat) -> Vec<u8>
```

## Batch A: foundations and the spike

### Task 1: Tracker, pins, licences and gates — tier: sonnet — A — hardware: software

**Depends on:** nothing.

**Files:**
- Modify: `Cargo.toml` (workspace: `cros-codecs = { version = "=0.0.6", default-features = false }`, `libloading = "=0.9.0"`), `crates/fin-media/src/backend.rs` (`BACKENDS` gains `vaapi` {`gpu`, decode VP9, AV1; encode AV1}, `libvpx` {`software`, decode VP9}; `serves_without_answer` false for both; the reserved-names comment updated), `crates/fin-core/src/events/names_media.rs` (`MEDIA_BACKENDS` gains the two), `deny.toml` (BSD-3-Clause, ISC: confirm), `scripts/check-crate-deps.mjs` (+ test), `scripts/check-native-deps.mjs` (`fin-va-fake` added to `DEV_ONLY`), create `scripts/check-royalty-free.mjs` (+ `check-royalty-free.test.mjs`; in `scripts/gates.mjs`: the source and bindings rules) and `scripts/check-release-binaries.mjs` (+ test; the `nm` and `readelf` rules, wired into the CI release job with SHA-pinned actions unchanged), `third_party/runtime.json` (`libva.so.2`, `libva-drm.so.2`: `provider: os`), `THIRD_PARTY_NOTICES.md` (cros-codecs), `crates/fin-codecs/tests/data/vp9/` (the libvpx vectors and `.md5`s, Decision 18; `README.md` with provenance and licence), `TASKS.md` (the 6B-2 section: this plan, every task unticked, the dependency records; the counsel item for the VP9/AV1 pool claims, OD1; the sub-project 8 note on machine-dependent feeds, OD4; the 6B-1 Task 8 input for `vp9Extension`).

**Steps:** re-read each row of "Dependency and licence checks" at the pinned version and record `{version, date (CET), licence, source URL}`; verify each VP9 vector's SHA-1 against libvpx v1.17.0's `test/test-data.sha1`; record whether any diagnostic relies on `log` `trace!` in release and stop for the owner if one does.

**Failing tests first:** `check-crate-deps.test.mjs` `cros_codecs_features_refused`, `cros_libva_refused`, `gbm_refused`, `libloading_outside_fin_codecs_refused`, `fin_va_fake_never_shipped`; `check-royalty-free.test.mjs` `h264_module_reference_refused`, `hevc_va_profile_reference_refused`, `h264_struct_in_bindings_refused`, `fake_driver_and_tests_exempt`, `vp9_and_av1_pass`; `check-release-binaries.test.mjs` `libva_needed_refused`, `h26x_symbol_in_binary_refused` and `h26x_generic_instantiation_refused` (fixture `nm` listings), `missing_artifact_fails`; `fin-media` `backend::tests::stateless_backends_listed`, `vaapi_encoder_refused_for_export`; `crates/fin-codecs/tests/vp9_vectors.rs` `vectors_match_libvpx_sha1`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media -p fin-codecs`, `rtk node scripts/gates.mjs`, `rtk pnpm test:gates` → PASS. **Commit** `chore(media): 6B-2 pins, backend names, royalty-free gate and tracker`.

### Task 2a: Spike, software half — parsers, thread model, porting cost — tier: opus — A — hardware: software

**Depends on:** Task 1. Throwaway code in `archive/sp6/6b2-spike-sw/` (git-ignored); only conclusions land. **Partly answered by the revision-2 review from the 0.0.6 source** (recorded here; Task 2a confirms by building): the featureless crate pulls only `log`; the AV1 parser keeps its sequence header in `Rc` (`codec/av1/parser.rs`), so Decision 3a's thread model is required; the VP9 parser splits superframes itself; the AV1 synthesizer cannot serve the encoder (Decision 12).

**Steps:** (1) a scratch crate parses every Task 1 VP9 vector and an SVT-AV1 clip through the featureless parsers, from outside the crate (the types Finisher needs are public), inside one thread built from a `Send` factory; (2) measure what porting `cros-codecs`' `decoder/stateless/{vp9,av1}.rs` without `nix`/`VideoFrame` costs (lines; plumbing vs logic); (3) a prototype of Decision 12's AV1 header writer for one key frame and one inter frame, parsed back by `cros-codecs`, with the bit offsets recorded.

**Go criteria:** (1)–(3) work; else the plan is revised before Batch B. **Commit** `docs(media): 6B-2 software spike record` (TASKS.md only).

- [ ] Run; record; commit.

### Task 2b: Spike, hardware half — VP9/AV1 decode and AV1 encode over run-time libva — tier: opus — A — hardware: `linux-va` (a host with a visible GPU, Owner question 4)

**Depends on:** Task 2a; a GPU host. Throwaway code in `archive/sp6/6b2-spike-va/`.

**Steps:**
0. **Inventory, read-only** (OD9; done once on 2026-11-17, see "Hardware", and repeated on the host that is finally used): `lspci -nn`/`-k` for the GPUs, `/dev/dri` render nodes and their PCI ids, the libva and VA driver packages and versions, `vainfo --display drm --device <node>` for each node. If `vainfo`, the VA driver or `strace` is missing, **stop and ask the owner** with the exact package names (the agent never installs or uses sudo). Record the GPU class and every VP9/AV1 profile and entrypoint in `TASKS.md` (no host name).
1. Load `libva.so.2`/`libva-drm.so.2` with `libloading`, `vaGetDisplayDRM` on the render node, `vaInitialize`; list VP9/AV1 profiles, entrypoints, minimum/maximum sizes and, for AV1 encode, `VAConfigAttribEncPackedHeaders`, rate-control modes, `VAConfigAttribEncAV1`/`EncAV1Ext1`/`Ext2` and tile limits.
2. Hand-feed one libvpx VP9 vector's key frame and first inter frame through `cros-codecs`' featureless VP9 parser into hand-filled `VADecPictureParameterBufferVP9`/`VASliceParameterBufferVP9` (bindgen-generated from the vendored, allow-listed 2.24.1 headers, Decision 4), decode, `vaDeriveImage`, compare with the vector's `.md5`. Then an SVT-AV1 key frame and one inter frame through `VADecPictureParameterBufferAV1`/`VASliceParameterBufferAV1`, compared with dav1d.
3. Confirm Task 2a's thread model with a real VA backend inside the session thread.
4. strace the spike under 7C's worker profile (`FIN_REQUIRE_LANDLOCK=1`): every path the driver opens; list denials (input to Task 13).
5. Check `vaSyncSurface2` presence and its behaviour with a timeout.
6. **If the GPU has an AV1 encoder:** encode 16 frames of a frame-id pattern with hand-filled AV1 encode buffers and packed headers from Task 2a's writer prototype (with its bit offsets); decode with dav1d; frame ids exact. Record whether the driver requires packed headers. If the GPU has none, record it; Task 11's hardware half then waits for an AV1-encode-capable host (Owner question 1).

**Go criteria** (record in `TASKS.md` and `archive/sp6/6b2-spike.md`; durable conclusions become an as-built note in spec §6.1 at Task 19): steps 1–2 decode bit-exact for VP9 and (where the GPU decodes AV1) AV1. **No-go** stops the hardware halves of Batch C for the owner.

- [ ] Run; record; **Commit** `docs(media): 6B-2 VA-API spike record` (TASKS.md only).

## Batch B: the portable stateless core (software)

### Task 3: The stateless decoder frame, the backend seam and the decoder hang guard — tier: opus — B — hardware: software

**Depends on:** Task 1, Task 2a's go.

**Files:** Create `crates/fin-codecs/src/stateless/{mod.rs, decoder.rs, surfaces.rs, output.rs, guard.rs, recording.rs (cfg test/testing)}`, `crates/fin-codecs/src/session_decode.rs` (`DecoderSession`, Decision 9; beside `hung.rs`, sharing its clock helpers). Modify `lib.rs`, `registry.rs` (`vaapi` decoders open inside a `DecoderSession` with the remaining candidates as fallbacks; every other decoder unchanged), `crates/fin-core` error codes (`DECODER_HUNG`, exit 5 in `crates/fin/src/output_codes_media.rs`).

**What:** `StatelessDecoder<M: CodecMachine, B: StatelessBackend>` implementing `LocalDecoder`; the surface pool (Decision 8); `guard.rs` (limits before parsing; `catch_unwind` around every parser call → `MEDIA_CORRUPT {reason: bitstream}`, then poisoned and rebuilt at the next keyframe); `DecoderSession` (Decisions 3a and 9: built on the session thread from a `Send` factory; deadline, detach, fallback with resume from the last keyframe ≤ the wanted frame, `DECODER_HUNG`, cancel, the worker's retire flag after a hang).

**Failing tests first** (`tests/stateless_core.rs`, with a scripted fake machine and `RecordingBackend`): `output_in_presentation_order`, `flush_drops_references`, `finish_drains_everything`, `surfaces_bounded`, `resolution_change_reallocates`, `parser_panic_is_media_corrupt`, `panic_poisons_until_next_keyframe`, `oversized_unit_refused_before_parse`; `tests/decoder_session.rs`: `non_send_decoder_runs_on_its_thread`, `hang_falls_back_and_resumes_at_keyframe` (a fake hardware decoder that blocks in `download`, beside a fake software one: the buffered packets are replayed, every frame once, ids exact), `replay_buffer_cap_answers_restart` (600 packets without a keyframe: `Restart`, and `FrameReader` re-seeks), `second_hang_is_decoder_hung`, `hang_without_candidate_is_decoder_hung`, `cancel_within_2s`, `drop_never_waits_on_a_hung_thread`, `hang_sets_retire_flag`, `software_decoders_have_no_session`, `videotoolbox_has_no_session` (the predicate: only `vaapi`); `crates/fin-workers/tests/media_look.rs` `warm_worker_retired_after_decoder_hang`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): stateless decoder core and decoder hang guard`.

### Task 4: The VP9 state machine — tier: opus — B (parallel with 5 after 3) — hardware: software

**Depends on:** Task 3.

**Files:** Create `crates/fin-codecs/src/stateless/vp9/{mod.rs, refs.rs, desc.rs}` (ported where it applies, attributed).

**What:** the eight reference slots and `refresh_frame_flags`; `show_existing_frame`; superframes (the parser already splits them; hidden frames decoded, not output); intra-only frames (their profile-0 reference reset rules); `frame_size_with_refs` and resolution changes (reference scaling passed through when the backend says it can, else `CODEC_UNAVAILABLE {reason: refScaling}`, Decision 8); profile 0 and 2 (8/10-bit 4:2:0); profiles 1 and 3 refused `reason: chroma`; segmentation and loop-filter deltas carried across frames as the parser leaves them; `PictureDesc::Vp9`.

**Failing tests first** (`tests/stateless_vp9.rs`, over Task 1's libvpx vectors): output order and count equal each vector's `.md5` line order; `show_existing_frame_outputs_slot`, `superframe_hidden_frame_not_output`, `intra_only_resets_refs`, `resize_vector_refscaling_reported`, `profile2_accepted`, `profile1_refused_chroma`, `refresh_flags_follow_header` (the recorded slots per frame equal a table derived from the headers).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): stateless VP9 state machine`.

### Task 5: The AV1 state machine and test stream builders — tier: opus — B (parallel with 4) — hardware: software

**Depends on:** Task 3.

**Files:** Create `crates/fin-codecs/src/stateless/av1/{mod.rs, refs.rs, tiles.rs, desc.rs}` (ported where it applies, attributed), `crates/fin-codecs/src/av1w/{mod.rs, bits.rs, seq.rs, frame.rs, tile_group.rs}` (**shipped**: Finisher's restricted AV1 sequence-header, frame-header and tile-group OBU writer with bit-offset tracking, used by Task 11's encoder and by the tests), `crates/fin-codecs/src/testing/av1_streams.rs` (behind `testing`: structural OBU streams built with `av1w`; placeholder tile payloads, which the `RecordingBackend` never decodes).

**What:** the `av1w` writer (above); sequence header, temporal units and OBUs; the eight-slot reference map and `refresh_frame_flags`; `show_existing_frame` (including a key frame's refresh); tile groups (`submit` per group, in order); film grain parameters passed through (normative, applied by the driver or the software decoder); `OperatingPoint` 0 only; Main profile 8/10-bit 4:2:0 (High and Professional refused `reason: profile | chroma`); `PictureDesc::Av1`.

**Failing tests first** (`tests/stateless_av1.rs`): over SVT-AV1 clips encoded in the test from frame-id patterns: `reference_map_follows_refresh`, `film_grain_params_passed`, `ten_bit_accepted`, output order equals the frame ids; over builder streams: `show_existing_key_refreshes`, `tile_groups_submitted_in_order` (two tiles in two groups), `operating_point_0_only`, `high_profile_refused`; `av1w` tests: `sequence_header_round_trip`, `frame_header_round_trip` (key and inter, 1, 2 and 4 uniform tiles), `bit_offsets_point_at_fields` (each recorded offset reads back the field's value), `av1_streams_parse_back`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs` → PASS. **Commit** `feat(media): stateless AV1 state machine and AV1 header writer`.

### Task 6: Fuzz targets — tier: sonnet — B — hardware: software

**Depends on:** Tasks 4, 5.

**Files:** Create `crates/fin-codecs/fuzz/fuzz_targets/{stateless_vp9.rs, stateless_av1.rs}` (parser + guard + state machine over a `RecordingBackend`), the nightly workflow entry (pinned actions unchanged; the targets join the existing nightly job's list), seed corpora from Task 1's vectors and Task 5's `av1w` streams.

**Failing tests first:** `fuzz_targets_listed_in_nightly` (the gate test that reads the workflow's target list); each target runs 60 s locally with `-timeout=10 -rss_limit_mb=2048` and no finding (recorded in `TASKS.md`).

- [ ] Tests → FAIL; implement; fuzz 60 s each → PASS. **Commit** `test(media): fuzz the VP9 and AV1 stateless decoders`.

## Batch C: VA-API and libvpx (Linux)

### Task 7: The libva loader, bindings and the fake driver — tier: opus — C — hardware: software

**Depends on:** Task 1.

**Files:** Create `third_party/libva-headers/` (the `va/*.h` of tag 2.24.1 and `COPYING`), `scripts/gen-va-bindings.mjs`, `scripts/check-va-bindings.mjs` (+ tests; in `pnpm gates`), `crates/fin-codecs/src/vaapi/{mod.rs, sys/mod.rs, sys/bindings.rs (generated, allow-listed), sys/loader.rs, sys/display.rs}`, `crates/fin-va-fake/` (test-only `cdylib`, `publish = false`, not a default member; Linux only). Modify `lib.rs` (`#[cfg(target_os = "linux")] pub mod vaapi;`, `unsafe` list).

**What:** `VaApi::load()` → `Result<VaApi, VaLoadError {missing: libva | libvaDrm | symbol(name) | tooOld(major, minor)}>` (`FIN_TEST_LIBVA_DIR` in test-hooks builds only); a `Display` RAII (`vaGetDisplayDRM` on an `O_RDWR | O_CLOEXEC` render-node fd, `vaInitialize`, `vaTerminate` on drop) exposing the VA-API version (Decision 4's AV1 floors); libva callbacks to the worker's log; nothing sets `LIBVA_MESSAGING_LEVEL` (the callbacks already capture libva's messages).

**Failing tests first** (`tests/vaapi_loader.rs`, Linux): `missing_libva_is_typed`, `missing_symbol_is_typed`, `too_old_is_typed`, `av1_floors_from_version` (fake answers 1.7: no AV1 decode; 1.13: no AV1 encode), `initialise_and_terminate_balanced`, `test_binary_links_no_libva` (the same `readelf` rule on the test binary); `check-va-bindings.test.mjs` `stale_bindings_fail`, `matching_bindings_pass`, `h264_struct_in_allow_list_fails`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs --features testing`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): libva loaded at run time, never linked`.

### Task 8: The VA-API device and surfaces — tier: opus — C — hardware: software, then `linux-va`

**Depends on:** Tasks 3, 7.

**Files:** Create `crates/fin-codecs/src/vaapi/{device.rs, caps.rs, surfaces.rs, image.rs}`.

**What:** render-node choice (Decision 10: the pinned adapter's node when it has a working driver, else the first that has one, noted; `FIN_VAAPI_DEVICE` override); queries into `VaCaps` **for VP9 and AV1 profiles only** (VLD, `RTFormat` 420/420_10, max size; AV1 encode: `EncSlice`/`EncSliceLP`, rate-control modes, packed headers, AV1 encode attributes, tile limits); NV12/P010 surfaces; download (Decision 7) under the session deadline into `DecodedFrame` planes, stride-correct, P010 MSB-aligned.

**Failing tests first** (`tests/vaapi_device.rs`, the fake): `pinned_adapter_picks_matching_node`, `pinned_without_driver_falls_back_and_notes_it`, `vaapi_adapter_is_none_while_copy_path_is_cpu`, `override_wins`, `sysfs_unreadable_is_unknown_not_other` (ids unreadable: the node is reported with `adapter: unknown`, never `vaapiOtherAdapter`), `caps_intel_like`, `caps_amd_like`, `h264_hevc_profiles_ignored` (the fake lists them; `VaCaps` has none), `download_nv12_strides`, `download_p010_msb`, `sync_timeout_is_hang`. Hardware (`FIN_REQUIRE_VAAPI=1`): `real_device_caps_recorded`.

- [ ] Tests → FAIL; implement; → PASS (software); on `linux-va` → PASS. **Commit** `feat(media): VA-API device for VP9 and AV1`.

### Task 9: VA-API decode: VP9 and AV1 — tier: opus — C — hardware: software, then `linux-va`

**Depends on:** Tasks 4, 5, 8; the T3 rows also need Task 10 (libvpx).

**Files:** Create `crates/fin-codecs/src/vaapi/decode/{mod.rs, vp9.rs, av1.rs}`, `crates/fin-codecs/tests/golden/va/` (buffer dumps). This task registers no probe candidate (Task 12 does).

**What:** `VaDecoderBackend: DecoderBackend` (`entry` = `vaapi`, `hw` true, `adapter` None per Decision 10, `decodes` from `VaCaps`) and `StatelessBackend` for VA-API: `VADecPictureParameterBufferVP9` + `VASliceParameterBufferVP9` (segmentation from the parser) + frame data; `VADecPictureParameterBufferAV1` + `VASliceParameterBufferAV1` per tile (+ tile group data), film grain parameters (the driver applies grain into a separate display surface, `current_display_picture`, while the reference surface stays grain-free: a grain frame takes a second surface from the pool, counted by Decision 8's bound; whether a driver applies grain correctly is decided by the probe's grain fixture, Task 12, and a driver that fails it is offered only for grain-free streams, dav1d decoding the rest); `vaBeginPicture`/`vaRenderPicture`/`vaEndPicture`; buffers destroyed per picture.

**Failing tests first** (`tests/vaapi_decode.rs`, the fake): buffers recorded for the VP9 vectors and an SVT-AV1 clip equal the golden dumps (written first by hand for the key frames from the specifications' semantics, then **re-blessed only from a hardware run that is T3-exact**, `FIN_BLESS_VA=1`), `refs_by_surface_id`, `tile_offsets_exact`, `grain_uses_display_surface`, `grain_fixture_failure_limits_row`; hardware: `t3_vp9_equals_libvpx` (profile 0; profile 2 where listed), `t3_av1_equals_dav1d` (8-bit; 10-bit where listed), `t3_av1_film_grain_equals_dav1d`, `t3_real_footage` (`FIN_MEDIA_FIXTURES`, skipped with a notice when absent), `random_access_through_frame_reader` (seek to frames 0, 17, 29 of a 30-frame GOP: ids exact).

- [ ] Tests → FAIL; implement; → PASS (software); on `linux-va`: `FIN_REQUIRE_VAAPI=1` → PASS, dumps blessed. **Commit** `feat(media): VA-API decode of VP9 and AV1`.

### Task 10: libvpx VP9 decode on Linux — tier: opus — C (parallel with 7–9) — hardware: software

**Depends on:** Task 1.

**Files:** Create submodule `third_party/libvpx` (v1.17.0), `crates/fin-vpx-sys/{Cargo.toml, build.rs, shim/fin_vpx.c, shim/fin_vpx.h, config/<target>/{vpx_config.h, vpx_dsp_rtcd.h, vp9_rtcd.h, vpx_scale_rtcd.h}, src/lib.rs}`, `scripts/gen-vpx-config.mjs` (runs libvpx's `configure --disable-vp8 --disable-vp9-encoder --disable-examples --disable-tools --disable-docs --disable-unit-tests` in `archive/` per shipped Linux target and copies the generated headers; a developer tool), `crates/fin-codecs/src/vpx/{mod.rs, ffi.rs}`; `third_party/native.json` entry. Modify `crates/fin-codecs/Cargo.toml` (Linux target block), `scripts/check-native-deps.mjs`, `THIRD_PARTY_NOTICES.md` (libvpx licence and `PATENTS`).

**What:** `fin-vpx-sys` compiles the VP9 decoder sources with `cc` (x86_64: nasm; aarch64: NEON C intrinsics), refusing any other libvpx version until the source lists are re-checked; the shim owns every libvpx struct; threads as `DecodeThreads`; `libvpx` `DecoderBackend` (`software`) for profiles 0 and 2 (profiles 1/3 refused `reason: chroma`). Registered in `probe/linux.rs` by Task 12 (it needs no hardware, so its registration is not held by OD9).

**Failing tests first** (`tests/vpx.rs`): every committed vector decodes to its `.md5`; `profile1_refused_chroma`; `truncated_frame_is_decode_failed`; `threads_bit_exact_with_one`; `seek_through_frame_reader`; WebM and MP4 VP9 files muxed in the test from the vectors' frames decode with exact frame order; a ThreadSanitizer run recorded.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs vpx`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): libvpx VP9 decode on Linux`.

### Task 11: VA-API AV1 encode for proxies — tier: opus — C — hardware: software, then `linux-va` with an AV1 encoder

**Depends on:** Tasks 5 (the AV1 header writer), 7, 8; Task 2b step 6 for the hardware half.

**Files:** Create `crates/fin-codecs/src/vaapi/encode/{mod.rs, params.rs, packed.rs, rc.rs, gop.rs}` (`packed.rs` turns `av1w` output and its offsets into packed-header buffers and the picture buffer's offset fields). Modify `scripts/check-encoder-call-sites.mjs` (+ test).

**What:** Decision 12: `VaEncoderBackend: EncoderBackend` (`entry` = `vaapi`, class `gpu`, `hw` true, `adapter` None, `encodes(Av1, Main)`); config with the LP entrypoint first; `VAEncSequenceParameterBufferAV1`, `VAEncPictureParameterBufferAV1` (with the header bit offsets), `VAEncTileGroupBufferAV1`, `VAEncMiscParameterBufferRateControl`/`FrameRate`; packed sequence and frame headers; coded buffer read out to `EncodedPacket`s (one temporal unit each, temporal delimiter included as 6A's AV1 path expects), `config()` = `av1C`; `hardware()` = `Some(true)`.

**Failing tests first** (`tests/vaapi_encode.rs`, the fake): `sequence_header_parses_back` (profile, level, size, colour config, `still_picture` 0), `frame_header_offsets_exact` (each `bit_offset_*` points at its field in the written OBU), `gop_per_tier` (`540`: key frame every 0.25 s or every frame when intra-only; `1080`: ≤ 0.5 s; no hidden frames), `cqp_per_tier`, `lp_entrypoint_preferred`, `av1c_matches_sequence_header`, `export_purpose_refused_before_open` (`gpuForDistributed`), `hang_in_sync_restarts_with_svt`; `check-encoder-call-sites.test.mjs` `va_encode_outside_allowed_files_fails`. Hardware (`FIN_REQUIRE_VAAPI_AV1ENC=1`, an AV1-encode-capable GPU): `proxy_floor_540_and_1080` (a proxy of the pattern clip decoded by dav1d, look vs original look: frame ids exact, PSNR ≥ 32 dB, SSIM ≥ 0.90; the `base_qindex` values tuned and recorded), `speed_540_at_least_10x` (§14), `intra_only_timed`.

- [ ] Tests → FAIL; implement; → PASS (software); hardware where the GPU can. **Commit** `feat(media): VA-API AV1 encode for proxies`.

### Task 12: The Linux probe rows and guidance — tier: opus — C — hardware: software, then `linux-va`

**Depends on:** Tasks 9, 10, 11. **Lands in two steps (OD9):** the software half (libvpx rows, guidance, every fake-driver test) merges when green; the `vaapi` decoder rows' registration merges only after the hardware rows passed on the Linux GPU host, and the `vaapi` encoder row only after Task 11's hardware rows passed on an AV1-encode-capable GPU. Until then a `vaapi_rows_enabled()` constant (one place, flipped by the landing commit) keeps them out.

**Files:** Modify `crates/fin-codecs/src/probe/linux.rs` (rewritten; split into `probe/linux/{mod.rs, fixtures.rs}` if needed), `probe/guidance.rs` (`Gap::LibvaMissing`, `VaDriverMissing`, `VaapiOtherAdapter` (new codes), `H26xPluginLinux` (code `codecPlugin`); `LinuxDecodeLater` and an unused `Batch::B6b2` deleted), `crates/fin-media/src/jobs/caps.rs` (codes in the closed enum, generated TS), `crates/fin-codecs/src/probe/fixtures/` (an embedded VP9 vector key frame with its MD5, an SVT-AV1 key frame with its dav1d hash).

**What:** Decision 19 (and `tests/probe.rs`, which asserts `LinuxDecodeLater` today). `backends()` on Linux: `vaapi` decoders and encoder on the chosen device before `dav1d`, `libvpx`, `svt-av1`; `hw_decode` from `VaCaps`; H.264 and HEVC rows carry `h26xPluginLinux` and no built-in backend; the decode fixtures run under `DECODE_DEADLINE`; a dropped row is avoided by every job (6B-1's `BackendAvoid`); the AV1 encoder clip as 6B-1 (so `hwenc` sizes from VA-API's `sessionLimit`, and `media.proxy` takes `hwenc` with no further code).

**Failing tests first** (`tests/probe.rs` additions, the fake): `no_libva_reports_libva_missing_and_software_rows`, `no_driver_reports_va_driver_missing`, `other_adapter_reported_and_vaapi_used`, `fixture_mismatch_drops_row`, `hung_fixture_is_provisional`, `vaapi_before_software`, `vp9_always_decodes` (libvpx row with no VA-API), `h264_hevc_point_to_plugin` (`codecPlugin` guidance from `H26xPluginLinux`, no backend, even when the fake driver lists H.264/HEVC), `av1_encoder_listed_with_session_limit`, `no_av1_encoder_keeps_svt`; `crates/fin-workers` `caps.rs` `linux_answer_with_vaapi_serialises` (a JSON fixture for `media-pools.test.ts`); `apps/finisherd` `media-pools.test.ts` "VA-API AV1 encoder takes hwenc for proxies"; hardware: `report_matches_this_machine`.

- [ ] Tests → FAIL; implement; → PASS (software; then hardware, then the landing commit flips the rows on). **Commit** `feat(media): VA-API and libvpx in the Linux capability probe`.

### Task 13: The worker profile for VA-API — tier: sonnet — C — hardware: software, then `linux-va`

**Depends on:** Task 12's software half (and Task 2b's strace record). **Task 13 lands before Task 12's registration commit** (S10: under the profile, the render node's sysfs ids resolve into `/sys/devices/pci*`, which only Task 13 grants).

**Files:** Modify `crates/fin-sandbox/data/linux/gpu.txt` (Decision 20), `crates/fin-sandbox/src/linux/gpu.rs` (+ tests: `LIBVA_DRIVERS_PATH` grants, Decision 11), `apps/finisherd/src/jobs/kinds.ts` (`FAMILY_ENV` gains `LIBVA_DRIVER_NAME`, `LIBVA_DRIVERS_PATH`, `FIN_VAAPI_DEVICE`; + tests), `crates/fin-workers/tests/media_sandbox.rs` (VA-API rows).

**Failing tests first:** `gpu::tests::libva_drivers_path_grants_driver_files_only`, `relative_or_missing_path_grants_nothing`, `driver_name_with_path_characters_dropped`, the kinds test "libva variables are forwarded only to media"; hardware (`FIN_REQUIRE_LANDLOCK=1 FIN_REQUIRE_VAAPI=1`): `vaapi_decode_under_profile` (a confined `media.probeDeep` of an AV1 file decodes on `vaapi`), `vaapi_encode_under_profile` (where the GPU encodes AV1: a confined `media.proxy`), and the escape suite unchanged (plus `cannot_write_sysfs`).

- [ ] Tests → FAIL; implement; → PASS (software, hardware). **Commit** `feat(sandbox): VA-API rows of the worker profile`.

## Batch D: Windows guidance (software)

### Task 14: VP9 on Windows without the extension — tier: sonnet — D — hardware: software

**Depends on:** Task 1.

**Files:** Modify `crates/fin-codecs/src/probe/guidance.rs` (`Gap::Vp9Extension`: "install the VP9 Video Extensions from the Microsoft Store, then restart finisherd"; the LTSC text names VP9 beside HEVC and AV1), `crates/fin-media/src/jobs/caps.rs` (the code), `TASKS.md` (6B-1 Task 8's Windows half reports `vp9Extension` when MF has no VP9 decoder; its validation records whether the VP9 Video Extensions are preinstalled and whether their software fallback runs on a GPU without VP9).

**Failing tests first:** `guidance::tests::vp9_extension_text_and_code`, `ltsc_names_vp9`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs guidance` → PASS. **Commit** `feat(media): VP9 extension guidance for Windows`.

## Batch E: `media.frames` (software, lavapipe)

### Task 15: The frame feed: types, recipe, the GPU path and its key — tier: opus — E — hardware: software (lavapipe)

**Depends on:** Task 1.

**Files:** Create `crates/fin-media/src/jobs/frames.rs`, `crates/fin-media/src/frames/{mod.rs, size.rs, index_bin.rs}`, `crates/fin-compositor/src/scale/feed.rs` (`scale_feed`: rotation, `Planes::{Rgb8, Gray8}` readback; `scale/gpu.rs` gains the two `Planes` variants and their output stage, re-counted against 600 lines first), `crates/fin-compositor/src/reference/feed.rs` (the CPU twin, beside `reference/scale.rs`), `crates/fin-media/tests/frames.rs`, `crates/fin-compositor/tests/feed.rs`. Modify `crates/fin-media/src/cache.rs` (`FRAMES` recipe v1), `crates/fin-media/src/jobs/mod.rs`, `crates/fin-store/examples/export_schema.rs`, generated TS.

**What:** Decisions 13, 14 and 16: target size (exact integer maths, display aspect and rotation, even, never upscaled, ≥ 16); `scale_feed` on the compositor's GPU path; `FeedGpu` from the `Gpu`'s device info; `index.bin` v1; the sampling (`times`, `stride`, `rate`) through `frame_at`; the key with `gpu`.

**Failing tests first:** `fin-media`: `target_size_rules` (portrait, 90°, anamorphic, a source smaller than `maxSide`), `index_bin_round_trip`, `index_bin_refuses_bad_magic`, `stride_and_rate_through_frame_at` (VFR with midpoint ties), `limits_refused`, `key_includes_gpu_decoder_class_and_params` (two `FeedGpu`s that differ only in `driver_id` give different keys); `fin-compositor` (`FIN_GPU=software`, `FIN_REQUIRE_GPU=1`): `feed_rgb8_within_t1_of_reference` (against `reference::scale_feed`, same size), `feed_rotation_applied`, `feed_gray8_is_bt709_luma`, `feed_hdr_pq_and_hlg_within_t1`, `feed_repeatable_on_one_adapter` (the same frames twice: byte-identical), `feed_gpu_from_device_driver_id` (equals the report's `GpuAdapter` for the same adapter).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media -p fin-compositor`, `rtk pnpm --filter @finisher/core-types generate`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): frame feed recipe on the GPU colour path`.

### Task 16: The `media.frames` kind, commit and RPC — tier: opus — E — hardware: software (lavapipe)

**Depends on:** Task 15.

**Files:** Create `crates/fin-workers/src/media/frames.rs` (+ `frames_tests.rs`), `crates/fin-workers/tests/media_frames.rs`, `apps/finisherd/src/jobs/kinds/media.frames.ts`, `apps/finisherd/src/media/frames.ts`, `apps/finisherd/test/media-frames.test.ts`, `packages/contracts/src/media-frames.ts`. Modify `crates/fin-workers/src/media/mod.rs`, `apps/finisherd/src/media/wiring.ts`, `apps/finisherd/src/media/avoid.ts`, the 7C `KindSpec.reads` (the source file only).

**What:** Decision 17: the worker checks its adapter's `FeedGpu` against the key's, opens the original (no-follow opener, avoid set), decodes in presentation order with `FrameReader`, scales each wanted frame with `scale_feed`, writes chunks with `create_output`, one `item` per chunk, `index.bin` and `meta.json` last; the host's commit, `serve`, pin; the RPC cache-first, `wait` as `media.proxy`'s; `job.done.media` filled (`frames`, `backend`, `hw`, `gpu`).

**Failing tests first:** `media_frames.rs` `feed_frame_ids_exact` (an SVT-AV1 frame-id clip at a stride: each feed frame's id read back at feed size equals `frame_at`'s), `adapter_mismatch_returns_actual_identity`, `crash_in_chunk_retries_only_that_chunk` (final bytes equal an uninterrupted run on the same adapter), `original_missing_is_originals_missing`, `under_landlock_reads_only_its_source`; `media-frames.test.ts` "cache hit answers without a job", "dedupe by key joins a running job", "the key carries the pinned adapter's identity", "a different GPU identity misses the cache", "adapterChanged re-keys once, then fails", "an answer without driver_id is re-probed first", "no GPU refuses with GPU_UNAVAILABLE", "reach: another project's asset is NOT_FOUND", "meta and files are checked at commit".

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-workers`, `rtk pnpm --filter finisherd test` → PASS. **Commit** `feat(media): media.frames analysis frame feeds`.

## Batch F: diagnostics, e2e, validation and docs

### Task 17: Diagnostics and e2e — tier: sonnet — F — hardware: software (VA-API rows on `linux-va`)

**Depends on:** Tasks 12, 16.

**Files:** Modify `crates/fin-workers/src/media/diag.rs` (`render.stats` decode rows for `vaapi`, `libvpx`), `scripts/e2e/proxy.mjs` + `proxy-lib.mjs` (on Linux: a VP9 file always decodes; an AV1 file decodes on `vaapi` when listed; an H.264 file is `CODEC_UNAVAILABLE` with `codecPlugin` guidance; an AV1 proxy is made on `vaapi` when the report lists the encoder; with `FIN_REQUIRE_PLATFORM_CODECS=1` the VA-API rows must run), create `scripts/e2e/frames.mjs` (a feed at a stride and at times, fetched through `media.url`, ids checked; a cache hit the second time).

**Failing tests first:** `pnpm test:gates` `proxy-lib` cases `linux_vp9_decodes`, `linux_h264_points_to_plugin`, `linux_av1_proxy_on_vaapi_when_listed`; `frames-lib` cases; `diag_test.rs` `stateless_backends_named_in_render_stats`.

- [ ] Tests → FAIL; implement; `rtk pnpm e2e` → PASS (software rows; VA-API rows on `linux-va`). **Commit** `test(media): 6B-2 diagnostics and e2e`.

### Task 18: Validation — tier: opus — F — hardware: the Linux GPU host, plus software-only hosts

**Depends on:** Tasks 1–17.

Rows run on **the Linux GPU host** (and any further Intel/AMD class at hand: Intel Gen12+ and an AV1-encode-capable GPU are the ones that add coverage), a **Linux host without libva** and one **without a VA driver** (a container is enough for these two), and the software adapters. Numbers go to `archive/sp6/6b2-validation.md` by role; durable conclusions to the spec (Task 19). 6B-2 is done when every row passes or has an accepted, recorded exception.

- [ ] 1. Full suites green (`FIN_REQUIRE_SERVER=1 cargo test --workspace`, `pnpm test`, `pnpm gates`, `pnpm e2e`), with `FIN_REQUIRE_VAAPI=1` (and `FIN_REQUIRE_VAAPI_AV1ENC=1` where the GPU encodes AV1) and `FIN_REQUIRE_PLATFORM_CODECS=1`.
- [ ] 2. T3: per-fixture hashes of the VP9 vectors and AV1 clips agree between VA-API (each driver), libvpx and dav1d, 8- and 10-bit; a backend that differs is dropped by the probe and recorded.
- [ ] 3. VA-API AV1 proxies (where the GPU encodes AV1): the proxy floor and speed (§14: `540` ≥ 10× real time; record `1080`), the `base_qindex` values confirmed, `intraOnly`/`intraFps`, `sessionLimit` and `hwenc`.
- [ ] 4. Decode throughput: 1080p and 2160p VP9/AV1 through VA-API vs libvpx/dav1d (record).
- [ ] 5. `DECODER_HUNG` and `ENCODER_HUNG` on real hardware: a GPU reset during decode falls back to software or fails typed; nothing hangs past the deadline. **The reset needs root on the validation host: the agent asks the owner to run that step**, never uses sudo itself.
- [ ] 6. Capability reports (codes only): `libvaMissing`, `vaDriverMissing`, `vaapiOtherAdapter` (an iGPU+dGPU host if at hand), `codecPlugin` for H.264/HEVC.
- [ ] 7. The worker profile with VA-API: decode (and encode where possible) under Landlock, the strace-justified rows, the escape suite.
- [ ] 8. `media.frames`: a 10-minute 1080p clip at `maxSide` 256 every frame, time recorded; repeatability on the host's GPU (two runs, identical bytes); the same feed on lavapipe differs only within T1 and has a different key.
- [ ] 9. `check-release-binaries` on the release artifacts: no H.264/HEVC symbol and no libva `DT_NEEDED` (recorded with the `nm` count).
- [ ] 10. Fuzz: each stateless target 3 × 60 s and one nightly run, no finding.

- [ ] Run; record; **Commit** `docs(media): 6B-2 validation record`.

### Task 19: Spec as built, architecture pointer, notices and tracker — tier: sonnet — F — hardware: software

**Depends on:** Task 18 (or its accepted exceptions).

**Files:** Modify `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (a new "Sub-batch 6B-2 as built" section at the next free number; the owner's royalty-free decision of 2026-11-17 in §6.1 (no H.264/HEVC code, Linux H.264/HEVC through the codec plugin only), the §6.2 decode table (Linux H.264/HEVC → plugin; Windows HEVC without the extensions → unsupported, guidance; D3D11VA cut with Decision 6's evidence), §6.4 (libvpx built), §6.6 (plan written before the spike), §7.1 (AV1 proxies through a hardware AV1 encoder where one passed the probe), §3.3/§3.4 (the cache entry and 8D's ring), §7.2 (the GPU identity in the `frames` key), §13.2 (frame feeds are T1 across machines), §16 rows (`cros-codecs` VP9/AV1 parsers only; `cros-libva` not used; libva headers; libvpx), **§16.4** (the VP9/AV1 pool claims as a risk for counsel), §17, §18, §23's HEVC-on-Windows risk row closed as "not supported without the extensions"), `docs/specs/2026-11-01-finisher-architecture-design.md` (§27 pointer; §27.11's HEVC-on-Windows row), the sub-project 8 spec's analysis section (a note: frame feeds are GPU-dependent within T1; bit-exact detectors key on the feed key), `THIRD_PARTY_NOTICES.md`, `TASKS.md`.

- [ ] Docs only; `rtk node scripts/gates.mjs` → PASS. **Commit** `docs(media): 6B-2 as built`.

## Needs hardware (recorded, not built blind)

| Task | Software half (CI) | Hardware half (the Linux GPU host) |
|---|---|---|
| 2a | all | none |
| 2b | — | inventory, then the go/no-go for Batch C's hardware halves |
| 3–7, 10, 14–16 | all | none |
| 8, 9, 12, 13 | the fake libva: every buffer, every error path | real drivers, T3, strace; Task 12's `vaapi` decoder registration lands after |
| 11 | the fake libva | an AV1-encode-capable GPU (Intel Arc/Meteor Lake+, AMD RDNA3+); Task 12's encoder registration lands after |
| 17 | software rows | VA-API e2e rows |
| 18 | the no-libva and no-driver rows | everything else |

## Questions for the owner

Revision 1's nine questions are answered ("Owner decisions"). Five new ones follow from those answers; each has a default (the first option), which the plan uses until the owner answers, in one named place.

**1. What happens if the Linux GPU host has no AV1 hardware encoder.** AV1 hardware encoding needs a recent GPU: Intel Arc or Meteor Lake and later, or AMD RDNA3 and later. Older Intel and AMD GPUs decode VP9 and often AV1 but cannot encode AV1. Task 2b records what the host's GPU has. If it has no AV1 encoder, Task 11's code can still be written and tested against the fake driver, but nothing proves it on a real driver. *Where:* Task 11, Task 12's landing rule, "Hardware".
- **(a, recommended)** Build and land Task 11's software half, but keep the VA-API AV1 encoder out of the probe (so no user ever gets it) until an AV1-encode-capable host passes its hardware rows. Proxies stay SVT-AV1 everywhere until then. No untested encoder reaches users; the code waits on hardware.
- (b) Skip Task 11 entirely until such a host exists, and build it then. Less code sitting unproven; the encoder work starts later, and the plan's AV1 proxy decision waits too.
- (c) Register it when the fake-driver tests pass, relying on the probe's 16-frame clip to drop a driver that misbehaves. AV1 hardware proxies reach users sooner; an encoder no Finisher host has ever run would be in the product, guarded only by the probe.

**2. How strictly "no H.264/HEVC code" applies to the `cros-codecs` crate.** `cros-codecs` has no per-codec switches: its H.264 and HEVC parsers are part of the crate's source and are compiled with it, even though Finisher never calls them. The linker drops code nothing calls, and the plan adds a gate that checks the shipped binaries for any H.264/HEVC symbol from the crate. A parser reads a format's syntax; it decodes no pictures. Still, the source sits in the build. *Where:* Decision 1, Global Constraints (`check-royalty-free`), Task 1.
- **(a, recommended)** Use the published crate as is; the gate proves no H.264/HEVC code reaches a shipped binary. No fork to maintain; the H.264/HEVC source is present only in the build's dependency cache, as it is in the crate download.
- (b) Vendor a trimmed copy of `cros-codecs` 0.0.6 with the `h264`, `h265` (and `vp8`) modules deleted, through a `[patch]`, kept by Finisher. Nothing H.264/HEVC is even compiled; Finisher owns a small fork that must be re-trimmed for each upgrade (the crate is nearly idle, so rarely).

**3. VP9 on Windows when Microsoft's VP9 extension is missing.** On Windows, VP9 decodes through Media Foundation with Microsoft's free VP9 Video Extensions. They come with consumer editions, but LTSC and some N editions lack them, and a user can uninstall them. Without them Windows has no VP9 decoder. libvpx is royalty-free, and 6B-2 builds it for Linux anyway; building it for Windows too would decode VP9 without the extension, on any GPU. *Where:* Decision 6, Task 14.
- **(a, recommended)** Guidance only for v1: the capability report says "install the VP9 Video Extensions". No Windows build work in 6B-2, and no Windows host needed. VP9 is rare in editing footage (mostly web downloads and screen recordings).
- (b) Also build libvpx for Windows x64 (and Arm64) in 6B-2, as the VP9 fallback after Media Foundation. About one extra task (configuration headers per Windows target, and the Windows build checked on a Windows host); VP9 then always decodes on Windows.

**4. Where the VA-API hardware rows run, now that the Linux GPU host shows no GPU.** The owner's Linux GPU worker, as T3 Code reaches it, is a Hyper-V virtual machine: the PCI bus is empty and the only display device is Hyper-V's virtual framebuffer, so VA-API has no GPU to open. The drivers are all installed; the GPU itself is not passed into the VM. Task 2b (the hardware spike) and every hardware row need a real Intel or AMD render node with its own driver (`iHD` or `radeonsi`), because T3 exactness and the sandbox rows are properties of those drivers. *Where:* "Hardware", Task 2, Tasks 8, 9, 11–13, 18.
- **(a, recommended)** Pass the physical GPU through to the VM (Hyper-V Discrete Device Assignment of the Intel or AMD GPU, so the guest sees it on PCI with a `renderD*` node and loads `iHD` or `radeonsi`), or boot that machine's Linux on bare metal, and free disk to 25 GB or more. The plan runs unchanged on the real driver. Needs your admin work on the host; the agent then re-runs the read-only inventory.
- (b) Name another Linux machine with an Intel or AMD GPU and a render node. Same plan, a different host; nothing to change on the current VM.
- (c) Use Hyper-V GPU partitioning (`/dev/dxg` with Mesa's `d3d12` VA driver, which translates VA-API to the Windows driver's D3D12 video). No passthrough needed; but it tests Mesa's translation layer, not the `iHD`/`radeonsi` drivers users run, so T3 rows and sandbox rows would not count for them and a real host is still needed before Task 12's registration lands.

**5. Whether VP9 and AV1 are accepted despite third-party pool claims.** The owner's rule is "if it adds any patenting or licensing we should not add it". VP9 (Google's royalty-free grant) and AV1 (the AOMedia Patent License 1.0) are free to use from their own licensors, but third-party pools (Sisvel's VP9 and AV1 pools since 2019, and Avanci Video's streaming-codec programme) claim patents essential to both and offer paid licences. AV1 already ships in Finisher (dav1d and SVT-AV1 since 6A); 6B-2 adds new VP9 code (libvpx and VA-API VP9) and AV1 hardware paths. The plan currently treats the pool claims as a risk for counsel, not as "adds licensing". *Where:* OD1, Decisions 5 and 12, Tasks 4, 9, 10, 11.
- **(a, recommended)** Accept VP9 and AV1 as royalty-free under their licensors' grants and keep the pool claims on counsel's list before release. 6B-2 goes ahead as planned; the industry treats both as royalty-free, and no pool has sued an application maker.
- (b) Accept AV1 (already shipped) but add no new VP9 code: no libvpx, no VA-API VP9. Linux VP9 then needs the codec plugin, as H.264 does; Tasks 4 and 10 and the VP9 half of Task 9 drop out.
- (c) Pause the VP9 and AV1 hardware work until counsel answers. Batch E (`media.frames`) and the guidance tasks go ahead; the rest waits.

## Review fixes

**Revision 1** (reviewer: a fresh Claude Opus 5.5, as codex-o was out of usage until 2026-11-22; on `2c85cc3a`): blockers B1 (missing H.264/HEVC header writers), B2 (`!Send` parser and DPB types: Decision 3a), B3 (unsourced test streams: own fixtures) and 16 should-fix items, all taken in `8c13da3c`. B1 and B3's H.264/HEVC parts are moot in revision 2; B2's thread model and the should-fix items that still apply (hang guard, `fin-va-fake` build mechanism, libva variable validation, warm-worker retirement, parser poisoning and fuzz limits, the §3.3/§3.4 deviations) are kept.

**Revision 2** (reviewer: a fresh Claude Opus 5.5 on the "o" account, as a native subagent after two delegated reviewers on "o" and "m" failed to start on an MCP registration timeout; codex-o is out until 2026-11-22; on `85fffb08`). OD1 was confirmed: no H.264/HEVC path, binding, probe row or fixture remained. Every finding was checked against the code before it was taken; all were taken:
- **B1** Task 2 was hardware-only, so Batch B (software) would wait on a GPU the host does not have: split into Task 2a (software, now) and Task 2b (hardware); Batch B and the software halves of C depend only on 2a.
- **S1** `cros-codecs`' AV1 synthesizer records no bit offsets and refuses multi-tile layouts (its own VA-API encoder sends offsets as 0): Finisher's restricted `av1w` writer (Task 5, shipped) with offset tracking; Task 11 packs its output.
- **S2** the GPU identity already exists (`fin_compositor::device::driver_id`, `GpuAdapter.driver_id`): reused; an answer without it is re-probed; an adapter mismatch returns the worker's actual identity and the host re-keys once.
- **S3** `VideoDecoder` is push-only: the session keeps the packets since the last keyframe and replays them into the fallback (or answers `Restart` past a cap); `spawn` takes the candidates and the decoder config.
- **S4** only `vaapi` decoders open inside a `DecoderSession`, so VideoToolbox is unchanged.
- **S5** film grain: VA-API applies it into a separate display surface (counted in the pool); the grain row is decided by a probe fixture, not by `VAConfigAttribDecAV1Features`.
- **S6** the `nm`/`readelf` rules need a built artifact: `check-release-binaries.mjs` in the CI release job, failing when the artifact is missing; demangled names matched anywhere.
- **S7** `THIRD_PARTY_NOTICES.md` (not `third_party/NOTICES`); no `scripts/test-rust.mjs`; `fin-va-fake` in `DEV_ONLY`.
- **S8** the compositor interface follows `scale_nv12(&mut self, gpu, src, out)` and `encode_scale(.., Planes)`, with rotation, and a `reference::scale_feed` twin.
- **S9** `H26xPluginLinux` maps to the existing `codecPlugin` code; the unknown-code claim replaced by a check in Task 12; `Batch::B6b2` removed if unused.
- **S10** render-node sysfs reads need Task 13's rows: Task 13 lands before Task 12's registration; an unreadable id is `unknown`, not `vaapiOtherAdapter`.
- **S11** the VP9/AV1 pool claims are an owner question (5), not only a counsel item.
- **Optional, all taken:** the VP9 parser splits superframes (no `superframe.rs`); AMD VP9 hardware starts with VCN parts; `fin-va-fake` built in its own target directory; `LIBVA_MESSAGING_LEVEL` dropped; the source gate exempts tests and `fin-va-fake`.
- **Not verified by the reviewer:** libva 2.24.1 and libvpx v1.17.0 dates (Task 1 re-reads them), the exact AV1 encode attribute names in `va.h`, the Windows VP9 extension's behaviour (Task 14's input to 6B-1), and real drivers' packed-header needs (Task 2b).
