# Sub-project 6F: Preview engine — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the async compositor, ingest parity, the demux and GOP planner, the frame ring, the audio rings and worklet, the scheduler and its clock, the T2 measurement, the server scrub kind, every parity suite), `sonnet` for plumbing (tracker, scaffolds, build scripts, the harness page and runner, e2e and CI, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** Tasks 24–26 need a macOS arm64, a Windows 11 and a Linux real-desktop host; Task 2 is a controller-run dependency gate (pins and records, no source code).

**Goal:** a headless preview engine that plays and scrubs a timeline in a browser exactly as `fin look` and export draw it (spec §12). After 6F:
- **`fin-wasm`** (new crate, `wasm32-unknown-unknown`, spec §18) exports op replay and eval (`eval_frame`, `eval_audio` with a font-backed `TextMeasurer`), the wgpu compositor on WebGPU (same WGSL, same placement, spec §5.3), the CPU reference (for in-browser parity only), demux of proxies from byte ranges (`fin-container`), `frame_at` on the proxy's `table.bin`, and the caption and image rasters (`fin-captions`, `fin-graphics::image`); a second build of the same crate (`--features worklet`, no wasm-bindgen) is the mixer the AudioWorklet runs;
- **`@finisher/preview`** (new package, no UI) mounts on a canvas: a WebCodecs decoder pool (one `VideoDecoder` per active reader (layer or item) of an asset and tier, at most 4 per asset-tier and 8 in the pool, sharing one fetched proxy entry, GOP-sized range fetches through `media.url` capability URLs, a frame ring keyed by original frame index), the Opus proxy audio decoded by `AudioDecoder` into `SharedArrayBuffer` rings read by the worklet mixer, the **audio-clock scheduler** of arch §27.2 (cadence-aware, presentation-offset probe, nearest frame, per-platform display constant, interpolated clock), scrub (keyframe of `1080`, `540` while dragging fast, last good frame kept), dotlottie-web for Lottie layers, and a capability probe that chooses the proxy codec;
- **server-rendered scrub frames** (`media.previewFrames`, spec §12 and arch §12.3) for clients without WebGPU, and the no-WebGPU playback of the `540` proxy in a `<video>` element with no compositing, which says so;
- **the harness** (`packages/preview/harness/`), served by `finisherd` only behind `--preview-harness` with COOP/COEP, driven by Playwright in Chromium and in Electron, measuring **T0/A0** (wasm builds against the committed hashes), **T1** (browser WebGPU against the in-browser CPU reference), **T2** (native thorvg against the shipped dotlottie-web, Decision 20), **T3** (WebCodecs AV1 decode against dav1d), the sampling rule by frame ids, A/V latency and the §14 preview budgets.

**The Lottie parity prerequisite (6D plan Decision 28, the 6F-prerequisite Gitea issue):** 6D pins native thorvg to its **latest release tag ≥ 7 days old (v1.1.3, published 2026-10-15, at 6D's planning time)**, not to the thorvg inside dotlottie-web, so arch §27.10's pixel-identical pair (thorvg v1.1.1 / dotlottie-web 0.81.0) no longer covers what ships. **6F measures T2 between the native thorvg that 6D Task 22 actually pins and the dotlottie-web release 6F pins (Task 18), gates every later change of either side on a new measurement (the pair lock, Decision 21), and has a stated path when the measurement fails (Decision 20, Owner question 1).** Until Task 18 passes, preview draws Lottie layers from server rasters (Decision 20 (4)), never from an unmeasured dotlottie-web.

**What can be built where today** (integration `home/sp4c-edit-breadth` at `6d423d15`, read 2026-11-15):
- **Now, on Linux (Batches A, B, D, F, most of G):** the crate and package, the wasm builds, eval, fonts, demux, the worklet mixer, the decoder pool, audio, scheduler, the server scrub kind, the harness and the Node-side T0/A0 suites. Every proxy is SVT-AV1 today (spec §7.1 as built), and Playwright's Chromium decodes AV1 in software, so the decode path is fully testable on Linux.
- **After 6D's compositor core-file chain ends (Batch C):** 6D edits `fin-compositor/src/{gpu.rs, source.rs, placement.rs, reference/mod.rs, reference/layer.rs}` only in the order Tasks 2 → 3 → 8 → 12 → 15 → 16 → 28 → 20 (6D plan "Batches"). 6F Tasks 8–9 edit `gpu.rs` and come **after 6D Task 20**, as the next link of that chain. Tasks 2, 3, 8, 12 and 13–14 of 6D have landed; 15, 16, 28, 20 have not.
- **After 6D Batch F (Batch E):** native thorvg does not exist yet (`third_party/` has no thorvg submodule; 6D Task 22 not started). T2 needs it.
- **Hosts (Batch H):** Metal/D3D12 WebGPU, VideoToolbox and Media Foundation WebCodecs (H.264 hardware decode, also with Electron's open-codecs ffmpeg), A/V latency capture, real vsync on Linux.

**Spec:** `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (cited as *spec §n*): §1 (success: "the preview through a headless Playwright harness"), §2 (principles 1, 3, 4, 7, 8), §5.1 (render graph, sampling, coverage), §5.2 (adapter pin, as fixed in 6D), **§5.3 (WASM preview)**, §7.1 (proxies: one frame per original frame, codec rule, Opus audio as built), §7.3 (capability URLs, as built), **§8.3 (preview audio)**, §10.2 (nearest frame), §11.1 (Lottie, preview through dotlottie-web), §11.2 (SVG only in a throwaway worker, owner 2026-11-15), §11.4 (captions), **§12 (all)**, **§13.1–13.4 (preview row, T0, T1, T2, T3, A0)**, **§14 (preview rows)**, §15 (`preview.stats` reserved), §16 (dotlottie-web MIT, `wasm-bindgen`, Electron's ffmpeg provisional), §17, §18 (`fin-wasm`, `@finisher/preview`), §19 row 6F, §21 decision 2 and F4, §23 (Linux desktop WebGPU risk), §25–§27 (as built: 6A wasm32-wasip1 T0, 6B-1 capability URLs, 6C "the worklet, the ring and the clock scheduler are 6F's", WSOLA cost). Architecture (*arch §n*): §12.3, §12.7, **§27.2 (S3/S3b: ingest, scheduler, latency, per-OS facts)**, **§27.10 (S11: Lottie parity)**, §27.11 (Linux real desktop open). 6D plan: Decisions 3, 13, 15–17, 25, 27, **28**; 6E plan (shared seams, Coordination).

**Depends on (spec §19):** 6B-1, 6C, 6D. As built today: 6B-1 on Linux except Tasks 4–8; 6C except Tasks 15–17; 6D Batches A–C and Tasks 13–14 plus the adapter pin. So Batches A, B, D, F start now; C waits on 6D Task 20; E on 6D Tasks 22–23; H on hosts and, for H.264 rows, on 6B-1 Tasks 4–8.

**Builds on, as built** (read at `6d423d15`, 2026-11-15):
- `fin-compositor` (8,138 lines): `Gpu` (`device.rs`, 435 lines: `enumerate` and `request_device` through `pollster::block_on`, error-scope pops blocked on in `Compositor::scoped`, `gpu.rs:172–174`), `Compositor::render{,_with}` (`gpu.rs:113–149`: synchronous readback via `readback::read`, which `map_async`s and `device.poll(wait_indefinitely())`; `std::time::Instant::now()` at `gpu.rs:142`, which panics on `wasm32-unknown-unknown`), `Picture::{Yuv(SourceFrame), Rgba(RgbaPicture)}` (`picture.rs`, 170 lines), `RgbaColour::{Rec709Encoded, DisplayP3Encoded}`, `PictureProvider`, the shared `placement`/`walk`; wgpu **30.0.1** with the `webgpu` feature; `pnpm gates` already `cargo check`s it for `wasm32-unknown-unknown` with `reference` (`scripts/gates.mjs:54`), but nothing has ever *run* it there. The WASI half keeps the reference only (`#[cfg(not(target_os = "wasi"))]` on every wgpu module).
- `fin-core`: `Replay::new`, `apply_committed` (`replay.rs`), `eval_frame(project, timeline, t, m: Option<&dyn TextMeasurer>)` (`eval/frame.rs:45`), `eval_audio` (`eval/audio.rs:133`); `TextMeasurer: Send + Sync` (`layout.rs:138`).
- `fin-text`: `Measurer::new(bytes: Arc<dyn FontBytes>)` (`lib.rs:69`), cosmic-text `no_std`; wasm32-clean (gates).
- `fin-media`: `frame_at(table, s)` (`sample.rs:150`), `table_bin::{decode, TABLE_FILE, TABLE_VERSION 1}`, `cache` recipes (`cache.rs`, 397 lines), `RENDER_VERSION` 3 (6D).
- `fin-container`: `Demuxer<R: Read + Seek>::open(r, &Limits)` (`demux/mod.rs:157`); proxies are written `moov` first (`Mp4Options.moov_reserve`).
- `fin-audio`: `Mixer::{new(plan, sources: BTreeMap<String, Box<dyn PcmSource>>), render(&mut Stereo)}` (streaming, block-length independent, A0 bit-identical native vs `wasm32-wasip1`), `PcmSource {layout, read(at, frames, out)}`; WSOLA ≈ 40 ms CPU per output second per stretched item (6C Task 4, release, M4).
- `fin-graphics`: `image` and `svg` (pure, wasm32), `svg::prepass`; no `lottie` yet. `fin-captions`: a stub (`lib.rs` 431 B; 6D Tasks 18–21 not built).
- `finisherd`: `media.url {key, file}` → `{url, expiresAt}` (`media/cap-tokens.ts`: `CAP_TTL_MS` 10 min, **`MAX_CAP_TOKENS_PER_PRINCIPAL` 64, oldest dropped**, `MAX_MEDIA_STREAMS_PER_PRINCIPAL` 8; `media/http.ts`: `MAX_MEDIA_STREAMS` 16 per listener, single `bytes=` ranges, `Cross-Origin-Resource-Policy: same-origin`, `Cache-Control: private, max-age=600, immutable`); `media.proxy {projectId, asset, branch?, tier?, codec?: h264|av1, wait?}`; `media.thumbs` (a recipe whose files are fetched by `media.url`: the pattern Decision 22 reuses); `snapshot.get {projectId, branch}` → `{rev, project, generation?}`; `ops.subscribe` (stream of committed txs); `auth.ticket` and the WebSocket upgrade with `Sec-WebSocket-Protocol: finisher.v2, finisher.ticket.<t>` and an Origin check (`upgrade.ts`); the HTTP front (`http/front.ts`, `http/policy.ts`). **No route serves a page, no response sets COOP/COEP, and there is no binary RPC channel.** `main.ts` is at **600 lines** (the limit), `handlers.ts` 555.
- Tooling: Rust 1.99.1 with the `wasm32-unknown-unknown` target (`rust-toolchain.toml`); in `Cargo.lock` already (through wgpu's WebGPU backend): `wasm-bindgen` 0.2.129, `wasm-bindgen-futures` 0.4.79, `js-sys` 0.3.106, `web-sys` 0.3.106; Node ≥ 24.22, pnpm 12.15.0, TypeScript 7.0.2, vitest 5.0.5; no Playwright, Electron, bundler or dotlottie-web in `pnpm-lock.yaml`. Age gates: `pnpm check:crate-age`, `check:npm-age`, `check:dep-age` (network, not in `pnpm gates`). `scripts/check-wasm-deps.mjs` (`CRATES` list; wasm-only packages must be on `deny.toml`'s allow list).

**Architecture (6F slice):**
- **`fin-wasm`** (new; `crate-type = ["cdylib", "rlib"]`): `src/core/` (plain Rust, native-testable: `session.rs` replay and eval, `fonts.rs` (`FetchedFonts: FontBytes`), `demux.rs` (`SparseFile`, `NeedBytes`), `gop.rs` (range planner), `frames.rs` (`frame_at` over `table.bin`), `rasters.rs` (captions, images), `lottie_frame.rs` (the frame rule shared with native, Decision 19)), `src/bindings/` (`#[cfg(target_arch = "wasm32")]`, `wasm-bindgen`: `session`, `compositor`, `demux`, `rasters`, `reference` (feature `parity`)), `src/worklet/` (feature `worklet`, no `wasm-bindgen`: `extern "C"` exports over a bump arena; the mixer and its `RingSource: PcmSource`).
- **`fin-compositor`** (Batch C, after 6D Task 20): `device_web.rs` (`Gpu::open_web` async, `request_adapter` with no enumeration; the browser picks the GPU), `drive.rs` (one `encode` path, two drivers: native `block_on`, wasm `async`), `readback.rs` async variant, `surface.rs` (the output pass onto a canvas texture), `picture.rs` gains `Picture::Texture(TexturePicture)`; `gpu.rs` keeps the native API byte for byte.
- **`@finisher/preview`** (new, `packages/preview`): `src/session/` (RPC over WebSocket with a ticket, snapshot and ops, `CapUrls` pool), `src/decode/` (`DecoderPool`, `GopFetcher`, `FrameRing`), `src/audio/` (`AudioFeeder`, `PcmRing`, `worklet.ts`), `src/clock/` (`Scheduler`, `PresentationProbe`, `DisplayConstants`), `src/player.ts`, `src/render-worker.ts`, `src/lottie/` (`LottieWorker`), `src/raster-worker.ts` (SVG, throwaway), `src/fallback/` (server frames, `<video>`), `src/probe.ts`; `harness/` (page, Playwright specs, the Electron main).
- **`finisherd`**: `media/preview-frames.ts` + `jobs/kinds/media.previewFrames.ts`, `media/asset-url.ts` (`media.url {asset}` form), `media/font-url.ts` (`fonts.url`), `http/harness.ts` (the `--preview-harness` route with COOP/COEP); wired through `media/wiring.ts` (146 lines), never `main.ts`.
- **`fin-workers`**: `media/preview_frames.rs` (the look pipeline at display size, lossless WebP).
- **`fin-graphics`** (Batch E): `lottie/t2.rs` behind `testing` (the generated T2 corpus) and `examples/t2_native.rs`.

**Tech stack:** Rust crates already in the lock (above); new tooling and npm packages are pinned by Task 2 at exact versions ≥ 7 days old (see "Dependency and licence checks"). No bundler and no bare import specifiers (Decision 30). WebGPU, WebCodecs, AudioWorklet, `SharedArrayBuffer`, `OffscreenCanvas` and Element Timing are browser APIs, not dependencies.

## Global Constraints

**Code**
- MIT. No GPL/LGPL/AGPL/SSPL/EUPL in shipped code; `pnpm gates` runs cargo-deny, the native, notices and run-time library gates, and `check-wasm-deps` (Task 1 adds `fin-wasm` to its `CRATES`). Electron and Playwright's browsers are **test tooling, never shipped** by 6F (Decision 29); Electron's ffmpeg (LGPL-2.1, the provisional exception of spec §16.1) is therefore not a 6F shipping question, but its open-codecs build is what the harness tests (spec §12).
- **Every dependency at least 7 days old at its exact pinned version**, its licence named in this plan and checked at that version (Task 2). npm packages are pinned exactly (`"x.y.z"`, no range) and checked by `pnpm check:npm-age`; crates by `pnpm check:crate-age`; the wasm-bindgen CLI and Playwright's browser builds by Task 2's recorded check.
- **Test data is generated in code** (spec §2.8, §13.3): frame-id patterns, tones and flash/beep pairs, generated Lottie templates (Task 18's corpus), generated SVG and images. No LottieFiles or other downloaded templates, fonts or clips with NC, share-alike or bespoke licences; real footage only through `FIN_MEDIA_FIXTURES` on hosts.
- **Primitive ops live only in `fin-core`:** 6F adds no op and no model field. `fin-wasm` replays and evaluates; it never commits (the preview is read-only; edits are sub-project 9's through `tx.commit`).
- **TypeScript model types are generated:** `PreviewFramesParams`, `PreviewFramesResult` and any new job type derive `JsonSchema`, are listed in `crates/fin-store/examples/export_schema.rs` and regenerated (`rtk pnpm --filter @finisher/core-types generate`); RPC envelopes are Effect schemas in `packages/contracts`. `@finisher/preview` imports model types from `@finisher/core-types` only.
- **Dependency rules** (`scripts/check-crate-deps.mjs`): `fin-wasm` links `fin-core`, `fin-text`, `fin-media`, `fin-container`, `fin-compositor`, `fin-audio`, `fin-captions`, `fin-graphics` (features `image`, `svg` only) and never `fin-codecs`, `fin-shm`, `fin-store`, `fin-node`, `fin-fonts` (its fetcher), `fin-thorvg-sys` or `fin-graphics/lottie`; `fin-node` still links no compositor; `finisherd` never parses SVG (spec §11.2): the harness route serves bytes only.
- **Workers never start processes;** `media.previewFrames` runs in `fin-workers media` (**warm**, like `media.look`: proxies only, spec decision 20's rule for warm untrusted-input kinds applies, so it is cold under a sandbox, as look is).
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500. Re-count with `wc -l` before each edit. Near the limit: `apps/finisherd/src/main.ts` **600** (6F adds no line: wiring goes into `media/wiring.ts` and `http/`), `handlers.ts` 555, `crates/fin/src/output_codes.rs` 552, `fin-compositor/src/stages/mod.rs` 496, `device.rs` 435, `gpu.rs` 425.
- **Errors** are `{code, message, details, fix?}`. New: `PREVIEW_UNSUPPORTED {missing: [webgpu|webcodecs|crossOriginIsolated|audioWorklet|offscreenCanvas]}` (the engine refuses to mount; fix names the fallback), `PREVIEW_STALLED {what: video|audio, asset?, millis, reason?: cursors|decoders}` (a notice, never thrown). Reused: `PROXY_UNAVAILABLE`, `LAYER_UNAVAILABLE {reason}` (with new reasons `lottieUnmeasured`, `svgUnchecked`, `rasterWorkerCrashed`), `CODEC_UNAVAILABLE {direction: decode, where: client}`, `CAPTIONS_UNMEASURED`, `GPU_DEVICE_LOST`, `NOT_FOUND` (one answer for a token out of reach, as 6B-1).

**Determinism** (spec §13.2–13.4; Decision 25)
- 6F changes no T0 hash and no native T1 reference: **no `RENDER_VERSION` bump**. Tasks 8–9 refactor the GPU driver; `tests/reference.rs`'s T0 corpus and every native T1 test must pass unchanged on lavapipe before and after (`render_api_unchanged_on_native`).
- The wasm32-unknown-unknown builds must reproduce the committed T0 (compositor reference, captions, PNG/WebP rasters) and A0 (mixer) hashes **in Node** (no browser needed), as the `wasm32-wasip1` runs do today.
- Browser GPU output is T1 against the CPU reference computed **in the same page** from the same plan and source pixels (no golden image committed, spec §13.2).

**Testing**
- `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings` (and `--target wasm32-unknown-unknown -p fin-wasm`), `rtk pnpm test`, `rtk node scripts/gates.mjs`, `rtk pnpm e2e`, and the new `rtk pnpm --filter @finisher/preview harness` (Playwright). GPU tests: lavapipe natively (`FIN_GPU=software`, `FIN_REQUIRE_GPU=1`), SwiftShader-backed WebGPU in headless Chromium on Linux CI (flags confirmed by Task 2 at the pinned Chromium; Owner question 10).
- Browser rows skip with a notice where an API is missing; `FIN_REQUIRE_BROWSER_GPU=1` (hosts) and `FIN_REQUIRE_HW_DECODE=1` (hosts with H.264 hardware decode) make them fail instead.

## Batches

| Batch | Tasks | Needs | Branch | Can run beside |
|---|---|---|---|---|
| **A** Foundations: tracker, scaffolds, pins, wasm builds | 1–3 | integration (now) | `sp6f-a` | — |
| **B** `fin-wasm` core, the server's URLs, the harness | 4–7, 12, 20 | A; 20 after 12 | `sp6f-b` | D (11, 13–15 after 4, 6, 20) |
| **C** The compositor in the browser | 8–10 | A; Task 20 (harness specs); **6D Task 20 merged** (end of 6D's core-file chain); 10 also after 6D Tasks 14, 19–20 | `sp6f-c` | E, F |
| **D** `@finisher/preview` engine | 11, 13–16 | B (4, 6, 7, 12, 20); 16's compositor provider after C | `sp6f-d` | C, F |
| **E** Lottie and T2 | 17–18 | D (11, 16's provider seam); **6D Tasks 22–23 merged** | `sp6f-e` | F |
| **F** Server-rendered scrub | 19 | A; 6D Task 3's `Pictures` (landed) | `sp6f-f` | B–E |
| **G** Suites, e2e | 21–23 | 21–22 after C, D; 23 after D, F (E rows when E lands) | `sp6f-g` | E |
| **H** Hosts, validation, docs | 24–27 | G; H.264 rows after **6B-1 Tasks 4–8** | `sp6f-h-mac`, `sp6f-h-win`, `sp6f-h-linux`, `sp6f-h` | — |

Every batch merges into `sp6f-preview` (from integration) green on Linux x86_64; `sp6f-preview` fast-forwards into integration after each batch (the controller's rule). **Deviation from owner decision 8** ("green on all three OSes before the next sub-batch"), as for 6B-1, 6C, 6D and 6E: 6F proceeds on Linux; Batch H is the hosts' work; Task 27 records it. Inside a batch, tasks marked parallel touch disjoint files and run in their own worktrees and target directories; check `df -h /` before each build (owner rule: keep ≥ 25 GB free).

**Shared files (one owner per file per batch):** `crates/fin-compositor/src/{gpu.rs, picture.rs, lib.rs}` (Tasks 8 → 9 only), `apps/finisherd/src/media/wiring.ts` (Tasks 5 → 12, then Tasks 10 and 19 in merge order, each re-reading it; Task 14 adds nothing there), `packages/contracts/src/media.ts` and `media-rpcs.ts` (Tasks 5, 12, 19: additive, sequential), `crates/fin-store/examples/export_schema.rs` (Task 19), `scripts/check-crate-deps.mjs` and `check-wasm-deps.mjs` (Task 1 only), `packages/preview/src/player.ts` (Tasks 16 → 17), `crates/fin-audio/src/mix/{item.rs, mod.rs}` (Task 7 only), `scripts/build-preview.mjs` (Tasks 3 → 20 → 21), the branch's `.work/` handoff file (the controller; tasks report their lines).

**Coordination (merge points; re-read each file on integration before editing it):**
- **6D (in progress):**
  - *Core-file order:* 6F Tasks 8–9 are appended to 6D's chain as **… → 20 → 6F Task 8 → 6F Task 9**. Nothing else in 6F edits `gpu.rs`, `source.rs`, `placement.rs` or `reference/{mod,layer}.rs`. If 6D Task 20 slips, Batch D still lands with the server-frames fallback as the only video path in the harness (Task 16's provider seam takes the compositor when it exists).
  - *Task 20's `warm.rs` follow-up* (a Gitea issue: `Compositor::warm` does not warm 6D's pipelines): 6F's render worker calls `warm` at mount; Task 9's `warm_reaches_every_pipeline_on_web` extends the same table and depends on that follow-up being in or done there.
  - *Tasks 18–21 (captions raster):* Task 10 links `fin-captions` as 6D leaves it; captions in preview are `CAPTIONS_UNMEASURED`-skipped (reported) until then.
  - *Task 14 (SVG) and its follow-ups S1–S5:* Task 10 reuses `fin_graphics::svg::{prepass, convert}` and the verdict (`media/svg-check.ts`) exactly; any constant change there flows in by dependency, none is forked.
  - *Tasks 22–24 (thorvg, Lottie, template check):* Task 18 reads the pin 6D Task 22 records (tag, commit, date) and the frame rule of 6D Decision 16; Task 17 moves that rule into `fin-wasm::core::lottie_frame` only if 6D's `fin-graphics::lottie` exposes it as a pure function (else it calls it through a shared pure module `fin-media::graphic_time`, created by whichever of 6D Task 23 or 6F Task 17 runs first, with the test `lottie_frame_rule_one_definition`).
  - *Task 27* (spec revision with 6D as built): 6F Task 27 takes the next free revision and section number at landing.
- **6E (planned, not built; shared with 6F):**
  - *`fin-media::quality`* (6E Task 1 moves `psnr_rgb`, `ssim_luma` there and adds `psnr_nv12`): Task 18's T2 metric and Task 21's T1 report use `quality::psnr_rgba8` (added here). Whichever plan runs first creates `quality.rs` with 6E's frozen signatures; the other adds its functions.
  - *The look provider's mode* (6E Task 10 adds `SourceMode {Look, Render}` at the one place the provider is built): `media.previewFrames` (Task 19) is `SourceMode::Look` (proxy-first, as `media.look`); if 6E has not landed, Task 19 uses `look.rs`' existing `LayerReads::ProxyFirst`.
  - *`crates/fin/src/output_codes_media.rs`* (exists, 49 lines): 6F adds no `fin` command, so it adds rows only if a new code reaches `fin` (`PREVIEW_UNSUPPORTED` does not).
  - *`apps/finisherd/src/main.ts` at 600 lines:* neither plan adds a line; whichever needs room first splits it (6E's note "split by the tasks that touch them").
  - *The CPU reference as oracle, frame-id patterns, `frame_at`, `fin-audio::testing` flash/beep pairs* are used by both, unchanged.
  - *A1 vs preview audio:* 6E's A1 checks the export's decoded audio; 6F's preview audio is checked by A0 on equal PCM plus Decision 25's decoded-Opus row. **6F changes the mixer's internals only** (Task 7: an allocation-free per-block path and `Mixer::wants_into`, every A0 hash unchanged, `check-a0-history.mjs`); 6E's export mix uses `Mixer::render` as is. Whichever of 6E Task 9 and 6F Task 7 merges second re-runs the other's audio tests.
- **6B-1 Tasks 4–8:** H.264 proxies exist only after hardware H.264 encode (Tasks 5, 7); until then the codec probe and the desktop rule (Decision 8) resolve to AV1 everywhere and the H.264 rows of Tasks 24–25 are skipped with a notice.
- **6C:** none beyond Builds on (6C Tasks 15–17 do not touch the preview).
- **Sub-project 9:** owns the desktop shell, the UI and `preview.stats`. 6F's Electron rows are harness-only (Decision 29); the proxy-codec rule of spec §12 stays provisional with owner decision 2.

## Decisions taken here

1. **Scope.** 6F ships a headless engine, its server-side pieces and a test harness; no editor, timeline or preview widget (sub-project 9), no edits from the client, no `preview.stats` emitter (Decision 26). The harness is also the walking skeleton's "bare web client" (arch §24 row 3).
2. **One `fin-wasm` crate, two builds.** The main build (`wasm-bindgen --target web`) runs in the render worker; the worklet build (`--no-default-features --features worklet`) exports `extern "C"` functions over a bump arena and imports nothing, because an `AudioWorkletGlobalScope` has no `TextDecoder`/`fetch` and wasm-bindgen's glue assumes them. Logic lives in `core/`, which is plain Rust and tested natively; `bindings/` and `worklet/` are thin, tested in Node (Task 3) and the harness.
3. **The async compositor.** One `encode` path (record and submit), two drivers: native keeps `render` exactly (blocks on error scopes and readback with `pollster`), wasm gets `render_to_canvas(...) -> Promise<RenderReport>` and `render_readback(...) -> Promise<RenderOutput>` that `await` the scopes and `map_async`. No `std::time::Instant` on wasm (`gpu.rs:142` today would panic): timings come from `performance.now()` through a `Clock` trait. `Gpu::open_web` calls `request_adapter` (WebGPU has no enumeration; the browser picks the GPU, and Chromium ignores `powerPreference`, arch §27.2), so the adapter pin of spec §5.2 does not apply in the browser; the adapter's `info` is reported, never chosen.
4. **Ingest:** `copyExternalImageToTexture(VideoFrame)` into an `rgba8unorm` texture (spec §5.3: one GPU copy, 0.4 ms p95), wrapped as `Picture::Texture {texture, size, display, colour: Rec709Encoded, opaque: true}` and ingested like `Rgba` without the upload. Because Chromium does the YUV→RGB conversion there, **parity is measured, not assumed**: Task 9's probe `external_copy_t1` decodes a frame-id fixture, ingests it both ways (`VideoFrame.copyTo` into I420/NV12 planes → the existing YUV ingest, which is exactly native's), and compares within T1; a browser/OS where it fails uses the planes path (`ingest: planes` in the player's report). The planes path is also what every T1 parity golden uses, so the goldens never depend on Chromium's matrix (Owner question 3).
5. **Output:** an `OffscreenCanvas` transferred to the render worker, `alphaMode: opaque`, the canvas's preferred format (`bgra8unorm` on most platforms) through one extra output-pass pipeline (same maths as `rgba8unorm` output, swizzled); the Lottie target and the canvas are sized from the intended pixel size, never the bounding rect (arch §27.10).
6. **Threads.** Main thread: session, UI glue, `<video>` fallback. Render worker: `fin-wasm`, WebGPU, `VideoDecoder`s, the GOP fetcher and the audio feeder (`AudioDecoder`). One Lottie worker per player (dotlottie-web). A raster worker per SVG check-run (throwaway, Decision 16). The AudioWorklet: the mixer only.
7. **Capability URLs on the client.** `CapUrls` keeps at most **48** live tokens (of the server's 64 per principal, oldest dropped server-side, `cap-tokens.ts:22`), least recently used out first, re-mints at `expiresAt − 60 s` and once on a 404, and runs at most **6** concurrent range streams per principal (of 8; `MAX_MEDIA_STREAMS_PER_PRINCIPAL`), leaving room for thumbnails. No server limit changes (Owner question 11).
8. **Proxy codec choice** (spec §7.1, §12): `probe.ts` runs `VideoDecoder.isConfigSupported` for `av01.0.08M.08` and `avc1.640028` with `prefer-hardware` and `prefer-software`. **Those answers are hints, not proof:** the WebCodecs specification lets a browser ignore the hardware preference, so `preferredCodec(probe, shell)` uses them only to pick a first choice (H.264 only where `prefer-hardware` is supported, and in the Electron open-codecs shell only then, owner decision 2, provisional; else AV1), and **correctness comes from an actual decode:** the first GOP of the chosen proxy must configure and decode (`decoder.configure` and the first `output`), else the pool re-requests the asset with `codec: av1` and records `codecFallback {from: h264, reason: configure|decode}` in the report. Whether a decode ran in hardware is a host fact (Chromium's media log names the decoder: Tasks 24–26 record it; Task 2 confirms how to read it at the pinned version), never asserted from JavaScript. The choice is passed as `media.proxy {codec}` (the parameter exists); **deviation from §12's "sent in the handshake"**: per-request is enough and keeps the server stateless about clients (Owner question 7). Until 6B-1 Tasks 5/7, every proxy is AV1 whatever the probe says.
9. **Demux from byte ranges.** `fin-wasm::core::demux::SparseFile` implements `Read + Seek` over fetched ranges; a read of a missing range fails with an internal `NeedBytes {from, to}` that the binding returns to JS, which fetches and retries. The first fetch is 256 KiB (proxies are `moov` first); `gop.rs` turns the sample table into GOP byte spans and plans fetches of whole GOPs ahead of the playhead (2 GOPs on `540`, 1 s on `1080`), coalescing adjacent spans up to 4 MiB.
10. **The frame ring.** Decoded `VideoFrame`s are kept by **original frame index** (a proxy holds exactly one frame per original frame in order, spec §7.1, so the decode order index of the proxy's sample is the original's), at most 8 per decoder (hardware decoders stall when frames are not `close()`d); frames behind the playhead are closed first; `optimizeForLatency: true` while scrubbing. One ring per reader lane; 8 frames per decoder, so at most 64 pool-wide; readers beyond the per-asset-tier cap share the nearest lane (served what it reaches without a reset, else borrowing it with one reset when no request is in flight and its owner has not used it in the current render tick) and raise `PREVIEW_STALLED {what: video, reason: decoders}` once per episode; at the pool's cap the least recently used lane not in use this tick is closed, and a reader of a new asset when all 8 are in use this tick is refused with that notice; `release(reader)` and idle pruning free lanes.
11. **One sampling rule.** The source frame of a layer is `frame_at(table.bin, sourceTime)` in `fin-wasm`, the same function `fin look` and export call (spec §10.2), with the proxy's own sample table only for byte offsets.
12. **Scrub.** A seek decodes from the nearest keyframe at or before the target in the `1080` proxy, or the `540` one while the drag moves faster than 2 s of timeline per second of wall time (or `1080` is not ready); the last good frame stays up; a newer seek cancels older decodes (`decoder.reset()` once the target's GOP is queued).
13. **Preview audio sources.** For an asset with video, the Opus proxy audio (recipe v2) is demuxed by `fin-wasm`, decoded by `AudioDecoder` in the render worker, **trimmed by the track's edit list in our code** (priming and padding, 6C Decision 22; the decoder's own pre-skip handling is not relied on, Task 14 test `edit_list_trims_priming_exactly`). **An audio-only asset has no proxy** (`media.proxy` refuses it: `apps/finisherd/src/media/proxy.ts:255` `ASSET_TYPE_UNSUPPORTED`, and the worker needs a video track, `crates/fin-workers/src/media/proxy.rs:267`), so its source is its **`pcm48` entry** (6C, `media.pcm`; 48 kHz `f32` canonical layout in 8 MiB chunks, the mixer's native input, so A0 holds exactly), fetched by `media.url` like any entry (Task 14 test `pcm48_files_via_media_url`). Both feed one `PcmRing` per asset in the render worker (`SharedArrayBuffer`, 8 s window around the playhead, a seqlock header). A video asset whose proxy answers `audioSkipped` has no audio source either way (the same decoder tables, spec §7.1) and is reported missing by the mixer, as natively (Owner question 12).
14. **Rings to the mixer by bounded copies; the mixer in the worklet.** The worklet's wasm memory is its own (not shared: a shared `WebAssembly.Memory` needs the `atomics` target feature and a std rebuilt with it, i.e. nightly `-Z build-std`, which the pinned stable toolchain does not do). Before each 128-frame quantum the worklet asks the mixer what it will read (`fin_mix_wants(ptr)`: per source, the frame span the active items' next quanta read, from their `source_at`/`input_needed`, 6C), copies exactly those frames from the matching ring span (Atomics-checked seqlock) into a pre-sized **span slot** in wasm memory (`fin_mix_window(source, slot, …)`, 1 s of frames each), then calls `fin_mix_render`. **One asset can be read at distant source times at once** (two clips of one recording at 0 s and 60 s; the mixer shares a `PcmSource` per asset and each item reads independently, `crates/fin-audio/src/mix/mod.rs:122`), so each source has up to **16 span slots**, one per active read cursor (an item, or a stretched item's input), and the feeder keeps one ring span per cursor (spans that overlap share decoded frames); `WindowSource: PcmSource` serves a read from the slot that contains it, and a 17th concurrent cursor on one asset is `PREVIEW_STALLED {what: audio, reason: cursors}` for that item. `WindowSource` reads only its slots; outside it is zeros plus an underrun count, and the scheduler stalls video rather than play silence silently (`PREVIEW_STALLED {what: audio}`). Per quantum this copies about `items × 128 × speed` frames. **The quantum must not allocate:** `fin-audio`'s stretched read allocates per call today (`crates/fin-audio/src/mix/item.rs:117`, `l.to_vec()`/`r.to_vec()`), so Task 7 makes the mixer's per-block path allocation-free (reusable buffers) with every A0 hash unchanged; a plan change (`fin_mix_new`, between quanta) may allocate and its cost is measured. WSOLA's cost (≈ 40 ms CPU per output second per stretched item) makes 8 stretched items ≈ 0.85 ms per quantum, above §14's 0.5 ms: Task 14 measures it and, when the p99 quantum cost over a 10 s window passes the budget, the player switches to **mix-ahead** (the same worklet `.wasm` and the same window copies in the render worker, 100 ms ahead, the worklet copying from an output ring), reported as `audioPath: mixAhead` (Owner question 4).
15. **The scheduler is arch §27.2's,** not a new design: the audio clock (`getOutputTimestamp`, interpolated between render callbacks), sampled at rAF plus the running median of the last 9 Element-Timing probes (`presentationTime − rAF`, a 1-px probe every 30 rAFs) plus scan-out plus panel response (5 ms until verified), never `outputLatency`; nearest frame within half the **display** interval; cadence measured from rAF deltas. `DisplayConstants` is a table per (OS, browser) seeded with arch §27.2's measured values (macOS +1.75 ms, Windows −4.8 ms) and **0 with `measured: false`** elsewhere until Batch H measures it.
16. **Rasters in the client.** Captions and images rasterise in `fin-wasm` (pure Rust, T0). **SVG** rasterises only for an SVG with a passing `media.svgCheck` verdict of the same BLAKE3 (the client asks `media.svgVerdict {asset}`, Task 10), in a raster worker spawned per batch of SVG layers and terminated after them, with a 5 s deadline; a trap or timeout is `LAYER_UNAVAILABLE {reason: rasterWorkerCrashed}` for that layer only. The browser's worker is the sandbox the owner's rule asks for ("SVG parsed only in a throwaway worker"); `finisherd` still never parses SVG (Owner question 5).
17. **Asset bytes for graphics.** `media.url` gains an asset form `{projectId, asset, branch?}` for assets of kind `image`, `svg`, `lottieTemplate`, `lut` and `matte` up to 64 MiB, fingerprint-checked and staged as `media.thumbs` stages its inputs, served through the same capability URLs and reach rule (`project.read` and reach over that project). **Video and audio originals are never served** (proxies only).
18. **Fonts.** `fonts.url {projectId, sha256}` mints a capability URL for a pinned font file of that project (reach as above, the file named by its SHA-256 in the font cache); `FetchedFonts` implements `fin_text::FontBytes` and refuses bytes whose SHA-256 differs. Without a font, captions are unmeasured and reported, as natively.
19. **Lottie in preview** (spec §11.1): dotlottie-web in the Lottie worker, frame `round_half_even(GraphicPlan.time × fr)` clamped to `[ip, op − 1]` (6D Decision 16) computed by `fin-wasm`, rendered at the raster ladder size of 6D Decision 3, slots as 6D applies them (colour, number, vec2, image); text slots laid out by `fin-text` and rasterised by `fin-captions` in `fin-wasm`, injected as image slots (`data:image/png;base64,`). Frames (dotlottie-web's raw buffer: straight RGBA8, sRGB-encoded) are uploaded as they are with `queue.writeTexture` into an `rgba8unorm` texture and ingested as `Picture::Texture {premultiplied: false, colour: Rec709Encoded}`, premultiplied in the ingest shader (`lottie/upload.ts`; no `ImageBitmap`, so no browser colour or alpha conversion; revised at Task 17's re-check).
20. **T2: how native/preview Lottie parity is measured, gated and recovered.**
    1. *Corpus* (`fin-graphics::lottie::t2`, generated in code, MIT): 24 templates × 6 frames (first, last, the midpoint, a frame at a fractional time, two inside eased keyframes) × 3 sizes (256², 1080×1920, 333×777), covering shapes and paths, linear and radial gradients, strokes (dashes, caps, joins), trim paths, repeaters, alpha and luma mattes, masks (add, subtract, intersect), precomps with time remap, an embedded PNG image layer, and every slot type 6D applies (colour, number, vec2, image, and a text slot as an image), with non-default slot values on a second pass. No downloaded template.
    2. *Metric:* both sides as premultiplied RGBA8 of the same size and slots; per frame `PSNR` over all four channels (`quality::psnr_rgba8`), max |Δ| and the share of pixels with |Δ| > 2/255, plus a "byte-identical" count. The browser side reads dotlottie-web's raw frame buffer (straight RGBA, premultiplied in our code with one rounding, `round(c·a/255)`, the same function applied to the native side's straight output if thorvg answers straight); a canvas `getImageData` read is refused because it un-premultiplies lossily (Task 18 verifies the pinned version exposes the buffer, else stops).
    3. *Threshold:* spec §13.2 T2, **PSNR ≥ 60 dB on every corpus frame** (Owner question 2); max |Δ| and the > 2/255 share are reported, not gated.
    4. *Gate and failure path:* `harness/specs/t2.spec.ts` runs on Linux CI (dotlottie-web's renderer is CPU wasm, so its output does not depend on the OS); the native side is produced on each OS's runner (`examples/t2_native.rs`, Apple clang and MSVC in Tasks 24–25). **Until it passes, the player draws Lottie layers from server rasters** (`media.previewFrames`' raster path, Task 19, `LAYER_UNAVAILABLE {reason: lottieUnmeasured}` as a notice when even those are missing) and the dotlottie-web path is off (`packages/preview/src/lottie/client.json` `enabled: false`, Decision 21). On failure Task 18 (a) records which features fail, (b) looks for a dotlottie-web release ≥ 7 days old whose bundled thorvg equals the native tag and re-measures with it, and (c) if none passes, stops and asks the owner (Owner question 1) with the measured table; it never lowers the threshold itself.
21. **The pair lock.** `third_party/lottie-pair.json` records `{native: {tag, commit}, dotlottieWeb: {version, thorvgCommit, dotlottieRsCommit}, measured: {minPsnrDb, frames, date (CET), corpusVersion}}`; the client switch is data, `packages/preview/src/lottie/client.json` `{enabled}` (read by the provider and by the gate). `scripts/check-lottie-pair.mjs` (in `pnpm gates`) fails when client Lottie is **enabled without a lock**, or when `third_party/native.json`'s thorvg entry, `packages/preview/package.json`'s `@lottiefiles/dotlottie-web` version or `T2_CORPUS_VERSION` differs from the lock; a missing lock passes only while `enabled` is false. So neither side, nor the corpus, moves without a new T2 run, and the T2 spec runs on every CI harness run (Owner question 10 (a)).
22. **Server-rendered scrub frames** (spec §12): `media.previewFrames {projectId, timeline, branch?, at: [t…] (≤ 8), maxSide (≤ 960, default 640)}` is a warm interactive `media` kind (the look pipeline at the requested size, proxies first) that writes **lossless WebP** (`image-webp`'s encoder, already in the tree) into a `preview` cache recipe v1 keyed by (plan hash, **the render selection**: `all` or the sorted, de-duplicated `layers` item ids, size, `RENDER_VERSION`), so a full frame and a layer-only render at the same time never share an entry; the client fetches the files with `media.url`. **Deviation from §12's "WebP over the binary channel":** no binary channel exists, and the thumbs pattern (recipe + capability URL) is built and reach-checked (Owner question 6). The same kind serves Lottie rasters while T2 is unmeasured (Decision 20 (4)), as layer-only renders (`layers: [item]`).
23. **No WebGPU.** `PREVIEW_UNSUPPORTED {missing: [webgpu]}` from `mount`, then the fallback player: scrub through `media.previewFrames`, playback of the `540` proxy in a `<video>` element with no compositing; captions, graphics and effects are absent and the player's report and a notice say so (spec §12: server playback is cut from v1).
24. **Cross-origin isolation.** `finisherd --preview-harness <dir>` (off by default; refused when the server is not loopback-only unless `--preview-harness-remote` is also given, for the Batch H remote rows) serves `<dir>` at `/harness/` with `Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Embedder-Policy: require-corp`, `Cross-Origin-Resource-Policy: same-origin` and `Content-Type` from a fixed table (`.html`, `.js`, `.mjs`, `.wasm`, `.json`); media stays same-origin, so its existing `CORP: same-origin` holds. The engine refuses to mount without `crossOriginIsolated`. Headers for the real app are sub-project 9's.
25. **Parity tiers in 6F.** T0: `fin-wasm`'s reference, caption and PNG/WebP raster hashes under Node equal the committed goldens. A0: the worklet build's mixer, fed the A0 corpus PCM, equals the committed A0 hashes (Node), and the live worklet equals native on the same PCM (harness). T1: browser compositor vs in-page reference, with planes ingest, over 6A's 33-case corpus and 6D's layer cases. T2: Decision 20. T3: WebCodecs AV1 decode of the generated fixtures copied out as I420 equals dav1d's planes byte for byte (decoding is normative); H.264 hardware rows on hosts. Sampling: frame ids read from the preview at exact midpoints, just before and just after. Decoded-Opus preview audio is informational (Chromium's libopus build may differ from ours): cross-correlation lag 0 and loudness within 0.1 LU of the `pcm48` mix.
26. **Diagnostics.** `preview.stats` stays reserved for sub-project 9 (spec §15); the harness writes its measurements (drops, A/V offset histogram, scrub latency, quantum cost, ingest path) as JSON test output, and `media.previewFrames` sends `job.done.media` like `media.look`.
27. **Errors** as in Global Constraints; no new `fin` exit code (no `fin` command), the two new codes are added to spec §17 by Task 27.
28. **No version bumps:** no `RENDER_VERSION`, `SCHEMA_VERSION`, `DB_VERSION`, `AUDIO_VERSION` or `PROBE_VERSION` change; new kinds start at v1 (`media.previewFrames`), the new recipe at v1 (`preview`).
29. **Electron is harness-only** (owner decision 2, F4): the newest stable Electron ≥ 7 days old at Task 2, run twice: its default build and with the release's **open-codecs ffmpeg** library swapped in (the `ffmpeg-v<version>-<platform>-<arch>.zip` asset of the same Electron release; Task 2 confirms the asset name and that its codec list excludes H.264/AAC). Task 24–25 answer spec §12's *(verify)*: does WebCodecs hardware H.264 decode work with the open-codecs build at that version? Nothing Electron is shipped by 6F (Owner question 8).
30. **No bundler, and no bare specifiers.** `tsc` emits ES modules; `scripts/build-preview.mjs` lays out `packages/preview/dist/` as `{index.js, render-worker.js, lottie-worker.js, raster-worker.js, worklet.js, wasm/{fin_wasm.js, fin_wasm_bg.wasm, fin_wasm_worklet.wasm}, vendor/dotlottie-web/…}` (dotlottie-web's ESM files and its `.wasm` copied as published; Task 2 lists its runtime dependencies, which must be none or be copied the same way), and every import in `dist/` is a **relative URL** (a document import map does not apply inside workers or worklets, so none is used); the dotlottie-web `.wasm` location is set through its own URL option (named by Task 2 at the pinned version). The test `dist_loads_without_node_modules` (Task 23, once every module exists) serves `dist/` alone; Task 20's smoke test checks relative loading early on fixtures. A bundler is sub-project 9's choice.

## Review focus

1. **Lottie parity is measured, gated and never silently assumed** (6D Decision 28): corpus, metric, threshold, pair lock, the server-raster fallback until it passes. → Tasks 2, 17, 18.
2. **One sampling rule and one frame rule:** `frame_at` and the Lottie frame rule in one place each, used by preview, look and export. → Tasks 6, 13, 17, 21.
3. **Native behaviour unchanged by the async refactor:** T0, native T1 and `render`'s API untouched. → Tasks 8, 9.
4. **The browser never sees what it should not:** no originals of video or audio, SVG only with a verdict in a throwaway worker, every byte through capability URLs with reach, no server limit relaxed. → Tasks 10, 12, 13.
5. **Audio drives video, and a stall is visible:** underruns and late frames are reported, never hidden; the WSOLA budget is measured with a fallback. → Tasks 14, 15, 22.
6. **Licences and ages:** every new package pinned exactly, ≥ 7 days, licence named; test corpora generated in code. → Tasks 2, 18, 27.

## Frozen interfaces

```rust
// fin-wasm/src/core/session.rs
pub struct Session { /* Project, rev, measurer */ }
impl Session {
    pub fn from_snapshot(project_json: &str, rev: u64, generation_json: Option<&str>) -> Result<Session, CoreError>; // generation kept for ops.subscribe
    pub fn apply(&mut self, committed_tx_json: &str) -> Result<u64 /* rev */, CoreError>; // fin_core::replay::apply_committed
    pub fn frame(&self, timeline: &str, t: Rational) -> Result<FramePlan, CoreError>;
    pub fn audio(&self, timeline: &str, from: Rational, to: Rational) -> Result<AudioPlan, CoreError>;
    pub fn set_fonts(&mut self, fonts: FetchedFonts);
}
// fin-wasm/src/core/demux.rs
pub struct NeedBytes { pub from: u64, pub to: u64 }
pub enum Step<T> { Ready(T), Need(NeedBytes) }
pub struct ProxyTrack { pub codec: String /* WebCodecs string */, pub description: Vec<u8>, pub samples: u64, pub timescale: u32 }
pub fn open_proxy(file: &mut SparseFile) -> Result<Step<ProxyIndex>, CoreError>;
pub fn chunk(file: &mut SparseFile, idx: &ProxyIndex, sample: u64) -> Result<Step<Chunk>, CoreError>; // Chunk {data, key, pts_us, dur_us}
// fin-wasm/src/core/gop.rs
pub fn plan(idx: &ProxyIndex, from_sample: u64, ahead: Ahead) -> Vec<Span>; // Span {from, to, first_sample, last_sample}
// fin-compositor (Batch C)
pub enum Picture<'a> { Yuv(SourceFrame<'a>), Rgba(RgbaPicture<'a>), Texture(TexturePicture<'a>) }
pub struct TexturePicture<'a> { pub texture: &'a wgpu::Texture, pub size: Size, pub display: Size, pub colour: RgbaColour, pub premultiplied: bool }
#[cfg(target_arch = "wasm32")] impl Compositor {
    pub async fn render_to_canvas(&mut self, gpu: &Gpu, plan: &FramePlan, src: &mut dyn PictureProvider, target: &wgpu::SurfaceTexture) -> Result<RenderReport, CoreError>;
    pub async fn render_readback(&mut self, gpu: &Gpu, plan: &FramePlan, src: &mut dyn PictureProvider, out: Size) -> Result<RenderOutput, CoreError>;
}
// fin-wasm/src/worklet (extern "C", no wasm-bindgen)
fin_mix_new(plan_ptr, plan_len) -> i32; fin_mix_source(asset_ptr, asset_len, layout) -> i32 /* source id */;
fin_mix_wants(out_ptr, cap) -> i32 /* n × {source, cursor, at_lo, at_hi, frames} for the next quantum, n ≤ cap */;
fin_mix_window(source, slot, at_lo, at_hi, frames) -> u32 /* ptr to write `frames` canonical f32 frames at `at` into slot `slot` (< 16) */;
fin_mix_render(out_l_ptr, out_r_ptr, frames) -> i32; fin_mix_seek(sample_lo, sample_hi) -> i32; fin_mix_stats(ptr) -> i32;
```

```ts
// @finisher/preview
export interface PlayerOptions { canvas: HTMLCanvasElement; rpc: PreviewRpc; projectId: string; branch: string; timeline: string; }
export function mount(o: PlayerOptions): Promise<Player>; // PREVIEW_UNSUPPORTED → use mountFallback
export interface Player { play(): void; pause(): void; seek(t: Rational, opts?: { dragging?: boolean }): Promise<void>; report(): PlayerReport; on(ev: "notice" | "stall" | "frame", f: (e: unknown) => void): () => void; close(): Promise<void>; }
export interface PlayerReport { ingest: "external" | "planes"; audioPath: "worklet" | "mixAhead"; codec: "av1" | "h264"; adapter: { vendor: number; device: number; description: string } ; lottie: "client" | "server"; notices: Notice[]; }
// contracts (additive)
MediaUrlPayload = Union(Struct({ key, file }), Struct({ projectId, asset, branch? }));
FontsUrlPayload = Struct({ projectId, sha256 }); MediaPreviewFramesPayload = Struct({ projectId, timeline, branch?, at: Array(Rational) /* ≤ 8 */, maxSide?, layers? });
MediaSvgVerdictPayload = Struct({ projectId, asset, branch? }); // → { state: pass | fail | checking, blake3, code? }
```

## Batch A: foundations

### Task 1: Tracker, scaffolds and gates — tier: sonnet — A

**Depends on:** nothing.

**Files:**
- Create: `crates/fin-wasm/{Cargo.toml, src/lib.rs, src/core/mod.rs, src/bindings/mod.rs, src/worklet/mod.rs}` (module docs and empty modules; features `default = ["main"]`, `main` (wasm-bindgen, web-sys, js-sys, wasm-bindgen-futures, the compositor's `webgpu`), `worklet`, `parity` (the reference)); `packages/preview/{package.json (private, MIT, `"type": "module"`, exact versions only), tsconfig.json, src/index.ts, harness/README.md}`; `scripts/check-lottie-pair.mjs` + `.test.mjs` (Decision 21), `packages/preview/src/lottie/client.json` (`{"enabled": false}`).
- Modify: `Cargo.toml` (`members` already globs `crates/*`; add `fin-wasm` to `default-members` only for its native `core` tests), `scripts/check-crate-deps.mjs` (the `fin-wasm` rules of Global Constraints), `scripts/check-wasm-deps.mjs` (`CRATES` gains `fin-wasm`), `scripts/gates.mjs` (`cargo build -p fin-wasm --target wasm32-unknown-unknown` and `--no-default-features --features worklet`; `check-lottie-pair.mjs`), the branch's `.work/` handoff file (the 6F section: this plan, batches, every task unticked, Coordination's merge points).

**Failing tests first:** `scripts/check-crate-deps.test.mjs` cases `fin_wasm_may_not_link_codecs` (a fixture graph with `fin-wasm → fin-codecs` fails), `fin_wasm_may_not_link_lottie` (`fin-graphics/lottie` or `fin-thorvg-sys`), `fin_wasm_may_not_link_store_or_shm`; `scripts/check-wasm-deps.test.mjs` `fin_wasm_listed`; `scripts/check-lottie-pair.test.mjs` `no_pair_file_passes_while_client_disabled`, `client_enabled_without_lock_fails`, `native_tag_moved_fails`, `dotlottie_version_moved_fails`, `corpus_version_moved_fails`, `matching_pair_passes`; `crates/fin-wasm/tests/scaffold.rs` `core_builds_natively`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-wasm`, `rtk node scripts/gates.mjs`, `rtk pnpm test:gates` → PASS. **Commit** `chore(preview): 6F crate, package, gates and tracker`.

### Task 2: Pins, ages, licences and the Lottie pair read — tier: opus — A (controller-run dependency gate: no source code; it commits pins and records only)

**Depends on:** Task 1. **Runs again** before Tasks 17–18 (dotlottie-web) and 20 (Playwright, Electron) if more than 7 days have passed.

**Files:** Modify `packages/preview/package.json` (exact pins), `pnpm-lock.yaml`, the branch's `.work/` handoff file (the record below); create `third_party/preview-tools.json` (`{wasmBindgenCli, playwright, chromiumRevision, electron, electronFfmpeg: {<platform>: {asset, archiveSha256, library, librarySha256}}}` with versions, publish dates in CET and SPDX licences).

**Steps** (each fact read from the primary source: the registry's publish time, the project's LICENSE file at that exact version; nothing taken from this plan):
1. `wasm-bindgen-cli`: must equal the locked `wasm-bindgen` **0.2.129** (the CLI refuses a schema mismatch); record its crates.io publish date and licence (expected MIT OR Apache-2.0); **stop if it is younger than 7 days** (then the lock's `wasm-bindgen` must move back with it, a decision for the owner).
2. `@lottiefiles/dotlottie-web`: the newest non-pre-release ≥ 7 days old (6D recorded **0.82.1, 2026-11-02** at its planning; re-read); its licence (expected MIT) and the licences of everything its package contains (the wasm binary embeds thorvg (MIT) and dotlottie-rs (MIT); any other bundled source listed by the package's notices must be permissive, else stop); **identify the thorvg it embeds**: the dotlottie-rs tag the release names, and the thorvg submodule commit at that tag, mapped to a thorvg tag if one points at it. Record `{version, date, dotlottieRsTag, thorvgCommit, thorvgTag?}`. Confirm it exposes a raw frame buffer and slot APIs for colour, scalar, vector and image slots at that version (Decision 20 (2), 19), the option that sets its `.wasm` URL, and its runtime dependencies (Decision 30: none, or each copied into `dist/vendor/` with its licence); if not, record what it offers and stop for Task 17.
3. Playwright (`@playwright/test`, Apache-2.0): newest ≥ 7 days; the Chromium revision it downloads (a test tool; record its licence summary: BSD-3-Clause plus bundled notices) and the headless flags that give WebGPU over SwiftShader on Linux at that revision (arch §27.2 noted SwiftShader WebGPU only "behind unsafe flags"; record the exact flags), and how a test reads which video decoder Chromium used (its media log / `chrome://media-internals` at that revision) for the host rows of Decision 8.
4. Electron (MIT): newest stable ≥ 7 days; the open-codecs ffmpeg asset name for linux-x64, darwin-arm64 and win32-x64 in the same release and its licence file (LGPL-2.1-or-later expected: test tooling only, Decision 29); for each platform record the **archive's SHA-256** (read from the release's published checksums file by Task 2 and recorded in `third_party/preview-tools.json`; `fetch-electron-ffmpeg.mjs` verifies the download against that record) and the **extracted library's** name and SHA-256 (what `electron_open_codecs_swapped` checks against the library the Electron process loaded).
5. Re-run `rtk pnpm check:dep-age` on the result; every package in the new lock entries is ≥ 7 days old, or the step names the offender and stops.
6. Compare the dotlottie-web thorvg (step 2) with 6D's native pin (the 6D Task 22 record, or 6D Decision 28's v1.1.3 if Task 22 has not run): record **equal / differs** in the spec. "Differs" is expected; it is what Task 18 measures.

**Acceptance:** `third_party/preview-tools.json` complete; `rtk pnpm check:dep-age` clean; the pins recorded in the spec. **As built (2026-11-16):** the pair **differs**: dotlottie-web 0.82.1 embeds dotlottie-rs `e09b1967` → thorvg `ce12cdd0` (v1.1.3 plus one audio-only commit) against the native pin v1.1.3 (`589bc412`); Task 18 records `ce12cdd0`, not the tag, in `third_party/lottie-pair.json`. No code. **Commit** `chore(preview): pin the preview tooling and record the Lottie pair`.

### Task 3: The WASM builds and their checks — tier: sonnet — A

**Depends on:** Tasks 1, 2.

**Files:** Create `scripts/build-wasm.mjs` (+ `.test.mjs`): `cargo build --release --target wasm32-unknown-unknown -p fin-wasm` (main) and `--no-default-features --features worklet` (worklet), `wasm-bindgen --target web --out-dir packages/preview/dist/wasm` for main only, the worklet `.wasm` copied as is; a **size budget** (main ≤ 12 MiB, worklet ≤ 2 MiB uncompressed; recorded, raised only by a plan note); `scripts/build-preview.mjs` (tsc + copy). `crates/fin-wasm/tests/node/{t0.mjs, a0.mjs}` (Node loaders, used by Tasks 4, 7, 10). Modify `packages/preview/package.json` (`build`, `test`, `harness` scripts), `.gitignore` (`packages/preview/dist/`).

**Failing tests first:** `scripts/build-wasm.test.mjs` `worklet_imports_nothing` (the worklet module's import section is empty: parsed with `WebAssembly.Module.imports`), `main_build_instantiates` (the main build exports only a `version()` placeholder here; each binding task asserts its own exports: session in Task 4, demux in Task 6, compositor in Task 8, rasters in Task 10), `size_budget_enforced` (a fixture over budget fails); `packages/preview/test/load.test.ts` `node_instantiates_main_without_webgpu` (the main build loads in Node).

- [ ] Tests → FAIL; implement; `rtk node scripts/build-wasm.mjs`, `rtk pnpm --filter @finisher/preview test` → PASS. **Commit** `build(preview): wasm builds for the render worker and the worklet`.

## Batch B: `fin-wasm` core and the server's URLs

### Task 4: Session: snapshot, committed ops, eval — tier: opus — B

**Depends on:** Task 3.

**Files:** Create `crates/fin-wasm/src/core/session.rs`, `src/bindings/session.rs`, `crates/fin-wasm/tests/session.rs`. Modify `crates/fin-wasm/tests/node/t0.mjs` (plan hashes).

**Behaviour:** Frozen interfaces. `from_snapshot` parses `snapshot.get`'s `project` as `fin_core::Project` (the generated schema), `apply` takes one `ops.subscribe` item through `apply_committed` and refuses a gap (`rev ≠ self.rev + 1`: `REV_GAP {have, got}`, the client re-snapshots); plans serialise with the same canonical JSON as `fin look`'s plan hash.

**Failing tests first:** `snapshot_round_trip_hash_equal` (a 4C corpus project: plan hashes at 12 times equal `fin_core`'s natively), `apply_committed_matches_server_replay` (a 20-tx history applied one by one gives the server's state hash), `rev_gap_refused`, `captions_unmeasured_without_fonts` (`noMeasurer` as natively); `node/t0.mjs` `plan_hashes_equal_under_wasm` (the same 12 hashes from the wasm build in Node), `node_session_exports_present`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-wasm`, `rtk node crates/fin-wasm/tests/node/t0.mjs` → PASS. **Commit** `feat(preview): replay and eval in fin-wasm`.

### Task 5: Fonts for the browser — tier: opus — B (parallel with 6, 7)

**Depends on:** Task 4.

**Files:** Create `crates/fin-wasm/src/core/fonts.rs` (`FetchedFonts: FontBytes`, SHA-256 check with `sha2`, already in the tree), `apps/finisherd/src/media/font-url.ts`, `apps/finisherd/test/font-url.test.ts`, `crates/fin-wasm/tests/fonts.rs`. Modify `packages/contracts/src/media.ts`, `media-rpcs.ts`, `scopes.ts` (`fonts.url` needs `project.read`), `apps/finisherd/src/media/wiring.ts`, `apps/finisherd/src/media/cap-tokens.ts` (a token may name a font file: `{kind: font, sha256}` beside `{kind: entry, key, file}`; same TTL, cap and revocation), `media/http.ts` (serves `font` tokens from the font cache directory by name, no path from the client).

**Failing tests first:** finisherd `fonts_url_requires_project_read`, `fonts_url_only_pinned_by_that_project` (a font in the cache but not pinned by the project: `NOT_FOUND`), `font_token_serves_exact_bytes_with_ranges`, `font_token_revoked_with_principal`, `one_404_for_unknown_and_out_of_reach`; Rust `fetched_font_sha_mismatch_refused`, `measure_with_fetched_fonts_equals_native` (layout hash of a 4C caption equal to `fin-text` with the font cache).

**As built (review fix):** a face pinned from a font asset is served too, as natively (cache first, else the asset's file): `media/font-stage.ts` stages the asset's file, SHA-256-checked, under `<server-data>/media/font-urls/` (token `{kind: font, sha256, from: cache | stage}`). Refusals use fin-node's `FONT_MISSING` reasons: `notFetched` / `hashMismatch` for a catalog pin (fix: `fonts.fetch`), `notFound` / `hashMismatch` for an asset pin (fix: relink or re-add the asset). Tests `asset_pin_served`, `asset_pin_file_missing`, `asset_pin_hash_mismatch`, `asset_pin_one_copy_for_concurrent_calls`, `asset_pin_copy_deadline`, and `font-url-chain.test.ts` (scope, reach, production wiring).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-wasm`, `rtk pnpm --filter finisherd test -- font-url` → PASS. **Commit** `feat(preview): pinned fonts for the browser through capability URLs`.

### Task 6: Demux from byte ranges and the GOP planner — tier: opus — B (parallel with 5, 7)

**Depends on:** Task 3.

**Files:** Create `crates/fin-wasm/src/core/{demux.rs, gop.rs, frames.rs}`, `src/bindings/demux.rs`, `crates/fin-wasm/tests/{demux.rs, gop.rs}`.

**Behaviour:** Decisions 9–11. `SparseFile` holds ranges (sorted, merged), at most 64 MiB, LRU by span; `open_proxy` reads `moov` through `fin-container`'s `Demuxer` (its `Limits` unchanged) and answers the WebCodecs codec string (`av01.<profile>.<level><tier>.<bitDepth>` from `av1C`, `avc1.<profile><constraints><level>` from `avcC`) and `description` (the `av1C`/`avcC` payload); the Opus track's codec `opus` with its `dOps`-derived `OpusHead` description and the edit list's priming and segment; `frames::source_frame(table_bin, t)` = `frame_at` (spec §10.2).

**Failing tests first:** `need_bytes_then_ready` (a generated SVT-AV1 proxy served in 64 KiB pieces: open answers `Need` until the `moov` is in, then the same `ProxyIndex` as reading the whole file), `codec_string_av1_and_h264` (fixtures muxed with a known `av1C` and an `avcC`), `chunk_bytes_equal_native_demux`, `gop_plan_whole_gops_coalesced_4mib`, `gop_plan_540_two_gops_ahead`, `sparse_file_lru_bound`, `opus_track_priming_and_segment` (the 6C proxy recipe v2 fixture), `frame_at_midpoint_ties_go_earlier` (the tie rule through `table.bin`), `vfr_table_maps_proxy_index_to_original` (a VFR rotated proxy: the decode index equals the original frame index).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-wasm` → PASS. **Commit** `feat(preview): proxy demux from byte ranges and the GOP planner`.

### Task 7: The worklet mixer build — tier: opus — B (parallel with 5, 6)

**Depends on:** Task 3.

**Files:** Create `crates/fin-wasm/src/worklet/{mod.rs, arena.rs, window.rs}` (`WindowSource: PcmSource` over the per-source windows of Decision 14, `wants` from the mixer's item state), `crates/fin-wasm/tests/{worklet.rs, node/a0.mjs}`. Modify `crates/fin-audio/src/mix/{item.rs, mod.rs}` (and any other file the allocation test points at; re-count each first, `item.rs` is 9.2 KB): the per-block path reuses buffers instead of `to_vec()` (`item.rs:117`), and `Mixer` gains `wants_into(&self, frames, out: &mut [Want]) -> usize` (the caller owns `out`; nothing is allocated) over `source_at`/`input_needed`, one `Want {source, cursor, at, frames}` per active read cursor.

**Behaviour:** Frozen interfaces' `extern "C"` set and Decision 14; the plan arrives as JSON once per change (`fin_mix_new`); no allocation inside `fin_mix_wants`, `fin_mix_window` or `fin_mix_render` once a source is registered, **including stretched items and effects** (`render_never_allocates`, a counting global allocator in the native test over the real `fin-audio` mixer).

**Failing tests first:** `a0_corpus_equal_through_windows` (natively: the 11 A0 plans fed only through `wants` → window copies in 128-frame quanta give the committed A0 hashes; `scripts/check-a0-history.mjs` sees no hash move), `node/a0.mjs` `a0_equal_in_wasm_worklet_build` (the same in Node from the worklet `.wasm`, the copies done by JS from a `SharedArrayBuffer` ring, so the JS → linear-memory boundary is exercised), `wants_cover_every_read` (a mixer reading outside what it asked for fails the test, over speeds 0.5–2 and crossfades), `overlapping_uses_far_apart_offsets` (two items of one asset at source 0 s and 60 s, overlapping on the timeline: A0-equal to the native mix), `seventeenth_cursor_stalls_that_item`, `window_outside_is_zero_and_counted`, `seek_restarts_items_exactly` (a seek to sample s equals a fresh mixer from s), `render_never_allocates` (stretched items, all four effects, 10 s of quanta after initialisation), `plan_swap_cost_recorded`, `quantum_cost_recorded` (Node: microseconds per quantum for 0, 1, 4, 8 stretched items, printed for Task 14; not gated here).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-audio`, `rtk cargo test -p fin-wasm --no-default-features --features worklet`, `rtk node crates/fin-wasm/tests/node/a0.mjs`, `rtk node scripts/check-a0-history.mjs` → PASS. **Commit** `feat(preview): an allocation-free mixer quantum as an import-free worklet module`.

### Task 12: Graphic asset bytes and the harness route — tier: opus — B (parallel with 5–7; Task 5 first in `wiring.ts`)

**Depends on:** Task 1; after Task 5 for `wiring.ts`, `cap-tokens.ts`, `media/http.ts`.

**Files:** Create `apps/finisherd/src/media/asset-url.ts` (Decision 17), `apps/finisherd/src/http/harness.ts` (Decision 24), `apps/finisherd/test/{asset-url.test.ts, harness-route.test.ts}`. Modify `packages/contracts/src/media.ts` (`MediaUrlPayload` union), `cap-tokens.ts` (`{kind: asset, fingerprint, file}`), `media/http.ts`, `serve-options.ts` (`--preview-harness`, `--preview-harness-remote`), `media/wiring.ts`, `http/front.ts` (one route entry, no logic).

**Failing tests first:** `asset_url_kinds_allowed` (image, svg, lottieTemplate, lut, matte), `asset_url_refuses_video_and_audio_originals` (`NOT_FOUND`, one answer), `asset_url_64mib_cap`, `asset_url_fingerprint_moved_refused` (`ASSET_CHANGED`), `asset_url_reach_and_scope`; `harness_off_by_default` (404), `harness_headers_coop_coep_corp`, `harness_refuses_remote_listener_without_flag`, `harness_no_path_escape` (`..`, encoded variants, symlinks out of `<dir>`: 404), `harness_content_types_fixed`.

- [ ] Tests → FAIL; implement; `rtk pnpm --filter finisherd test -- asset-url harness-route` → PASS. **Commit** `feat(media): graphic asset capability URLs and the preview harness route`.

### Task 20: The harness page and the Playwright runner — tier: sonnet — B (the first browser task; every harness spec of Tasks 9, 13, 14, 16, 17, 18, 21–23 runs on it)

**Depends on:** Tasks 2, 3, 12.

**Files:** Create `packages/preview/harness/{index.html, harness.ts, playwright.config.ts, electron-main.mjs, fixtures.ts (starts `finisherd --preview-harness`, mints a ticket, generates the fixture project), specs/smoke.spec.ts}`, `scripts/fetch-electron-ffmpeg.mjs` (downloads the open-codecs asset named in `third_party/preview-tools.json`, checks its SHA-256 recorded there, into `target/electron-ffmpeg/`; never into the repo). Create also `packages/preview/harness/smoke/{worker.js, worklet.js}`. Modify `packages/preview/package.json` (`@playwright/test`, `electron` exact pins; `harness` script), `scripts/build-preview.mjs` (Decision 30's `dist/` layout).

**Failing tests first:** `smoke.spec.ts` `cross_origin_isolated` (Chromium and Electron), `smoke_modules_load_relative` (the server serves only the harness's own smoke fixtures, `harness/smoke/{worker.js, worklet.js}` plus Task 3's main and worklet `.wasm`: a module worker and a worklet load them by relative URL, Decision 30; the production modules do not exist yet and are covered by Task 23's `dist_loads_without_node_modules`), `webgpu_adapter_reported` (SwiftShader on Linux CI), `webcodecs_av1_decodes` (a real decode of a generated AV1 clip, not only `isConfigSupported`), `audio_worklet_loads`, `electron_open_codecs_swapped` (build evidence only: the loaded ffmpeg library's SHA-256 equals the open-codecs asset recorded by Task 2; `isConfigSupported` answers for `avc1` are recorded as hints, not asserted, since browsers may ignore the hardware preference; the decode proof is a host row, Tasks 24–25).

- [ ] Tests → FAIL; implement; `rtk pnpm --filter @finisher/preview harness smoke` → PASS on Linux. **Commit** `test(preview): the harness page and the Playwright runner for Chromium and Electron`.

## Batch C: the compositor in the browser (after 6D Task 20)

### Task 8: Async device, scopes and readback — tier: opus — C

**Depends on:** Task 3; **6D Task 20 merged** (core-file order). **Sequential.**

**Files:** Create `crates/fin-compositor/src/{drive.rs, device_web.rs, clock.rs}`, `crates/fin-compositor/tests/web_api.rs` (native compile-and-behaviour tests of the shared driver). Modify `src/gpu.rs` (split `scoped` into `record` + `finish(popped)`; native `render`/`render_with` unchanged in signature and behaviour), `src/readback.rs` (async `read_async`), `src/lib.rs` (modules, cfgs: `device_web` and the async methods `#[cfg(target_arch = "wasm32")]`), `crates/fin-wasm/src/bindings/compositor.rs` (`open`, `render_readback`).

**Behaviour:** Decision 3. `clock.rs`'s `Clock::now_micros` is `Instant` natively and `performance.now()` through `web-sys` on wasm32. `Gpu::open_web(canvas_format)` → `request_adapter` (default options), `request_device` with the same limits rule as `finish`, the same lost and uncaptured hooks; `AdapterSummary` filled from what the browser reports (`vendor`/`device` are often 0 in browsers: recorded as is).

**Failing tests first:** `render_api_unchanged_on_native` (every existing `tests/gpu*.rs` test passes; a byte comparison of 6A's 33 T1 renders before and after on lavapipe: identical), `t0_unchanged` (`tests/reference.rs`), `scopes_record_then_finish_same_errors` (validation, OOM and internal errors injected through the testing stage give the same codes in the same order through the split path), `no_instant_on_wasm` (a `cargo check --target wasm32-unknown-unknown` with a `disallowed-methods` clippy rule for `std::time::Instant::now` in `fin-compositor`), Node `wasm_compositor_exports_present`.

- [ ] Tests → FAIL; implement; `FIN_GPU=software FIN_REQUIRE_GPU=1 rtk cargo test -p fin-compositor`, `rtk cargo clippy -p fin-compositor --target wasm32-unknown-unknown -- -D warnings` → PASS. **Commit** `refactor(compositor): one encode path with native and async drivers`.

**As built (2026-11-27, #802):** `drive.rs` holds the split: `record` (the pool's frame begun, the three scopes pushed, the work recorded and submitted) returns the encode's answer and its `Scopes`; `Scopes::pop` (an `async fn`, innermost first) gives `Popped`; `finish(popped, encoded)` keeps the old order (lost, out of memory, internal, validation, uncaptured, then the frame's own answer; anything but `INTERNAL` clears the pool, inputs and readback buffer). `scoped` is `record` + `pollster::block_on(pop)` + `finish`; `render_async` is the browser's driver, public as `render_readback` on wasm32. `readback::read_async` awaits the map through a small waker-backed future; `read_bytes` drives it with `pollster`, so native readback is one implementation. `Gpu::open_web` shares `device_descriptor` (the limits rule) and `Gpu::assemble` (the lost and uncaptured hooks) with native `finish`; the summary is `adapters_seen: 1`, `pick: onlyOne`, unpinned; it records the canvas format (`Gpu::canvas_format`) for Task 9. The fin-wasm `Compositor` class: `open(canvasFormat)` (`bgra8unorm` | `rgba8unorm`, else `INVALID_ARGUMENT`), `renderReadback(planJson, width, height)` → `{width, height, skipped, readbackMicros, rgba}`, `setPicture(asset, width, height, colour, rgba)`, `clearPictures`, `adapterJson`; its argument checks and refusals live in `fin-wasm::core::compositor` (`tests/compositor_args.rs` checks each against its catalogue row and `DETAIL_KEYS`): a bad argument is `INVALID_ARGUMENT {field, value?, expected?, actual?}` (`canvasFormat`, `colour`, `rgba`, `planJson`; the row declares the four keys, which `DETAIL_KEYS` already had), a layer with no picture is skipped as `LAYER_UNAVAILABLE {reason: notYet, asset}`, and a call while a render runs is `CONFLICT` (the state is taken out for the render, so no borrow is held across an `await`). `Gpu::open_web`'s refusals are the row's `GPU_UNAVAILABLE {choice: webgpu, reason: noAdapter | noDevice}`, `noDevice` with `pinned: false` (so `fin-workers`' retry-by-reason never retries one). The browser-only code (`device_web`, `render_readback`, the `performance.now()` clock) is gated on `all(target_arch = "wasm32", not(target_os = "wasi"))`, as the target dependencies are; the WASI build keeps the reference only. Deviations: (1) native `render`/`render_with` keep their own blocking steps instead of `block_on(render_async)`, so `the_async_driver_renders_what_the_native_one_does` compares two real drivers byte for byte; (2) `scopes_record_then_finish_same_errors` injects out-of-memory and internal errors through a `testing`-feature hook on the native driver (`testing::Injected`, `frame_for_test`), not a stage, since neither can be provoked on demand on lavapipe; a real validation error (a zero-sized texture) is checked beside them, and the frame holds a pooled texture so the test shows `finish` keeping it (success, `INTERNAL`) or clearing it (anything else); the async driver is covered end to end by `render_driven(Driver::Async)`, not by this hook; (3) `render_api_unchanged_on_native` commits no digests (GPU bytes are T1, they differ between drivers): `FIN_T1_BYTES=<file>` compares the 56 renders' BLAKE3 (T1 corpus and picture cases) against that file, which must exist, and `FIN_T1_BYTES_WRITE=1` writes it; the before file was written on the unmodified tree on lavapipe and matched after; (4) `fin-compositor` re-exports `wgpu` (so `fin-wasm` needs no wgpu dependency of its own), gains wasm32-only `js-sys`, `wasm-bindgen` and `web-sys` (`Performance`) at the locked versions, and a `clippy.toml` (`Instant::now` disallowed) with `clippy-allow.json` listing `src/clock.rs` and `tests` (three timing tests carry the allow); (5) on wasm32 `last_readback_micros` includes the GPU's work (the wait before the map returns at once there); (6) a map refused because the device was lost reads as `INTERNAL` in the browser when the device-lost promise has not run yet: not fixed, since wgpu's `BufferAsyncError` does not say why and the browser does not order the lost promise before the map's rejection, so a re-check would need a timed yield on the event loop that cannot be tested natively; the next frame's `check_lost` reports `GPU_DEVICE_LOST`. Residual: with the compositor reachable from the exports, wgpu is linked live and the main build is 13,438,188 B against the 12 MiB budget (12,552,321 B before); the budget fix (release profile, wasm-opt) is outside this task.

### Task 9: Canvas output and the texture picture — tier: opus — C

**Depends on:** Tasks 8, 20. **Sequential.**

**Files:** Create `crates/fin-compositor/src/surface.rs` (the output pass onto a `bgra8unorm` or `rgba8unorm` surface texture), `crates/fin-compositor/tests/texture_picture.rs`, `packages/preview/harness/specs/ingest.spec.ts` (the `external_copy_t1` probe). Modify `src/picture.rs` (`Picture::Texture`), `src/ingest.rs` (a texture picture skips the upload and is ingested as `Rgba` from its view: premultiplied in the shader when `premultiplied: false`, colour as `RgbaColour`), `src/warm.rs` (the surface pipeline; `warm_reaches_every_pipeline_on_web`), `crates/fin-wasm/src/bindings/compositor.rs` (`render_to_canvas`, `import_video_frame`, `import_bitmap`).

**Failing tests first:** native `texture_picture_equals_rgba_picture` (the same RGBA bytes uploaded as `Rgba` and as a pre-made texture give identical output on lavapipe), `bgra_surface_equals_rgba_output_swizzled`; harness `external_copy_t1` (Chromium: a generated AV1 frame-id clip decoded by WebCodecs; `copyExternalImageToTexture` ingest vs `VideoFrame.copyTo` planes ingest within T1; the result picks `ingest` in the report), `planes_ingest_equals_native_ingest` (the planes path against the CPU reference of the same planes, T1).

**Lottie layers (Task 17's hand-off):** the compositor provider owns the Lottie worker's lifecycle. Per mount, when `provider.ts` `LOTTIE_CLIENT` is true: one `new LottieHost({module, spawn})` (`lottie/host.ts`; `module` the main build compiled once, `raster-host.ts` `compileMain`, the one the raster workers get; `spawn: () => new Worker(new URL("./lottie/worker.js", import.meta.url), {type: "module"})`), and `report().lottie` is `lottieSource()`; `host.close()` on unmount (idempotent; a draw in flight settles, later draws are refused). Per template asset: `rpc.mediaTemplateVerdict({projectId, asset, branch})`, asked again while `checking`, and again with `{side}` when a draw answers `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side}` (that starts the sized check). Per graphic layer and frame: `host.draw({layer: item, asset: graphic.asset, verdict, bytes: () => the template file through media.url's asset form, draw: {graphic: JSON.stringify(layer.graphic), scale: the layer's effective scale (the SVG raster's), pins: JSON.stringify(project.fonts), fonts: [[sha256, bytes]] not sent before (fonts.url), images: [[asset, bytes]] for each {asset} value of graphic.slots}})`; an `ok` frame is straight (un-premultiplied) RGBA8 of `width × height`, sRGB-encoded: create the texture from `lottieUpload(frame).texture` (`lottie/upload.ts`: `rgba8unorm`, `COPY_DST | TEXTURE_BINDING`), write it with `writeLottieFrame(device.queue, texture, frame)` (one `queue.writeTexture` of the bytes as they are, tight rows: no `ImageBitmap`, so no colour or alpha conversion), and hand the compositor `Picture::Texture` with the fields it answers: `premultiplied: false` (the ingest premultiplies in the shader, in float, where native premultiplies to 8 bits, `round(c·a/255)` of Decision 20: the two differ by at most 0.5/255 per channel, inside T1, and T2 is unaffected because it compares the straight rasters before any upload), `colour: Rec709Encoded`, `size` the frame's, `display` the composition's (`frame.display`); a refusal is the layer's skip (`LookSkipped` with its code and details). `skipsFor`'s `lottieRaster(item)` is true for a graphic the host drew or will draw.

- [x] Tests → FAIL; implement; native tests; `rtk pnpm --filter @finisher/preview harness ingest` → PASS (Linux SwiftShader). **Commit** `feat(compositor): canvas output and texture pictures for the browser`.

**As built (2026-11-27, #807):**
- *Texture picture.* `Picture::Texture(TexturePicture)` as frozen, not on WASI (no wgpu there). It is read when it is a sampled 2D `rgba8unorm` texture of its `size` with a non-empty display, else the layer's `UNSUPPORTED_PIXEL_FORMAT {format: texture, reason}`. The ingest binds the texture's own view and skips the upload. `premultiplied: true` runs the RGBA ingest's own pipeline (`IngestRgba`), so it is byte-equal to the same bytes as `Rgba` (`texture_picture_equals_rgba_picture`: every picture case, both drivers). `premultiplied: false` is a new entry, `rgba_ingest.wgsl` `fs_straight` (`Stage::IngestStraight`), that premultiplies in float. The CPU reference reads no GPU memory: a texture picture handed to it panics (its provider gives it bytes). The walk still counts a texture's size as an upload in the memory ledger (conservative).
- *Canvas output.* In `surface.rs`, `encode` is split into `compose` (the layers onto the accumulation) and the output pass. `render_to_canvas` draws at the surface's size onto opaque black, with `Stage::Output` for `rgba8unorm` and the one extra `Stage::OutputBgra` (same `fs_output`) for `bgra8unorm`. A surface of any other format is `INVALID_ARGUMENT {field: target}`. It returns `RenderReport {size, skipped, micros}`. `device_web::Canvas` (wasm32) configures the transferred `OffscreenCanvas` with the open format, `alphaMode: opaque` and `colorSpace: srgb`, and configures it again when its owner resizes it. The native T0 corpus and the 56 T1 render digests are unchanged on lavapipe (`render_api_unchanged_on_native` against the before file); there is no `RENDER_VERSION` bump. The shader digest changes, so a shader cache made before this rebuilds.
- *Warm.* `Compositor::warm_web(gpu, canvas_format)` (async) runs `warm`'s plans at the small source size, read back and drawn onto a texture of the canvas format, then a straight texture picture. It builds no scales. `warm_reaches_every_pipeline_on_web`: `warm`'s set minus `Scale`, `Luma` and `Chroma`, plus `IngestStraight` and, for `bgra8unorm`, `OutputBgra` (31 pipelines on lavapipe); a second warm builds nothing.
- *Bindings* (`fin-wasm` `Compositor`, additive):
  - `attachCanvas(offscreenCanvas)` and `renderToCanvas(planJson)` → `{width, height, skipped, micros}`, presented.
  - `importVideoFrame(asset, frame, dw, dh)` and `importBitmap(asset, bitmap, colour, dw, dh)`: `copyExternalImageToTexture`, premultiplied.
  - `importTexture(asset, gpuTexture, w, h, dw, dh, colour, premultiplied)`: a texture the page made on `device()`, wrapped by `create_texture_from_webgpu_handle`.
  - `setFrame(asset, format, w, h, data, layoutJson, colourJson, dw, dh)`: `VideoFrame.copyTo`'s I420 or NV12 planes into the YUV ingest.
  - `device()` and `warm()`.

  A layer's picture is the one set under its item id, else under its asset (two clips of one asset at two times). The checks are in `core::compositor`, with `field` values `format`, `layout`, `colourTags`, `size`, `display` and `canvas`; there are no new detail keys (`tests/compositor_args.rs`).
- **Deviation: the external copy goes around wgpu.** wgpu 30's WebGPU backend `unwrap`s an exception from `copyExternalImageToTexture`, which aborts the module, so the binding calls the browser's `queue.copyExternalImageToTexture` itself (`js_sys`) and a throw is `INTERNAL {where: copyExternalImageToTexture}`.
- **The ingest choice is measured at run time, and on this host it is `planes`.** `src/ingest.ts` `measureIngest` draws the provider's first frame both ways. It keeps `external` only within T1 of the planes ingest. A copy that throws, leaves its texture invalid, or loses the device (`lost`: the provider opens its compositor again) is `planes`. The choice is cached per render worker and reported as `ProviderReport.ingest`. Measured on the Linux harness (SwiftShader), the copy is unusable in every shell: Chromium and both Electron builds take `copyExternalImageToTexture(VideoFrame)` and leave the destination invalid. Plain JS shows the same: the next `createView` fails validation. So `external_copy_t1` asserts that the measure picks `external` only where every frame and plan is within T1, and otherwise records the reason. An `ImageBitmap` copy (not shipped) is recorded too: 31.7–36.7 dB, max |Δ| 98–191, so not T1. Hosts (Tasks 24–25) measure real GPUs.
- *T1 numbers (SwiftShader, every shell the same):*
  - planes ingest vs the native CPU reference of dav1d's planes, 4 frames × 2 plans: 65.25–65.75 dB filling the frame, 68.28–68.95 dB placed, max |Δ| 1, over2 0. The browser's planes equal dav1d's (T3).
  - The Lottie upload on a GPU (`lottie_frame_upload_t1`): a straight frame written by `lottie/upload.ts` and drawn `premultiplied: false`, against the natively premultiplied raster: 56.13 dB / 66.68 dB, max 1.
  - Native, lavapipe (`straight_texture_picture_within_t1_of_the_reference`), the same comparison against the CPU reference: sRGB 56.27 / 57.77 dB, max 1, within T1. Display P3 straight is 55.09 / 57.11 dB but max 6 / 4, so it is held only to 48 dB. The reference converts a colour it recovers by un-premultiplying the 8-bit copy, and the gamut conversion bends that error. Lottie frames are sRGB, so this is not the Lottie contract.
- **Deviation: harness flags.** A WebGPU canvas on the pinned headless shell and on Electron needs `--enable-features=Vulkan --use-angle=swiftshader` on Linux, now in `fixtures.ts` `gpuArgs` and `electron-main.mjs`. Without them `getCurrentTexture()` on a WebGPU `OffscreenCanvas` throws "A valid external Instance reference no longer exists" and the device is lost. Task 2's note that these flags change nothing covered the adapter, not the canvas. Lane D's e2e launch (#806) needs the same flags for `provider compositor`.
- **The compositor provider** (`src/compositor-provider.ts`) is a `WORKER_PROVIDERS` entry:
  - clips come from the decoder pool through the measured ingest; a proxy the pool cannot read is `PROXY_UNAVAILABLE`, and the display size is the asset's;
  - images use `rasterImage`, held per asset;
  - Lottie, only when `LOTTIE_CLIENT`, follows the paragraph above: a `LottieHost` per mount, `mediaTemplateVerdict` (asked again while `checking`, and with `{side}` after `sizeUnchecked`), the `lottieUpload` + `writeLottieFrame` upload onto the compositor's device, and `importTexture` straight with `srgb` and the composition's display;
  - the look's skips come from `skipsFor`, with the compositor's own merged under them.

  The render worker takes the canvas's 2D context only when a provider first shows an image. Once the compositor holds the WebGPU context, a later server-frames provider shows its frames through a compositor of its own (`gpuSurface`). The player now tries its providers in order and falls to the next when one fails to open.
  - **Deviation: not the default yet.** `provider.ts` `COMPOSITOR_BY_DEFAULT = false`, and `PlayerOptions.providers` (additive) picks the compositor. Today it leaves out measured captions (no caption raster in the client), checked SVGs (the raster worker is not wired to it) and Lottie layers while `LOTTIE_CLIENT` is false, all of which server frames draw. Making it the default now would remove them from the reel (`plays_reel_60s_no_errors`). On the reel, `compositor_provider_draws` (harness `player`) draws every clip and the image, `ingest: planes`; it skips only `CAPTIONS_UNMEASURED` and `lottieUnmeasured`.
- *Sizes:* main build 15,069,585 B before (Task 8 head) and 15,484,209 B after (+414,624 B), against the 14 MiB budget (L4's size pass). The worklet is 598,723 B both times.

### Task 10: Rasters in `fin-wasm`: captions, images, SVG behind the verdict — tier: opus — C (parallel with 8–9: new files only)

**Depends on:** Task 3; 6D Tasks 13–14 (landed) and 19–20 (captions; until then the caption half is a skip test).

**Files:** Create `crates/fin-wasm/src/core/rasters.rs`, `src/bindings/rasters.rs`, `packages/preview/src/raster-worker.ts`, `apps/finisherd/src/media/svg-verdict.ts` (`media.svgVerdict`: looks up `media/svg-check.ts`' verdict for the asset's BLAKE3, starts a check on a miss), `crates/fin-wasm/tests/rasters.rs`, `apps/finisherd/test/svg-verdict.test.ts`, `packages/preview/test/raster-worker.test.ts`. Modify `packages/contracts/src/media.ts`, `media-rpcs.ts`, `scopes.ts`, `media/wiring.ts`.

**Failing tests first:** Rust `image_raster_equals_worker_raster` (PNG, WebP: T0 hash equal to `fin-workers`' `images.rs` output), `jpeg_raster_per_architecture_informational` (6D Decision 25), `caption_raster_t0` (skipped with a notice until 6D Task 20), `svg_raster_requires_pass_verdict` (no verdict: `LAYER_UNAVAILABLE {reason: svgUnchecked}`), `svg_prepass_runs_again_in_client`; `node/t0.mjs` `raster_hashes_equal_under_wasm`; finisherd `svg_verdict_same_blake3_only`, `svg_verdict_starts_check_on_miss`; TS `raster_worker_trap_kills_only_that_worker` (a test wasm that traps: the layer is skipped `rasterWorkerCrashed`, the player continues), `raster_worker_deadline_5s`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-wasm`, `rtk node crates/fin-wasm/tests/node/t0.mjs`, `rtk pnpm --filter finisherd test -- svg-verdict`, `rtk pnpm --filter @finisher/preview test` → PASS. **Commit** `feat(preview): caption, image and checked SVG rasters in the client`.

## Batch D: the `@finisher/preview` engine

### Task 11: Session and capability URLs on the client — tier: sonnet — D

**Depends on:** Tasks 4, 12.

**Files:** Create `packages/preview/src/session/{rpc.ts, snapshot.ts, cap-urls.ts}`, `packages/preview/test/{cap-urls.test.ts, snapshot.test.ts}`.

**Behaviour:** `PreviewRpc` is an interface (the harness passes an Effect RPC client over `ws` with a ticket minted by the test runner through `auth.ticket`; sub-project 9 passes its own); `snapshot.ts` keeps a `Session` current from `snapshot.get` and `ops.subscribe`: it keeps the snapshot's **`generation`** with its `rev` and subscribes with exactly those (`ops.subscribe` requires `generation` since protocol 2 and ends the stream with `HISTORY_REWOUND` after a rewind or a rebuild, `packages/contracts/src/rpc.ts:375–378`, which need not show as a numeric gap), and re-snapshots on `REV_GAP`, `HISTORY_REWOUND`, a `lagged` end of the stream and every reconnect; `CapUrls` per Decision 7.

**Failing tests first:** `cap_urls_48_lru`, `cap_urls_renew_before_expiry`, `cap_urls_reissue_once_on_404_then_error`, `range_streams_capped_at_6`, `rev_gap_resnapshots`, `rewind_resnapshots_even_with_reused_revs` (a rewind then new commits reusing the old revision numbers: the session takes the new history, never a mix), `lagged_and_reconnect_resnapshot`, `subscribe_passes_snapshot_generation`, `ops_stream_applies_in_order` (fake RPC).

- [ ] Tests → FAIL; implement; `rtk pnpm --filter @finisher/preview test` → PASS. **Commit** `feat(preview): client session and capability URL pool`.

### Task 13: Decoder pool, GOP fetch and the frame ring — tier: opus — D

**Depends on:** Tasks 6, 11, 20.

**Files:** Create `packages/preview/src/decode/{pool.ts, gop-fetcher.ts, frame-ring.ts}`, `packages/preview/src/probe.ts`, `packages/preview/test/{frame-ring.test.ts, pool.test.ts, probe.test.ts}`, `packages/preview/harness/specs/decode.spec.ts`.

**Behaviour:** Decisions 8–12. One `VideoDecoder` per (asset, tier) in use, closed 5 s after its last use; `media.proxy {codec: preferredCodec(...), tier}` and `media.proxy.status` to find keys; `PROXY_UNAVAILABLE` (still `making`) shows the last good frame and a notice and retries on the job's completion (`jobs.watch` through `PreviewRpc`).

**Failing tests first:** TS (fake decoder) `ring_keyed_by_original_index`, `ring_closes_behind_playhead_first`, `ring_bound_8_per_decoder`, `seek_cancels_older_decodes`, `fast_drag_uses_540`, `last_good_frame_kept`, `preferred_codec_rule` (the table of Decision 8, including the Electron open-codecs row), `h264_configure_or_decode_failure_falls_back_to_av1` (the pool re-requests `codec: av1` and reports `codecFallback`), `decoder_idle_close_5s`; harness `t3_av1_decode_bit_exact` (generated AV1 fixtures: `VideoFrame.copyTo` I420 equals dav1d's planes, frame by frame), `frame_ids_through_proxy_midpoints` (ids read back at exact midpoints, just before and after, equal `frame_at`'s).

- [ ] Tests → FAIL; implement; `rtk pnpm --filter @finisher/preview test`, `rtk pnpm --filter @finisher/preview harness decode` → PASS. **Commit** `feat(preview): WebCodecs decoder pool, GOP fetching and the frame ring`.

### Task 14: Audio: Opus into PCM rings, the worklet, mix-ahead — tier: opus — D

**Depends on:** Tasks 6, 7, 11, 20.

**Files:** Create `packages/preview/src/audio/{feeder.ts, pcm-ring.ts, worklet.ts, mix-ahead.ts}`, `packages/preview/test/{pcm-ring.test.ts, feeder.test.ts}`, `packages/preview/harness/specs/audio.spec.ts`.

**Behaviour:** Decisions 13–14. The worklet module instantiates the worklet `.wasm` from a `WebAssembly.Module` posted through its port and runs `wants` → window copies → `render` per quantum; the feeder keeps each asset's ring filled over the plan's source ranges for [playhead − 1 s, playhead + 7 s], from the Opus proxy track (video assets) or the `pcm48` chunks (audio-only assets, `media.pcm {wait: false}` then `media.url` per chunk, through `CapUrls`); mix-ahead is the same `.wasm` and the same copy loop in the render worker.

**Failing tests first:** TS `ring_seqlock_writer_reader` (Atomics, two workers in vitest's browser-free mode via `node:worker_threads` and a `SharedArrayBuffer`), `feeder_window_follows_playhead`, `feeder_one_ring_span_per_cursor` (two cursors 60 s apart on one asset keep two spans filled), `edit_list_trims_priming_exactly` (the decoded proxy's first sample is the source's sample 0, length equal to the source's to the sample), `audio_only_asset_reads_pcm48`, `underrun_counts_and_stalls`; finisherd `pcm48_files_via_media_url` (the entry's chunk files are reachable through `media.url` for a principal reaching the project, `NOT_FOUND` otherwise); harness `feeder_to_worklet_to_rust` (a real feeder → `SharedArrayBuffer` ring → worklet copy → Rust mixer path renders a generated tone to the expected samples), `plays_audio_only_timeline` (a WAV voice-over alone on a timeline: audible, sample-exact against the native mix of the same `pcm48`), `worklet_a0_equal_native_on_pcm48` (the worklet fed `pcm48` bytes renders the A0 corpus bit-identically), `decoded_opus_informational` (Decision 25's row, recorded), `quantum_budget_and_mix_ahead_switch` (8 items with effects ≤ 0.5 ms p99 on the CI machine or `audioPath: mixAhead` is reported; 0–8 stretched items measured and recorded in the test output).

- [ ] Tests → FAIL; implement; `rtk pnpm --filter @finisher/preview test`, `rtk pnpm --filter @finisher/preview harness audio` → PASS. **Commit** `feat(preview): Opus proxy audio into rings and the worklet mixer`.

### Task 15: The scheduler — tier: opus — D (parallel with 13–14: pure TS)

**Depends on:** Task 11.

**Files:** Create `packages/preview/src/clock/{scheduler.ts, presentation-probe.ts, display-constants.ts}`, `packages/preview/test/scheduler.test.ts`.

**Behaviour:** Decision 15, arch §27.2 line by line. Inputs are injected (`now`, `rafTimestamps`, `outputTimestamp`, `presentationTimes`, display interval), so every rule is tested with a fake clock.

**Failing tests first:** `audio_clock_interpolated_between_callbacks` (a 10 ms step clock, as on Windows, interpolates linearly), `median_of_last_9_probes`, `probe_every_30_rafs`, `never_adds_output_latency`, `nearest_frame_half_display_interval` (144 Hz display, 30 fps content: the window is 3.47 ms, not 16.7 ms), `cadence_follows_measured_raf` (53 Hz under contention: paces against 53), `display_constants_table` (macOS +1.75, Windows −4.8, others 0 with `measured: false` and a notice in the report), `pause_seek_resume_keeps_sync`.

- [ ] Tests → FAIL; implement; `rtk pnpm --filter @finisher/preview test -- scheduler` → PASS. **Commit** `feat(preview): the audio-clock scheduler`.

### Task 16: The player core — tier: opus — D

**Depends on:** Tasks 13–15, 20; Tasks 9–10 for the compositor provider (16 can land before Batch C with the server-frames provider only; the compositor provider is added when Task 9 lands).

**Files:** Create `packages/preview/src/{player.ts, render-worker.ts, provider.ts, notices.ts, fallback/server-frames.ts, fallback/video-element.ts}`, `packages/preview/test/{player.test.ts, provider.test.ts}`, `packages/preview/harness/specs/player.spec.ts`.

**Behaviour:** Decisions 5, 6, 16, 23. Per rAF: the scheduler's target time → `Session.frame` → the provider maps each layer to a picture (frame ring, raster, Lottie, group by the compositor itself) → `render_to_canvas`; missing pictures become the same skips and codes as `fin look` (`LookSkipped`'s codes) in `report().notices`; `GPU_DEVICE_LOST` remounts once, then the fallback.

**Failing tests first:** TS `skips_match_look_codes` (a plan with an unavailable proxy, an unchecked SVG and an unmeasured caption yields the codes `fin look` yields for it), `device_lost_remounts_once_then_fallback`, `unsupported_lists_every_missing_api`, `fallback_reports_absent_layers`, `server_frames_scrub_last_good_kept` (fake RPC); harness `plays_reel_60s_no_errors` (the e2e reel project on SwiftShader: plays to the end, frame ids in order, notices only the expected ones), `scrub_keeps_last_good_frame`, `server_frames_fallback_end_to_end` (after Task 19 merges; skipped with a notice before).

- [ ] Tests → FAIL; implement; `rtk pnpm --filter @finisher/preview test`, `rtk pnpm --filter @finisher/preview harness player` → PASS. **Commit** `feat(preview): the player core, providers and fallbacks`.

## Batch E: Lottie and T2 (after 6D Tasks 22–23)

### Task 17: dotlottie-web in the Lottie worker — tier: opus — E

**Depends on:** Tasks 2 (re-run if stale), 16, 20; 6D Tasks 22–23 merged.

**Files:** Create `packages/preview/src/lottie/{worker.ts, slots.ts}`, `crates/fin-wasm/src/core/lottie_frame.rs` (or the shared `fin-media::graphic_time` of Coordination), `packages/preview/test/lottie-slots.test.ts`, `crates/fin-wasm/tests/lottie_frame.rs`. Modify `packages/preview/package.json` (`@lottiefiles/dotlottie-web` at Task 2's exact version), `packages/preview/src/provider.ts` (the Lottie picture, behind `lottie/client.json`'s `enabled`, false until Task 18 passes).

**Failing tests first:** `lottie_frame_rule_one_definition` (fin-wasm's frame index equals `fin-graphics::lottie`'s on 1,000 random rational times, including ties and the clamps), `slot_json_equals_native` (the slot JSON the worker applies equals the JSON 6D's `slots.rs` builds for the same plan), `text_slot_image_from_fin_captions` (the injected image's bytes equal `fin-captions`' raster), `render_size_from_ladder_not_rect`; harness `lottie_worker_renders_frames` (a generated template, three frames, non-empty, sizes exact).

**As built (2026-11-27; Fable judge rulings, long-term view):**
- *Frame rule:* `fin-media::graphic_time` (`frame_index`, ties to even, and `template_rate`, moved from `fin-probe::lottie::rate`), the Coordination's shared pure module: `fin-graphics::lottie` and `fin-probe` re-export it, `fin-wasm::core::lottie_frame::frame` calls it over the count thorvg reports (dotlottie-web's `totalFrames`). `lottie_frame_rule_one_definition` checks it against the look's call and an independent oracle.
- *Slots, texts, budget (judge Q1):* one definition, not a re-implementation: `fin-graphics`' Lottie module splits into a pure feature `lottie-plan` (slots, prepare, text, check, budget and a new `lottie::plan`: the plan's slot and text selection, the raster size, the frame count, `MAX_RASTER_SIDE`, `TEXT_OVERSAMPLE`, `PLAN_LIMIT`, `READ_LIMIT`, moved out of `fin-workers` `media/lotties.rs`, which calls them) and `lottie` (= `lottie-plan` + thorvg, the FFI alone in `lottie/tvg.rs`). `fin-wasm` takes `image`, `svg`, `lottie-plan`, never `lottie`; `check-crate-deps.mjs` allows `lottie-plan` and still refuses `lottie` and any reach of `fin-thorvg-sys`. The text slots' layout and `fin-captions` raster call is the look's, copied in `core::lottie_frame` (fin-wasm cannot link fin-workers), held to `fin-captions`' raster by `text_slot_image_from_fin_captions`.
- *dotLottie reader (judge Q2):* the bounded reader moves from `fin-probe` to `fin-container::dotlottie` (pure, `Read + Seek` only, its limits defined there alone), so the browser reads the member and limits the probe and the look read. The judge named `fin-graphics`; the crate gates forbid it (`fin-probe` and `fin-node` never link `fin-graphics`), and `fin-container` is the shared pure crate both may link. `fin-probe` keeps `zip` only for its fixtures.
- *Verdict (judge Q3):* the Lottie worker loads a template only behind a passing `media.templateVerdict` (new, `project.read`: the look's listing of the asset's fingerprint, `apps/finisherd/src/media/template-verdict.ts`; a miss starts the look's background check, a `side` the pass does not cover its sized check) and only bytes of the pass's BLAKE3; without one the layer is the look's own skip, `TEMPLATE_UNCHECKED {reason: noVerdict|otherBytes}` (the look's code, not a new `LAYER_UNAVAILABLE` reason), and a raster above the classes the pass covers is the look's #238 gate (`TEMPLATE_INVALID {reason, side}` or `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side}`, `fin-wasm` `lottie_frame::size_gate` over `fin_media`'s `TemplateChecked::covers`). Crashes and deadlines are contained as the raster worker's (`LAYER_UNAVAILABLE {reason: rasterWorkerCrashed}`).
- **Deferred to Task 9 (review B1):** nothing in `src` draws a Lottie layer through the worker yet. Its consumer is the in-browser compositor provider (Task 9); until then the server-frames provider draws Lottie layers (the server's look includes them), and `ProviderReport.lottie` stays `server`. Task 17 ships the unit that provider consumes (`lottie/host.ts`, `lottie/worker.ts`, `lottie/slots.ts`, `fin-wasm`'s `LottieTemplate`, `PreviewRpc.mediaTemplateVerdict`) and Task 9 owns its lifecycle (Task 9's text).
- *One frame budget (review B2):* the look's per-frame steps moved to `fin-graphics`' `lottie::frame` (`begin`, `texts`, `slots`, `Held`), which `fin-workers` and `fin-wasm`'s `LottieTemplate::prepare_frame` both run on one `Budget`, so the browser refuses what the look refuses (`texts_and_image_slots_share_one_frame_budget`). The read limit's refusal names its own `max` (`plan::check_read`, both sides).
- **Plan note: the main wasm budget is raised from 12 MiB to 14 MiB (14,680,064 B)** (Task 3's budget, raised only by a plan note; judge ruling: one module, compiled once by the host and posted to the render, raster and Lottie workers, Decision 2 stands). Measured (release, wasm-bindgen 0.2.129, no LTO, no wasm-opt): `fin_wasm_bg.wasm` 12,091,469 B before Task 17 (gzip -9: 3,315,303), 13,713,624 B after (gzip -9: about 3.70 MB); of the growth, the dotLottie reader (zip, zlib-rs) is about 135 KB and the rest is Lottie's plan (prepare, slot JSON with its PNG encoder, the budget, the bindings). **The next breach is met first by a size pass** (wasm-opt or a wasm-only size profile, owner-approved, the T0/A0 hashes re-baselined), never by another raise. The Lottie worker always gets the host's compiled module (`LottieHost` requires it), and `lottie-plan` stays a separate feature with no native dependency, so a third build stays a cheap later change if render-worker start-up suffers (Task 22 measures).
- *Files added:* `packages/preview/src/lottie/host.ts` (the worker's host), `packages/preview/test/lottie-host.test.ts`, `packages/preview/harness/{lottie-rows.ts, specs/lottie.spec.ts}`, `crates/fin-wasm/src/bindings/lottie.rs`, `crates/fin-wasm/tests/golden/lottie.json` (the look's answers the Node run checks), `crates/fin-container/src/dotlottie.rs`, `crates/fin-media/src/graphic_time.rs`, `crates/fin-graphics/src/lottie/{plan.rs, tvg.rs}`, `apps/finisherd/src/media/template-verdict.ts` (+ test; the RPC in `packages/contracts/src/{media.ts, rpc/media.ts}`); `scripts/build-preview.mjs` vendors dotlottie-web into `dist/vendor/dotlottie-web/`, listed in `THIRD_PARTY_NOTICES.md`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-wasm`, `rtk pnpm --filter @finisher/preview test`, `rtk pnpm --filter @finisher/preview harness lottie` → PASS. **Commit** `feat(preview): Lottie layers through dotlottie-web, frame rule shared with native`.

### Task 18: The T2 measurement and the pair lock — tier: opus — E

**Depends on:** Task 17.

**Files:** Create `crates/fin-graphics/src/lottie/t2.rs` (behind `testing`: the corpus of Decision 20 (1), `T2_CORPUS_VERSION = 1`), `crates/fin-graphics/src/lottie/t2-corpus.json` (`{"version": 1}`, read by `check-lottie-pair.mjs`), `crates/fin-graphics/examples/t2_native.rs` (renders the corpus with native thorvg, writes `target/t2/native/<case>.rgba` and `manifest.json` with sizes, slots and BLAKE3), `crates/fin-media/src/quality.rs` (`psnr_rgba8`, `premultiply_rgba8`; or added to 6E's file, Coordination), `packages/preview/harness/specs/t2.spec.ts`, `third_party/lottie-pair.json`, `crates/fin-graphics/tests/t2_corpus.rs`. Modify `packages/preview/src/lottie/client.json` (`enabled: true` only in the commit that records a passing pair).

**Steps:**
1. Generate the native side on Linux x86_64; the harness renders the same cases in dotlottie-web (raw buffer, Decision 20 (2)) and compares.
2. **Pass** (every frame ≥ 60 dB): write `third_party/lottie-pair.json` with the measured minimum, frame count and date (CET), set `enabled: true`, record in the spec (including "pixel-identical" if every frame is byte-equal).
3. **Fail:** leave `enabled: false`; record per-feature results (the failing cases' features, PSNR, max |Δ|); try the dotlottie-web release whose embedded thorvg equals the native tag if one ≥ 7 days old exists (Task 2's method), re-measure; if none passes, **stop and ask the owner** (Owner question 1) with the table. The server-raster path (Task 19) stays the preview's Lottie source meanwhile.

**Failing tests first:** `t2_corpus_version_matches_json` (`T2_CORPUS_VERSION` equals `crates/fin-graphics/src/lottie/t2-corpus.json` `{"version": n}`, the file the pair-lock gate reads; as built in Task 1's review, the gate never reads Rust), `t2_corpus_covers_features` (every feature of Decision 20 (1) appears; every slot type with a non-default value), `t2_corpus_generated_not_downloaded` (no file read), `psnr_rgba8_hand_computed`, `premultiply_rounding_defined`; harness `t2_parity` (the gate), `pair_lock_matches_pins` (`check-lottie-pair.mjs` against the real files).

- [ ] Tests → FAIL; implement; `rtk cargo run -p fin-graphics --example t2_native --features testing,lottie`, `rtk pnpm --filter @finisher/preview harness t2`, `rtk node scripts/gates.mjs` → PASS (or the stop of step 3, reported). **Commit** `test(preview): T2 parity of native thorvg and dotlottie-web, and the pair lock`.

## Batch F: server-rendered scrub

### Task 19: `media.previewFrames` — tier: opus — F

**Depends on:** Task 1 (and 6E Task 10 if landed, Coordination).

**Files:** Create `crates/fin-media/src/jobs/preview_frames.rs` (params, result; `JsonSchema`), `crates/fin-workers/src/media/preview_frames.rs`, `apps/finisherd/src/jobs/kinds/media.previewFrames.ts`, `apps/finisherd/src/media/preview-frames.ts` (the RPC, recipe `preview` v1, dedupe by key), `crates/fin-workers/tests/media_preview_frames.rs`, `apps/finisherd/test/preview-frames.test.ts`. Modify `crates/fin-media/src/jobs/mod.rs`, `crates/fin-workers/src/media/mod.rs` (`KINDS`; 256 lines), `crates/fin-store/examples/export_schema.rs`, `@finisher/core-types` (regenerate), `packages/contracts/src/{media.ts, media-rpcs.ts, scopes.ts}` (`project.read`), `media/wiring.ts`. **Server half only:** the client of these frames (`packages/preview/src/fallback/server-frames.ts`) is Task 16's, which tests it against a fake RPC and, once this task has merged, in the harness.

**Behaviour:** Decision 22: warm, interactive, pool `gpu`, timeout 10 s, the look's plan-sample check; `layers` renders those items alone on transparent black (the Lottie-raster use); each frame's file name built from host values only (`<n>_<d>-<w>x<h>-<plan hash 8>.webp`, as spec decision 19); `job.done.media` filled.

**Failing tests first:** Rust `preview_frame_equals_look_png_decoded` (the WebP decodes to the look's RGBA, lossless: equal bytes), `max_side_960_enforced`, `layers_only_on_transparent`, `plan_mismatch_refused`; finisherd `preview_frames_cached_by_plan_hash`, `full_and_layer_subset_keys_differ`, `different_subsets_keys_differ`, `subset_order_and_duplicates_normalised`, `preview_frames_files_via_media_url`, `at_most_8_times`, `waits_for_the_adapter_pin` (as `media.look` does, spec §5.2).

- [ ] Tests → FAIL; implement; regenerate types; `FIN_GPU=software FIN_REQUIRE_GPU=1 rtk cargo test -p fin-workers --features test-hooks --test media_preview_frames`, `rtk pnpm --filter finisherd test -- preview-frames` → PASS. **Commit** `feat(media): server-rendered preview frames`.

## Batch G: suites, e2e

### Task 21: Browser parity suites — tier: opus — G

**Depends on:** Tasks 9, 10, 13, 16, 20.

**Files:** Create `packages/preview/harness/specs/{t1.spec.ts, sampling.spec.ts}`, `crates/fin-wasm/src/bindings/reference.rs` (feature `parity`: the CPU reference over the same pictures), `packages/preview/harness/corpus.ts` (loads `fin-compositor/tests/common/corpus.rs`' cases as JSON exported by `crates/fin-compositor/examples/corpus_json.rs`, new). Modify `scripts/build-wasm.mjs` (a `parity` build for the harness only, never in `dist/` for sub-project 9).

**Failing tests first:** `t1_corpus_in_browser` (every 6A case and every 6D layer case: GPU vs in-page reference within T1, planes ingest), `t0_reference_in_browser_equals_committed` (the in-page reference's BLAKE3 equals the committed T0 hashes), `sampling_rule_frame_ids` (the reel and the VFR rotated fixture at midpoints and neighbours), `transitions_bit_exact_ends` (`s = 0` and `s = 1` equal the single sides).

- [ ] Tests → FAIL; implement; `rtk pnpm --filter @finisher/preview harness t1 sampling` → PASS (SwiftShader). **Commit** `test(preview): T1, T0 and sampling-rule parity in the browser`.

### Task 22: Latency and budget instrumentation — tier: opus — G

**Depends on:** Tasks 14–16, 20.

**Files:** Create `packages/preview/harness/specs/{budgets.spec.ts, av-sync.spec.ts}`, `packages/preview/harness/av-capture/README.md` (the host procedures: ScreenCaptureKit on macOS, Windows.Graphics.Capture + WASAPI loopback on Windows, as arch §27.2 measured; Linux PipeWire capture, owed), `packages/preview/harness/flash-beep.ts` (a generated timeline of flash frames and 1 kHz beeps at exact rational times, from `fin-audio::testing` and `fin-media::testing` patterns).

**Behaviour:** CI measures what CI can (drops at the headless rAF, composite GPU time via timestamp queries where the adapter offers them, scrub latency, quantum cost) and records; the §14 numbers are **gated only on hosts** (`FIN_STRICT_TIMING=1`), the CI budget for A/V is the arch §12.7 "±1 frame at 30 fps" on the in-page clocks (audio clock vs presented frame time, not glass).

**Failing tests first:** `drops_recorded_and_within_ci_bound`, `scrub_latency_p95_recorded`, `av_offset_in_page_within_one_frame`, `quantum_cost_recorded`, `strict_timing_gates_on_hosts_only`.

- [x] Tests → FAIL; implement; `rtk pnpm --filter @finisher/preview harness budgets av-sync` → PASS. **Commit** `test(preview): latency and budget instrumentation`.

**As built (2026-11-27):**
- **The rows.** The rows play the generated flash/beep project (`harness/flash-beep.ts`; `budgets.ts` `flashBeepProject`: a white PNG per flash, the beeps' WAV on an audio track) in the shipped player, which uses the `serverFrames` provider. Each row is written as JSON test output (`<row>.json` in the results folder, also attached and annotated). Every row has a loose CI bound. Spec §14's D31-minimum bound gates only under `FIN_STRICT_TIMING=1`, with the reference column recorded as the target.
- **A/V offset.** The audio side is a tap worklet after the `fin-mixer` node, which `budget-rows.ts` finds by wrapping `AudioWorkletNode` while `mount` runs. Each beep's first sample is mapped to the time it is heard through `getOutputTimestamp`. The video side is the frame event's `due`, the scheduler's `displayAtMs` (the rAF time plus its rAF-to-glass delay, the instant it chose the frame for), for a frame drawn on time; a late frame's estimate is when its event landed plus that delay, recorded but not gated. So the gated row checks the scheduler's choice of frame against the audio clock, not paint latency. The sign is arch §27.2's (sound − light).
- **Deviation: late frames.** A frame the provider drew after its due time is still shown, late: it is excluded from the gated row and counted with the drops (arch §12.7: late frames are to be dropped). The player's frame event now carries `late` (`player.ts`; `late_frame_flagged_in_its_event`). The gated row is p95 |offset| over the frames drawn on time, and the all-frames p95 is recorded beside it.
- **Deviation: drops.** The drop row gated is missed rAFs (deltas past 1.5× the measured cadence). Content frames shown are recorded but not gated, because server frames show every 4th frame by design (`AHEAD_TIMES`).
- **Not available: composite GPU time.** It is recorded as "not available (provider serverFrames)" until Task 9's compositor provider exists.
- **Quantum cost** is timed on the page, because Chromium's worklet scope has no clock. The scene is 8 items with the `05-chain` effects, unstretched and all stretched.
- **Glass capture** procedures are in `harness/av-capture/README.md`: macOS and Windows as arch §27.2 measured; Linux PipeWire is owed (Task 26).
- **Measured on the Linux CI-class host** (loaded, load 30–55; re-measured after the review fixes, 2026-11-27), in Chromium / Electron / Electron open-codecs:

  | Row | Chromium | Electron | Electron open-codecs |
  |---|---|---|---|
  | rAF drop fraction | 0 | 0 | 0 |
  | Frames drawn late in 10 s (drops row) | 10 | 13 | 8 |
  | Scrub: cold first / p50 / p95 of 40 | 8.1 / 4.5 / 125.5 ms | 117.3 / 4.6 / 122.3 ms | 9.8 / 5.3 / 146.8 ms |
  | Quantum p99, 0 / 8 stretched (1,500 quanta) | 155 / 2,965 µs | 165 / 2,945 µs | 190 / 4,015 µs |
  | A/V p95 \|offset\|, on-time frames at their due time (all frames) | 23.4 (61.4) ms | 13.6 (72.5) ms | 22.7 (62.9) ms |
  | A/V frames measured / late fraction | 155 / 0.20 | 122 / 0.22 | 137 / 0.23 |
  | Beep clock spread | 0.01 ms | 0.21 ms | 0.04 ms |

  Under `FIN_STRICT_TIMING=1` this host would fail scrub p95 (bound 120 ms) and quantum p99 (bound 1,500 µs). With `FIN_STRICT_TIMING=1`, the glass row, which has a §14 bound but no value here, prints "not measured"; it never fails.
- **Review fixes.**
  - An on-time frame is timed at the scheduler's `displayAtMs`, which the player's frame event now carries as `due`; before, it was timed by when its draw landed, which biased every offset by the provider's round trip.
  - The late fraction is gated (CI ≤ 0.8).
  - Quantum cost is timed over the plan's 4 s (1,500 quanta, all mixing), not 10 s, of which 6 s mixed nothing.
  - Scrub takes 41 seeks: the cold first seek is a row of its own and the p95 is over the other 40.
  - The flash threshold is 127.5 (full-range RGB), deliberately not Rust's 125.5 (video-range Y).
- **What the scrub row measures.** The flash/beep timeline is mostly empty frames, so the scrub row measures the server-frames round trip, not compositing load. The p95 is the first, cold call.

### Task 23: The e2e `preview` scenario and CI — tier: sonnet — G

**Depends on:** Tasks 16, 19, 20 (Task 18's row when E lands).

**Files:** Create `scripts/e2e/{preview.mjs, preview-lib.mjs, preview-lib.test.mjs}`. `preview.mjs` declares `export const SCENARIO = {...}` (#230 Task 9: `scripts/e2e.mjs` lists no scenario; the run is skipped with a notice when no Chromium is installed unless `FIN_REQUIRE_BROWSER=1`), `.github/workflows/*.yml` (a Linux job installing Playwright's Chromium at the pinned revision; actions pinned to commit SHAs).

**Failing tests first:** `dist_loads_without_node_modules` (the server serves only `dist/`: the page, the render worker, the raster worker, the worklet and, when Batch E has landed, the Lottie worker load their modules and `.wasm` files by relative URL), `preview_lib_frame_ids_match_look` (`preview-lib.test.mjs`).

**Scenario:** the e2e reel project; proxies made through the `proxy540` stage and `fin media proxy --tier 1080`; the harness plays 10 s, scrubs to the seven `look` times and compares frame ids with `fin look`'s; a no-WebGPU run (`--disable-unsafe-webgpu`) scrubs through `media.previewFrames` and plays `<video>`; the journal is grepped for paths and tokens (none).

- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- preview`, `rtk pnpm test:gates` → PASS. **Commit** `test(e2e): the preview scenario and its CI job`.

## Batch H: hosts, validation, docs

### Task 24: macOS arm64 host — tier: opus (macOS host)

**Depends on:** Batch G. **Rows:** the whole harness in Chromium and Electron (default and open-codecs) on Metal WebGPU; `external_copy_t1` (which ingest path macOS takes); T1 on Metal; T2's native side built with Apple clang (`t2_native` on arm64, compared with the Linux dotlottie-web output); VideoToolbox WebCodecs H.264 hardware decode (after 6B-1 Tasks 4–5 for H.264 proxies; else a locally encoded VideoToolbox clip in `FIN_MEDIA_FIXTURES`), **and with the open-codecs ffmpeg** (spec §12 *(verify)*); A/V latency with ScreenCaptureKit (compensated |offset| p95 ≤ 16 ms, §14); the §14 preview rows on an M-series Mac and on an 8 GB M1 (D31 minimum), `FIN_STRICT_TIMING=1`; the macOS display constant re-measured. Record every number in the spec.

### Task 25: Windows 11 host — tier: opus (Windows 11 host)

**Depends on:** Batch G. **Rows:** as Task 24 on D3D12 WebGPU (the RX 9070 XT desktop, and an Intel UHD 620-class iGPU as the D31 minimum); T2's native side built with MSVC; Media Foundation WebCodecs H.264 hardware decode with the default and the open-codecs Electron builds; A/V latency with Windows.Graphics.Capture + WASAPI loopback (arch §27.2's method), the 10 ms clock step interpolation, the −4.8 ms constant re-measured; a hybrid-GPU row (Chromium ignores `powerPreference`: record which GPU it took and under which Windows graphics setting).

### Task 26: Linux real desktop — tier: opus (a Linux x86_64 desktop host, a real X11 and a Wayland session)

**Depends on:** Batch G. **Rows:** arch §27.11's open item: real vsync, WebGPU on the hardware Vulkan adapter (X11 with the switches of arch §27.2; Wayland with none), VA-API WebCodecs decode of AV1 and H.264, A/V latency with a PipeWire capture (method recorded, numbers informational if the method is not validated against a physical check), the §14 rows on the Intel Gen12 reference machine if available, and the Linux display constant.

### Task 27: Spec as built, notices and tracker — tier: sonnet — H

**Depends on:** every task that landed. **Files:** `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (the next free revision and section: "Sub-batch 6F as built", each Decision marked **As built**, **Deviation** or **Not yet built**, the measured tables, residuals; §12 and §8.3 amended by Decisions 8 and 22; §17 gains `PREVIEW_UNSUPPORTED`, `PREVIEW_STALLED`; §16.2 gains dotlottie-web's exact version and its embedded thorvg; §11.1's "built from source at the version inside the shipped dotlottie-web" replaced by the pair lock's terms), `docs/specs/2026-11-01-finisher-architecture-design.md` (§27.10 pointer: the measured pair), `THIRD_PARTY_NOTICES.md` (dotlottie-web and what it embeds, as shipped in `@finisher/preview`). **Commit** `docs: sub-batch 6F as built`.

## Needs macOS or Windows (recorded, not built blind)

| Item | Host | Why |
|---|---|---|
| WebGPU on Metal and D3D12; `external_copy_t1` per OS | macOS arm64, Windows 11 | the adapters and Chromium's per-OS video paths |
| WebCodecs H.264 hardware decode, default and open-codecs Electron (spec §12 *(verify)*) | macOS (VideoToolbox), Windows (Media Foundation) | OS decoders; H.264 proxies need 6B-1 Tasks 4–8 |
| A/V latency on the glass, display constants | macOS (ScreenCaptureKit), Windows (Graphics.Capture + WASAPI loopback) | capture tooling and real panels (arch §27.2) |
| T2 native side with Apple clang and MSVC | macOS, Windows | thorvg's C++ build per toolchain (6D's `fin-thorvg-sys` rows) |
| §14 preview budgets on reference and D31-minimum machines | M-series Mac, 8 GB M1, RX-class desktop, UHD 620-class iGPU | hardware |
| Linux real desktop: vsync, X11 and Wayland, VA-API | a Linux x86_64 desktop host | arch §27.11, spec §23 |

## Dependency and licence checks

| Dependency | Version | Licence | Shipped? | Age check |
|---|---|---|---|---|
| `wasm-bindgen`, `wasm-bindgen-futures`, `js-sys`, `web-sys` | 0.2.129, 0.4.79, 0.3.106, 0.3.106 (in `Cargo.lock` through wgpu) | MIT OR Apache-2.0 | yes (in `fin-wasm`) | `pnpm check:crate-age` (Task 2 step 5) |
| `wgpu` (feature `webgpu`) | 30.0.1 (in tree) | MIT OR Apache-2.0 | yes | already gated |
| `sha2` | 0.11 (in tree: `fin`, `fin-fonts`, `fin-graphics`; a normal dependency of `fin-wasm`) | MIT OR Apache-2.0 | yes | `check:crate-age` |
| `image-webp` (encoder) | 0.2.4 (in tree) | MIT OR Apache-2.0 | yes (`fin-workers`) | already gated |
| `wasm-bindgen-cli` | **= 0.2.129** (must match) | MIT OR Apache-2.0 | no (build tool) | Task 2 step 1; stop if < 7 days |
| `@lottiefiles/dotlottie-web` | newest ≥ 7 days at Task 2/17 (6D recorded 0.82.1, 2026-11-02; re-read) | MIT (embeds thorvg MIT, dotlottie-rs MIT; every bundled notice read) | yes (`@finisher/preview`) | `check:npm-age`; Task 2 step 2 |
| `@playwright/test` and its Chromium | newest ≥ 7 days at Task 2/20 | Apache-2.0 (Chromium: BSD-3-Clause plus its notices) | no (test) | `check:npm-age`; Task 2 step 3 |
| `electron` and its open-codecs ffmpeg asset | newest stable ≥ 7 days at Task 2/20 | MIT (ffmpeg asset LGPL-2.1-or-later *(verify)*) | no (harness only, Decision 29) | `check:npm-age`; Task 2 step 4 |
| thorvg (native, from 6D) | the tag 6D Task 22 records (v1.1.3 at 6D planning) | MIT | yes (workers) | 6D Task 22; the pair lock |
| T2 corpus, fixtures | generated in code | MIT (ours) | no | — |

Rejected: a bundler (Vite, esbuild) in 6F (Decision 30; sub-project 9's choice); `wasm-pack` (wraps the same CLI, another tool to pin); `web-time` (one cfg'd `Clock` is enough); `wasm-bindgen-test` (Node loaders and the harness cover the bindings); any LottieFiles template (licence not on our allow list); a lossy WebP or JPEG encoder (Owner question 6 (b) would add one, gated then).

## Owner questions

**Answered (owner, 2026-11-15): Q1–Q12 are all (a), as recommended.** The plan already used each (a) default in the place named, so no Decision or Task changes; each question below is marked. Each default sits in one place (named).

1. **T2 fails between native thorvg and the shipped dotlottie-web** **Owner, 2026-11-15: (a).** (Decision 20 (4); 6D Decision 28 left parity unmeasured).
   - **(a, recommended)** Align first: pin the dotlottie-web release ≥ 7 days old whose embedded thorvg equals the native tag and re-measure; if none passes, preview takes Lottie layers from server rasters (`media.previewFrames {layers}`) until a passing pair exists, and the owner is asked again with the measured table. Why: keeps both of the owner's earlier choices (native on thorvg's latest tag, parity required by spec T2) and never shows an unmeasured renderer. *Where:* `third_party/lottie-pair.json`, `packages/preview/src/lottie/client.json`.
   - (b) Move native thorvg to the tag inside dotlottie-web (reverses Q10 (b); restores arch §27.10's original rule).
   - (c) Build thorvg for the browser ourselves from the same submodule (a clang/wasi-libc C++ toolchain for wasm32 and our own slot glue: parity by construction, a new build tool to pin).
   - (d) Accept the measured gap: lower T2 to the measured minimum and show a "Lottie approximate" notice.
2. **The T2 threshold.** **Owner, 2026-11-15: (a).**
   - **(a, recommended)** Spec §13.2: PSNR ≥ 60 dB on every corpus frame, max |Δ| reported. Why: 60 dB is well below the 77.6 dB measured before and far above visible difference; a per-frame minimum catches one broken feature that a mean hides.
   - (b) Mean ≥ 60 dB and minimum ≥ 50 dB.
   - (c) Byte-identical (arch §27.10's v1.1.1/0.81.0 result), which only an aligned pair can meet.
3. **Video ingest path.** **Owner, 2026-11-15: (a).**
   - **(a, recommended)** `copyExternalImageToTexture` (spec §5.3), measured per browser and OS by `external_copy_t1`, with the planes path where it fails T1; goldens always on planes. *Where:* `packages/preview/src/provider.ts`.
   - (b) Planes always (`VideoFrame.copyTo` + our YUV ingest): parity by construction, a readback per frame on hardware decoders.
4. **Where the mixer runs.** **Owner, 2026-11-15: (a).**
   - **(a, recommended)** In the AudioWorklet (spec §8.3), switching to mix-ahead in the render worker when the measured quantum p99 passes 0.5 ms (Decision 14). *Where:* `packages/preview/src/audio/`.
   - (b) Mix-ahead always (simpler worklet, about 100 ms more latency after an edit or seek).
5. **SVG in the client.** **Owner, 2026-11-15: (a).**
   - **(a, recommended)** Only with the server's passing verdict, in a throwaway raster worker with a deadline (Decision 16). Why: the browser worker is a throwaway sandbox, `finisherd` still never parses SVG, and SVG layers then preview at interactive speed.
   - (b) Server-rasterised SVG only (`media.previewFrames {layers}`): no SVG parser in any client.
6. **Server scrub frame format.** **Owner, 2026-11-15: (a).**
   - **(a, recommended)** Lossless WebP with the `image-webp` already in the tree, ≤ 960 px (default 640), Task 19 records bytes and milliseconds per frame. *Where:* `crates/fin-workers/src/media/preview_frames.rs`.
   - (b) Add a pure-Rust lossy encoder (JPEG or WebP; a new dependency through the age and licence gates) for remote clients.
   - (c) PNG.
7. **How the server learns the client's proxy codec.** **Owner, 2026-11-15: (a).**
   - **(a, recommended)** Per request (`media.proxy {codec}` from the client's probe; Decision 8). *Where:* `packages/preview/src/probe.ts`.
   - (b) A handshake field (spec §12's wording), with the server remembering each connection's preference.
8. **Electron in the harness before sub-project 9 decides the shell.** **Owner, 2026-11-15: (a).**
   - **(a, recommended)** Yes: the newest stable Electron ≥ 7 days, default and open-codecs builds, harness-only, to answer spec §12's *(verify)* early. Why: the answer decides H.264 proxies on the desktop and is cheap to get now.
   - (b) Chromium only until sub-project 9 picks a shell.
9. **Graphic asset bytes reaching the client.** **Owner, 2026-11-15: (a).**
   - **(a, recommended)** `media.url {asset}` for image, SVG, Lottie, LUT and matte assets up to 64 MiB, never video or audio originals (Decision 17).
   - (b) Server-made raster entries only: the client never receives asset bytes (every such layer through `media.previewFrames`).
10. **Browser rows in Linux CI.** **Owner, 2026-11-15: (a).**
    - **(a, recommended)** Headless Chromium with SwiftShader WebGPU for T1/T2/T3/sampling and the e2e scenario; hardware and timing rows on hosts. Why: parity regressions are caught per commit; timing is not trustworthy on CI runners anyway.
    - (b) No browser rows in CI; harness on hosts only.
11. **Capability-token limits.** **Owner, 2026-11-15: (a).**
    - **(a, recommended)** Keep 64 tokens and 8 streams per principal; the client pools 48 and 6 (Decision 7).
    - (b) Raise the per-principal limits for `device` principals (the app), e.g. 256 tokens and 16 streams.

12. **Audio-only assets in preview** **Owner, 2026-11-15: (a).** (Decision 13: they have no proxy).
    - **(a, recommended)** Their `pcm48` entry (48 kHz `f32`, about 384 KB/s for stereo) through `media.url`. Why: exists today, is exactly the mixer's input (A0 holds), and on loopback the bandwidth does not matter. *Where:* `packages/preview/src/audio/feeder.ts`.
    - (b) A new audio-only Opus proxy recipe (64–128 kb/s, a 6B-1/6C-style worker change and a recipe v1), for remote clients.
    - (c) (a) on loopback and (b) for remote principals.

**Decided here, not asked:** one `fin-wasm` crate with two builds (Decision 2); one encode path with native and async drivers, the native API unchanged (Decision 3); no adapter pin in the browser (Decision 3); demux from sparse ranges and whole-GOP fetching (Decision 9); one sampling rule and one Lottie frame rule (Decisions 11, 19); audio trimmed by our edit list, underruns reported (Decision 13); arch §27.2's scheduler as measured (Decision 15); fonts through capability URLs (Decision 18); the pair lock (Decision 21); the harness behind a flag with COOP/COEP (Decision 24); no version bumps (Decision 28); no bundler (Decision 30).

## Review record

**Review 1** (codex-o, `gpt-6.1-sol`, reasoning high, 2026-11-15; read-only, no builds): 3 blockers, 6 should-fix, 1 nit. Every code claim was checked before acting on it and held (`proxy.ts:255`, `proxy.rs:267`, `mix/item.rs:117`, `rpc.ts:375–378`). Disposition:

| # | Finding | Disposition | Where |
|---|---|---|---|
| B1 | A `SharedArrayBuffer` ring is not addressable by the worklet's Rust through `sab_offset`; a shared `WebAssembly.Memory` is not configured (and would need nightly `build-std` for `atomics`) | **Fixed.** Bounded JS copies: the mixer says what it will read (`fin_mix_wants`), the worklet copies exactly those frames from the ring into pre-sized per-source windows in wasm memory (`fin_mix_window`), then renders; `WindowSource` reads only the window. A real feeder → ring → worklet → Rust test, and the Node A0 run copies from a `SharedArrayBuffer` | Decision 14, Frozen interfaces, Tasks 7, 14 |
| B2 | Audio-only assets have no proxy, so no preview source | **Fixed.** Audio-only assets read their `pcm48` entry through `media.url`; tests `audio_only_asset_reads_pcm48`, `pcm48_files_via_media_url`, `plays_audio_only_timeline`; remote bandwidth is Owner question 12 | Decision 13, Task 14, Owner question 12 |
| B3 | The real mixer allocates per stretched read (`item.rs:117`), so a wrapper arena cannot make the quantum allocation-free | **Fixed.** Task 7 makes `fin-audio`'s per-block path allocation-free with every A0 hash unchanged (`check-a0-history.mjs`), and `render_never_allocates` runs the real mixer with stretched items and all effects; plan swaps may allocate and are measured | Decision 14, Task 7 |
| S1 | Harness specs in Batches C–E ran before the harness existed (Task 20 in G); Task 3 asserted compositor exports before Task 8 | **Fixed.** Task 20 moved to Batch B (after Tasks 2, 3, 12) and added to the dependencies of Tasks 9, 13, 14, 16, 17; Task 3 asserts only its own exports, each binding task its own | Batches, Tasks 3, 9, 13, 14, 16, 17, 20 |
| S2 | A document import map does not resolve modules inside workers or worklets | **Fixed.** No import map and no bare specifiers: a fixed `dist/` layout with relative URLs, dotlottie-web copied with its runtime dependencies and its `.wasm` URL option (Task 2 names both); `dist_loads_without_node_modules` | Decision 30, Tasks 2, 20 |
| S3 | `media.previewFrames`' key omitted the layer selection | **Fixed.** The key includes `all` or the sorted, de-duplicated `layers`; three key tests | Decision 22, Task 19 |
| S4 | Snapshot recovery ignored `generation` and `HISTORY_REWOUND` | **Fixed.** The session keeps `generation`, subscribes with it, re-snapshots on `REV_GAP`, `HISTORY_REWOUND`, `lagged` and reconnect; `rewind_resnapshots_even_with_reused_revs` | Frozen interfaces, Task 11 |
| S5 | Deleting the pair lock disabled the T2 guard | **Fixed.** The client switch is a data file the gate reads; a missing lock passes only while client Lottie is disabled; the corpus version is in the lock; T2 runs on every CI harness run | Decision 21, Tasks 1, 17, 18 |
| S6 | `isConfigSupported` hardware/software preferences treated as proof | **Fixed.** Hints pick a first choice only; correctness from an actual configure and decode with AV1 fallback (`codecFallback`); hardware use is a host fact read from Chromium's media log; the Electron swap is checked by the library's SHA-256 | Decision 8, Tasks 2, 13, 20 |
| N1 | Task 2 called read-only but commits | **Taken.** Relabelled "controller-run dependency gate (pins and records, no source code)" | Task 2, header |

**Re-check 1** (a new codex-o task, same model and effort, 2026-11-15): B2, S2–S6 and N1 **resolved**; B1, B3 and S1 **partly**, plus one new blocker and three consistency gaps, all fixed:

| # | Finding | Disposition | Where |
|---|---|---|---|
| R1 (new blocker; completes B1) | One window and one ring per asset cannot serve two distant reads of one asset at once (two clips of one recording at 0 s and 60 s; the mixer reads per item, `mix/mod.rs:122`) | **Fixed.** Up to 16 span slots per source, one per read cursor, and one ring span per cursor in the feeder; `Want` carries the cursor; a 17th cursor stalls that item visibly; tests `overlapping_uses_far_apart_offsets`, `seventeenth_cursor_stalls_that_item`, `feeder_one_ring_span_per_cursor` | Decision 14, Frozen interfaces, Tasks 7, 14 |
| R1v (Task 13 review, judge ruling, 2026-11-26) | The same defect on the video side: one decoder lane per asset let two readers of one asset (two clips of one recording far apart) cancel each other and close each other's frames | **Fixed.** One lane (decoder and ring) per reader of an asset and tier, sharing the fetched proxy entry; at most 4 lanes per asset-tier and 8 decoders pool-wide (the least recently used lane not held in the current tick closed first); a reader past a cap shares the nearest lane without cancelling its owner and raises `PREVIEW_STALLED {what: video, reason: decoders}`; `release(reader)` and idle pruning free lanes; tests `two_readers_far_apart_do_not_supersede`, `fifth_reader_shares_nearest_lane_and_notices`, `global_cap_evicts_idle_lane_first`, `release_closes_decoder_and_frames` | Decision 10, Global Constraints (errors), Task 13 |
| R2 (completes B3) | `wants(&self) -> Vec<Want>` allocates although the quantum must not | **Fixed.** `wants_into(&self, frames, out: &mut [Want]) -> usize`, caller-owned; `fin_mix_wants(out_ptr, cap)` | Task 7, Frozen interfaces |
| R3 (completes S1) | Task 20's smoke test needed production workers made later; Task 3 asserted session exports before Task 4 | **Fixed.** Task 20 loads its own smoke fixtures (`smoke_modules_load_relative`); `dist_loads_without_node_modules` moved to Task 23; Task 3 asserts only a placeholder export, Task 4 `node_session_exports_present` | Tasks 3, 4, 20, 23, Decision 30 |
| R4 | The ffmpeg SHA-256 Task 20 checks was never recorded | **Fixed.** Task 2 records per platform the archive's SHA-256 (against the release's checksums) and the extracted library's name and SHA-256 | Task 2, Task 20 |
| R5 | Coordination still said neither 6E nor 6F changes the mixer | **Fixed.** States Task 7's internal refactor (A0 unchanged) and the re-run rule with 6E Task 9; `fin-audio/src/mix/*` added to the shared-file list | Coordination, Shared files |
| R6 | Task 19 edited the client fallback that Task 16 creates | **Fixed.** Task 19 is the server half only; the client (`fallback/server-frames.ts`) and its tests are Task 16's, with an end-to-end harness row after Task 19 merges; the `wiring.ts` order corrected (Task 20 never touched it; Task 10 does) | Tasks 16, 19, Shared files |

**Re-check 2** (a new codex-o task, same model and effort, 2026-11-15): R1–R6 **resolved**, no new blocker or should-fix; verdict "ready for implementation".
