# Sub-project 6E: Export — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the export policy and encoder choice, the frame and sample arithmetic of a range, the two-pass loudness contract, the render and encode pipeline and its failure modes, the preflight's refusals, the T5/A1 suites, OS encoder sessions), `sonnet` for plumbing (gates, tracker, templates as data, kinds that copy an existing pattern, RPC and CLI wiring, e2e, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** Tasks 19 and 20 need a macOS and a Windows 11 host; Task 22 is controller-run.

**Goal:** Finisher exports what the plan says to a file a platform accepts. After 6E:
- **format templates** are data (`FormatTemplate`, spec §9.2): the first-party `social-9x16-1080p`, `master-16x9-1080p`, `master-16x9-2160p` (H.264 + AAC-LC) and `av1-web` (AV1 + Opus, the royalty-free reserve); **no HEVC template** (owner decision 9);
- **the export encoder policy** decides the backends at preflight and again in the worker: for H.264 an `os` encoder (VideoToolbox, Microsoft's H.264 MFT), else the codec plugin, **never a `gpu` encoder**; AV1 through SVT-AV1; AAC-LC from the OS encoder or vo-aacenc on Linux (owner decisions 1 and 9, `encoder_allowed(…, EncodePurpose::Export)`);
- **preflight** in `finisherd` refuses, before a job is submitted and listing every item or asset: an unsupported template (`EXPORT_TEMPLATE_UNSUPPORTED`), a **missing original even where a proxy exists** (`ORIGINALS_MISSING`; owner answer 4 of 2026-11-14, spec §26.7: a proxy never stands in for an original in an export), a moved fingerprint (`ASSET_CHANGED`), an undecodable source (`CODEC_UNAVAILABLE`), unmeasured captions (`CAPTIONS_UNMEASURED`), a layer that cannot be drawn (`LAYER_UNAVAILABLE`, `MATTE_MISSING`, `LUT_INVALID`, `TEMPLATE_INVALID`), a bad destination (`EXPORT_DESTINATION`);
- a cold **`media.render`** job renders a range frame by frame from the originals at the template's size (eval, decode by the nearest-frame rule, composite, NV12, encode), mixes the audio in **two passes** (measure; static gain and true-peak limiter, then measure again and `loudness::verify`, spec §8.6 and 6C Decision 18), encodes it, muxes an MP4 with `moov` first, BT.709 `colr` and the encoders' priming in edit lists, **verifies** the file and answers the **export report** (spec §9.3);
- **`fin render`** (`media.render` RPC) waits with progress or answers a job id (`--no-wait`), cancels within 2 s, and `finisherd` commits the file temp-then-rename to `workspace/shared/exports/<name>.mp4` (or `--out`);
- 7F's **`PreRender`** (blocking) and **`PostRender`** (observe) hooks fire; `job.done.media` carries the new optional **`encoder`** field (owner answer 6);
- **export quality is gated by T5** (owner answer 1 of 2026-11-14 keeps T5 for export): decoded output against the CPU reference render, PSNR ≥ 38 dB and SSIM ≥ 0.97 at the template bitrate, frame count and frame ids exact; audio by **A1** (integrated loudness ±0.1 LU against the mixer's output, cross-correlation lag 0, A/V start offset ≤ ½ sample by construction and ≤ 1 ms measured).

**What can be built where today.** 6B-1 Tasks 4–8 are not built (spec §26.6): on every OS the only video encoder is SVT-AV1, and macOS and Windows have no AAC encoder until 6C Tasks 15–16. So:
- **Linux-buildable now (Batches A–E):** the whole pipeline end to end with **`av1-web`** (SVT-AV1 + Opus) on every OS, and AV1 + **AAC-LC through vo-aacenc** on Linux (an internal test template, Decision 4), every refusal, the kind, RPC, CLI, hooks, diagnostics, the T5/A1 suites and the e2e `render` scenario. The H.264 templates are refused with `EXPORT_TEMPLATE_UNSUPPORTED` (fix: the codec plugin, or `av1-web`) everywhere until Batch G.
- **After 6D (Batch F):** export of 6D's layer kinds (effects, adjustment layers, nested groups, masks and mattes, images, SVG, Lottie, captions) and the 60 s reel row of spec §14. 6E Batches A–E do not wait for 6D (Coordination).
- **macOS and Windows hosts (Batch G):** H.264 export through VideoToolbox and Microsoft's H.264 MFT, with AAC through AudioToolbox and Media Foundation, after **6B-1 Tasks 4–8** and **6C Tasks 15–16** (and 6C Task 17 for the audio capability rows). Not built blind.

**Spec:** `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (cited as *spec §n*): §1, §2 (principles 1, 3, 4, 7, 9), §3.2–3.5 (5C asks, kinds, `fin-shm`, the worker profile), §4.2 (manifest), §6.1–6.2 (encoder policy, formats per OS), §8.6 (loudness), §9 (all), §10.1–10.2 (colour, sampling rule), §11.1, §11.3, §11.4 ("export refuses"), §13 (T5, A1, fixtures), §14 (export rows: "provisional; measured in 6E"), §15 (`job.done.media`), §16 (licences, counsel items 6.1 and 6.9), §17 (codes), §18, §19 row 6E, §21 decisions 1, 3, 9 and F3, **§26** (6B-1 as built; **§26.7 owner answers of 2026-11-14: answer 1 export keeps T5, answer 4 export refuses a missing original, answer 6 the `encoder` field**), **§27** (6C as built: audio encoders, the gapless muxer, loudness, `normalise` is a prediction and 6E must `verify`). Architecture (*arch §n*): §6.7 (temp-then-rename, offline libraries), §9 (`fin`), §10 (hooks: `PreRender`/`PostRender`), §12, §17, §18, §21.1, §27 items 27 and 30 (7F's render hooks inert "until 6E registers a render job kind"). Control plane (*cp §n*): §6 (5C: kinds, pools, cancel, `onSucceeded`). Agent runtime: 7C's `worker` profile (`crates/fin-sandbox/src/profile/worker.rs`), 7F hooks (`docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §9.1 table row `PreRender`/`PostRender`). Plans: 6B-1 (`2026-11-08-sub-project-6b1-platform-codecs-and-proxies.md`, Tasks 5, 7, 8, 14, 21 row 4), 6C (`2026-11-13-sub-project-6c-audio.md`, Decisions 10, 18, 22), **6D (`2026-11-14-sub-project-6d-layers.md`, in progress on another machine; every merge point below cites its task)**.

**Depends on (spec §19):** 6B-1, 6C, 6D. **As built today** 6B-1 is in on Linux except Tasks 4–8 and 6C except Tasks 15–17, so Batches A–E start now on `home/sp6owner`; Batch F waits for 6D; Batch G for the macOS/Windows halves of 6B-1 and 6C.

**Builds on, as built** (`home/sp6owner` at `9af4e58f`, read 2026-11-14):
- `fin-media`: `backend::{VendorClass, EncodePurpose {Export, QaRender, Matte, Proxy, TestFixture (testing)}, encoder_allowed, PolicyRefusal::to_error}` (`backend.rs`, 235 lines; only `Proxy` and `TestFixture` are opened today, `Export`/`QaRender`/`Matte` are unit-tested only), `backend_audio::audio_encoder_allowed`; `jobs::{RenderManifest, ManifestAsset {asset, kind, fingerprint, original?, proxies}, ManifestPcm, OriginalFile, LookSkipped, ListenParams/ListenResult}` (`jobs/manifest.rs`, `look.rs`, `listen.rs`); `jobs::caps` (`LegacyMediaCapabilities` v1, the answer the worker still gives; `MediaCapabilities` v2 types with `EncoderCaps`, `AudioCodecCaps`, `GuidanceCode`); `RENDER_VERSION` 2; `cache` recipes.
- `fin-codecs`: `open_encoder(cfg, caps)` → `EncoderSession` (ENCODER_HUNG with fallback and `Restart`), `EncoderConfig {codec, profile, size, rate, gop, rc: RateControl {Crf, Vbr {bps}, Cqp}, purpose, adapter, preset, threads, colour}` (no `Default`), `ProbeResult::software_only()`; `av1/backends.rs` **refuses any `RateControl` but `Crf`** (`ENCODE_FAILED {reason: rateControl}`); `av1/svt.rs` sets SVT-AV1 parameters by name through the shim (`fin_svt_param`); `audio::registry::open_audio_encoder(cfg, purpose)` (Opus everywhere; AAC-LC via `aac_linux.rs` on Linux only), `EncodedLength {priming, valid, padding}`.
- `fin-container`: `Mp4Writer::{new(file, Mp4Options {moov_reserve, brands}), add_video(VideoTrackConfig {config, coded, timescale, rotation, pixel_aspect, colour, hdr}), add_audio(AudioTrackConfig {config, sample_rate, channels, priming, presented}), write(track, data, pts, dts, duration, key), finish}` (`mux/mod.rs` 459 lines; a `moov` larger than its reserve is written after moving the media forward; `ctts` is written when `pts ≠ dts`); the audio edit list cuts priming and padding exactly (6C Decision 22); the demuxer for verification.
- `fin-audio`: `Mixer::{new(plan, sources), render}` (any block length, bit-identical: A0), `loudness::{Meter, Measured, Limiter (latency 310, compensated), normalise → GainDecision {gain_db, limit, warning}, verify(after, target) → Option<LOUDNESS_TARGET_UNREACHABLE>, normalise_pcm}` (`loudness/normalise.rs`), `time::sample_at`.
- `fin-workers` `media` family (`crates/fin-workers/src/media/`): `mod.rs` (`KINDS`, dispatch; 181 lines), `look.rs` (eval, plan-sample check, GPU render, PNG), `sources.rs` + `open_cache.rs` (557 lines: originals through `fin-library`'s no-follow opener and the manifest's `Expect`, proxies through `proxy_source.rs`), `encode_pipeline.rs` (306 lines: `Frames` trait, `Track`, `timing(rate)`, the `AudioMux` that interleaves pre-encoded audio packets by time, the moov reserve; **refuses any purpose but `Proxy`** and any reordered packet), `proxy_audio.rs` (`AudioPackets` spilled to `out/<key>.audio`, `PacketReader`, `Throttle`), `audio_src.rs` (`DecodedSource`, `CachedSource`), `listen.rs` (581 lines: the per-asset decoder pool for a mix), `diag.rs` (`render.stats`, `job.done.media`), `caps_report.rs`. `crates/fin-workers/tests/media_support/mod.rs` has `psnr_rgb` and `ssim_luma` (test-only); `examples/reference_render.rs` is the e2e oracle.
- `fin-node` (`crates/fin-node/src/media/`): `mod.rs` (`prepareMediaJob` → `{rev, planSamples, sources}`; `commitJobOutput(from, to, cap, copy)` over `fin_shm::commit_output`/`commit_output_copy`), `inputs.rs` (`build_manifest`, `layer_assets` (no `mask.matte` until 6D Task 16), `original_file` → `OriginalFile` with `Expect`, `with_proxies`), `listen.rs` (`prepareListenJob`: a range, plan samples every 10 s), `cache/` (`MediaCache.attachProxies`, used by looks only). `fin_probe::fingerprint(path)` is the fast fingerprint (`fp1:`, size + mtime + head/middle/tail).
- `finisherd`: kinds `apps/finisherd/src/jobs/kinds/media.{look,capabilities,probeDeep,proxy,thumbs,pcm,waveform,listen,journal}.ts`; `KindSpec` (`kinds.ts`: `resources`, `warm`, `timeoutS`, `maxAttempts`, `resumable`, `dedupe`, `prepare`, `reads`, `onSucceeded`, `journal`, `memory`, `crashRestarts`); `media.look.ts` `lookDestination(projectDir, outDir, protect)` (the `EXPORT_DESTINATION` rules: `.finisher` and `assets/` by `(dev, ino)` on every ancestor, server data); `media/caps.ts` (the cached capability answer, v1 today); `media/memory.ts` `mediaBatchMemory(display)`; `media/listen.ts` (an RPC that submits and waits); `hooks/jobs.ts` (`INERT_EVENTS = ["PreRender", "PostRender"]`), `hooks/config.ts:360` (`inert: noRenderKind`), `hooks/chain.ts` (the blocking-before pattern, `hookBlockedError`); 5C empties a writable mapped directory before each attempt (`jobs/files.ts` `createFiles`), so `out/` never survives a retry.
- 7C: the cold `worker` profile (`crates/fin-sandbox/src/profile/worker.rs`) writes the job's `out/` and a private temp only and reads the kind's `reads` grants, the caches and `in/`; there is no write grant outside the job directory, and none is added here.
- 7F: `HookEvent::{PreRender (BlockingBefore), PostRender (Observe)}` parse (`crates/fin-plugin-api/src/protocol/hook.rs`) and are inert.
- CLI and codes: `crates/fin/src/commands/listen.rs` (the wait / `--no-wait` / `--json` pattern), `crates/fin/src/registry_rpcs.rs`, `crates/fin/src/output_codes.rs` (580 lines; 6D's first row-adding task moves the media rows to `output_codes_media.rs`), `apps/finisherd/src/console/exit-codes.ts` with its parity test; `EXPORT_DESTINATION` is exit 3 already.
- Owner follow-ups on `sp6owner` (TASKS.md "6B-1 owner answers"): **A4** (a look draws a layer from its proxy when the original is gone) and **A6** (`JobMedia.encoder`) are **not built yet**. 6E names both as merge points (Coordination).
- Files at or near the limit: `crates/fin-workers/src/media/proxy.rs` 597 (not touched), `listen.rs` 581, `open_cache.rs` 557, `apps/finisherd/src/main.ts` 595, `handlers.ts` 558, `crates/fin/src/output_codes.rs` 580, `crates/fin-container/src/mux/mp4.rs` 491.

**Architecture (6E slice):**
- **`fin-media`** (pure): `export/{mod,template,choose,fit,severity,preflight}.rs` and `export/templates/*.json` (first-party templates as data, `include_str!`), `jobs/render.rs` (`RenderParams`, `RenderResult`, `ExportReport`), `quality.rs` (`psnr`, `ssim_luma` moved from the test support so the worker's verification and the tests share one definition).
- **`fin-core`**: `eval/range.rs` (`references(project, timeline, from, to)`: the assets, fonts, captions and layer facts a range reaches, by an interval walk, without evaluating every frame).
- **`fin-codecs`**: SVT-AV1 VBR (`av1/backends.rs`, `av1/svt.rs`).
- **`fin-node`**: `media/render.rs` (`prepareRenderJob`: snapshot, a whole-range manifest **with no proxies**, plan samples, preflight facts, fingerprints), `media/export_check.rs` (`checkExportOutput`: the host's own demux of the committed file against the report).
- **`fin-workers`** (`media` family, kind `media.render` v1, cold): `render.rs` (entry, params, the report), `render_audio.rs` (two-pass mix, loudness, encode, packet spill), `render_video.rs` (eval per frame, plan samples, originals-only pictures, the frame fit, NV12), `render_pipeline.rs` (render and encode on two threads with a bounded queue), `render_encode.rs` (the export encoder session, `ENCODER_HUNG` restarts, the mux), `render_verify.rs`, `mix_sources.rs` (the per-asset decoder pool extracted from `listen.rs`, shared), `mux_audio.rs` (`AudioMux` extracted from `encode_pipeline.rs`, shared).
- **`finisherd`**: `jobs/kinds/media.render.ts`, `media/render.ts` (RPC, preflight, hooks), `media/destination.ts` (look's and export's destination rules, moved out of `media.look.ts`), `media/space.ts` (free space).
- **`@finisher/contracts`**: `render.ts` (payload and success schemas), `media-rpcs.ts` (`media.render`), `scopes.ts`.
- **`fin`**: `commands/render.rs` (`fin render`).
- **e2e**: `scripts/e2e/render.mjs`, `render-lib.mjs` (+ `.test.mjs`), `render-golden/`.

**Tech stack:** no new dependency. SVT-AV1 v4.3.0 (VBR through its `rc`/`tbr` parameters), libopus 1.6.1, vo-aacenc (Linux), `ebur128` 0.1.11, `mp4-atom` 0.17.0, wgpu 30.0.1 — all already in the tree and gated. VideoToolbox, AudioToolbox and Media Foundation arrive with 6B-1 Tasks 5/7 and 6C Tasks 15/16 (their `objc2-*` and `windows` bindings are declared already).

## Global Constraints

**Code**
- MIT. No GPL/LGPL/AGPL/SSPL/EUPL in shipped code; `pnpm gates` runs cargo-deny, the native build gate, the notices gate and the run-time library gate (6E loads nothing by name and adds no native library). No FFmpeg, x264, x265 or GStreamer anywhere; Linux has **no built-in H.264 export** (owner decision 9). Counsel items 6.1 (Linux AAC) and 6.9 (the encoder policy) stay open and block release, not this plan.
- **The encoder policy has one definition** (`fin_media::backend::encoder_allowed`, `backend_audio::audio_encoder_allowed`): export opens encoders only through `fin_codecs::open_encoder` and `open_audio_encoder` with `EncodePurpose::Export` or `QaRender`; `scripts/check-encoder-call-sites.mjs` lists the new call sites (`render_encode.rs`, `render_audio.rs`) and nothing else. A template never names a backend (spec §9.2).
- **A proxy never stands in for an original in an export** (owner answer 4): `prepareRenderJob` never calls `MediaCache.attachProxies`; the worker refuses a render manifest that lists a proxy (`PLAN_MISMATCH {reason: proxyInRender}`); the render source path opens originals only, whatever A4 adds to looks (Coordination).
- **Dependency rules** (`scripts/check-crate-deps.mjs`): unchanged. `fin-node` links `fin-media`, `fin-container` and `fin-probe` (the host demux check uses `fin-container`'s demuxer) but never `fin-codecs`, `fin-compositor`, `fin-audio` or wgpu; `fin` links no media crate.
- **Primitive ops live only in `fin-core`:** 6E adds no op and no model field (an export is not recorded in the model), so no `SCHEMA_VERSION` or `DB_VERSION` bump. `eval/range.rs` is an eval function, pure, wasm32-clean.
- **TypeScript model types are generated:** `FormatTemplate`, `RenderParams`, `RenderResult`, `ExportReport` and every new job type derive `JsonSchema`, are listed in `crates/fin-store/examples/export_schema.rs`, and are regenerated with `rtk pnpm --filter @finisher/core-types generate`; `scripts/check-generated-types.mjs` fails on drift. RPC envelopes are Effect schemas in `packages/contracts`.
- **Workers never start processes;** `media.render` runs in `fin-workers media`, **cold** (it reads untrusted media; spec decision 20). Its read grants are exactly the manifest's originals and font files; **its only write is the job's `out/`** (the 7C cold profile, unchanged); the destination is written by `finisherd` alone.
- **File sizes:** non-test source ≤ 600 lines, tests ≤ 1,500. Every task re-counts a file with `wc -l` before editing it and splits first if the edit would pass the limit (the near-limit list above; `main.ts` 595 and `listen.rs` 581 are split by the tasks that touch them).
- **Errors** are `{code, message, details, fix?}` with spec §17's codes: `EXPORT_TEMPLATE_UNSUPPORTED {missing: [{codec, direction, profile?, level?, reason}], template}` (fix: the codec plugin, or `av1-web`), `ORIGINALS_MISSING {assets: [{asset, reason}]}` (reasons as 6A's: `missing|notInManifest|notFound|changed|link|cloudOnly|escapes|io`), `ASSET_CHANGED {asset}`, `CODEC_UNAVAILABLE {asset, codec, direction}`, `CAPTIONS_UNMEASURED {items, keys}`, `LAYER_UNAVAILABLE {items: [{item, code}]}`, `MATTE_MISSING {item, matte}`, `LUT_INVALID {asset, line, reason}`, `TEMPLATE_INVALID {asset, reason}`, `EXPORT_DESTINATION {reason: exists|protected|notWritable|space|name}`, warnings `LOUDNESS_TARGET_UNREACHABLE {measured, target}`, `SOURCE_OUT_OF_RANGE {item, time}`, `COLOUR_PROFILE_UNSUPPORTED`, and two new warnings recorded by Task 23 into §17: **`EXPORT_ASPECT_FIT {timeline, template}`** (Decision 7) and **`EXPORT_QUALITY_LOW {frame, psnr, ssim}`** (Decision 15). Internal: `PLAN_MISMATCH {reason: hash|noSample|proxyInRender|exportReport}`. **Exit codes:** each code maps in `crates/fin/src/output_codes_media.rs` and `apps/finisherd/src/console/exit-codes.ts` with the parity test (Task 16).

**Determinism** (spec §13.2, §13.4; Decision 14)
- Export output is **not** byte-reproducible across machines (SVT-AV1 compiles with the platform's FP contraction and runs on several threads; OS encoders are opaque). What is pinned: the **plans** (plan samples, `PLAN_MISMATCH`), the **frames handed to the encoder** (`renderDigest`, BLAKE3 over the NV12 planes in frame order: equal run to run on one adapter; across adapters the composite is T1 against the CPU reference), the **mix handed to the audio encoder** (`mixDigest`, BLAKE3 over the post-limiter `f32` samples: A0-exact given the same decoded sources, so equal across OSes for PCM and FLAC sources), and the **decoded output against the CPU reference render (T5)** and **against the mixer's output (A1)**. `RENDER_VERSION` is not bumped by 6E: the frame-fit pass (Decision 7) is new output only for exports, and a test asserts every existing T0 hash is unchanged.
- The reference's float rules (`scripts/check-eval-floats.mjs`) apply to `fin-media/src/export/fit.rs` (integer maths only) and `fin-core/src/eval/range.rs` (exact rationals).

**Testing**
- `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk node scripts/gates.mjs` (`pnpm gates`), `rtk pnpm e2e`. GPU tests run on lavapipe (`FIN_GPU=software`, `FIN_REQUIRE_GPU=1` on Linux CI).
- **Fixtures are generated in code** (spec §13.3): frame-id patterns from `fin-media::testing` encoded by SVT-AV1 into MP4; audio tones, sweeps, silences and **flash/beep sync pairs** (a white flash frame and a 1 kHz beep starting at the same exact rational time) from `fin-audio::testing`; WAV and FLAC written in tests. No real footage in the repository; the real-footage rows use `FIN_MEDIA_FIXTURES` with `FIN_REQUIRE_MEDIA=1` on validation hosts only.
- Platform rows skip with a notice where the encoder is missing; `FIN_REQUIRE_PLATFORM_CODECS=1` on the macOS and Windows hosts makes them fail instead (6B-1's switch).

## Batches

| Batch | Tasks | Needs | Branch | Can run beside |
|---|---|---|---|---|
| **A** Foundations: tracker, templates, the export policy, SVT-AV1 VBR | 1–4 | `home/sp6owner` (now) | `sp6e-a` | B (Task 5) |
| **B** The range, the job's inputs and preflight | 5–8 | 5 now; 6–8 after Task 2 | `sp6e-b` | A (3–4), C (9) |
| **C** The worker: audio, video, encode, verify | 9–12 | 9 after Tasks 2, 6; 10–12 after A and Task 6 | `sp6e-c` | B (7–8) |
| **D** The kind, RPC, hooks and CLI | 13–15 | B, C | `sp6e-d` | — |
| **E** Diagnostics, T5/A1 suites, e2e | 16–18 | D | `sp6e-e` | — |
| **F** 6D layers in export | 19 | E, **6D Batches A–F merged** (Task 25 for the e2e half) | `sp6e-f` | G |
| **G** OS H.264 export (hosts) | 20–21 | E; **6B-1 Tasks 4–8**; **6C Tasks 15–17** | `sp6e-g-mac`, `sp6e-g-win` | F |
| **H** Validation and docs | 22–23 | A–E (F, G rows as they land) | `sp6e-h` | — |

Every batch merges into `sp6e-export` (from `home/sp6owner`, then from integration once `sp6owner` lands) green on Linux x86_64; `sp6e-export` fast-forwards into integration after each batch (the controller's rule). **Deviation from owner decision 8** ("green on all three OSes before the next sub-batch"), as for 6B-1, 6C and 6D: 6E proceeds on Linux, Batches A–E also build and run their AV1/Opus rows on macOS and Windows in Task 22, and Batch G is the hosts' work; Task 23 records it. Inside a batch, tasks marked parallel touch disjoint files and run in their own worktrees and target directories.

**Coordination (merge points; re-read each file on integration before editing it):**
- **6D (in progress on pc-worker-ubuntu, plan as written):**
  - *Task 2* (`Picture`, `PictureProvider`, `RENDER_VERSION` 3) and *Task 3* (`LookSkipped.drawn`, `fin-workers/src/media/pictures.rs`, `fin-compositor/tests/common/corpus.rs`): 6E's Task 10 renders through `look.rs`'s source provider **as it stands at that merge**. Before 6D Task 3 it is `sources.rs` (clips only; other layer kinds are `LAYER_UNAVAILABLE {reason: notYet}`, which export refuses); after it, `Pictures`. Task 10 introduces `SourceMode {Look, Render}` at the one point where the provider is built, so either version takes the render mode.
  - *Task 4* (`AssetKind::Matte`, `Item::ids` sees `mask.matte`) and *Task 16* (`layer_assets` collects the matte; `MaskPlan.time`): 6E's `eval::references` (Task 5) collects `mask.matte` when it names an asset from the start, so a matte's original is in the render manifest and its read grant whichever lands first; Task 5's test `references_collect_mask_matte` pins it.
  - *Task 17* (`media.matteEncode`, `EncodePurpose::Matte`): touches `scripts/check-encoder-call-sites.mjs`; 6E's edits to it (Tasks 3, 9, 11) are additive rows.
  - *Tasks 19–20* (`CAPTIONS_UNMEASURED` skips) and *Task 24* (the template-check verdict cache in `apps/finisherd/src/media/template-check.ts`): 6E's preflight (Task 8) reads unmeasured captions from `eval::references` (available now: eval already marks `unmeasured`) and, in Task 19, the template verdict cache.
  - *Decision 1* ("6E's preflight reads the same skips"): the severity table (Task 2, `export/severity.rs`) classifies every skip code 6D can emit; Task 19 adds a test over 6D's full code list.
  - *Global Constraints* ("`LUT_INVALID`, `MATTE_MISSING`, `CAPTIONS_UNMEASURED` … are mapped by 6E when export raises them"; `output_codes.rs` → `output_codes_media.rs`): Task 16 maps them, in `output_codes_media.rs` if 6D's split landed, else Task 16 makes the split.
  - *Task 25* (`scripts/e2e/layers.mjs`, reel goldens re-blessed): Task 19 renders the `layers` project and the reel through `fin render`.
  - *Task 27* (spec revision 6, "Sub-batch 6D as built"): Task 23 takes the next free revision and section number at landing.
- **6B-1 owner answers on `sp6owner`:** **A6** (`JobMedia.encoder`): if it has landed when Task 16 runs, Task 16 fills it; otherwise Task 16 adds it as A6 specifies (an optional `encoder: Name` from `MEDIA_BACKENDS`, skipped when absent, types regenerated) and notes it in the tracker's A6 line. **A4** (a look draws a layer from its proxy when the original is gone): Task 10's `SourceMode::Render` disables the proxy path wherever A4 put it; Task 10's test `render_never_reads_a_proxy` holds whichever lands first.
- **6B-1 Tasks 4–8:** Tasks 20–21 need VideoToolbox and Microsoft's H.264 MFT encode (Tasks 5, 7), their decoders for verification (Tasks 4, 6) and the v2 capability answer (Task 8, which deletes the `Legacy*` types: Task 7's `templateSupport` reads v2 rows and falls back to the build's static tables for a v1 answer, so it compiles before and after).
- **6C Tasks 15–17:** AAC encode on macOS and Windows (Batch G), and the audio capability rows the preflight reads once present.
- **7F:** `apps/finisherd/src/hooks/{jobs.ts, config.ts}` lose `PreRender`/`PostRender` from `INERT_EVENTS` and the `inert` marker (Task 14).
- **5C:** no 5C change. `media.render` uses existing `KindSpec` fields only.

## Decisions taken here

1. **One kind for exports and QA renders.** `media.render` v1 (spec §3.3: `normal`, pools `gpu` plus `hwenc` when the chosen video encoder is hardware, else `cpu`) with `purpose: export | qaRender`, mapped to `EncodePurpose::Export` / `QaRender` (QA renders follow export so the QA gate checks the encoder that ships, spec §6.2). The purpose changes the policy purpose, the default destination (`workspace/shared/exports/` vs `workspace/shared/qa/`) and the journal; nothing else (Owner question 5).
2. **Templates are data.** `FormatTemplate {name, version, title, container: mp4, video: {codec: h264|av1, profile, size: {fixed: [w, h]} | timeline, rc: {vbr: {bps}} | {vbrPerPixel: {bpp, minBps, maxBps}}, gop: {seconds, closed: true}, preset?}, audio: {codec: aac|opus, bitrate, channels: 2, rate: 48000}, loudness: {integrated, truePeak} | null, safeZone?}`; the rate is always the timeline's (spec §9.2). First-party templates live in `crates/fin-media/src/export/templates/*.json`, parsed and validated at compile-test time (`FIRST_PARTY`), so a content-pack template later passes the same `template::parse` (Owner question 6). A template names capabilities, never a backend.
3. **The first-party table** (Owner question 1):

   | Template | Video | Size | Rate control | GOP | Audio | Loudness |
   |---|---|---|---|---|---|---|
   | `social-9x16-1080p` | H.264 High | 1080 × 1920 | VBR 12 Mb/s | closed, 2 s | AAC-LC 192 kb/s | −14 LUFS / −1 dBTP |
   | `master-16x9-1080p` | H.264 High | 1920 × 1080 | VBR 20 Mb/s | closed, 1 s | AAC-LC 320 kb/s | none (measured, reported) |
   | `master-16x9-2160p` | H.264 High | 3840 × 2160 | VBR 45 Mb/s | closed, 1 s | AAC-LC 320 kb/s | none |
   | `av1-web` | AV1 Main 8-bit | the timeline's | VBR 0.1 bit/pixel/frame, 2–16 Mb/s | closed, 2 s | Opus 160 kb/s | −14 LUFS / −1 dBTP |

   The H.264 level is derived, never stored: the smallest level of ITU-T H.264 Table A-1 whose MaxFS, MaxMBPS and MaxBR admit the size, the timeline's rate and the bitrate (`export/fit.rs` `h264_level`); none (above 6.2) is `EXPORT_TEMPLATE_UNSUPPORTED {reason: level}`. SVT-AV1 runs at preset 8 (Owner question 7). B-frames are off in every encoder (6B-1 Tasks 5 and 7 set `AllowFrameReordering = false` and `BPictureCount = 0`; SVT-AV1 emits one temporal unit per frame), so every packet has `pts = dts` and the proxy pipeline's in-order check stays; reordering is a later quality step (the muxer already writes `ctts`).
4. **A test template for Linux AAC.** `test-av1-aac` (AV1 Main at a fixed 1080 × 1920, VBR 6 Mb/s, closed 2 s GOP, AAC-LC 192 kb/s, −14 LUFS / −1 dBTP) is compiled only with fin-media's `testing` feature, so the vo-aacenc export path, its 1024-sample priming and the AAC verification are exercised on Linux in CI without shipping an AV1+AAC template; its fixed 9:16 frame also serves the letterbox tests (Instagram and TikTok ask for H.264 + AAC; a user who wants AV1 takes `av1-web`).
5. **Encoder choice at preflight and in the worker.** `export::choose::encoders(template, caps, os) -> Result<ExportEncoders {video: {codec, profile, level?, candidates: [backend]}, audio: {codec, candidates}}, CoreError>`: the template's codec, the encoders the capability answer lists that `encoder_allowed(class, codec, Export)` accepts (v2 answer), or, for a v1 answer (until 6B-1 Task 8), the build's static backend tables on this OS (`BACKENDS` entries with code: `svt-av1`; `audio_backend` entries: `libopus`, `vo-aacenc` on Linux). None → `EXPORT_TEMPLATE_UNSUPPORTED {missing}` with fix `codecPlugin` (H.264, HEVC) and the offer of `av1-web`. The worker opens through `open_encoder` with the same purpose, so a mismatch fails typed there too. **An export never switches template or codec on its own**: a template that cannot be produced is refused, never silently made AV1. Within a codec, `ENCODER_HUNG` falls back to the next allowed candidate and the render restarts from frame 0 (6B-1 Decision 20's `Restart`; Task 11).
6. **The range.** `from`/`to` are exact rationals (default `[0, timeline end)`); `INVALID_RANGE` when empty, negative or past the end. Output frame `n` is at `t = from + n / rate` for `n < N = ⌈(to − from) × rate⌉`; the audio covers samples `sample_at(from) … sample_at(to)` (spec §9.1: the start is off the exact time by at most ½ sample and never accumulates, because every chunk boundary is computed from the rational time). The MP4's video duration is `N / rate`; the audio edit list presents exactly `sample_at(to) − sample_at(from)` samples after the priming; `avOffsetSamples` in the report is the start offset in samples (`|sample_at(from) − from × 48000|`, ≤ 0.5).
7. **Frame fit** (Owner question 2): the timeline is rendered at the largest even size of its own aspect that fits inside the template's size (exact integer maths, `export/fit.rs` `fit_inside`), centred on opaque black in the template's frame; equal aspects (within one pixel after rounding to even) need no bars. A fit with bars adds the warning `EXPORT_ASPECT_FIT {timeline, template}` to the report. `size: timeline` templates take the timeline's resolution rounded down to even (AV1 needs even sizes ≥ 64; smaller is `EXPORT_TEMPLATE_UNSUPPORTED {reason: size}`). The bars are drawn by the render pass (a clear of the frame target and a viewport), identically in the CPU reference (`fin_compositor::reference::render_into(plan, src, out, viewport)`), so T5's oracle is the same picture.
8. **Inputs for the whole range, not samples.** `prepareRenderJob` builds the manifest from `fin_core::eval::range::references` (every asset an item in the range reaches, through nested timelines, effects (LUTs), graphics, masks (mattes) and captions (fonts)), not from the sampled plans as looks do, so a layer that appears only between samples is in the manifest and in the grants. Plan samples are the first and last frame and every 10 s of output (spec §3.3), plus the **audio plan's hash** over the range (the worker evaluates `eval_audio` itself and compares). The worker evaluates every frame; a layer that references an asset the manifest lacks is `ORIGINALS_MISSING {reason: notInManifest}` (a bug in `references`, never a silent skip). A property test runs `references` against an exhaustive per-frame eval of the 4C corpus and the 6D corpus once it exists.
9. **Preflight is one pure function over facts.** `export::preflight::check(facts) -> PreflightReport {refusals: [CoreError], warnings: [CoreError]}` (`fin-media`), fed by `fin-node` (range references, manifest originals, their fast fingerprints, the caption layouts, decodability of each source's codec from the capability answer or the static tables) and by `finisherd` (the template, the capability answer, the destination, free space, 6D's template-check verdicts). All refusals are collected and answered together, each listing its items or assets (spec §9.1 item 1), in a fixed order: template → range → destination → originals → changed → codecs → captions → layers. `dryRun: true` (`fin render --check`) answers the report without submitting.
10. **Missing originals are refused, never substituted** (owner answer 4). Preflight lists every asset whose original is `null` in the manifest, unreachable, a link, cloud-only, escaping its root, or whose fast fingerprint (`fin_probe::fingerprint`) differs from the model's (`ASSET_CHANGED`, listed separately). The render manifest carries no proxies, and the worker refuses one that does. A file that disappears between preflight and the worker's open fails the job `ORIGINALS_MISSING` (not a skip). Export does not wait for an offline library (arch §6.7's "waits" is the user waiting: the refusal lists what is missing, and `fin render` again once it is back).
11. **Every skip refuses or warns, by one table.** `export::severity::of(code, drawn) -> Refuse | Warn`: `LAYER_UNAVAILABLE`, `CODEC_UNAVAILABLE`, `ORIGINALS_MISSING`, `CAPTIONS_UNMEASURED`, `MATTE_MISSING` (drawn unmasked in looks), `LUT_INVALID`, `TEMPLATE_INVALID`, `FONT_UNPINNED`, `UNSUPPORTED_PIXEL_FORMAT`, any unknown code → **Refuse**; `SOURCE_OUT_OF_RANGE`, `COLOUR_PROFILE_UNSUPPORTED` → **Warn** (in the report). The worker applies it to every frame's skips: the first refusing skip fails the job with that code and every item seen so far (spec principle 7: export refuses; preview and `fin look` draw the rest). Preflight catches what it can see without rendering; the worker is the backstop.
12. **Audio first, mixed twice.** The audio is mixed before the video: pass 1 mixes the range in 1 s blocks (`Mixer::render`, boundaries from exact rational times) into a `Meter`; `normalise` decides the gain and whether to limit; pass 2 mixes again (A0: the same samples), applies the gain and the `Limiter`, meters the result (**`verify`**, the binding check, 6C Decision 18), digests it (`mixDigest`) and encodes it under `EncodePurpose::Export` into packets spilled to `out/audio.pkt` (6C's spill format). Nothing is held in memory but one block; a 2-hour export costs two mixes (≥ 100× real time each). Sources are decoded from the originals (`DecodedSource`, a per-asset decoder pool extracted from `listen.rs` into `mix_sources.rs`); **export reads no cache entry** (no `pcm48`), so its grants are only originals and fonts and it never depends on cache state. A template with `loudness: null` skips the gain and limiter and reports the measurement. An unreachable target is the warning `LOUDNESS_TARGET_UNREACHABLE`, never a failure (spec §8.6). A timeline with no audio item writes a silent audio track of the range's length (platforms expect one); silence with a loudness target is reported with the warning and no gain.
13. **Video on two threads with a bounded queue** (spec §9.1 item 2, §14 "memory flat"): a render thread (eval, plan-sample check, decode by the nearest-frame rule from originals, composite at the fitted size into the template frame, GPU NV12 conversion, double-buffered readback, spec §5.2) feeds an encode thread through a channel of 4 frames; the encode thread drives the `EncoderSession` and the muxer and interleaves the audio packets by time (`AudioMux`, extracted from `encode_pipeline.rs` into `mux_audio.rs` with no behaviour change for proxies). Cancel and progress are checked between frames on the render thread; the encode thread drains and stops. A `Restart` from the encoder session re-renders from frame 0 (frames are not kept).
14. **Determinism has three digests and two oracles** (Global Constraints): `planSamples` (host vs worker), `renderDigest` (NV12 to the encoder), `mixDigest` (`f32` to the audio encoder), T5 (decoded file vs CPU reference render of the same plans and sources, the reference fed the same decoded source frames) and A1 (decoded audio vs the mixer's pass-2 output). The report carries the three digests; the T5/A1 suites (Task 17) gate them on generated content in CI and on real footage in validation.
15. **Verification in the worker, a check in the host** (spec §9.1 item 5): after `Mp4Writer::finish` the worker reopens `out/<name>.mp4` with `fin-container`, checks the track count, codecs, the video frame count `N`, the presented audio samples, the edit lists and `colr` (BT.709/BT.709/BT.709, limited); decodes the first and last frames and compares them with the NV12 frames it sent (kept for that purpose): below T5 is the warning `EXPORT_QUALITY_LOW {frame, psnr, ssim}` (content noisier than the bitrate holds), never a failure; decodes the whole audio track and measures it (A1 against the pass-2 measurement: more than 0.1 LU apart is `ENCODE_FAILED {reason: verify, what: loudness}`). A structural mismatch is `ENCODE_FAILED {reason: verify, what}`. In `onSucceeded`, `finisherd` re-demuxes the file through `fin-node` (`checkExportOutput`: tracks, codecs, frame and sample counts, duration, size against the report) before committing; a difference is `PLAN_MISMATCH {reason: exportReport}` (internal, never retried).
16. **Commit: the worker writes `out/`, `finisherd` writes the destination** (Owner question 4). The worker writes `out/export.mp4` through `fin-shm::create_output` (its only write, the 7C cold profile unchanged). `onSucceeded` (after the worker exited) checks the file through `fin_shm::checked_open` (no link, `nlink == 1`, size ≤ the template's cap: `bps × duration × 1.5 + 64 MiB`), then commits it with `commitJobOutput`: a rename when `out/` and the destination's directory are on one device, else a copy into an `O_EXCL` temporary beside the destination, `fsync`ed and renamed over it (`commit_output_copy`), then the directory `fsync`ed (arch §6.7 temp-then-rename). The destination is never opened by the worker and never granted to it.
17. **Destinations.** Default `workspace/shared/exports/<timeline>-<template>.mp4` (QA: `workspace/shared/qa/…`); `--out <file>` absolute or relative to the project folder, ending in `.mp4`. Refused (`EXPORT_DESTINATION`) by look's rules (moved to `apps/finisherd/src/media/destination.ts`, shared): inside `.finisher` (case-folded, every ancestor by `(dev, ino)`), `assets/`, or the server's data; a name with a separator, a control character or a reserved Windows name (`name`); an existing file unless `overwrite: true` (`exists`; Owner question 9); a directory that cannot be created or written (`notWritable`); free space below the size cap on the destination's volume or below twice the cap on the server-data volume (`space`, `media/space.ts`: `statfs`, `GetDiskFreeSpaceExW`). Naming `out` needs `project.write` (as `fin look --out`, 6A-2 review M1); the default destination needs `project.read` and `jobs.submit`.
18. **No resume in v1** (Owner question 3): `media.render` is not `resumable`; a worker crash, a `JOB_INTERRUPTED` restart or an `ENCODER_HUNG` fallback restarts from frame 0 (5C empties `out/` before each attempt), `maxAttempts` 2; `fin job pause` on an export answers that it is not resumable (5C finishes it as cancelled). Cancel is honoured within 2 s (between frames and between audio blocks); the destination is never touched by a cancelled or failed export. Chunked, resumable export is spec §9.4's later work.
19. **Hooks.** `PreRender` fires in the `media.render` RPC after preflight passed and before the job is submitted (blocking: a `block` refuses with `HOOK_BLOCKED`, a `context` reaches the session), payload `{projectId, timeline, branch, rev, range, template, purpose, destination (project-relative), dryRun: false}`; `PostRender` fires (observe-only) after `onSucceeded` committed the file, payload `{jobId, projectId, timeline, template, purpose, destination, bytes, frames, durationS, warnings: [code]}` (codes only, no paths outside the project). A dry run fires neither. `INERT_EVENTS` becomes empty.
20. **The export report** (spec §9.3, with deviations Task 23 records): `{file (project-relative), bytes, duration, frames, rate, size, range {from, to}, template {name, version}, purpose, video {codec, profile, level?, encoder, class, hw, bitrate}, audio {codec, encoder, rate, channels, bitrate, priming, loudness {target?, before: Measured, after: Measured, gainDb, limited}}, avOffsetSamples, verify {frames, samples, first {psnr, ssim}, last {psnr, ssim}}, digests {plan, render, mix}, warnings, renderVersion, audioVersion, textEngine, planSamples, rev, branch}`. `Measured` is `{integrated, range, truePeak, samplePeak}` as `fin-audio` gives it; numbers are JSON numbers in the result (the job result is not a journal payload). The report is the job's result (printed by `fin render`, kept by `fin job show`); no sidecar file is written into the project.
21. **Long calls.** `fin render` waits by default with progress on stderr (`frames done / total`, the encoder, ETA; `--json` prints only the final report on stdout), as a long call (no RPC deadline; the job's own `timeoutS` 12 h bounds it); `--no-wait` prints the job id for `fin wait`; Ctrl-C while waiting cancels the job (asked once: "cancel the export? y/N" when a terminal, else cancels).

## Review focus

1. **No proxy ever reaches an export, and every missing or moved original is listed** (owner answer 4). → Tasks 6, 7, 8, 10 (`render_never_reads_a_proxy`, `preflight_refuses_missing_original_with_proxy_present`).
2. **The policy holds:** no `gpu` encoder for `Export`/`QaRender`; no HEVC; no codec switch behind the user's back; Linux H.264 refused with the plugin and `av1-web` as fixes. → Tasks 3, 11, 20, 21.
3. **Sample-exact time:** frame `n` at `from + n/rate`, audio from `sample_at(from)`, no drift at 29.97 over an hour, priming cut exactly, A/V start ≤ ½ sample. → Tasks 9, 11, 17.
4. **The loudness contract:** two passes, `verify` after the limiter, the warning never a failure, A1 on the decoded file. → Tasks 9, 12, 17.
5. **T5 is the export's gate** (owner answer 1), against the CPU reference, with exact frame counts and ids. → Task 17.
6. **The sandbox story:** reads = originals and fonts; writes = `out/` only; the destination written by `finisherd` alone. → Tasks 13, 17.
7. **Failure modes are typed and leave nothing behind:** cancel, crash, hang, a full disk, a verify mismatch: no partial file at the destination. → Tasks 11, 12, 13.

## Frozen interfaces

```rust
// crates/fin-media/src/export
pub struct FormatTemplate { pub name: String, pub version: u32, pub title: String, pub container: Container /* Mp4 */,
    pub video: VideoSpec, pub audio: AudioSpec, pub loudness: Option<LoudnessTarget>, pub safe_zone: Option<String> }
pub struct VideoSpec { pub codec: VideoCodec /* H264 | Av1 */, pub profile: Profile, pub size: SizeRule, pub rc: RcRule, pub gop: GopRule, pub preset: Option<u8> }
pub enum SizeRule { Fixed { width: u32, height: u32 }, Timeline }
pub enum RcRule { Vbr { bps: u32 }, VbrPerPixel { bpp_milli: u32, min_bps: u32, max_bps: u32 } }
pub struct GopRule { pub seconds_milli: u32, pub closed: bool }
pub struct AudioSpec { pub codec: AudioCodec /* Aac | Opus */, pub bitrate: u32, pub channels: u16, pub rate: u32 }
pub struct LoudnessTarget { pub integrated: f64, pub true_peak: f64 }
pub mod template { pub fn parse(json: &str) -> Result<FormatTemplate, CoreError>; pub fn first_party() -> &'static [FormatTemplate]; pub fn find(name: &str) -> Option<&'static FormatTemplate>; }
pub mod fit { pub fn fit_inside(timeline: Size, frame: Size) -> Viewport; pub fn output_size(t: &FormatTemplate, timeline: Size) -> Result<Size, CoreError>;
              pub fn bitrate(t: &FormatTemplate, size: Size, rate: Rational) -> u32; pub fn h264_level(size: Size, rate: Rational, bps: u32) -> Result<H264Level, CoreError>; }
pub struct Viewport { pub frame: Size, pub x: u32, pub y: u32, pub width: u32, pub height: u32 }
pub mod choose { pub fn encoders(t: &FormatTemplate, caps: &CapsView, os: Os) -> Result<ExportEncoders, CoreError>; } // EXPORT_TEMPLATE_UNSUPPORTED
pub enum CapsView<'a> { V2(&'a MediaCapabilities), Static /* v1 answer or none: the build's tables */ }
pub mod severity { pub enum Severity { Refuse, Warn } pub fn of(code: &str) -> Severity; }
pub mod preflight { pub fn check(f: &PreflightFacts) -> PreflightReport; }
pub struct PreflightReport { pub refusals: Vec<CoreError>, pub warnings: Vec<CoreError> }
// crates/fin-media/src/jobs/render.rs
pub enum RenderPurpose { Export, QaRender }
pub struct RenderParams { pub project_id: String, pub branch: String, pub rev: u64, pub timeline: String, pub from: Rational, pub to: Rational,
    pub template: FormatTemplate /* resolved, copied in */, pub purpose: RenderPurpose, pub out_name: String /* export.mp4 */ }
pub struct RenderResult { pub report: ExportReport }
// crates/fin-media/src/quality.rs
pub fn psnr_rgb(a: &[u8], b: &[u8]) -> f64; pub fn ssim_luma(a: &[u8], b: &[u8], width: u32) -> f64; pub fn psnr_nv12(a: &Nv12Frame, b: &Nv12Frame) -> f64;
// crates/fin-core/src/eval/range.rs
pub fn references(p: &Project, timeline: &str, from: Rational, to: Rational) -> Result<RangeRefs, CoreError>;
pub struct RangeRefs { pub assets: BTreeSet<String>, pub fonts: BTreeSet<String>, pub unmeasured: Vec<(String /* item */, String /* key */)>, pub items: Vec<RangeItem> }
pub struct RangeItem { pub item: String, pub kind: ItemKind, pub assets: Vec<String> }
// crates/fin-workers/src/media
pub enum SourceMode { Look, Render }   // Render: originals only, never a proxy; every skip goes through export::severity
```

```ts
// packages/contracts/src/render.ts
media.render { projectId, timeline?, branch, from?, to?, template, purpose?: "export" | "qaRender", out?, overwrite?, dryRun?, wait? }
  → { job } | { preflight: PreflightReport } | RenderResult
```

---

## Batch A: foundations

### Task 1: Tracker, modules, gates and the call-site rows — tier: sonnet — A

**Depends on:** nothing.

**Files:**
- Modify: `TASKS.md` (the 6E section: this plan's path, batches, every task unticked, the merge points of Coordination), `crates/fin-media/src/lib.rs` (`pub mod export; pub mod quality;` with module docs), `crates/fin-media/src/jobs/mod.rs` (`pub mod render;` stub), `scripts/check-encoder-call-sites.mjs` (allow `open_encoder` in `crates/fin-workers/src/media/render_encode.rs` and `open_audio_encoder` in `render_audio.rs`, each naming `EncodePurpose::Export` or `QaRender`; refuse `EncodePurpose::Proxy` in any `render_*.rs`), `scripts/check-eval-floats.mjs` (render rules for `crates/fin-media/src/export/fit.rs` and `crates/fin-core/src/eval/range.rs`).
- Create: `crates/fin-media/src/export/mod.rs` (empty submodules with their docs), `crates/fin-media/src/jobs/render.rs` (module docs only; Task 6 fills it), `crates/fin-media/src/quality.rs` (moved `psnr_rgb`, `ssim_luma` from `crates/fin-workers/tests/media_support/mod.rs`, which re-exports them; plus `psnr_nv12`).

**Failing tests first:** `scripts/check-encoder-call-sites.test.mjs` cases `render_encode_may_open_for_export`, `render_may_not_open_for_proxy` (a fixture `render_encode.rs` naming `EncodePurpose::Proxy` is refused), `export_call_outside_listed_files_refused`; `crates/fin-media/tests/quality.rs` `psnr_equal_is_infinite`, `ssim_matches_the_test_support` (the moved functions give the old values on a fixed pair), `psnr_nv12_hand_computed`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media -p fin-workers`, `rtk node scripts/gates.mjs`, `rtk pnpm test -- scripts` → PASS. **Commit** `chore(media): 6E modules, gates and tracker`.

### Task 2: Format templates as data; the severity table — tier: sonnet — A (parallel with 3 after its types)

**Depends on:** Task 1.

**Files:**
- Create: `crates/fin-media/src/export/template.rs` (the types of Frozen interfaces with `JsonSchema`, `parse` with `deny_unknown_fields`, validation: name `[a-z0-9][a-z0-9-]{0,63}`, version ≥ 1, H.264 profiles `high|main|baseline`, AV1 `main`, even fixed sizes 64…8192, bitrate 100 kb/s … 400 Mb/s, GOP 0.1…10 s, AAC 32…512 kb/s, Opus 6…510 kb/s, `channels: 2`, `rate: 48000`, loudness −40…0 LUFS and −9…0 dBTP; **HEVC is refused as `EXPORT_TEMPLATE_UNSUPPORTED {reason: hevcBuiltIn}` at parse**, owner decision 9), `export/templates/{social-9x16-1080p,master-16x9-1080p,master-16x9-2160p,av1-web}.json` and `export/templates/test-av1-aac.json` (behind `testing`, Decision 4), `export/severity.rs` (Decision 11), `crates/fin-media/tests/export_templates.rs`.
- Modify: `crates/fin-store/examples/export_schema.rs` (`FormatTemplate`), `@finisher/core-types` (regenerate).

**Failing tests first:** `first_party_parse_and_validate` (each JSON parses; the table of Decision 3 holds field by field); `no_hevc_template` (a template naming `hevc` is refused with `hevcBuiltIn`); `unknown_field_refused`; `bounds_refused` (one case per bound); `test_template_only_with_testing` (not in `first_party()` without the feature); `severity_table` (every code of Decision 11 in its class; an unknown code refuses; `drawn: true` `MATTE_MISSING` refuses).

- [ ] Tests → FAIL; implement; regenerate types; `rtk cargo test -p fin-media --features testing`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): export format templates as data and the export severity table`.

### Task 3: Sizes, levels and the export encoder choice — tier: opus — A

**Depends on:** Task 2.

**Files:** Create `crates/fin-media/src/export/{fit.rs, choose.rs}`, `crates/fin-media/tests/export_choose.rs`. Modify `crates/fin-media/src/backend.rs` only to add `BackendEntry::has_code_on(os)` if the static tables lack it (re-count first; 235 lines).

**Behaviour:** Decisions 3, 5, 7. `fit_inside` and `output_size` in integer maths (even sizes, centred, `x`/`y` even); `bitrate` (`VbrPerPixel`: `bpp × w × h × rate`, clamped); `h264_level` from Table A-1 (MaxFS in macroblocks, MaxMBPS, MaxBR for High at `cpbBrVclFactor` 1250); `choose::encoders` over a v2 answer's encoder rows filtered by `encoder_allowed(class, codec, Export|QaRender)` and `audio_encoder_allowed`, or over the static tables (`CapsView::Static`), with guidance: H.264 → `codecPlugin` plus the `av1-web` offer; AAC on macOS/Windows before 6C Tasks 15–16 → `laterBatch` 6C; Windows N (a v2 answer with `mediaFeaturePack` guidance) → that fix.

**Failing tests first:** `fit_same_aspect_no_bars`, `fit_16x9_into_9x16_letterboxed` (1920×1080 → 1080×608 at y 656), `fit_odd_rounded_to_even`, `timeline_size_even_down`, `av1_too_small_refused`; `bitrate_per_pixel_clamped`; `h264_level_table` (1080×1920@30 12 Mb/s → 4.0; @60 → 4.2; 3840×2160@30 45 Mb/s → 5.1; 7680×4320@60 → `EXPORT_TEMPLATE_UNSUPPORTED {reason: level}`); `linux_static_h264_refused_with_plugin_fix` (`missing: [{codec: h264, direction: encode}]`, fix names the codec plugin and `av1-web`); `static_av1_opus_supported_everywhere`; `static_aac_linux_only` (`test-av1-aac` on `Os::Linux` ok, on macOS `laterBatch` 6C); `gpu_encoder_never_chosen_for_export` (a v2 answer listing a `gpu` H.264 encoder first and an `os` one second: the `os` one only; with the `gpu` one alone: refused `gpuForDistributed`); `qa_render_follows_export` (same results for `QaRender`); `v2_answer_without_ms_mft_n_edition` (the Media Feature Pack fix).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media` → PASS. **Commit** `feat(media): export sizes, H.264 levels and the export encoder choice`.

### Task 4: SVT-AV1 at a target bitrate — tier: opus — A (parallel with 2–3)

**Depends on:** Task 1.

**Files:** Modify `crates/fin-codecs/src/av1/{backends.rs, svt.rs}` (`Av1EncoderConfig.rc: Av1Rc {Crf(u8), Vbr {kbps}}`; `RateControl::Vbr {bps}` maps to SVT-AV1's `rc` 1 and `tbr` in kb/s, one pass, `RateControl::Cqp` still refused), `crates/fin-codecs/tests/av1.rs` (new cases). No shim change (parameters go by name through `fin_svt_param`; if v4.3.0 refuses a name, the test shows it and the shim is not touched without a re-plan).

**Failing tests first:** `svt_vbr_hits_target_within_15_percent` (10 s of the frame-id pattern with motion at 1920×1080, 6 Mb/s: the muxed size over the duration within ±15 %); `svt_vbr_round_trip_t5` (decoded with dav1d: PSNR ≥ 38 dB, SSIM ≥ 0.97, frame count and ids exact at 6 Mb/s); `svt_vbr_gop_closed` (sync samples every `keyint`); `svt_crf_unchanged` (6B-1's proxy encode at CRF 32 gives the same packets as before: the pinned `encode.json` hash on this machine class); `svt_threads_output_recorded` (records whether `lp 1` and `lp 8` outputs are byte-equal, as information for Decision 14; asserts only that both decode within T5).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-codecs --features testing --test av1` → PASS. **Commit** `feat(codecs): SVT-AV1 at a target bitrate for exports`.

## Batch B: the range, the job's inputs and preflight

### Task 5: `eval::range::references` — tier: opus — B (runs now, beside Batch A)

**Depends on:** nothing.

**Files:** Create `crates/fin-core/src/eval/range.rs`, `crates/fin-core/tests/eval_range.rs`. Modify `crates/fin-core/src/eval/mod.rs` (export; re-count first).

**Behaviour:** Decision 8. An interval walk over the timeline's tracks: every item whose span (with transition handles, as eval resolves them) intersects `[from, to)`, recursing into nested timelines at their mapped source range (depth ≤ `MAX_NESTING`, cycles impossible by construction but guarded), collecting: clip and image assets; effect assets (`lut.asset`, any `PlanValue` naming an asset, as `inputs.rs` `value_asset` does); graphic assets; **`mask.matte` when it names an asset** (before or after 6D Task 4); caption fonts (the block's resolved style fonts) and the `(item, key)` of every caption block in the range without a layout (`unmeasured`). Exact rationals only; no frame is evaluated.

**Failing tests first:** `references_equal_exhaustive_eval_on_corpus` (for every 4C eval corpus project and three ranges each, `references().assets` equals the union of `inputs::referenced_assets`-style collection over `eval_frame` at every frame of the range; the test samples every frame at the timeline rate); `references_include_between_samples` (an asset whose only item lies between two 10 s samples is listed); `references_through_nested_offset`; `references_transition_handles` (an outgoing item's handle past its out point is in range); `references_collect_mask_matte`; `references_unmeasured_caption_keys`; `references_empty_range_refused` (`INVALID_RANGE`); wasm32: `rtk cargo test -p fin-core --target wasm32-wasip1 --test eval_range`.

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-core` and the wasm32 run → PASS. **Commit** `feat(core): the assets, fonts and captions a range reaches`.

### Task 6: Render job types and the range arithmetic — tier: opus — B

**Depends on:** Tasks 2, 5.

**Files:** Create `crates/fin-media/src/jobs/render.rs` (`RenderParams`, `RenderPurpose`, `RenderResult`, `ExportReport` of Decision 20, `RenderRange {frames: N, first_sample, samples}` with `RenderRange::of(from, to, rate)`), `crates/fin-media/tests/render_types.rs`. Modify `crates/fin-media/src/jobs/mod.rs`, `export_schema.rs`, `@finisher/core-types`.

**Failing tests first:** `frames_ceil_exact` (`[0, 10)` at 30000/1001 → 300 frames; `[1/3, 2)` at 24 → 40); `audio_samples_from_rationals` (29.97 fps over one hour: `sample_at(to) − sample_at(from)` equals the exact rounding, no accumulated drift; start offset ≤ ½ sample at every frame boundary of a 10 min range); `report_round_trips` (serde ↔ JSON Schema; optional fields absent when `None`); `params_carry_template_copy` (a job replays from `in/params.json` without the template table); `qa_purpose_maps_to_qa_render`.

- [ ] Tests → FAIL; implement; regenerate types; `rtk cargo test -p fin-media` → PASS. **Commit** `feat(media): media.render params, the export report and range arithmetic`.

### Task 7: `prepareRenderJob` and the preflight facts — tier: opus — B

**Depends on:** Tasks 5, 6.

**Files:** Create `crates/fin-node/src/media/render.rs` (napi `Engine.prepareRenderJob(branch, timeline, from, to, inputDir, {fontCache, paramsJson}) → {rev, planSamples, audioPlan, sources, facts}`: snapshot at the head it reads, the manifest from `references` (**never** `with_proxies`), plan samples at frames `0`, `N − 1` and every 10 s of output, the audio plan hash, and `facts {originals: [{asset, state: ok|missing|link|cloudOnly|escapes|io, fingerprintMatches}], unmeasured, codecs: [{asset, codec, profile}]}` with the fast fingerprints computed on the libuv pool), `crates/fin-node/tests/render_prepare.rs`. Modify `crates/fin-node/src/media/{mod.rs, inputs.rs}` (`build_manifest_for(assets: &BTreeSet<String>, …)` beside the plan-driven one; re-count `mod.rs` first).

**Failing tests first:** `render_manifest_has_no_proxies` (a project whose asset has a `1080` proxy committed in the cache: the render manifest's `proxies` is empty for every asset); `render_manifest_covers_range` (Task 5's between-samples asset is listed); `plan_samples_first_last_every_10s` (a 25 s range at 30 fps → frames 0, 300, 600, 749); `audio_plan_hash_written`; `fingerprint_mismatch_reported` (a file touched after add: `fingerprintMatches: false`); `missing_original_reported_not_dropped` (`state: missing`, the asset still in the manifest with `original: null`); `sources_are_originals_and_fonts_only` (no cache path); `large_project_prepare_time` (a 2 h timeline with 2,000 items prepares in < 2 s, debug: the walk is not per frame).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-node` → PASS. **Commit** `feat(node): render job inputs over a whole range, originals only`.

### Task 8: Preflight, destinations and free space — tier: opus — B

**Depends on:** Tasks 3, 7.

**Files:** Create `crates/fin-media/src/export/preflight.rs` (Decision 9: `PreflightFacts` (serde, filled by `finisherd` from Task 7's facts and its own checks) → `PreflightReport`), `apps/finisherd/src/media/destination.ts` (moved from `media.look.ts`: `lookDestination` unchanged in behaviour, plus `exportDestination(projectDir, out, purpose, name, overwrite, protect)` of Decision 17), `apps/finisherd/src/media/space.ts` (`freeBytes(dir)`), `apps/finisherd/src/media/preflight.ts` (gathers the facts: the template from `fin-node`'s `templateFind` napi, the cached capability answer (`media/caps.ts`), Task 7's facts, the destination, free space; calls the napi `exportPreflight(factsJson)` that wraps `preflight::check`), `crates/fin-media/tests/export_preflight.rs`, `apps/finisherd/test/media-render-preflight.test.ts`. Modify `apps/finisherd/src/jobs/kinds/media.look.ts` (imports `lookDestination` from `media/destination.ts`; behaviour and tests unchanged), `crates/fin-node/src/media/render.rs` (napi `exportPreflight`, `templateFind`, `templateList`).

**Failing tests first (Rust):** `preflight_collects_all_refusals_in_order` (a template unsupported here, two missing originals, one changed, an unmeasured caption: four refusals, each listing its assets or items, in Decision 9's order); `preflight_refuses_missing_original_with_proxy_present` (facts say a proxy exists and the original is missing: `ORIGINALS_MISSING {assets: [{asset, reason: missing}]}`; owner answer 4); `preflight_changed_is_asset_changed`; `preflight_undecodable_source` (H.264 source on Linux: `CODEC_UNAVAILABLE {asset, codec: h264, direction: decode}`); `preflight_aspect_warning`; `preflight_ok_is_empty`. **(TS):** `export_destination_default_name`; `export_destination_refuses_finisher_assets_serverdata` (each by `(dev, ino)`, case-folded `.Finisher`); `export_destination_exists_without_overwrite`; `export_destination_bad_name` (`a/b`, `CON`, a control character); `export_destination_out_needs_project_write`; `free_space_refused` (a `space.ts` stub reporting less than the cap); `look_destination_unchanged` (6A-2's look destination tests pass against the moved module).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-media -p fin-node`, `rtk pnpm test` → PASS. **Commit** `feat(media): export preflight: templates, originals, captions, layers, destinations`.

## Batch C: the worker

### Task 9: Export audio: two passes, loudness, encode — tier: opus — C (parallel with 10)

**Depends on:** Tasks 2, 6.

**Files:** Create `crates/fin-workers/src/media/mix_sources.rs` (the per-asset decoder pool of `listen.rs` moved, its behaviour and `listen`'s tests unchanged; `Mode {Listen (pcm48 entries or originals), Render (originals only)}`), `crates/fin-workers/src/media/render_audio.rs` (Decision 12: `export_audio(plan, range, template, sources, out, ctl) -> AudioOut {packets: AudioPackets, track: AudioTrackConfig, loudness, mix_digest, warnings}`), `crates/fin-workers/tests/media_render_audio.rs`. Modify `crates/fin-workers/src/media/listen.rs` (uses `mix_sources.rs`; 581 lines → shrinks), `scripts/check-encoder-call-sites.mjs` (the row of Task 1 now matches a real call).

**Failing tests first:** `two_passes_bit_identical_mix` (pass 1 and pass 2 before the gain give the same samples: digest equal); `gain_and_limiter_then_verify` (a −23 LUFS programme to −14: after-measurement within ±0.1 LU of −14, true peak ≤ −1 dBTP; `verify` returns `None`); `unreachable_is_warning` (a full-scale square wave to −14 / −1 dBTP: `LOUDNESS_TARGET_UNREACHABLE` in the warnings, the job succeeds); `silence_reported_no_gain`; `no_loudness_template_measures_only` (`master-*`: gain 0, limiter off, before = after); `no_audio_items_writes_silent_track` (presented samples = the range's); `opus_export_priming_exact` and `aac_linux_export_priming_exact` (mux, demux, decode: sample 0 of the decoded track is the mix's sample `sample_at(from)`, length exact, for lengths that are and are not codec-frame multiples); `render_mode_reads_no_cache` (a `pcm48` entry in the manifest is ignored, the original decoded; with the original gone the job fails `ORIGINALS_MISSING`); `audio_block_boundaries_rational` (29.97 fps range of 10 min: block starts equal `sample_at` of their rational times); `cancel_between_blocks_within_2s`; `undecodable_audio_refuses` (an asset whose audio cannot be decoded in an export fails with `CODEC_UNAVAILABLE`, unlike listen's skip).

- [ ] Tests → FAIL; implement; `rtk cargo test -p fin-workers` (listen's suites included) → PASS. **Commit** `feat(media): export audio in two passes with loudness verification`.

### Task 10: Export video frames: originals only, frame fit, NV12 — tier: opus — C (parallel with 9)

**Depends on:** Tasks 3, 6; **6D Task 3 if merged** (else the clip-only `sources.rs`; Coordination).

**Files:** Create `crates/fin-workers/src/media/render_video.rs` (`RenderFrames`: for frame `n`, `eval_frame` at `from + n/rate`, the plan-sample check at sampled frames (`PLAN_MISMATCH`), the source provider in `SourceMode::Render`, every skip through `export::severity` (refuse: fail with the code and the items; warn: kept for the report), composite at the fitted viewport into the template frame (Decision 7), GPU NV12 conversion and double-buffered readback, the `renderDigest`), `crates/fin-workers/tests/media_render_video.rs`. Modify `crates/fin-workers/src/media/{sources.rs, open_cache.rs}` (or `pictures.rs` after 6D Task 3) only to take `SourceMode` (Render: no proxy path, A4's included; a manifest listing a proxy is `PLAN_MISMATCH {reason: proxyInRender}`; re-count `open_cache.rs` (557) first and move the mode switch into `sources.rs` if it would pass 600), `crates/fin-compositor/src/{gpu.rs, reference/mod.rs}` (a `viewport` on render: clear the frame target to opaque black, draw the plan into the viewport; the existing `render` is `render_into` with the full frame: **T0 hashes unchanged**; this is outside 6D's core-file order only if 6D's Task 20 has merged, else the controller sequences it after 6D's last core-file task).

**Failing tests first:** `render_never_reads_a_proxy` (a manifest whose asset lists a verified `1080` proxy and whose original is present: frames come from the original (frame ids of the original's pattern), no proxy file is opened; with the proxy listed the job fails `PLAN_MISMATCH {reason: proxyInRender}`); `missing_original_fails_not_skips` (`ORIGINALS_MISSING`, the job failed, nothing in `out/`); `frame_n_at_rational_time` (VFR source, a 30 fps range starting at 1/3 s: frame ids equal `frame_at` of `from + n/rate` for every `n`, ties to the earlier frame at exact midpoints); `plan_sample_mismatch_fails`; `skip_refuses_by_severity` (a layer of a kind the provider cannot draw: `LAYER_UNAVAILABLE {items}`; a `SOURCE_OUT_OF_RANGE` only warns); `viewport_letterbox_reference_and_gpu_t1` (16:9 timeline into 9:16 frame: bars exact black, picture within T1 of the reference); `existing_t0_unchanged` (the compositor's T0 corpus through `render_into` with the full frame); `render_digest_stable` (two runs on lavapipe: equal digests); `nv12_bt709_limited` (a grey ramp's NV12 values equal the reference's conversion).

- [ ] Tests → FAIL; implement; `FIN_GPU=software rtk cargo test -p fin-workers -p fin-compositor` → PASS. **Commit** `feat(media): export frames from originals into the template's frame`.

### Task 11: The export encode pipeline and the mux — tier: opus — C

**Depends on:** Tasks 4, 9, 10.

**Files:** Create `crates/fin-workers/src/media/mux_audio.rs` (`AudioMux` moved from `encode_pipeline.rs`, no behaviour change: proxy tests and the pinned video-only bytes unchanged), `crates/fin-workers/src/media/render_encode.rs` (the export `EncoderConfig` from the template (`Vbr {bps}`, `Gop {key_every_frames: round(seconds × rate), closed: true}`, `preset`, threads = available parallelism, colour BT.709 limited, purpose `Export`/`QaRender`), `open_encoder`, the mux with `moov` first (reserve from `N` and the audio packet count; `Mp4Writer` moves the media forward if it overflows), the audio interleave, the in-order check, `ENCODER_HUNG` `Restart` → re-render from frame 0 with the next candidate (`fell_back` in the report)), `crates/fin-workers/src/media/render_pipeline.rs` (Decision 13: the two threads, a bounded channel of 4, cancel and progress, the first and last NV12 frames kept for verification), `crates/fin-workers/tests/media_render_encode.rs`. Modify `crates/fin-workers/src/media/encode_pipeline.rs` (uses `mux_audio.rs`), `scripts/check-encoder-call-sites.mjs`.

**Failing tests first:** `export_av1_opus_mp4_structure` (`ftyp` then `moov` before `mdat`; two tracks; `colr` nclx 1/1/1 limited; video `N` samples at `rate`; audio edit list = priming, presented = range samples); `moov_reserve_overflow_moves_media` (a forced small reserve: the file still has `moov` first and demuxes equal); `interleave_by_time` (audio packets never more than one video frame ahead or behind in file order); `hang_restarts_from_zero_with_next_candidate` (a fake hung `os` encoder then SVT-AV1: the output has `N` frames, all from SVT-AV1, frame ids exact; `fell_back` recorded); `hang_without_candidate_fails_encoder_hung`; `gpu_candidate_never_opened_for_export` (a fake `gpu` encoder listed first is not opened; with it alone `CODEC_UNAVAILABLE {reason: gpuForDistributed}`); `reordered_packet_fails` (a fake encoder emitting B-frame order: `ENCODE_FAILED`); `pipeline_memory_bounded` (a fake slow encoder: at most 4 frames queued, RSS growth bounded over 600 frames); `cancel_within_2s` (cancel mid-render: `JOB_CANCELLED` within 2 s, the render and encode threads joined); `progress_throttled` (progress at most every 250 ms, `done/total` monotonic); `proxy_pipeline_unchanged` (6B-1's `encode_pipeline_tests` and the pinned video-only BLAKE3 pass).

- [ ] Tests → FAIL; implement; `FIN_GPU=software rtk cargo test -p fin-workers --features test-hooks` → PASS. **Commit** `feat(media): the export encode pipeline: two threads, policy-checked encoders, MP4 with moov first`.

### Task 12: Verification, the report and the `media.render` worker kind — tier: opus — C

**Depends on:** Task 11.

**Files:** Create `crates/fin-workers/src/media/render_verify.rs` (Decision 15), `crates/fin-workers/src/media/render.rs` (the kind: params, manifest checks, audio then video, verify, the report of Decision 20 as the result; output `out/export.mp4` through `create_output`), `crates/fin-workers/tests/media_render.rs`. Modify `crates/fin-workers/src/media/mod.rs` (`KINDS` gains `media.render` v1; dispatch), `crates/fin-workers/src/media/replay.rs` (`--replay` of a render job directory).

**Failing tests first:** `render_end_to_end_av1_web` (a 6 s project of two clips, a dissolve and a WAV: report fields filled, `frames` = `N`, `samples` = range, encoder `svt-av1`/`libopus`, classes `software`, `avOffsetSamples ≤ 0.5`); `verify_counts_and_tags`; `verify_quality_low_warns` (a per-pixel-noise clip at 2 Mb/s: `EXPORT_QUALITY_LOW` in warnings, success); `verify_structural_mismatch_fails` (a test hook dropping the last video packet: `ENCODE_FAILED {reason: verify, what: frames}`); `verify_loudness_a1` (decoded audio within 0.1 LU of the pass-2 measurement); `replay_reproduces_digests` (`--replay` of the job directory gives equal `render` and `mix` digests); `qa_render_purpose` (`purpose: qaRender` opens with `QaRender`, report says so); `worker_writes_only_out` (on Linux under `FIN_REQUIRE_LANDLOCK=1` with the cold profile: the job succeeds and an attempt by a test hook to create a file beside the destination is denied).

- [ ] Tests → FAIL; implement; `FIN_GPU=software rtk cargo test -p fin-workers --features test-hooks` → PASS. **Commit** `feat(media): media.render verifies its file and answers the export report`.

## Batch D: the kind, RPC, hooks and CLI

### Task 13: The `media.render` kind in `finisherd` — tier: opus — D

**Depends on:** Tasks 8, 12.

**Files:** Create `apps/finisherd/src/jobs/kinds/media.render.ts` (cold, `normal`, `qos: normal`, resources `["gpu", "hwenc"]` when the chosen video encoder is hardware else `["gpu", "cpu"]`, memory `mediaBatchMemory(template frame)`, `timeoutS` 12 h, `stallS` 120, `maxAttempts` 2, not `resumable`, `dedupe` = `(project, branch, rev, timeline, from, to, template name and version, purpose, destination)`; `prepare` calls `prepareRenderJob` and writes `in/params.json`; `reads` = the sources it returned (canonical); `onSucceeded`: `checked_open` with the cap, `checkExportOutput` (Decision 15), commit to the destination (Decision 16), then answer the report with `file` project-relative), `crates/fin-node/src/media/export_check.rs` (napi `checkExportOutput(path, reportJson)`), `apps/finisherd/test/media-render-kind.test.ts`. Modify `apps/finisherd/src/jobs/kinds/media.look.ts` `registerMediaKinds` (registers it), `apps/finisherd/src/main.ts` (595 lines: one wiring line moved into `media/wiring.ts` first if it would pass 600).

**Failing tests first:** `render_kind_registered_cold_normal`; `render_reads_are_originals_and_fonts` (no cache path, no destination path in the grants); `render_commit_rename_same_device` and `render_commit_copy_cross_device` (a stub `devOf`: the copy path leaves no temporary behind and `fsync`s); `render_commit_refuses_link_or_oversize` (`SHM_REFUSED`); `render_report_mismatch_fails` (`PLAN_MISMATCH {reason: exportReport}`, destination untouched); `render_failed_or_cancelled_leaves_no_file`; `render_retry_restarts_from_zero` (a worker killed mid-render: the second attempt's `out/` starts empty, the result complete); `render_dedupe_coalesces_identical`; `render_full_disk_typed` (the copy fails with `ENOSPC`: `EXPORT_DESTINATION {reason: space}`, no partial file).

- [ ] Tests → FAIL; implement; `rtk pnpm test` → PASS. **Commit** `feat(media): the media.render job kind with checked commits to the destination`.

### Task 14: The `media.render` RPC and the render hooks — tier: sonnet — D

**Depends on:** Task 13.

**Files:** Create `packages/contracts/src/render.ts` (payload and success schemas), `apps/finisherd/src/media/render.ts` (resolve the timeline (default: the project's main timeline), the template (`templateFind`), the purpose; preflight (Task 8); a dry run answers `{preflight}`; else `PreRender` (blocking), submit through `JobEngine.submit`, wait or answer `{job}`; `PostRender` from the kind's success path), `apps/finisherd/test/media-render-rpc.test.ts`, `apps/finisherd/test/media-render-hooks.test.ts`. Modify `packages/contracts/src/media-rpcs.ts` (`media.render`), `packages/contracts/src/scopes.ts` (`media.render`: `project.read` + `jobs.submit`, plus `project.write` when `out` is named; `resolve: BRANCH`), `apps/finisherd/src/handlers.ts` (one line; 558), `apps/finisherd/src/hooks/{jobs.ts, config.ts}` (`INERT_EVENTS` empty, no `inert` marker; module docs).

**Failing tests first:** `render_rpc_dry_run_answers_preflight` (nothing submitted, no hook fired); `render_rpc_refusals_typed` (each code of Decision 9 over the wire, with its list); `render_rpc_out_needs_project_write`; `render_rpc_waits_and_answers_report`; `render_rpc_no_wait_answers_job`; `pre_render_block_refuses` (a project hook answering `block`: `HOOK_BLOCKED`, no job); `pre_render_context_reaches_session`; `post_render_observes_commit` (payload fields of Decision 19, codes only, `destination` project-relative); `render_hooks_not_inert` (`hooks list` shows no `inert` for `PreRender`/`PostRender`); `scopes_parity` (the contracts' scope table test).

- [ ] Tests → FAIL; implement; regenerate types; `rtk pnpm test`, `rtk node scripts/gates.mjs` → PASS. **Commit** `feat(media): media.render RPC with preflight, dry runs and the PreRender/PostRender hooks`.

### Task 15: `fin render` — tier: sonnet — D

**Depends on:** Task 14.

**Files:** Create `crates/fin/src/commands/render.rs` (`fin render [--timeline <id>] [--template <name>] [--from <t>] [--to <t>] [--out <file>] [--overwrite] [--qa] [--check] [--json] [--no-wait]`; `--template` defaults to `social-9x16-1080p` for a 9:16 timeline, `master-16x9-1080p` otherwise, and `fin render --list-templates` lists them with whether each is supported here (from `--check`'s template step); progress on stderr; the report printed as text (or JSON); Ctrl-C cancels per Decision 21), `crates/fin/tests/cli_render.rs`. Modify `crates/fin/src/commands/mod.rs`, `crates/fin/src/registry_rpcs.rs` (`render` → `media.render`), the `fin schema` command table if commands are listed there.

**Failing tests first:** `render_check_prints_refusals` (exit 3 for `ORIGINALS_MISSING`, the assets listed one per line); `render_list_templates_marks_unsupported` (on Linux the H.264 ones say "needs the codec plugin; try av1-web"); `render_json_is_report_only`; `render_no_wait_prints_job`; `render_progress_on_stderr`; `render_default_template_by_aspect`; `render_interrupt_cancels` (SIGINT while waiting: the job is cancelled, exit 130, no file).

- [ ] Tests → FAIL; implement; `FIN_REQUIRE_SERVER=1 rtk cargo test -p fin --test cli_render` → PASS. **Commit** `feat(fin): fin render`.

## Batch E: diagnostics, the T5/A1 suites, e2e

### Task 16: Diagnostics and exit codes — tier: sonnet — E

**Depends on:** Task 15; **A6** if landed (Coordination).

**Files:** Modify `crates/fin-core/src/events/payloads/media.rs` (`JobMedia.encoder: Option<Name>` from `MEDIA_BACKENDS` if A6 has not landed; `#[serde(skip_serializing_if = "Option::is_none")]`), `crates/fin-workers/src/media/diag.rs` (`media.render`'s `job.done.media`: `codec`/`backend` the first source decoded, **`encoder` the video encoder**, `hw`, `resolution` of the template frame, `frames` = `N`, `rtFactorMilli` = output seconds over wall seconds of the whole job, `cacheHit` false, `copyPath`; `render.stats` rows for `decode`, `composite`, `readback`, `encode` (video encoder), `decodeAudio`, `mix`, `encodeAudio`), `apps/finisherd/src/jobs/kinds/media.render.ts` (`journal` through `mediaJournal`), `crates/fin/src/output_codes_media.rs` (created by 6D or here: `ORIGINALS_MISSING` 3, `ASSET_CHANGED` 3, `CAPTIONS_UNMEASURED` 3, `MATTE_MISSING` 3, `LUT_INVALID` 3, `TEMPLATE_INVALID` 3, `LAYER_UNAVAILABLE` 3, `EXPORT_TEMPLATE_UNSUPPORTED` 5, `CODEC_UNAVAILABLE` 5 (exists), `EXPORT_DESTINATION` 3 (exists)), `apps/finisherd/src/console/exit-codes.ts`, `@finisher/core-types`.

**Failing tests first:** `job_done_media_render_has_encoder` (the journal entry of a render names `svt-av1`); `job_done_media_without_encoder_unchanged` (a `media.proxy` entry's bytes are unchanged: the field is absent); `render_stats_export_phases`; `journal_has_no_path` (the leak grep over the journal after a render with a destination outside the default); `exit_code_parity` (fin's and finisherd's tables equal, every new row).

- [ ] Tests → FAIL; implement; regenerate types; `rtk cargo test -p fin-core -p fin-workers -p fin`, `rtk pnpm test` → PASS. **Commit** `feat(media): export diagnostics with the encoder field; export exit codes`.

### Task 17: The T5 and A1 suites — tier: opus — E

**Depends on:** Task 12.

**Files:** Create `crates/fin-workers/tests/media_render_t5.rs` (T5: every exported frame decoded with dav1d against the CPU reference render (`fin-compositor::reference` through the same plans, the reference fed the same decoded source frames by a test provider over the originals), at the template bitrate, PSNR ≥ 38 dB and SSIM ≥ 0.97 per frame, frame count and frame ids exact), `crates/fin-workers/tests/media_render_a1.rs` (A1: decoded audio against the mixer's pass-2 output: integrated loudness ±0.1 LU, cross-correlation lag 0 over the whole range, A/V start offset by flash/beep pairs ≤ 1 ms at the start, middle and end of a 10 min range and across a 29.97 fps hour (debug-skipped unless `FIN_LONG_TESTS=1`, run in Task 22)), `crates/fin-media/src/testing/sync.rs` (flash/beep pair generators and detectors, behind `testing`).

**Failing tests first:** `t5_av1_web_cfr`, `t5_av1_web_vfr_rotated` (the look scenario's VFR clip tagged 90°), `t5_letterboxed` (a 16:9 timeline through `test-av1-aac`'s 1080 × 1920 frame), `t5_dissolve_and_blend`, `frame_ids_exact_across_range` (ids decoded from every frame equal the nearest-frame rule from `from + n/rate`); `a1_opus`, `a1_aac_linux`; `a1_lag_zero`; `av_start_offset_le_1ms` (flash frame index × frame duration vs beep onset in the decoded audio); `ntsc_hour_no_drift` (long); `mix_digest_equal_for_pcm_sources` (a WAV/FLAC-only project: the `mixDigest` equals a pinned value; recorded per OS in Task 22).

- [ ] Tests → FAIL; implement; `FIN_GPU=software rtk cargo test -p fin-workers --features testing --test media_render_t5 --test media_render_a1` → PASS. **Commit** `test(media): export T5 and A1 suites`.

### Task 18: The e2e `render` scenario and CI — tier: sonnet — E

**Depends on:** Tasks 16, 17.

**Files:** Create `scripts/e2e/render.mjs`, `scripts/e2e/render-lib.mjs` (+ `render-lib.test.mjs` under `pnpm test:gates`), `scripts/e2e/render-golden/{plans.json, report.json}` (`E2E_RENDER_BLESS=1` rewrites them, refused under CI): `fin project create`; generated AV1 clips (CFR, VFR rotated 90°) with flash frames, a WAV with beeps aligned to them, a dissolve, an overlay with `multiply`; `fin render --check` with every original present (clean) → `fin render --template av1-web --json` → the report against the golden (fields, frames, samples, encoders, `avOffsetSamples`, plan samples equal `plans.json`; numbers within tolerances); the file decoded by `fin-workers`' `reference_render` example and a `t5` helper: T5 per frame and frame ids; A/V offset ≤ 1 ms; `fin media proxy` of a clip, then the clip's original moved away: `fin render --check` and `fin render` refuse `ORIGINALS_MISSING` listing it (exit 3) **while `fin look` still draws** (A4, once landed; else the look reports the skip); the original restored and touched: `ASSET_CHANGED`; `fin render --template social-9x16-1080p` on Linux: `EXPORT_TEMPLATE_UNSUPPORTED` naming the codec plugin and `av1-web` (on macOS and Windows the same until Batch G; `FIN_REQUIRE_PLATFORM_CODECS=1` there turns on Batch G's rows); a long render cancelled with `fin job cancel`: no file at the destination; `--out` into `.finisher/` refused; a `PreRender` project hook that blocks (trusted hooks file): `HOOK_BLOCKED`; the journal's `job.done` with `media.encoder` and the leak grep. Modify `scripts/e2e.mjs` (register `render`), `.github/workflows/ci.yml` (no new runner setup: lavapipe and cmake/nasm exist; actions pinned to SHAs).

**Failing tests first:** the scenario run before the goldens exist fails; `render-lib.test.mjs` cases for the report comparison and the offset detector on canned inputs.

- [ ] Tests → FAIL; bless; `rtk pnpm e2e render`, then the full set → PASS. **Commit** `test(e2e): the render scenario`.

## Batch F: 6D layers in export

### Task 19: Export of 6D's layers; the reel — tier: opus — F

**Depends on:** Task 18; **6D Batches A–F merged** (Tasks 2–24), **6D Task 25** for the e2e half.

**Files:** Modify `crates/fin-workers/src/media/render_video.rs` (the `Pictures` provider in `SourceMode::Render`: images, SVG, Lottie, captions, mattes, groups and adjustment layers through 6D's modules; Lottie in the render worker, spec §11.1), `apps/finisherd/src/media/preflight.ts` (6D Task 24's template-check verdicts: a `lottieTemplate` in range without a passing verdict runs the check first (≈ 1 s) and a failing one refuses `TEMPLATE_INVALID {asset, reason}`), `crates/fin-media/src/export/severity.rs` (only if 6D emits a code the table lacks), `crates/fin-workers/tests/media_render_layers.rs`, `scripts/e2e/render.mjs` (renders 6D's `layers` project and the reel), `scripts/e2e/render-golden/*`.

**Failing tests first:** `severity_covers_every_6d_code` (every code 6D's `LookSkipped` can carry, from its code list, has a class); `t5_layers_corpus` (each 6D corpus project through `tests/common/corpus.rs`' provider: decoded export within T5 of the reference); `matte_missing_refuses_export` (drawn unmasked by `fin look`, refused by `fin render` with `MATTE_MISSING {item, matte}`); `matte_original_granted` (the matte's file is in the render's reads); `captions_unmeasured_refuses_with_keys`; `lut_invalid_refuses`; `lottie_crash_refuses_template_invalid` (a template that crashes the check); e2e: the `layers` project exported (T5 against the reference per frame, `skipped` empty) and the 30 s reel exported with captions and the Lottie graphic (frame ids of its clips exact, loudness −14 LUFS ±0.1 LU).

- [ ] Tests → FAIL; implement; `FIN_GPU=software rtk cargo test -p fin-workers`, `rtk pnpm e2e render reel layers` → PASS. **Commit** `feat(media): export renders every layer kind`.

## Batch G: OS H.264 export (hosts; not built blind)

### Task 20: H.264 export on macOS (VideoToolbox, AudioToolbox) — tier: opus (macOS arm64 host)

**Depends on:** Task 18; **6B-1 Tasks 4, 5, 8** (VideoToolbox decode and encode, the v2 capability answer); **6C Tasks 15, 17** (AudioToolbox AAC encode, the audio capability rows).

**Files:** Modify `crates/fin-workers/src/media/render_encode.rs` (VideoToolbox's `avcC`, level from Task 3 passed as `ProfileLevel`, `AverageBitRate` and `DataRateLimits` from the template, `MaxKeyFrameIntervalDuration` from the GOP; class `os`, `hw: true` → pool `hwenc`), `crates/fin-workers/src/media/render_audio.rs` (AudioToolbox priming from its `EncodedLength`, 2112 expected), `crates/fin-workers/tests/media_render_platform.rs` (macOS rows), `scripts/e2e/render.mjs` (H.264 rows on when the report names an H.264 export encoder).

**Failing tests first:** `t5_h264_videotoolbox_social` (12 Mb/s at 1080×1920: decoded with VideoToolbox, T5 against the reference, ids exact); `h264_level_signalled` (`avcC` level equals Task 3's); `aac_audiotoolbox_priming_exact`; `a1_aac_audiotoolbox`; `vt_hang_falls_back_none_left` (no second H.264 candidate on macOS: `ENCODER_HUNG`, never AV1); `social_export_from_portrait_iphone_fixture` (`FIN_MEDIA_FIXTURES`, `FIN_REQUIRE_MEDIA=1`: HEVC HLG source tone-mapped by the OS path, `toneMapped: os`, exported H.264 SDR BT.709).

- [ ] On the macOS host: tests → FAIL; implement; macOS tests with `FIN_REQUIRE_PLATFORM_CODECS=1`, Linux gates → PASS. **Commit** `feat(media): H.264 export through VideoToolbox`.

### Task 21: H.264 export on Windows 11 (Microsoft's H.264 MFT, MF AAC) — tier: opus (Windows 11 host)

**Depends on:** Task 18; **6B-1 Tasks 6, 7, 8**; **6C Tasks 16, 17**.

**Files:** as Task 20 for Media Foundation (`CLSID_MSH264EncoderMFT` only, never a hardware MFT; `CODECAPI_AVEncCommonRateControlMode` `UnconstrainedVBR`, `MeanBitRate`, `MPVGOPSize`, `BPictureCount 0`; class `os`, software → pool `cpu`), MF AAC priming, `crates/fin-workers/tests/media_render_platform.rs` (Windows rows).

**Failing tests first:** `t5_h264_ms_mft_social`, `t5_h264_ms_mft_master_2160p` (45 Mb/s), `hardware_mft_never_chosen_for_export` (on a host with an AMD/NVIDIA/Intel MFT present: the report names `mf-ms`), `n_edition_refused_with_feature_pack_fix` (a test hook hiding the MFT: preflight `EXPORT_TEMPLATE_UNSUPPORTED` with `mediaFeaturePack`), `aac_mf_priming_exact`, `a1_aac_mf`.

- [ ] On the Windows host: tests → FAIL; implement; Windows tests with `FIN_REQUIRE_PLATFORM_CODECS=1`, Linux gates → PASS. **Commit** `feat(media): H.264 export through Microsoft's H.264 encoder MFT`.

## Batch H: validation and docs

### Task 22: Performance and cross-platform validation (controller-run) — tier: opus (controller)

**Depends on:** Tasks 1–18 (19–21 rows as they land).

**Hosts:** macOS arm64 (an M1/M2 and an M3 or later), Windows 11 x64 with a discrete GPU (and an Intel iGPU machine), Linux x64 (kernel ≥ 6.2, Landlock on; the Intel iGPU host for the GPU rows, the no-GPU VM for lavapipe numbers), and the D31-minimum machine when available (spec §14). Results by role in `archive/sp6/6e-validation.md`; durable conclusions into the spec by Task 23.

- [ ] 1. `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e` (all scenarios) green on each OS, with `FIN_REQUIRE_PLATFORM_CODECS=1` on macOS and Windows once Batch G has landed (before it, the H.264 rows skip with a notice and are recorded as owed).
- [ ] 2. Spec §14 export rows, release builds, the 60 s reel with captions and one Lottie (after Batch F; before it, the 60 s `render` scenario project): **SVT-AV1 1080p30 ≥ 1.5× real time on the reference machines, ≥ 0.5× on the D31-minimum** (replace "provisional; measured in 6E" with the measurement); VideoToolbox 1080p30 ≥ 4× (≥ 1.5× on an 8 GB M1) and 2160p30 ≥ 1×; Microsoft's MFT 1080p30 ≥ 2× (≥ 1× D31-minimum; this is 6B-1 Task 21 row 4's measurement, taken here if 6B-1's has not). Per phase (`render.stats`): decode, composite, readback, encode, mix. A miss is profiled and either fixed (pipelining, preset) or recorded as an owner question, never waived silently. The lavapipe VM figure is informational.
- [ ] 3. Memory stays flat: a 30 min 1080p export's RSS over time on each OS (the bounded queue of Decision 13), within `mediaBatchMemory`.
- [ ] 4. T5 and A1 on real footage (`FIN_MEDIA_FIXTURES`, `FIN_REQUIRE_MEDIA=1`): an iPhone portrait HEVC HLG clip (macOS, Windows with the HEVC Video Extensions), a VFR screen recording, an edit-listed clip; per template on each OS that produces it; frame count exact, PSNR/SSIM distribution recorded, `EXPORT_QUALITY_LOW` occurrences counted.
- [ ] 5. A/V sync over a 1 h 29.97 fps export (`FIN_LONG_TESTS=1`): offset ≤ 1 ms at start, middle and end on each OS and audio codec.
- [ ] 6. Cross-OS decoding of exports: an `av1-web` file from each OS decodes within T5 on the other two (dav1d, VideoToolbox on M3+, MF's AV1 extension); an H.264 export from macOS and Windows decodes on the other OS's decoder within T5; the `mixDigest` of the PCM/FLAC project equal on all three OSes.
- [ ] 7. The worker profile: on the Landlock host as a non-elevated user, a render's grants (originals and fonts only) and the denial of any write outside `out/`; the Landlock-disabled host runs with the warning.
- [ ] 8. Destinations on each OS: a NAS (SMB) destination (copy commit), a destination on another local volume, a full volume (`EXPORT_DESTINATION {reason: space}`), Windows UNC and 8.3 spellings of `--out`, `finisherd` killed during the copy (no partial file at the destination; the temporary removed at the next start or left as `*.finisher-tmp` and reported).
- [ ] 9. Encoder fallbacks on real hardware: `ENCODER_HUNG` injected on VideoToolbox and Microsoft's MFT (test hook) refuses with no AV1 substitution; a Windows N edition (or the hidden-MFT hook) refused with the Media Feature Pack fix.
- [ ] 10. Platform acceptance by hand, recorded: a `social-9x16-1080p` export uploaded as a private draft to the owner's test accounts on the platforms the owner names (owner action; no credentials here), noting any re-encode or rejection; an `av1-web` export played in Chromium, Safari and Firefox.
- [ ] 11. CI: a green `ci.yml` run on all three OSes with the `render` scenario.

### Task 23: Spec as built, architecture pointer, notices and tracker — tier: sonnet — H

**Depends on:** Task 22 (its rows recorded as done or owed).

**Files:** Modify `docs/specs/2026-11-07-sub-project-6-media-engine-design.md` (the next revision at landing; status line; a new section "Sub-batch 6E as built" after 6D's, each Decision of this plan marked **As built**, **Partly built** (Batch G rows not yet run), **Deviation** or **Not yet built**; "As built (6E)" notes in §9.1 (audio first and mixed twice; inputs from the range walk; commit by copy or rename), §9.2 (the template table and the derived H.264 level; `test-av1-aac`), §9.3 (the report's shape: Decision 20 as a deviation), §13.2 (what is deterministic: Decision 14), §14 (the measured export rows), §15 (`job.done.media.encoder` for `media.render`), §17 (`EXPORT_ASPECT_FIT`, `EXPORT_QUALITY_LOW` warnings; `PLAN_MISMATCH` reasons `proxyInRender`, `exportReport`; the exit codes mapped), §19 (6E's real dependencies on 6B-1 Tasks 4–8 and 6C Tasks 15–17 for H.264); §26.7 answers 1, 4 and 6 marked applied), `docs/specs/2026-11-01-finisher-architecture-design.md` §27 (a pointer item for 6E; item 27's "inert until 6E" for `PreRender`/`PostRender` updated), `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` §9.1 (the render rows no longer inert), `THIRD_PARTY_NOTICES.md` (checked: nothing new), `TASKS.md` (6E ticked per task with commits, reviewers and residuals; the A6 line if Task 16 built it; counsel items 6.1 and 6.9 unchanged).

- [ ] Docs; three gates → PASS. **Commit** `docs: sub-project 6E as built`.

## Needs macOS or Windows (recorded, not built blind)

| Item | Host | Why it cannot be done here |
|---|---|---|
| H.264 export through VideoToolbox, AAC through AudioToolbox (Task 20) | macOS arm64 | OS encoders; 6B-1 Tasks 4–5, 8 and 6C Tasks 15, 17 first |
| H.264 export through Microsoft's H.264 MFT, AAC through Media Foundation (Task 21) | Windows 11 x64 | OS encoders; 6B-1 Tasks 6–8 and 6C Tasks 16–17 first; N-edition guidance |
| The export performance rows of spec §14 on reference and D31-minimum machines | macOS, Windows, Linux iGPU | hardware |
| T1 of the viewport pass on Metal, D3D12 (FXC) and WARP | macOS, Windows | adapters; every new shader path compiled by FXC |
| HDR sources tone-mapped by the OS path in an export (`toneMapped: os`) | macOS | 6B-1 Task 4 |
| Cross-OS decode of exports (Task 22 row 6) | all three | decoders per OS |

## Owner questions

Each has a recommended default (a); the plan uses it until the owner answers. Each default sits in one place that is easy to change (named).

1. **The first-party template table** (Decision 3: sizes, bitrates, GOPs, audio, loudness targets; masters not normalised).
   - **(a, recommended)** As Decision 3. Why: 12 Mb/s H.264 at 1080×1920 and AAC-LC 192 kb/s at −14 LUFS / −1 dBTP are the spec's numbers (§9.2) and sit inside what TikTok, Reels and Shorts accept; masters keep the programme's loudness because a master is re-processed downstream, and are measured so the report still says what they are. *Where:* `crates/fin-media/src/export/templates/*.json`.
   - (b) Normalise the masters too (for example −16 LUFS / −1 dBTP, a common streaming reference).
   - (c) You give per-platform templates (separate TikTok, Reels and Shorts files) instead of one `social` template.
2. **A timeline whose aspect differs from the template's.**
   - **(a, recommended)** Fit inside with black bars, centred, and the warning `EXPORT_ASPECT_FIT` (Decision 7). Why: it matches the base-box rule (`contain`, owner decision 4), never loses picture, and the agent sees the warning and can reframe (sub-project 8) or pick another template. *Where:* `export/fit.rs`.
   - (b) Refuse (`EXPORT_TEMPLATE_UNSUPPORTED {reason: aspect}`) so nothing letterboxed is ever exported by accident.
   - (c) Cover (crop to fill).
3. **Resuming an interrupted export.**
   - **(a, recommended)** No resume in v1: a crash, restart or encoder fallback starts again from frame 0; pause is refused for exports (Decision 18). Why: 5C empties `out/` before each attempt, a resumable MP4 needs muxer state and closed-GOP segments the encoders do not all guarantee identically (spec §9.4), and a 60 s reel re-renders in under a minute. *Where:* `media.render.ts` (`resumable`, `maxAttempts`).
   - (b) Segment checkpoints (closed GOPs every N seconds, a 5C directory kept across attempts, a muxer that resumes): a 5C change plus §9.4's work now.
4. **How the file reaches its destination.**
   - **(a, recommended)** The worker writes the job's `out/` (its only write); `finisherd` renames it into place on the same volume, else copies it beside the destination with `fsync` and renames (Decision 16). Why: no new write grant for a worker that parses untrusted media, and the destination (often a synced folder or a NAS) is touched once, atomically. Cost: one extra copy when server data and the project are on different volumes (about 100 MB for a 60 s 1080p export; several GB for a 2 h master).
   - (b) A staging directory beside the destination granted to the worker as a write, so the commit is always a rename (a new `KindSpec` write grant and a 7C profile change; the worker could then write next to the user's files).
5. **QA renders in 6E.**
   - **(a, recommended)** `media.render {purpose: qaRender}` (`fin render --qa`): the same pipeline under `EncodePurpose::QaRender` into `workspace/shared/qa/`; QA profiles and verdicts are sub-project 10's (Decision 1). Why: the policy already names the purpose and sub-project 10 needs a renderer that matches the export exactly.
   - (b) Leave QA renders entirely to sub-project 10.
6. **Format templates from content packs.**
   - **(a, recommended)** First-party templates only in 6E, behind a schema and a parser a content pack can use as is (`template::parse`); making `formatTemplates` consumable (a plugin host API bump, 8A's `consumable` table) comes when a pack needs it. Why: no consumer exists yet and it keeps 6E off sub-project 8's files. *Where:* `export/template.rs`.
   - (b) Make `formatTemplates` consumable in 6E (host API 1.x minor bump, `plugin.content.get {kind: formatTemplate}`, `fin render --template @pub/pack:name`).
7. **SVT-AV1 speed for `av1-web`.**
   - **(a, recommended)** Preset 8, every core, VBR (Decisions 3, 4). Why: §14 asks ≥ 1.5× real time at 1080p30 on reference machines; preset 8 is SVT-AV1's usual "fast enough for delivery" point; byte-identical output across thread counts is not needed because T5 is the export's gate. Task 22 measures it; a miss moves it to 9–10 or this question comes back. *Where:* `av1-web.json` (`preset`).
   - (b) Preset 6 (better quality per bit, about half the speed).
8. **`av1-web`'s audio.**
   - **(a, recommended)** Opus 160 kb/s stereo in MP4. Why: royalty-free like AV1, accepted by YouTube and every current browser; platforms that need AAC take a `social`/`master` template.
   - (b) AAC-LC 192 kb/s (wider player support, but AAC is the patent-pool codec this template exists to avoid, and it is Linux-only in Finisher's own code).
9. **An existing file at the destination.**
   - **(a, recommended)** Refuse (`EXPORT_DESTINATION {reason: exists}`) unless `--overwrite` (Decision 17). Why: an agent re-running an export must not silently replace a file a person may already have uploaded or edited.
   - (b) Add a suffix (`-2`, `-3`, …) and report the name.

**Decided here, not asked:** one kind for exports and QA renders (Decision 1); templates as data with a derived H.264 level (Decisions 2–3); the export never switches template or codec on its own (Decision 5); missing originals refused and never substituted (Decision 10, owner answer 4); every skip refuses or warns by one table (Decision 11); audio mixed twice from the originals with `verify` after the limiter (Decision 12, 6C Decision 18); two threads and a bounded queue (Decision 13); the determinism story (Decision 14); worker-side verification plus a host-side demux check (Decision 15); no `RENDER_VERSION`, `SCHEMA_VERSION` or `DB_VERSION` bump. Counsel items 6.1 (Linux AAC-LC) and 6.9 (the export encoder policy) stay open and block release, not this plan.
