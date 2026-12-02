# Sub-project 8H: Media interfaces — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the model steps and their upgrade tables, the pin and slot ops with their inverses and footprints, the prefix conflict rule and array history, the stage ABI and its `naga` checks, the public stage path in the compositor, pin retention under the lifecycle lock, the codec and matte process protocols), `sonnet` for plumbing (manifest tables that copy a pattern, RPC and `fin` wiring, conformance profiles, the reference producer, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** A test marked *(regression)* already passes on integration and guards behaviour the task must keep; it is not one of the task's failing tests. Three kinds of task are not test-first, and say so: Task 14 lists **acceptance tests** of behaviour an earlier task built (they may pass on arrival), Task 40 lists **acceptance cases** run per OS, and Tasks 26 and 41 are documentation, verified by review and the gates. **Batches A and B come first: Tasks 1–14 unblock 8K Task 15 (Gitea #924) and 8K Task 19.** Questions 1–4 are settled by the judge (*Judge rulings*); several tasks still wait on an owner answer (*Open questions for the owner*), and each names the question it waits on.

**Goal:** packs and code plugins reach the media engine through public, pinned, validated interfaces. After 8H:
- **`fin-core`** stores pinned packs in `Project.plugins` (qualified kinds with their owned `ParamSpec`s, slot schemas), with the ops `plugin.pin`, `plugin.unpin`, `plugin.repin`, `slot.set`, `slot.remove` (one module each, with inverses and footprints); creation, edits (`param.set`, keyframes) and evaluation look up built-ins ∪ pinned specs, so one op log validates and evaluates the same on every machine; slot writes take an RFC 6901 `path` with the decoded prefix conflict rule, and store-level tests prove array history (fc §3.7 revision 17);
- **the package store keeps every pinned version** (#328's design), in place before the first pin is accepted;
- **`fin-plugin-api`** publishes **stage ABI 1** (the frozen prelude `stage_abi_1.wgsl`, `naga` validation of pack shaders and of 8K's `view` with its per-window budget), and types and validates `effects`, `transitions`, `generators`, `luts`, `slots`, `codecBackends`, `matteProducers`, `audioProcessors`, `editPresets`, each advertised (its `kind:` id in `HOST_FEATURES`) in the commit that gives it its runtime consumer;
- **the compositor and worker** draw pack effects, transitions and generator items through the stage ABI, resolved by pin, with a software-adapter GPU render as their oracle at the T1/T5 numbers; a missing pack is `PLUGIN_MISSING` by item;
- **code plugins**: codec backends over the process protocol, passing media §13.5's whole suite and chosen by capability; matte producers feeding `media.matteEncode`; offline audio processors writing a new audio asset; `@finisher/key-matte` as the reference producer;
- **the derived-asset design** (fc §14.0 answer 9) written with 8H, its implementation a batch of its own.

**Spec:** plugins (*pl §n*) `docs/specs/2026-11-07-sub-project-8-plugins-design.md`: §1.5 row 8H, §3.9, §4.2, §5.3 (#328's gap and design), **§10 whole** (§10.1–§10.4 with the 2026-11-19 and 2026-11-23 #315 notes), Decision 30, §20 rows 9, 30, 35, 38. First-class (*fc §n*) `docs/specs/2026-11-15-plugins-first-class-design.md` revision 17: §2.6 G3, G5, §3.3 (media table, `generators`, `transitions`, `effects`), §3.5 (`editPresets`), **§3.7** (slots, path-level writes, array history), §5.13 (`view`), §7.3, **§8.1, §8.2 row 8H**, §9, §14.0 answers 5, 9, 11, §15 row 14. Architecture (*arch*) `docs/specs/2026-11-01-finisher-architecture-design.md`: D24, **D39**, **D45**, **D47**, **D48**, §14.4, §24. Media (*media §n*) `docs/specs/2026-11-07-sub-project-6-media-engine-design.md`: §5.1 (the stage ABI as built and the #315 notes), §6.5, §11.3, §13.2, **§13.5**.

**Branch:** implementation branches from the integration branch `sp4c-edit-breadth` (read at `607c1c29`, 2026-12-02), **one branch per task**, `sp8h-t<N>-<slug>`; this plan on `p5-8h-plan`. Each task merges into integration green on Linux x86_64 after its review, **except the two model-step stacks**: Tasks 5, 6 and 7 (the pins step) and Tasks 12 and 13 (the slots step) are stacked branches, each reviewed on its own, merged into integration together, so each model step lands whole (judge ruling 3, condition 1).

**Depends on:** **8B** (built: plugin host, `fin-shm` rings, the store, `HOST_FEATURES`), **6B** (built: the codec registry, the helper runtime), **6D** (built: `AssetKind::Matte`, `media.matteEncode`, the mask list with schema 12), **6E** (built: the render worker, preflight). **#315** and **#314** (closed: `stage_abi`, `effect_kinds`, the open transition and generator model, schema 9). **The owner's answers** listed per task. **Not waiting for:** 8K (it consumes Batches A and B), 8I, 8J, sub-project 9 (it draws `view` panes).

**Builds on, as built** (read on `607c1c29`):
- **Model** (`crates/fin-core/src/model/mod.rs`, 229 lines): `REAL_SCHEMA_VERSION = 14` (`:84`; `SCHEMA_VERSION` equals it outside the test-skew features, `:76–80`); the doc at `:60–74` lists every step and its D39 class. `Project` (`:102–122`) has `fonts: Fonts` (`:117`, omitted when empty) and **no `plugins`**. Upgrade tables in `crates/fin-core/src/upgrade/steps.rs` (327 lines; `RECORD_STEPS` `:108–123`, last rows `breaking(12, …)`, `breaking(13, identity)`; `SNAPSHOT_STEPS`; `CLIENT_TX_IDENTITY_FROM`, the identity client-op steps, re-exported at `upgrade/mod.rs:81`), client-op upcasters `upgrade/client_ops.rs` and `client_ops_v{8,12,13}.rs` (arch D45; plugin transactions come through them in `crates/fin-node/src/plugin_outcome.rs`), frozen `snapshot_v*.rs`/`record_v*.rs`, goldens `crates/fin-core/tests/upgrade_golden_v13.rs` and earlier.
- **Font pins, the precedent** (`crates/fin-core/src/ops/font_pin.rs` 256 lines, `font_unpin.rs` 204, `font_repin.rs` 118; storage `model/fonts.rs` `Fonts {pins, fallback}`): a pin is plain data, the same pin twice is a no-op, a different pin is refused (`FONT_PINNED`), `font.repin` changes it; the diff records `font/<key>`. `fin fonts pin|repin|unpin` go through `tx.commit` (`crates/fin/src/registry/fonts.rs`, `row!("fonts.pin", op!("font.pin"), TX)`). No retention: the font cache never collects (`crates/fin-fonts/src/cache.rs`).
- **Registering an op** takes four places: `ops/mod.rs`, a variant with `#[serde(rename)]` in `ops/defs.rs` (369 lines), a row in `ops_table!` in `ops/dispatch.rs` (`:251`; 320 lines), the client-op list in `apply.rs` (`:250–262`); `rebase/seen_reads.rs` matches every op.
- **ParamSpec** (`crates/fin-core/src/params/mod.rs`, 191 lines): `ParamSpec {path, scope, ty, animatable, default, unit, fix}` (`:58`), `Serialize` only; its string and slice members are `&'static` (`path`, `unit`, `fix`, `Scope::Effect {kind}`, `ParamType::Enum {values}`, `AssetRef {kinds}`), beside value members (`animatable`, the numeric bounds, `DefaultValue`'s values); `ParamType::{Number, Bool, Enum, Color, Vec2, Time, Rational, Size, Text, AssetRef}` (`:91`); `ALL` (`:141`), `specs()` (`:171`). Pack kinds: `params/effects.rs` `find` (`:207–229`) answers `PARAM_UNKNOWN {reason: notYet}` for a kind outside `KINDS` except its `enabled` switch (`PACK_ENABLED`); `ops/effect_add.rs:105` refuses a pack kind from a client only (replay and internal applies keep it); `ops/util/kind_params.rs` bounds pack params structurally; keyframe ops `ops/keyframe_{set,remove,restore}.rs`; tests `crates/fin-core/tests/pack_effect_params.rs`, `generator_params.rs`.
- **Evaluation** (`crates/fin-core/src/eval/resolve.rs`): `effect_params` (`:202–219`) fills a registry kind's params from stored, keyframed or the spec default, and types an unknown kind's by their values; `generator_params` (`:253–264`) types by values only ("no spec until 8H"). A pinned kind's sparse default or a colour's interpolation is therefore wrong today.
- **Open vocabularies** (#314): `Effect {id, kind: String, enabled, params}` (`model/common_parts.rs:16`); `Transition {kind: TransitionKindName, params}` (`model/timeline.rs:117`, `model/transition_kind.rs`, `MAX_TRANSITION_PARAMS = 64`), `ops/transition_set.rs` (492 lines) refuses a non-built-in kind `INVALID_OP {reason: notYet}`; `ItemBody::Generator` (`model/item.rs:73–80`), its params `notYet` (`params/item.rs:371–382`); `kind_name_strict` and `KindName` (`model/kind_name.rs`); `HOST_FEATURES` already advertises `model:item.generator`, `model:transition.params`, `model:transition.kind.qualified` (`crates/fin-plugin-api/src/features.rs:389–391`).
- **The built-in LUT**: the `lut` effect's table is `lut.asset`, `ParamType::AssetRef {kinds: ["lut"]}` (`params/effects.rs:159–161`), `AssetKind::Lut` (`model/asset.rs:26`); `.cube` parsing `crates/fin-compositor/src/lut_cube.rs` (`parse_cube` `:69`); worker `crates/fin-workers/src/media/luts.rs`.
- **Conflicts** (`crates/fin-core/src/rebase/footprint.rs`, **578 lines**): `Touch::{Exists, Edge, Param(String)}` (`:67`), `Footprint {tracks, touches, removes, creates, uses, overwrites, follows}` (`:84`); `entity_conflict_in` (`:284–316`) judges `touches` and `uses` only for **removal** (`REMOVED`) and `same_touch` (`:319–332`) only for an equal `Edge` or `Param` (`Touch::Exists` has no reason, `:335–341`); `overwrite_conflict` (`:350`) judges any intervening change of a put-back entity or one nested in it. `param.set` touches the param's entity (an effect's own id for an effect param) with `Touch::Param(path)` (`ops/param_set.rs:185–199`). No prefix rule. Store history `crates/fin-store/src/history_ops/`, tests `crates/fin-store/tests/undo.rs`.
- **Slots**: nothing of fc §3.7 exists. The name is taken by the graphic item's `slots` (`model/item.rs:59`, `params/item.rs:288–301`, `SLOT_UNKNOWN`) and by `rebase/seen_reads.rs`'s index `SLOT` (`:80`); 8H's slot types use `PluginSlot*` names. `ContributionKind::Slots` exists (`crates/fin-plugin-api/src/contribution.rs:88`). 8K's UI checker already accepts own-slot bindings conditionally: `validate/ui/bindings.rs` `slots_declared` (`:85–88`) reads `contributes.unsupported()` for a `slots` key, and `slot` (`:93–116`) refuses a foreign or undeclared slot. `fin-schema-subset` has `CompiledArgs::new` (admission budgets) and `CompiledArgs::pinned` (replay; no production caller yet, fc §3.7).
- **Stage ABI** (`crates/fin-plugin-api/src/stage_abi.rs`, 82 lines): `STAGE_ABI = 1`, `HEADER_BYTES = 64`, `PARAMS_OFFSET = 64`, `offset::{OUT_SIZE 0, IN_SIZE 8, AXIS_SCALE 16, ITEM_TIME 24, FRAME 28, SEED 32}`, `Header`, `encode_header`, `seed`; test `tests/stage_abi.rs`. `effect_kinds.rs` (76 lines): `RESERVED_EFFECT_KINDS`, `RESERVED_TRANSITION_KINDS`, `reserved_by`, `transition_reserved_by`. `naga 30.0.1` is in `Cargo.lock` (`:2873`) only through `wgpu`; no crate depends on it directly, and there is no prelude file and no stage-ABI validator.
- **Compositor** (`crates/fin-compositor/src/stages/mod.rs`, **583 lines**): `common.wgsl` prepended; `@group(0)` binding 0 the block, 1 the picture, 2+ `StageInput`s; `StageShader` (`:70`, static module), `StageKind` (`:92`: `ColourAdjust`, `Lut`, `Blur`, `Matte`, `MaskList`), `StageChain::build` (`:373`); an unknown kind is skipped `LAYER_UNAVAILABLE {reason: notYet}` (`tests/stages.rs:198`). `wgpu 30.0.1` (`Cargo.toml:24`). WARP and lavapipe are adapters the open path already reports (`src/open_tests.rs`, `src/memory.rs:40`); there is **no software-adapter oracle harness** for shaders without a CPU twin.
- **Worker** (`crates/fin-workers/src/media/`): `pictures.rs:182` answers `not_yet()` for `ItemKind::Generator`.
- **Plugins**: `ContributionKind` `ALL` (44 entries) has `CodecBackends`, `MatteProducers`, `AudioProcessors`, `Luts`, `Effects`, `Transitions`, `Slots` (`contribution.rs:45–50, 88`; 267 lines), **no `Generators`**; none is typed in `Contributes` (`manifest/contributes.rs:228–265`, 516 lines); none is in `HOST_FEATURES` (`features.rs:350–404`, 459 lines). The host's set is `fin_plugin_api::host_features()`, given to validation at `crates/fin-node/src/registry/host.rs:254`. `fin-plugin-test` maps the `codec` and `matte` profiles to "8H" (`src/lib.rs:65`).
- **Public contract gates**: `docs/plugins/host-features.md` is generated by `pnpm regen` from `HOST_FEATURES` and checked by `scripts/check-handbook.mjs`; the Rust SDK's public set is the history `crates/fin-plugin-sdk/public-api.json`, checked by its `tests/public_api.rs` and `scripts/check-sdk-surface.mjs` (arch D45).
- **Store and lifecycle**: `crates/fin-registry/src/store.rs` (**533 lines**): `<server-data>/plugins/store/@pub/name/<version>-<treeHash12>/`, keeps no index, `remove` (`:226`, every tree of a version), `sweep_store` (`:328`), `installed_dirs` (`:378`). finisherd `apps/finisherd/src/plugins/store-sync.ts` (110 lines): at start, **removes every store folder whose version no installed row names, by version** (`:89–94`, `native.removePlugin(id, version)`); `lifecycle.ts` (**570 lines**; `replacePlugin`, revoked state, `PLUGIN_REVOKED` `:108`, `:332`), `tables.ts` (469), `host/dev.ts` (developer plugins), `rpc.ts` (257; `plugin.remove` `:224`); `control.db` migrations `apps/finisherd/src/control/migrations/plugins/0001–0013.ts`.
- **Mattes**: `media.matte.encode` (`apps/finisherd/src/media/matte.ts`) runs only the test-hooks producer, else `MATTE_PRODUCER_UNAVAILABLE` (`crates/fin-errors/src/codes/media/checks.rs`); chunk format `crates/fin-media/src/jobs/matte.rs` (`FINALPH1`, ≤ 64 frames a chunk, sides 64–4096).
- **Codecs**: `crates/fin-codecs/src/registry.rs` `DecoderBackend` (`:37`), `EncoderBackend` (`:57`), ranking with `VendorClass::Plugin => 3` (`:118–124`); `crates/fin-media/src/backend.rs` `BACKENDS` (`:214`), `encoder_allowed` (HEVC plugin-only, `:191`). The **helper infrastructure exists**: `fin-jobs` `HelperKind::{Codec, Plugin}` (`crates/fin-jobs/src/msg_host.rs:152`), the helper runtime (`crates/fin-jobs/src/helper.rs`), finisherd's `src/jobs/helpers.ts` (303 lines). **The `codec.*`/`demux.*` client in the media worker does not.**
- **Audio**: real-time effects only (`crates/fin-audio/src/effects/mod.rs`, `trait Effect` `:63`); no offline processor anywhere.
- **Errors**: `crates/fin-errors/src/codes/plugins.rs` (227 lines) with `codes/plugins/`; none of `PLUGIN_PIN_IN_USE`, `PLUGIN_MISSING`, `EFFECT_KIND_AMBIGUOUS`, `SLOT_INVALID`, `SLOT_TOO_LARGE`, `CODEC_BACKEND_NONCONFORMANT` exists.
- **Generated code**: TS model types from `crates/fin-store/examples/export_schema.rs` via `packages/core-types/scripts/generate.mjs`; `fin` commands `crates/fin/src/registry/<feature>.rs`; contract RPCs `packages/contracts/src/rpc/<feature>.ts`; handlers any `rpc.ts`/`*-rpc.ts` exporting `rpcHandlers`; indexes by `pnpm regen` (`scripts/regen.mjs`).
- **Files at or near the limit:** `rebase/footprint.rs` **578**, `stages/mod.rs` **583**, `lifecycle.ts` **570**, `fin-registry/src/store.rs` 533, `manifest/contributes.rs` 516, `ops/transition_set.rs` 492, `features.rs` 459.

**Architecture (8H slice):**
- **`fin-core`**: `params/{owned,lookup}.rs` (owned specs, built-ins ∪ pinned); `model/plugins.rs` (`PluginPin`, `PinnedKind`, `PluginSlotSchema`), `model/plugin_slots.rs` (the `pluginSlots` value map, judge ruling 4), `model/slot_path.rs` (decoded RFC 6901); ops `plugin_pin.rs`, `plugin_unpin.rs`, `plugin_repin.rs`, `slot_set.rs`, `slot_remove.rs`; `rebase/footprint/{mod,revalidate,slot_path}.rs` (split); `eval/resolve.rs` through the lookup; `upgrade/` two steps (pins, slots); `compose/edit_presets.rs`.
- **`fin-plugin-api`**: `manifest/media/{mod,params,effects,transitions,generators,luts,codecs,mattes,audio,presets}.rs`, `manifest/slots.rs`; `stage_abi/{mod,header,prelude,validate,passes,view}.rs` with `stage_abi/stage_abi_1.wgsl`; `ContributionKind::Generators`; `validate::ContentChecks::pack_param_specs`.
- **`fin-compositor`**: `stages/{mod,builtin,public}.rs` (split), `stages/public/{pipeline,passes,inputs,transition,generator}.rs`; `tests/oracle/` (software-adapter harness).
- **`fin-workers`**: `media/packs.rs` (pin → store tree → WGSL and textures), `media/pictures.rs` (generators), `media/codec_plugin/{decode,encode,demux}.rs` (the process client).
- **`fin-node`**: `registry/pins.rs` (pins built from installed packs; `ContentChecks::pack_param_specs`).
- **`fin-registry`**: `store/{mod,tree,place}.rs` (split; removal and placement by `(version, treeHash)`).
- **finisherd**: `src/plugins/pins/{pin,resolve,index,retain,missing,revoked,dev}.ts`, `src/plugins/pins-rpc.ts`, `control/migrations/plugins/0014.ts`; `src/media/{matte-run,audio-process}.ts`; jobs in `src/jobs/kinds/`.
- **`fin`**: `crates/fin/src/registry/{plugin_pins,slots}.rs`.
- **`fin-plugin-test`**: `src/profiles/{codec,codec_encode,matte,shader,audio}.rs`. **`fin-analyze`**: the `key-matte` producer.

**Tech stack:** one new direct dependency, **`naga`** (MIT OR Apache-2.0, pl §20 "WGSL validation") at **`30.0.1`**, the version `Cargo.lock` already holds through `wgpu 30.0.1` (`:2873`), so the tree keeps one copy and no new code is fetched; `rtk pnpm check:crate-age` before merge.

## Global Constraints

- MIT; no GPL/LGPL/AGPL/SSPL/EUPL dependency in shipped code. A copyleft **codec plugin** is a separately installed plugin, never linked (pl §10.1). **Every dependency ≥ 7 days old at its pin** (`rtk pnpm check:dep-age`).
- **Primitive ops live only in `fin-core`, one module per op** (D24): `plugin.pin`, `plugin.unpin`, `plugin.repin`, `slot.set`, `slot.remove`, each with inverse, footprint and the four registration places above. A plugin defines data, never an op.
- **One model step per change** (owner's bump-per-change rule; fc §3.7, §14.0 answer 5): the pins step (Tasks 5–7, one stack) takes the next free `REAL_SCHEMA_VERSION` when it merges, the slots step (Tasks 12–13, one stack) the next after. No number is reserved; both steps are **additive** (judge ruling 3), recorded in the upgrade tables with frozen `snapshot_v*`/`record_v*` and goldens; the pins step stays additive only if Task 7's floor test passes.
- **The public contract moves in the branch that changes it** (arch D39, D45), never in a later docs task: each new public op, model member, manifest field, host call or kind gets, in the same commit, (a) its `HOST_FEATURES` id; (b) its client-op upcaster step for a model step (the new `from` in `CLIENT_TX_IDENTITY_FROM` when older ops pass unchanged, else a `client_ops_v<N>.rs` table) and a test that a plugin transaction stamped at the previous schema still commits; (c) a new entry in `crates/fin-plugin-sdk/public-api.json` when a `fin-core` type joins the SDK's curated re-export, with `scripts/check-sdk-surface.mjs` green; (d) `docs/plugins/host-features.md` regenerated by `rtk pnpm regen` (`scripts/check-handbook.mjs` green). Each task's **Contract** line names its (a)–(d).
- **A kind is advertised with its runtime consumer** (fc §3.1): its `kind:` id enters `HOST_FEATURES` in the task that makes the host serve it end to end (pack effects: Task 22, once every entry Task 2 admits, asset inputs included, draws). Until then an installed manifest naming it stays `PLUGIN_CONTRIBUTION_UNSUPPORTED {kind, feature}`; tests that need an installed pack of an unadvertised kind use the `test-hooks` feature override of Task 10.
- **Generated TypeScript types:** every new model or protocol type derives `JsonSchema`, is listed in `crates/fin-store/examples/export_schema.rs` and regenerated with `rtk pnpm --filter @finisher/core-types generate`; never hand-written.
- **Errors** are rows in `crates/fin-errors/src/codes/<feature>.rs` with typed details, added in the first task raising each; a row's class fixes the exit. New RPCs, job kinds, `fin` commands and codes go in their feature module, never a generated index (`pnpm regen`; `pnpm regen --merge` in a conflicted merge).
- **File sizes:** non-test ≤ 600 lines, tests ≤ 1,500; re-count with `wc -l` before editing; split first (`footprint.rs`, `stages/mod.rs`, `lifecycle.ts`, `store.rs` each need a split before they grow).
- **Determinism:** built-ins keep their stages, blocks and renders; `RENDER_VERSION` (`crates/fin-media/src/version.rs:16`, 5) moves only if a built-in's pixels change, which no task here does. Pack shaders have no CPU twin; their oracle is the software-adapter GPU render at the T1/T5 numbers (owner, 2026-11-23; pl §10.4 point 6).
- **Disk:** one `CARGO_TARGET_DIR` per worktree, outside the checkout; `df -h` before a full build.
- **Testing:** `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e`; Batch D also runs `rtk cargo test -p fin-compositor --features oracle` on a lavapipe runner.

## Batches

| Batch | Tasks | Needs | Can run beside |
|---|---|---|---|
| **A** Pins, retention, stage ABI (**unblocks #924**) | 1–10 | integration (now); owner questions 9, 14 | B (11) |
| **B** Slots, path writes, array history (**unblocks #924**) | 11–14 | 11: integration; 12–14: Tasks 7, 10 | A |
| **C** Pin lifecycle completions (#328's open points) | 15–19 | Tasks 9, 10; owner questions 5–8 | D, E, F |
| **D** Pack shaders drawn; LUT packs; the derived-asset design | 20–26 | Tasks 3, 10, 16; owner questions 9, 10, 11 | C, E, F |
| **E** Codec backends | 27–31 | integration; owner question 15 | C, D, F |
| **F** Matte producers and audio processors | 32–37 | integration; 37 also owner question 12 | C, D, E |
| **G** Edit presets, shader profile, validation, docs | 38–41 | D, E, F; 38 also owner question 13 | — |

**Unblocks 8K:** #924 (8K Task 15) needs Tasks **1–10** (pinned pack `ParamSpec`s and `ContentChecks::pack_param_specs`, Task 10; the stage ABI, Task 3; the `view` check and budget, Task 4; and the retention guard, Tasks 8–9, which lands before the first pin is accepted) and Tasks **11–14** (slots consumable, own-slot bindings, `slot.set|remove` with `path`, the shared pointer vectors, the array history tests). 8K Task 19 needs Tasks 13 and 14.

**Shared files (serialise the commits that touch them):**
- `crates/fin-core/src/model/mod.rs` and `upgrade/steps.rs`: Task 5 (pins step, its class confirmed by Task 7), Task 12 (slots step). The slots stack rebases on the merged pins stack and takes the next number.
- `crates/fin-core/src/ops/{mod,defs,dispatch}.rs`, `apply.rs`: Tasks 6, 13.
- `crates/fin-core/src/rebase/footprint/`: Task 6 splits `footprint.rs` and adds `revalidate.rs`; Task 13 adds `slot_path.rs`.
- `crates/fin-plugin-api/src/features.rs` `HOST_FEATURES`: Tasks 5 and 12 (`model:` ids), 10 (`call:plugin.pin|repin|unpin`), 13 (`kind:slots`, `model:` slot op ids), 22 (`kind:effects`, with asset inputs), 23 (`kind:transitions`), 24 (`kind:generators`), 25 (`kind:luts`), 31 (`kind:codecBackends`), 35 (`kind:matteProducers`), 37 (`kind:audioProcessors`), 38 (`kind:editPresets`); 8I, 8J, 8K add theirs; rebased at merge.
- `crates/fin-plugin-api/src/manifest/contributes.rs`: Tasks 2, 11, 27, 32, 37, 38 replace their key's unsupported branch with a typed member.
- `crates/fin-plugin-api/src/validate/ui/bindings.rs`: Task 11 only (8K Task 15 extends it after).
- `crates/fin-node/src/registry/pins.rs`: created by Task 10; Task 13 adds slot schemas to the built pin.
- `crates/fin-core/src/ops/transition_set.rs`: Task 7 (pinned-spec validation), Task 23 (the audio-track refusal).
- `crates/fin-errors/src/codes/plugins.rs`: Tasks 3, 6, 10, 16, 17, 27, 31; split into `codes/plugins/media.rs` in Task 3 if the file would pass 600 lines.
- `crates/fin-compositor/src/stages/`: Task 21 splits `mod.rs` and creates `public/`; Tasks 22–24 add to it.
- `apps/finisherd/src/plugins/lifecycle.ts` and `store-sync.ts`: Task 9 splits `lifecycle.ts` first and guards `remove`; Tasks 15, 17–19 edit the split modules.

## Decisions taken here

These are implementation choices inside the specs; owner-level questions are in the last section.

1. **Owned `ParamSpec`s are `Cow`, not a second type** (pl §3.9 row 3): every `&'static` member of `ParamSpec`, `Scope`, `ParamType` and `DefaultValue` becomes `Cow<'static, _>`, built-ins stay `Borrowed` through `const` constructors, and `ParamSpec` gains `Deserialize`. A golden pins the serialised built-in table byte for byte (pl §3.9: "serialisation unchanged").
2. **The pack `ParamSpec` subset** is `Number`, `Bool`, `Enum`, `Color`, `Vec2`, `AssetRef` (asset inputs, pl §10.4 point 3); `Time`, `Rational`, `Size` and `Text` stay kernel-only until a pack needs them (`PLUGIN_MANIFEST_INVALID {reason: paramType}`). Each pack param is `vec4f`-packed in `ParamSpec` order (stage ABI 1).
3. **Retention before the first pin.** No path accepts a pin before retention is live: from Task 6 until Task 10, `plugin.pin`, `plugin.unpin` and `plugin.repin` are refused from every client by op policy (`INVALID_OP {reason: notYet}`, as generator creation is today), so `tx.commit` (`apps/finisherd/src/project-rpc.ts:42`), `fin`, MCP and a plugin's transaction cannot reach them; only internal applies (tests, replay) can. Task 10 lifts the refusal, and pinning from installed packs (Task 10) waits on the store's tree identity (Task 8) and on the pin index with the start reconcile obeying it (Task 9): from the first accepted pin, no store tree a pin names is removed while the server runs, and `store-sync.ts`'s start reconcile removes a version only when the rebuilt index names none of its trees and every project and branch head was read.
4. **Pin footprints.** `plugin.pin`, `plugin.unpin` and `plugin.repin` each touch `plugin/<id>` with `Touch::Param("pin")`, so two stale writes of one pin (two repins, a repin and an unpin) conflict `SAME_PARAM` through `same_touch`. `plugin.repin` and `plugin.unpin` also **revalidate** every user of the pack's kinds at their base: each effect whose kind has the `@pub/name:` prefix (its own entity, so its params and keyframes), each such transition, and each such generator item with the `params.` prefix (so a trim of the generator does not conflict). A new `Footprint::revalidates: Vec<(String, Option<String>)>` (entity, optional param prefix) is judged in `rebase/footprint/revalidate.rs` by `overwrite_conflict`'s rule, any intervening change of the entity or of an entity nested in it (narrowed to the prefix when given), without put-back semantics, reason `SAME_PARAM`. Users created after the base are validated when the op re-runs at the head. The diff records `plugin/<id>`; inverses: `plugin.pin` ↔ `plugin.unpin` (with the removed pin), `plugin.repin` ↔ `plugin.repin` back.
5. **Pins are built by the host, checked by the kernel.** `plugin.pin`'s payload is the full `PluginPin` (qualified kinds, specs, slot schemas, `treeHash`: the raw full BLAKE3 store tree hash, or a native-runtime package's `rest_hash`, judge ruling 2); finisherd builds it from the installed package, and the kernel checks structure (kind grammar, spec subset, schema admission via `CompiledArgs::new` at pin and `CompiledArgs::pinned` at replay). A pin payload a client sends is replaced by the one the host builds (as tx normalisation rewrites short kinds, pl §10.4).
6. **One lookup everywhere.** `params::lookup` (built-ins ∪ `Project.plugins`) is the only spec source for op policy (`effect.add`, `param.set`, keyframe ops, `transition.set`, generator creation), for `plugin.repin`'s revalidation (stored values and every keyframe) and for evaluation (`eval/resolve.rs` defaults and value types), so a pinned spec's sparse default and an animated colour evaluate as a built-in's would.
7. **`ContentChecks::pack_param_specs` belongs to 8H.** Task 10 adds the method to `fin_plugin_api::validate::ContentChecks` (signature `fn pack_param_specs(&self, kind: &str) -> Option<Vec<ParamSpec>>`: the specs of a qualified pack kind as installed packs declare them, `None` for a kind no installed pack has) and implements it in `fin-node` `registry/pins.rs`; 8K Task 15 only calls it from `validate/ui/bindings.rs`. This plan's commit amends 8K Task 15's Files line to say so.
8. **Slot paths are compared decoded, by segment** (fc §3.7): `model/slot_path.rs` parses a pointer into decoded segments once; the footprint stores them; the prefix test compares whole segments. A golden table `crates/fin-core/tests/data/slot-pointers.json` is shared with 8K Task 15 (`pointer_segments_compared_decoded`). The prefix rule is a new `Touch::Path {slot, segments}` judged in `rebase/footprint/slot_path.rs`: two path touches on one `(target, slot)` conflict `SAME_PARAM` when one segment list is a prefix of the other; a whole-value write is the empty list.
9. **Short kind names resolve in finisherd's tx normalisation** (pl §10.4 "one server-side place"): `apps/finisherd/src/plugins/pins/resolve.ts` against the pins of the head the tx applies to; the op records the qualified kind; `EFFECT_KIND_AMBIGUOUS {candidates}` with the exact spelling in `fix`.
10. **The software-adapter oracle** is a test harness, not a product path: `fin-compositor` gains an `oracle` test feature that opens lavapipe (Linux) or WARP (Windows) with `force_fallback_adapter` and compares the platform GPU's render of a fixture plan against it at T1/T5; CI runs it on Linux; Task 40 runs it against Metal and D3D12.

## Batch A: pins, retention and the stage ABI (unblocks #924)

### Task 1: Owned ParamSpecs and the lookup built-ins ∪ pinned — tier: opus — A

**Depends on:** integration.
**Files:** `crates/fin-core/src/params/mod.rs` (`Cow` members, `Deserialize`, `const` constructors), `params/effects.rs` (`find` takes a `&dyn SpecSource`), new `params/lookup.rs` (`SpecSource`, `BuiltinSpecs`, `PinnedSpecs` over a slice of pinned kinds; no model member yet), `ops/util/kind_params.rs`, `crates/fin-store/examples/export_schema.rs`; tests `crates/fin-core/tests/params_owned.rs`, `crates/fin-core/tests/data/builtin-specs.json` (golden).
**Contract:** none public (no model, op or SDK change; `ParamSpec`'s generated TS shape unchanged, which the golden checks).
**Failing tests first:** `owned_spec_round_trips` (fails: no `Deserialize`), `lookup_prefers_builtin_then_pinned`, `pinned_pack_param_found_by_qualified_kind`, `pinned_kind_never_matches_bare` (`glow` does not find `@a/looks:glow`), `pack_spec_subset_enforced` (Decision 2). *(Regression:)* `builtin_specs_serialise_unchanged` (the golden of `specs()`), `unpinned_pack_kind_still_not_yet`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `refactor(core): owned ParamSpecs and a pinned spec lookup`.

### Task 2: Pack shader manifests: `effects`, `transitions`, `generators`, `luts` — tier: opus — A

**Depends on:** Task 1.
**Files:** `crates/fin-plugin-api/src/contribution.rs` (`ContributionKind::Generators`, `ALL: [_; 45]`), `manifest/media/{mod,params,effects,transitions,generators,luts}.rs` (entries `{kind, wgsl, params, stageAbi: 1, passes?, bounds?, textures?, inputs?}` per pl §10.4; a transition's every pass `Same`; `luts: [{name, file}]` with `.cube` checked by `fin-compositor`'s `parse_cube` through `ContentChecks`), `manifest/contributes.rs` (typed members replace the unsupported branches), `validate/media.rs` (`kind_name_strict`, `reserved_by`, `transition_reserved_by`, duplicate kinds, params against Decision 2, defaults in range); tests `crates/fin-plugin-api/tests/media_manifest.rs`.
**Contract:** none advertised (each kind's id comes with its consumer, Tasks 21, 23–25); `tests/manifest_freeze.rs` updated for the typed members.
**Failing tests first:** `bare_kind_minted_strict` (`[a-z][A-Za-z0-9]{0,63}`), `reserved_effect_kind_refused_at_lowest_host`, `crossfade_reserved_for_packs`, `duplicate_kind_refused`, `params_outside_subset_refused`, `default_outside_range_refused`, `transition_pass_not_same_refused`, `asset_input_names_asset_param` (pl §10.4 point 3, at most 4), `lut_file_parsed_at_validation`, `generators_is_a_kind`. *(Regression:)* `kinds_still_unsupported_until_served` (each names its `kind:` id).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): typed effects, transitions, generators and luts entries`.

### Task 3: Stage ABI 1 published: the prelude, `naga` validation and pass limits — tier: opus — A

**Depends on:** Task 2; judge ruling 1 (the ABI points, confirmed); **owner question 9** (whether the prelude also names `sourceTime` at offset 44). The prelude is frozen by this task, so it lands only with question 9's answer.
**Files:** `crates/fin-plugin-api/src/stage_abi.rs` → `stage_abi/{mod,header,prelude,validate,passes}.rs` (`offset::PROGRESS = 36` and `offset::DURATION = 40` with `Header.progress: f32` and `Header.duration: f32`, which `encode_header` writes where it zeroes those bytes today; ruling 1), `stage_abi/stage_abi_1.wgsl` (header struct, host-declared bindings, premultiply helpers), `crates/fin-plugin-api/Cargo.toml` (`naga` 30.0.1, `wgsl-in` only), `crates/fin-errors/src/codes/plugins.rs` (`PLUGIN_MANIFEST_INVALID` reasons `stageSource`, `stageBinding`, `stagePasses`, `stageTextures`, `stageUniform`), `crates/fin-plugin-cli/src/cmd/validate.rs` (prints `naga`'s span); tests `crates/fin-plugin-api/tests/stage_abi_validate.rs`, `tests/data/stage/*.wgsl`.
**Contract:** none advertised (the kinds come with Tasks 21, 23, 24); the reasons are rows of an existing code, regenerated in the error ledger.
**Failing tests first:** `prelude_header_matches_encode_header` (pl §10.4: reflects the prelude's header struct through `naga` against `encode_header`, scalar packing and zeroed reserved bytes included; the first test), `progress_and_duration_follow_seed` (36 `progress`, 40 `duration`, no padding; ruling 1), `source_time_per_answer` (offset 44 only if question 9 says so; otherwise reserved and zero), `pack_binding_refused`, `storage_buffer_refused`, `atomic_refused`, `derivative_refused`, `uniform_block_over_limit_refused`, `passes_over_eight_refused`, `pass_finer_than_input_refused`, `pass_graph_cycle_refused`, `static_textures_over_four_or_64mib_refused`, `pad_over_512_refused`, `transition_reads_a_and_b_by_role`, `fin_plugin_validate_prints_naga_span`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): publish stage ABI 1 with naga validation`.

### Task 4: The `view` shader check and its per-window budget — tier: opus — A

**Depends on:** Task 3; **owner question 14** (the budget's value). No constant lands before the answer.
**Files:** `crates/fin-plugin-api/src/stage_abi/view.rs` (`validate_view`: one pass over `source: preview | item`, no readback, the shader's own install risk `gpu`, fc §5.13; `VIEW_PASSES_PER_WINDOW` per the answer, exported to `@finisher/core-types` through `export_schema.rs` for sub-project 9 and 8K's console); tests `crates/fin-plugin-api/tests/stage_abi_view.rs`.
**Contract:** none advertised (8K Task 15 un-reserves the `view` element with it).
**Failing tests first:** `view_shader_validated_as_single_pass`, `view_multi_pass_refused`, `view_reading_beyond_frame_refused`, `view_budget_constant_per_answer`, `view_budget_exported_to_ts`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): the view shader check and its window budget`.

### Task 5: `Project.plugins` and the pins model step — tier: opus — A

**Depends on:** Task 1; judge rulings 2 (`treeHash`) and 3 (additive; one step with Tasks 6 and 7, merged together).
**Files:** `crates/fin-core/src/model/plugins.rs` (`PluginPin {version, treeHash (the raw full BLAKE3 store tree hash; a native-runtime code package's platform-free `rest_hash`, ruling 2), kinds: [{kind (qualified), role: effect | transition | generator, params: [ParamSpec]}]}`; `BTreeMap<PluginId, PluginPin>`, omitted when empty), `model/mod.rs` (`Project.plugins`, `REAL_SCHEMA_VERSION` + 1, the doc line), `upgrade/steps.rs` (the step, `additive`, its `CLIENT_TX_IDENTITY_FROM` entry), `upgrade/snapshot_v<N>.rs`, `record_v<N>.rs`, `crates/fin-core/tests/upgrade_golden_v<N>.rs`, `Project::entity_ids` (`:139`; pins keyed by plugin id, as font pins by face), `export_schema.rs`, regenerated TS.
**Contract:** (a) `model:project.plugins`; (b) the identity client-op step and `plugin_tx_at_previous_schema_commits`; (c) `PluginPin` joins the SDK's re-export (a `public-api.json` entry); (d) `host-features.md` regenerated.
**Failing tests first:** `upgrade_from_14_adds_empty_plugins`, `pin_round_trips_owned_specs`, `pin_kinds_must_be_qualified_under_its_id`, `step_recorded_additive` (ruling 3), `older_reader_reads_in_part` (a schema-14 reader reads a project with pins in part, its branch read-only `NEWER_FORMAT {class: additive}`, `plugins` kept verbatim), `golden_v14_to_vN`, `plugin_tx_at_previous_schema_commits`. *(Regression:)* `empty_plugins_omitted` (a project without pins keeps its bytes).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): Project.plugins for pinned packs (schema N)`.

### Task 6: `plugin.pin`, `plugin.unpin`, `plugin.repin` — tier: opus — A

**Depends on:** Task 5 (stacked on it; merged with Tasks 5 and 7).
**Files:** `crates/fin-core/src/ops/{plugin_pin,plugin_unpin,plugin_repin}.rs` (Decision 4), `ops/{mod,defs,dispatch}.rs`, `apply.rs`, `rebase/seen_reads.rs`, `rebase/footprint.rs` → `rebase/footprint/{mod,revalidate}.rs` (split first; `Footprint::revalidates`), `params/lookup.rs` (`PinnedSpecs` from `Project.plugins`), `crates/fin-errors/src/codes/plugins.rs` (`PLUGIN_PINNED {id, pinned}`, `PLUGIN_PIN_IN_USE {id, uses}`, `PLUGIN_REPIN_INVALID {id, problems}`), `crates/fin/src/registry/plugin_pins.rs` (`fin plugin pins`, read-only); tests `crates/fin-core/tests/ops_plugin_pins.rs`, `crates/fin-core/tests/plugin_pin_conflicts.rs`.
**Contract:** (a) `model:op.plugin.pin|unpin|repin`; (b) none (same schema as Task 5; the ops are new in it, so the client-op step needs no table); (c) the op structs join the SDK's re-export; (d) regenerated.
**Failing tests first:** `pin_same_is_noop`, `pin_other_version_refused`, `pin_inverse_is_unpin`, `unpin_refused_while_kind_used` (an effect, a transition, a generator each), `repin_revalidates_every_user` (a dropped kind or an out-of-range stored value → `PLUGIN_REPIN_INVALID`, nothing written), `stale_repin_after_param_edit_conflicts` (another author's `param.set` of a pack effect's param after the repin's base: `SAME_PARAM`), `stale_repin_after_keyframe_edit_conflicts`, `two_stale_repins_of_one_pin_conflict`, `stale_repin_after_generator_trim_rebases` (the `params.` prefix), `repin_after_unrelated_edit_rebases`, `same_log_validates_without_pack_installed` (pl §20 "Pins" row: replay needs no package), `client_pin_ops_refused_until_host_path` (Decision 3: from a client, each of the three is `INVALID_OP {reason: notYet}`; an internal apply passes).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): plugin.pin, plugin.unpin and plugin.repin ops`.

### Task 7: Pinned specs through creation, edits and evaluation — tier: opus — A

**Depends on:** Task 6 (stacked on it; the pins stack merges after this task).
**Files:** `crates/fin-core/src/ops/{effect_add,param_set,keyframe_set,keyframe_remove,keyframe_restore,transition_set}.rs` and the generator insert path in `params/item.rs` (Decision 6: a pinned kind validates through the lookup; the `notYet` refusals stay for unpinned kinds), `ops/plugin_repin.rs` (revalidation covers every keyframe of every user), `eval/resolve.rs` (`effect_params` `:202–219` and `generator_params` `:253–264`, and transition params, take defaults and value types from the lookup); tests `crates/fin-core/tests/pinned_specs_edit.rs`, `crates/fin-core/tests/pinned_specs_eval.rs`, `crates/fin-core/tests/pins_step_floor.rs`.
**Contract:** none new (behaviour of existing ops and `model:` ids); `host-features.md` unchanged. **The pins step's class is decided here** (ruling 3, condition 2): a schema-14 reader already stores pack-kind records on replay (`notYet` is client policy only, `ops/util/kind_params.rs`, `ops/effect_add.rs:105`); if a spec-normalised value is not stored the same way structurally, the step is breaking, Task 5's row becomes `breaking` and the class tests change with it before the stack merges.
**Failing tests first:** `effect_add_pinned_kind_from_client`, `param_set_pinned_param_checked_against_spec` (out of range → the existing range error), `keyframe_set_pinned_param_checked`, `keyframe_on_non_animatable_pinned_param_refused`, `transition_set_pinned_kind_validates_params`, `generator_params_validate_against_pin`, `repin_refuses_keyframe_out_of_new_range`, `sparse_default_evaluated_through_frame_plan` (a pinned effect with no stored value: the frame plan carries the spec's default, typed by the spec), `animated_colour_interpolates_as_colour_through_frame_plan` (two colour keyframes on a pinned param: the plan's mid value is the colour interpolation, not a component-wise number), `schema14_reader_replays_pinned_kind_records_identically` (ruling 3, condition 2: a pinned-kind `param.set`, `keyframe.set`, `transition.set` and generator insert, applied by this code and replayed by the frozen schema-14 apply, give the same stored state). *(Regression:)* `unpinned_kind_still_not_yet`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): pinned ParamSpecs in edits and evaluation`.

### Task 8: The package store by exact tree identity — tier: opus — A

**Depends on:** integration; judge ruling 2.
**Files:** `crates/fin-registry/src/store.rs` → `store/{mod,tree,place}.rs` (split first; a tree is identified by its raw full BLAKE3 tree hash, and a native-runtime code package also by its platform-free `rest_hash` (`crates/fin-registry/src/package/tree.rs:138`, domain `finisher-tree-rest-v1`), which a pin of it records, ruling 2): `remove_tree(id, version, treeHash)` in place of version-wide `remove`, used by `place`'s rollback, the bundled same-version rebuild and the start reconcile; placement never replaces a different tree at its destination (full-hash directory names, or a conflicting destination kept and the new tree placed beside it); lookup verifies the full hash; `installed_dirs` reports the full hash; `apps/finisherd/src/plugins/store-sync.ts` removes by identity (`:89–94` today removes by version); tests `crates/fin-registry/tests/store_tree.rs`, `apps/finisherd/test/store-sync.test.ts`.
**Contract:** none public.
**Failing tests first:** `lookup_matches_native_package_by_rest_hash`, `remove_tree_leaves_other_tree_of_same_version`, `place_never_replaces_different_tree`, `lookup_verifies_full_hash`, `rollback_removes_only_tree_it_created`, `bundled_rebuild_keeps_old_tree`, `start_reconcile_removes_by_identity`. *(Regression:)* `content_pack_with_runtime_refused` (`contentRuntime`, `crates/fin-plugin-api/src/validate/kind.rs:111`: executables come only from `Runtime::Native`, so a content pack's raw hash is the same on every OS).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(registry): remove and place package trees by exact identity`.

### Task 9: The `plugin_pins` index, retained versions, and a start reconcile that obeys it — tier: opus — A

**Depends on:** Tasks 7, 8 (the merged pins stack).
**Files:** `apps/finisherd/src/plugins/lifecycle.ts` (split first: `lifecycle/{install,replace,remove}.ts`), `control/migrations/plugins/0014.ts` (`plugin_pins {projectId, branch, pluginId, version, treeHash, hashKind: raw | rest}`: what the pin records, ruling 2), `plugins/pins/index.ts` (rows written in the commit path for every committed `plugin.*` op, whoever sends it, under the lifecycle lock; dropped with a deleted project), `plugins/pins/retain.ts` (at start, under the lifecycle lock and **before** `store-sync`'s reconcile: rebuild `plugin_pins` from every project's every branch head; if any project or branch head cannot be read, the reconcile removes nothing that run), `store-sync.ts` (a tree is kept when an installed row names it or the rebuilt index does: a `raw` row matches a tree's raw hash, a `rest` row matches every installed tree of that plugin and version whose `rest_hash` equals it; removal is then by the kept-or-not tree's raw identity, Task 8), `lifecycle/remove.ts` (until Task 17 decides `plugin rm`, an ordinary `plugin.remove` (`lifecycle.ts:375`, which calls `native.removePlugin`) retires the installed row and keeps every tree the index names; unpinned trees go as today), `lifecycle/replace.ts` (an update or downgrade moves the installed row and keeps the replaced tree), `plugin.list` rows gain `retained: [{version, treeHash, projects}]`; tests `apps/finisherd/test/plugin-pin-retention.test.ts`.
**Contract:** `plugin.list`'s new `retained` field (an additive RPC output field; contracts schema updated in `packages/contracts/src/rpc/plugins.ts`).
**Failing tests first:** `pin_commit_writes_index_row`, `undo_and_merge_move_index_rows`, `update_keeps_pinned_version_tree`, `downgrade_onto_retained_tree_reuses_it`, `no_tree_removed_while_running`, `restart_keeps_retained_pinned_version` (an update leaves the old tree pinned; a restart rebuilds the index and the reconcile keeps it), `restart_removes_retained_unpinned_version` (the pin was undone before the restart), `unreadable_project_stops_reconcile` (one project's head unreadable at start: no tree is removed that run, the notice says why), `restart_keeps_replaced_native_tree_while_pinned` (a native code package pinned by `rest_hash` is replaced by an update and the server restarts: the old tree is kept, matched by `rest_hash`, and an unpinned old native tree is removed by its raw identity), `ordinary_remove_keeps_pinned_tree` (`plugin.remove` of a pinned version: the row is retired, the tree stays, a restart keeps it), `ordinary_remove_of_unpinned_version_unchanged` *(regression)*, `stale_index_after_crash_repaired_before_reconcile`, `bundled_rebuild_keeps_pinned_tree`, `deleted_project_drops_rows`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): keep pinned package versions, rebuilt at start`.

### Task 10: Pinning from installed packs, short names and `pack_param_specs` — tier: opus — A

**Depends on:** Tasks 3, 7, 9.
**Files:** `crates/fin-node/src/registry/pins.rs` (read the installed package's manifest from its store tree, validate, build `PluginPin`; `ContentChecks::pack_param_specs`, Decision 7), `crates/fin-plugin-api/src/validate/mod.rs` (the trait method), `crates/fin-node/src/registry/host.rs` (wires it; under `test-hooks` only, a feature-set override at `:254` that adds unadvertised `kind:` ids so tests can install fixture packs before their consumers land), `apps/finisherd/src/plugins/pins/{pin,resolve}.ts`, `apps/finisherd/src/plugins/pins-rpc.ts` (`plugin.pin {projectId, branch?, id, version?}`, `plugin.repin`, `plugin.unpin`, each committing through the tx path with the host-built payload, Decision 5; a pin checks its tree is installed or retained), `packages/contracts/src/rpc/plugin-pins.ts`, tx normalisation (Decision 9; the one funnel `tx.commit` (`project-rpc.ts:42`) and plugin transactions share, which also replaces every `plugin.*` payload by the host-built one, Decision 5), the client refusal of Decision 3 lifted in `fin-core`'s op policy in the same commit, `crates/fin/src/registry/plugin_pins.rs` (`fin plugin pin|repin|unpin`), `crates/fin-errors/src/codes/plugins.rs` (`EFFECT_KIND_AMBIGUOUS {candidates}`); tests `apps/finisherd/test/plugin-pins.test.ts`, `crates/fin-node/tests/registry_pins.rs`.
**Contract:** (a) `call:plugin.pin|repin|unpin` (**no `kind:` id**: the global constraint *a kind is advertised with its runtime consumer*); (d) regenerated; the RPCs in contracts.
**Failing tests first:** `pin_builds_qualified_kinds_and_specs`, `pin_records_raw_tree_hash` (ruling 2), `pin_of_native_code_plugin_records_rest_hash` (a code plugin pinned for its slots), `pin_of_uninstalled_or_disabled_refused`, `pin_to_retained_version_allowed`, `client_pin_refusal_lifted_only_through_host_payload` (Decision 3), `direct_tx_commit_pin_normalised_and_indexed` (a `plugin.pin` sent through `tx.commit`, `project-rpc.ts:42`, gets the host-built payload, commits once and writes its `plugin_pins` row), `client_supplied_pin_payload_replaced`, `short_name_resolves_once_server_side` (the op records the qualified kind), `ambiguous_short_name_refused_with_candidates`, `builtin_short_name_wins`, `dry_run_returns_resolved_op`, `pack_param_specs_answers_installed_kind` (8K Task 15's input), `unadvertised_kind_installs_only_under_test_hooks`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): pin packs from installed packages`.

## Batch B: slots, path writes and array history (unblocks #924)

### Task 11: The `slots` contribution and own-slot bindings — tier: sonnet — B

**Depends on:** integration.
**Files:** `crates/fin-plugin-api/src/manifest/slots.rs` (`{name, on: project | timeline | track | item | asset, schema, maxBytes ≤ 16384}`), `manifest/contributes.rs` (typed `slots`, which removes it from `unsupported()`), `validate/slots.rs` (schema through `fin_schema_subset` with `CompiledArgs::new`'s admission budgets; names `[a-z][A-Za-z0-9]{0,63}`, unique), `validate/ui/bindings.rs` (`slots_declared` at `:85–88` reads the typed member and `slot` checks the named slot exists in it, so the move off `unsupported()` keeps 8K's own-slot check working); tests `crates/fin-plugin-api/tests/slots_manifest.rs`, `tests/ui_slot_own.rs`.
**Contract:** none advertised (`kind:slots` with Task 13); `manifest_freeze.rs` updated.
**Failing tests first:** `slot_schema_in_subset`, `slot_schema_budget_refused`, `max_bytes_over_16k_refused`, `slot_on_closed_set`, `duplicate_slot_refused`, `slot_identity_is_qualified` (`@pub/name:<slot>`), `pack_declares_and_binds_own_slot` (a manifest with `slots` and a handle bound to its own slot validates under a feature set with `kind:slots`), `binding_to_undeclared_own_slot_name_refused` (`slotUndeclared` names the slot). *(Regression:)* `foreign_slot_write_refused`, `slots_unsupported_until_served`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): typed slots contribution`.

### Task 12: Slot values in the model and the slots model step — tier: opus — B

**Depends on:** Tasks 7, 11 (the merged pins stack); judge rulings 3 (additive; one step with Task 13, merged together) and 4 (storage).
**Files:** `crates/fin-core/src/model/plugins.rs` (`PluginPin.slots: [PluginSlotSchema {name, on, schema, maxBytes}]`), `model/plugin_slots.rs` (the `pluginSlots` value map, keyed by qualified slot, omitted when empty), the map on each target record: `Project` (`model/mod.rs`), `Timeline`, `Track`, an item's `Common` (`model/item.rs:102`) and `Asset` (ruling 4); `model/mod.rs` (`REAL_SCHEMA_VERSION` + 1 after the pins step), `upgrade/` step (`additive`, as schema 12's mask list), its `CLIENT_TX_IDENTITY_FROM` entry, frozen files, goldens; nothing to change for copies: `item.split` clones the item (`ops/item_split.rs:115`), a copy or paste is an `item.insert` (`ops/item_insert.rs`) whose `Common` carries the map, a restore's snapshot embeds it; id remaps (`refs_mut`), `export_schema.rs`, regenerated TS; tests `crates/fin-core/tests/plugin_slots_model.rs`, `upgrade_golden_v<N+1>.rs`.
**Contract:** (a) `model:plugin.slots`; (b) identity step and `plugin_tx_at_previous_schema_commits`; (c) `PluginSlotSchema` in the SDK set; (d) regenerated.
**Failing tests first:** `upgrade_adds_nothing`, `split_gives_both_halves_slot_data`, `inserted_copy_keeps_slot_data` (through `item.insert`), `remove_restore_keeps_slot_data`, `copies_never_refused_for_caps` (caps are `slot.set`'s client policy only; a split, restore or insert of a copy is never refused for them), `older_reader_keeps_plugin_slots_verbatim` (additive), `slot_data_survives_unpinned_plugin_removal` (fc §3.7), `per_plugin_project_cap_counted` (1 MiB), `step_recorded_additive`, `golden_vN_to_vN1`, `plugin_tx_at_previous_schema_commits`. *(Regression:)* `slots_omitted_when_empty`, `graphic_item_slots_unchanged`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): plugin slot values (schema N+1)`.

### Task 13: `slot.set` and `slot.remove` with `path`, and the prefix conflict rule — tier: opus — B

**Depends on:** Tasks 10, 12 (stacked on 12; the slots stack merges after this task).
**Files:** `crates/fin-core/src/model/slot_path.rs` (Decision 8), `ops/{slot_set,slot_remove}.rs`, `ops/{mod,defs,dispatch}.rs`, `apply.rs`, `rebase/footprint/slot_path.rs` (`Touch::Path`), `rebase/seen_reads.rs`, schema checks through `CompiledArgs::pinned` (its first production caller), `crates/fin-errors/src/codes/core.rs` (`SLOT_INVALID {reason: schema | pathUnknown | pathAppend | arrayStructure | notPinned | target, slot, path}`, `SLOT_TOO_LARGE {limit, bytes}`), `crates/fin-node/src/registry/pins.rs` (slot schemas in the built pin), `crates/fin/src/registry/slots.rs` (`fin slot get|set|remove`, through `tx`), `crates/fin-core/tests/data/slot-pointers.json` (shared with 8K); tests `crates/fin-core/tests/ops_slots.rs`, `crates/fin-core/tests/slot_conflicts.rs`.
**Contract:** (a) `kind:slots`, `model:op.slot.set|remove`; (c) the op structs in the SDK set; (d) regenerated.
**Failing tests first:** `set_whole_value_checked_against_schema`, `set_path_checked_against_sub_schema_then_whole`, `path_unknown_refused`, `append_pointer_refused` (`pathAppend`), `set_index_inside_array_replaces`, `set_index_at_or_past_end_refused` (`arrayStructure`), `remove_with_index_last_segment_refused`, `whole_array_write_at_array_path`, `inverse_restores_or_removes_path`, `slot_needs_pin_and_matching_on`, `value_over_16k_refused`, `plugin_total_over_1mib_refused` (client policy at `slot.set`; replay and internal applies never refuse for caps), `footprint_prefix_conflicts` (equal and prefix conflict; `/ab` vs `/abc` and siblings do not), `pointer_segments_compared_decoded` (the shared table: `/a~1b` ≠ `/a/b`), `replay_uses_pinned_compile` (no admission budget at replay), `slots_consumable_with_id`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): slot.set and slot.remove with path-level writes`.

### Task 14: Store-level array history tests — tier: opus — B

**Depends on:** Task 13.
**Why:** fc §3.7 and §8.2 (revision 17, second review; §15 row 14): the footprint rule alone does not show that history behaves; 8K Tasks 15 and 19 depend on these tests.
**Files:** `crates/fin-store/tests/slot_array_history.rs` (through the op log, the conflict check, rebase and undo of `crates/fin-store/src/history_ops/`, two authors on one branch); fixes in `fin-core` or `fin-store` that the tests expose.
**Contract:** none.
**Acceptance tests** (new tests of Task 13's behaviour through the store; they may pass on arrival, which the task records, and any that fail are fixed here): `sibling_index_writes_both_commit` (`/list/1` and `/list/2` from two authors on one base rev), `sibling_index_writes_rebase_over_each_other` (both commit orders; each value lands on its own element), `sibling_index_undo_reverts_only_own_element` (both orders), `whole_array_conflicts_with_stale_element_write` (the element write commits first; the whole-array write sent on the older rev conflicts), `stale_element_write_conflicts_with_whole_array` (the reverse order), `whole_array_undo_over_later_element_write_conflicts` (never drops it), `different_keys_of_one_object_undo_independently`.
- [ ] Tests → run; fix what they expose; → PASS. **Commit** `test(store): array history for path-level slot writes`.

## Batch C: pin lifecycle completions (#328's open points)

### Task 15: History and retained trees — tier: opus — C

**Depends on:** Tasks 9, 16 (answer (a) reports with Task 16's code); **owner question 5**.
**Files:** `apps/finisherd/src/plugins/pins/retain.ts` (answer (b): the rebuild also counts pins in checkpoints and the undo window), `plugins/pins/missing.ts` (answer (a): a restored pin whose tree is gone is reported, Task 16's code); tests `apps/finisherd/test/plugin-pin-history.test.ts`.
**Contract:** none.
**Failing tests first:** `fork_from_checkpoint_restoring_removed_pin_per_answer`, `undo_restoring_older_pin_after_restart_per_answer`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): retained trees and history`.

### Task 16: `PLUGIN_MISSING` by item — tier: sonnet — C

**Depends on:** Task 10.
**Files:** `apps/finisherd/src/plugins/pins/missing.ts` (preflight and project open: each item, transition or generator whose pinned tree this store lacks → `PLUGIN_MISSING {item, plugin, version, treeHash}`, `fix` `fin plugin install <id>@<version>`), `crates/fin-errors/src/codes/plugins.rs` (`PLUGIN_MISSING`), the `fin` preflight output; tests `apps/finisherd/test/plugin-missing.test.ts`.
**Contract:** the new code in the error ledger.
**Failing tests first:** `project_from_elsewhere_reports_missing_by_item`, `missing_fix_names_id_version_and_hash`, `export_refused_while_missing`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): report missing pinned packs by item`.

### Task 17: `plugin rm` of pinned versions — tier: opus — C

**Depends on:** Tasks 9, 16; **owner question 6**.
**Files:** `lifecycle/remove.ts`, `crates/fin/src/registry/plugin.rs` (`plugin rm` flags per answer), `crates/fin-errors/src/codes/plugins.rs` (`PLUGIN_PINNED_REMOVE {projects}` only under answer (c)); tests `apps/finisherd/test/plugin-rm-pinned.test.ts`.
**Contract:** `plugin.remove`'s new flag in contracts, if the answer adds one.
**Failing tests first:** `rm_of_pinned_version_per_answer`, `forced_rm_per_answer` (at once or at the next start), `rm_of_unpinned_version_unchanged`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): plugin rm respects pins`.

### Task 18: Revoked versions and pins — tier: opus — C

**Depends on:** Tasks 9, 16; **owner question 7**.
**Files:** `apps/finisherd/src/plugins/pins/revoked.ts`, `advisories.ts`, preflight; tests `apps/finisherd/test/plugin-revoked-pins.test.ts`.
**Contract:** a preflight warning code or `PLUGIN_REVOKED` by item, per answer.
**Failing tests first:** `revoked_version_renders_per_answer`, `no_new_pin_or_repin_onto_revoked`, `revoked_fix_offers_repin`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): revoked versions and existing pins`.

### Task 19: Developer plugins and pins — tier: opus — C

**Depends on:** Task 10; **owner question 8**.
**Files:** `apps/finisherd/src/plugins/pins/dev.ts`, `host/dev.ts` (answer (b): snapshot the folder into the store as a content tree with its hash, retained like any pinned tree; `plugin.repin` re-snapshots); tests `apps/finisherd/test/plugin-dev-pins.test.ts`.
**Contract:** none public beyond the answer's error reason.
**Failing tests first:** `dev_plugin_pin_per_answer`, `dev_snapshot_unchanged_by_later_folder_edit` (answer (b)), `dev_repin_takes_new_snapshot` (answer (b)).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): developer plugins and pins`.

## Batch D: pack shaders drawn; LUT packs; the derived-asset design

### Task 20: The software-adapter oracle harness — tier: sonnet — D

**Depends on:** Task 3.
**Files:** `crates/fin-compositor/Cargo.toml` (`oracle` test feature), `crates/fin-compositor/tests/oracle/{mod,adapter,compare}.rs` (lavapipe on Linux, WARP on Windows, `force_fallback_adapter`; T1/T5 comparisons of media §13.2), a CI job on a lavapipe runner (`.github/workflows/`, actions pinned to SHAs), media §13.2's decisions row 14 amended to name the oracle (owner decision 2026-11-23).
**Contract:** none.
**Failing tests first:** `oracle_opens_software_adapter`, `oracle_matches_builtin_blur_at_t1` (a built-in against its CPU twin through the harness, proving the harness), `oracle_reports_t5_failure_with_diff_image`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `test(compositor): software-adapter oracle for pack shaders`.

### Task 21: Pack effects drawn through the stage ABI — tier: opus — D

**Depends on:** Tasks 10, 16, 20; judge ruling 1; **owner question 9**.
**Files:** `crates/fin-compositor/src/stages/mod.rs` → `stages/{mod,builtin,public}.rs` (split first; built-ins unchanged), `stages/public/{pipeline,passes}.rs` (prelude + pinned WGSL → module; header via `encode_header` with `seed` over the effect id; params `vec4f`-packed; pass DAG with `Same`/`Level(k)`; static textures; `bounds.pad` growing only the processed picture, capped 512 px per side), `crates/fin-workers/src/media/packs.rs` (pin → store tree by full hash → sources and textures; GPU watchdog kept), the plan's effect state carrying the qualified kind; tests `crates/fin-compositor/tests/pack_effects.rs` (oracle), `crates/fin-workers/tests/pack_effects.rs`.
**Contract:** none advertised yet: Task 2 admits `inputs`, which only Task 22 binds, so `kind:effects` comes with Task 22.
**Edit-span timing (ruling 1):** the header producer writes `duration` = the item's edited duration and `progress` = `local / duration` over the edit span, whatever the item's `sourceIn`; fixtures trim and split items.
**Failing tests first:** `pack_effect_drawn_matches_oracle`, `header_fields_per_pass` (`outSize`, `inSize`, `axisScale`, `itemTime`, `frame`, `progress`, `duration`, and `sourceTime` per question 9), `trimmed_effect_header_progress_and_duration` (an item trimmed at both ends: `duration` is the shown span, `progress` runs 0 → 1 over it, unchanged by `sourceIn`), `seed_same_for_both_split_halves`, `item_time_over_split_per_answer` (question 9's split fixture), `nonzero_source_in_fixture`, `pad_grows_processed_picture_only`, `multi_pass_dag_levels`, `static_texture_read_raw`, `missing_pack_is_plugin_missing_by_item`, `watchdog_kills_hung_pass`, `effects_kind_still_unsupported`. *(Regression:)* `builtin_renders_unchanged` (golden; `RENDER_VERSION` unchanged).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(render): draw pack effects through stage ABI 1`.

### Task 22: Asset inputs on pack effects — tier: opus — D

**Depends on:** Task 21.
**Files:** `stages/public/inputs.rs` (up to 4 `AssetRef` params bound after the host's inputs and the static textures, `textureLoad` at the item's source time by the nearest-frame rule; kinds `matte`, image and video assets, the derived asset following in its own batch, Task 26), the worker's input decode, the uniform preflight issue for a missing input; tests `crates/fin-compositor/tests/pack_effect_inputs.rs`, `crates/fin-workers/tests/pack_effect_inputs.rs`.
**Contract:** (a) `kind:effects` (with Task 21's drawing, every admitted entry now renders); (d) regenerated.
**Failing tests first:** `effects_kind_advertised`, `asset_input_bound_in_order`, `asset_input_nearest_frame_at_source_time`, `missing_input_is_uniform_preflight_issue`. *(Regression:)* `asset_remove_guarded_by_input_param`, `id_remap_reaches_input_param` (`Effect`'s id walk already finds asset params, pl §10.4 point 3).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(render): asset inputs for pack effects`.

### Task 23: Pack transitions drawn through the two-input form — tier: opus — D

**Depends on:** Tasks 21, 22; judge ruling 1.
**Files:** `stages/public/transition.rs` (bindings: 0 header and params, 1 side A outgoing, 2 side B incoming by the layers' `role`, then earlier passes, static textures, asset inputs; every pass `Same`; `itemTime` from `cut − d/2`, `duration`, `progress` the record's `curve` of the raw position), the frame plan's mapping of the scheduler's accumulations to roles, `ops/transition_set.rs` (a pack kind on an audio track refused by policy, pl §10.4 point 4); tests `crates/fin-compositor/tests/pack_transitions.rs`.
**Contract:** (a) `kind:transitions`; (d) regenerated.
**Failing tests first:** `pack_transition_matches_oracle`, `output_is_a_at_0_and_b_at_1` (T1), `mix_progress_equals_dissolve`, `equal_power_curve_applied`, `sides_by_role_not_layer_order`, `transition_asset_input_bound_after_textures`, `pack_transition_on_audio_track_refused`, `transitions_kind_advertised`. *(Regression:)* `unknown_pack_transition_still_cut_with_not_yet`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(render): draw pack transitions`.

### Task 24: Generator items created and drawn — tier: opus — D

**Depends on:** Tasks 21, 22; judge ruling 1.
**Files:** `stages/public/generator.rs` (no picture input; first pass `inSize = outSize` = timeline frame; `seed` the item's stored seed; `itemTime` the generator's source time `sourceIn + local`), `crates/fin-workers/src/media/pictures.rs` (`:182`: `ItemKind::Generator` drawn instead of `not_yet()`), the client-creation refusal lifted for a pinned generator kind; tests `crates/fin-compositor/tests/generators.rs`, `crates/fin-core/tests/generator_params.rs` (extended).
**Contract:** (a) `kind:generators` (`model:item.generator` is already advertised, `features.rs:389`); (d) regenerated.
**Failing tests first:** `generator_matches_oracle`, `generator_continuous_over_split` (source time), `split_generator_header_values` (ruling 1: each half's `duration` is its own edited span and its `progress` runs 0 → 1 over it, while `itemTime` = `sourceIn + local` stays continuous across the cut), `generator_nonzero_source_in`, `client_creates_pinned_generator`, `generator_asset_input_bound`, `generators_kind_advertised`. *(Regression:)* `generator_seed_copied_by_split`, `unpinned_generator_still_not_yet`, `generator_effects_and_masks_apply`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(render): generator items from pack shaders`.

### Task 25: LUT packs — tier: sonnet — D

**Depends on:** Task 10; **owner question 11**.
**Files:** per question 11: (a) `plugin.content.get {kind: lut, name}` and `fin effect add lut --from @pub/pack:<name>` copying the file into the project as a `lut` asset through `asset.add` (`apps/finisherd/src/plugins/content.ts`, `crates/fin/src/registry/…`), or (b) a pinned-LUT parameter form (a model step of its own); tests `apps/finisherd/test/plugin-luts.test.ts`.
**Contract:** (a) `kind:luts`; (b) and (c) only under answer (b); (d) regenerated.
**Failing tests first:** `lut_pack_consumable_with_id`, `lut_applied_per_answer`, `lut_renders_as_builtin_lut`, `lut_travels_without_pack` (answer (a)) or `lut_missing_is_plugin_missing` (answer (b)), `invalid_cube_refused_at_install`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): LUT packs`.

### Task 26: The derived-asset design — tier: opus — D

**Why:** fc §14.0 answer 9 (owner): one model concept, a **derived asset** with a recipe and a storage policy (`project`, travels exactly; `machineLocal`, regenerated within tolerance, export refused when missing), effect inputs always binding an asset id, uniform missing-data preflight, "bake" from `machineLocal` to `project`; planned with 8H, built as its own batch.
**Depends on:** Task 22; **owner question 10**.
**Files:** a new section in fc §3.3 (as built by this design) and a plan `docs/superpowers/plans/<date>-derived-assets.md` in this plan's format: the model member and its step, the recipe shape (analyzer id and version, model hashes, params, never an artifact id, fc §3.3), the `machineLocal` storage per question 10, the regeneration job, `ARTIFACT_MISSING` with its fix, bake, sync rules.
**Contract:** none (design only).
**Failing tests first:** none (a design task); acceptance is the owner's review of the section and the plan, and `rtk pnpm gates` green.
- [ ] Write; review with the owner. **Commit** `docs(specs): the derived-asset design and its plan`.

## Batch E: codec backends

### Task 27: `codecBackends` admission — tier: sonnet — E

**Depends on:** integration; **owner question 15** (`mux`).
**Files:** `crates/fin-plugin-api/src/manifest/media/codecs.rs` (`{id, decode: [{codec, profiles, bitDepths, chroma}], encode, demux, mux (per question 15), priority, bitExact, seekCost, licence}`, pl §10.1; permission `media:file`, high), copyleft acknowledgement and "only from a registry the owner added" in `crates/fin-registry/src/plan/checks.rs`; tests `crates/fin-plugin-api/tests/codec_manifest.rs`, `crates/fin-registry/tests/plan.rs`.
**Contract:** none advertised (with Task 31); `manifest_freeze.rs` updated.
**Failing tests first:** `codec_backend_typed`, `media_file_permission_is_high`, `copyleft_backend_needs_acknowledgement`, `copyleft_backend_only_from_owner_registry`, `mux_per_answer`, `seek_cost_declared`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): typed codec backend contribution`.

### Task 28: The `codec.*` and `demux.*` client in the media worker — tier: opus — E

**Depends on:** Task 27.
**Files:** `crates/fin-plugin-api/src/protocol/codec.rs` (`codec.open {kind, stream, config}` → `{session, caps}`, `codec.packets`, `codec.frames`, `codec.flush`, `codec.close`; `demux.open`, `demux.read`), `crates/fin-workers/src/media/codec_plugin/{decode,encode,demux}.rs` (the media worker as client over `fin-shm` rings, on the existing helper runtime `fin-jobs` `HelperKind::Codec`, `msg_host.rs:152`, and finisherd's `jobs/helpers.ts`), the per-job read grant of one source file (`media:file`), `fin-plugin-sdk` `src/codec.rs`; tests `crates/fin-workers/tests/codec_plugin.rs` with a test backend `crates/fin-plugin-test/fixtures/codec-echo/`.
**Contract:** (c) the SDK's codec module in `public-api.json`; protocol types exported.
**Failing tests first:** `decode_round_trip_through_rings`, `encode_round_trip_through_rings`, `demux_reads_only_granted_file`, `flush_and_close_release_rings`, `crash_mid_stream_fails_job_typed`, `cancel_within_2s`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(media): the process codec backend client`.

### Task 29: The `codec` profile: decode, seek and robustness — tier: opus — E

**Depends on:** Task 28.
**Files:** `crates/fin-plugin-test/src/profiles/codec.rs` (media §13.5: the generated fixture set decoded to the right frame ids, T3 where `bitExact`; seek to any frame within the declared `seekCost`; capabilities reported truthfully against the fixtures; truncated and corrupt input survived with typed errors; cancel within 2 s; `fin-shm`'s ring rules (no write outside the ring, no read past the published head, slots released in order)), `src/lib.rs` (`codec` maps to a profile, not "8H"), a CI job running it against **every built-in decoder** (media §13.5); tests `crates/fin-plugin-test/tests/codec_profile.rs`.
**Contract:** none.
**Failing tests first:** `codec_profile_passes_builtin_decoders`, `decode_frame_ids_exact`, `bit_exact_claim_checked_at_t3`, `seek_within_declared_cost`, `seek_over_cost_fails`, `untruthful_caps_fail`, `truncated_input_typed_error`, `corrupt_input_typed_error`, `ring_rule_breach_fails` (a fixture backend writing past its slot), `cancel_over_2s_fails`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): the codec profile for decoders`.

### Task 30: The `codec` profile: encoders — tier: sonnet — E

**Depends on:** Task 29.
**Files:** `crates/fin-plugin-test/src/profiles/codec_encode.rs` (media §13.5: round trip within T5, exact frame counts, the requested GOP checked from the bitstream's keyframes), CI against **every built-in encoder**; tests `crates/fin-plugin-test/tests/codec_encode_profile.rs`.
**Contract:** none.
**Failing tests first:** `codec_profile_passes_builtin_encoders`, `encode_round_trip_within_t5`, `encode_frame_count_exact`, `encode_requested_gop_kept`, `dropped_frame_fails`, `wrong_gop_fails`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): the codec profile for encoders`.

### Task 31: Codec backends in the capability report, chosen by capability — tier: opus — E

**Depends on:** Tasks 29, 30; **owner question 15** (if `mux` is kept, a mux task with its protocol, export path and conformance is inserted before this one and this task depends on it).
**Files:** `crates/fin-codecs/src/registry.rs` and `crates/fin-media/src/backend.rs` (plugin backends listed with `VendorClass::Plugin`; chosen by capability, never by name; the install-time profile result decides selectability), `crates/fin-errors/src/codes/plugins.rs` (`CODEC_BACKEND_NONCONFORMANT {id, failures}`), `apps/finisherd/src/media/` capability report; tests `crates/fin-codecs/tests/plugin_backends.rs`, `apps/finisherd/test/codec-plugin-export.test.ts`.
**Contract:** (a) `kind:codecBackends`; (d) regenerated.
**Failing tests first:** `capability_report_lists_plugin_backend`, `template_never_names_backend`, `nonconformant_backend_listed_not_selectable`, `hevc_export_selects_conformant_plugin_encoder` (end to end with the echo fixture's HEVC encoder), `codec_backends_kind_advertised`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): codec backends in the capability report`.

## Batch F: matte producers and audio processors

### Task 32: `matteProducers` admission and protocol types — tier: sonnet — F

**Depends on:** integration.
**Files:** `crates/fin-plugin-api/src/manifest/media/mattes.rs` (`{id, subjects: [person | foreground | object | key], prompted, temporal, maxSide, resources}`), `protocol/matte.rs` (`matte.run {asset, range, size, prompts?}`), `fin-plugin-sdk` `src/matte.rs`; tests `crates/fin-plugin-api/tests/matte_manifest.rs`, `crates/fin-plugin-sdk/tests/matte.rs`.
**Contract:** (c) the SDK's matte module; not advertised (Task 35).
**Failing tests first:** `matte_producer_typed`, `subjects_closed`, `max_side_within_encode_limits` (64–4096), `sdk_matte_run_round_trip`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): typed matte producer contribution`.

### Task 33: `matte.run`: frames through the rings — tier: opus — F

**Depends on:** Task 32.
**Files:** `apps/finisherd/src/media/matte-run.ts`, `src/jobs/kinds/media.matte.run.ts` (rgb8 in through `in/`, gray8 out through `out/`, one per source frame, in order; cancel; crash), the source decode for the producer; tests `apps/finisherd/test/matte-run.test.ts`.
**Contract:** the job kind's RPC in contracts.
**Failing tests first:** `frames_one_per_source_frame_in_order`, `short_output_refused_typed`, `out_of_order_refused_typed`, `cancel_within_2s`, `crash_reported_typed`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(media): matte.run streams frames to a producer`.

### Task 34: Producer output into `media.matteEncode` — tier: opus — F

**Depends on:** Task 33.
**Files:** `apps/finisherd/src/media/matte.ts` (the producer's output written as `media.matteEncode`'s chunk files, `crates/fin-media/src/jobs/matte.rs`'s format; the test-hooks producer stays for tests), the asset registered write-once; tests `apps/finisherd/test/matte-encode-producer.test.ts`.
**Contract:** none new.
**Failing tests first:** `matte_run_feeds_matte_encode`, `matte_asset_registered_and_usable_as_mask`, `chunk_boundaries_follow_frames_and_size`. *(Regression:)* `no_producer_still_matte_producer_unavailable`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(media): encode producer mattes into matte assets`.

### Task 35: The `matte` profile; matte producers advertised — tier: sonnet — F

**Depends on:** Task 34.
**Files:** `crates/fin-plugin-test/src/profiles/matte.rs` (frame count and order, value range, size, declared determinism, cancel within 2 s, crash recovery), `src/lib.rs`; tests `crates/fin-plugin-test/tests/matte_profile.rs`.
**Contract:** (a) `kind:matteProducers`; (d) regenerated.
**Failing tests first:** `matte_profile_passes_fixture_producer`, `matte_profile_catches_extra_frame`, `matte_profile_catches_nondeterminism_when_declared`, `matte_producers_kind_advertised`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): the matte profile`.

### Task 36: `@finisher/key-matte`, the reference producer — tier: sonnet — F

**Depends on:** Task 35.
**Files:** `crates/fin-analyze/src/key_matte/{mod,chroma,luma,spill,edge}.rs` (chroma and luma keying with spill and edge controls, no model; deterministic), `resources/plugins/bundled/key-matte/finisher-plugin.json` (its `BUNDLED_PLUGINS` row generated by `crates/fin-node/build.rs`); tests `crates/fin-analyze/tests/key_matte.rs` (synthetic fixtures generated in the test, no committed media).
**Contract:** none new.
**Failing tests first:** `green_key_matches_expected_alpha`, `luma_key_threshold`, `spill_suppression_bounded`, `edge_softness_monotonic`, `key_matte_passes_matte_profile`, `deterministic_across_runs`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(analyze): key-matte reference producer`.

### Task 37: `audioProcessors`: offline processing to a new audio asset — tier: opus — F

**Depends on:** integration; **owner question 12** (how the copy attaches, and the profile).
**Files:** `crates/fin-plugin-api/src/manifest/media/audio.rs` (`{id, process: [denoise | isolateVoice | …], rates, channels, resources}`), `protocol/audio.rs` (`audio.process {asset, range, params}`; PCM in through `in/`, out through `out/`), `apps/finisherd/src/media/audio-process.ts`, `src/jobs/kinds/media.audio.process.ts` (a new audio asset, content-addressed), the attach builder per question 12 (`fin-core` `compose`), `crates/fin-plugin-test/src/profiles/audio.rs` (per answer), `fin-plugin-sdk` `src/audio.rs`; tests `apps/finisherd/test/audio-process.test.ts`.
**Contract:** (a) `kind:audioProcessors`; (c) the SDK's audio module; (d) regenerated.
**Failing tests first:** `audio_processor_typed_and_advertised`, `processed_copy_is_new_asset`, `sample_count_and_rate_preserved`, `attach_per_answer`, `undo_restores_original_audio`, `cancel_within_2s`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): offline audio processors`.

## Batch G: edit presets, shader profile, validation, docs

### Task 38: `editPresets` — tier: opus — G

**Depends on:** Tasks 10, 21, 23; **owner question 13** (the shape's scope).
**Files:** `crates/fin-plugin-api/src/manifest/media/presets.rs`, `crates/fin-core/src/compose/edit_presets.rs` (a builder expanding a preset into ordinary ops: effect chains of kernel or pinned pack kinds with their params, transition defaults, and caption timing per the answer; copied into the record, never referenced, as arch D48 copies caption presets), `plugin.content.get {kind: editPreset}`; tests `crates/fin-core/tests/compose_edit_presets.rs`, `crates/fin-plugin-api/tests/presets_manifest.rs`.
**Contract:** (a) `kind:editPresets`; (d) regenerated.
**Failing tests first:** `preset_expands_to_ordinary_ops`, `preset_pack_kinds_need_pins`, `preset_copied_not_referenced`, `preset_params_checked_against_specs`, `caption_timing_per_answer`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): edit presets`.

### Task 39: The pack shader profile and the effect-pack template — tier: sonnet — G

**Depends on:** Tasks 23, 24, 25.
**Files:** `crates/fin-plugin-test/src/profiles/shader.rs` (every entry renders on the software adapter; transitions A at 0 and B at 1 within T1; split and nonzero `sourceIn` fixtures; determinism over two runs), `crates/fin-plugin-cli/src/cmd/new.rs` (`--template effect-pack`), `examples/plugins/effect-pack/` (a glow effect, a wipe transition, a gradient generator, a LUT); tests `crates/fin-plugin-test/tests/shader_profile.rs`, e2e `scripts/e2e/effect-pack.mjs` (install, pin, apply, render, repin, unpin refused while used).
**Contract:** none new.
**Failing tests first:** `shader_profile_passes_example_pack`, `shader_profile_catches_transition_not_a_at_0`, `template_pack_validates`, `e2e_effect_pack_round_trip`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): pack shader profile and effect-pack template`.

### Task 40: Cross-platform and cross-machine validation — tier: sonnet — G

**Depends on:** Tasks 21–25, 31, 35, 37, 39.
**Files:** the oracle and profiles on macOS (Metal) and Windows (D3D12, WARP oracle), the codec helper on all three OSes under `fin-sandbox`'s `worker` profile; results recorded in the branch's PR description; fixes on the branch, each first reproduced as a named test.
**Contract:** none.
**Acceptance cases:** `pack_shader_fixtures_match_oracle_cross_machine` (the example pack's effect, transition and generator, rendered by Metal on macOS, D3D12 on Windows and Vulkan on Linux, each compared against the lavapipe oracle's render of the same plan at T1/T5: fc §4.1's cross-machine promise), `codec_profile_green_per_os` (the echo fixture and every built-in backend), `matte_and_audio_profiles_green_per_os`, `e2e_effect_pack_round_trip_per_os`.
- [ ] Run each case on each OS; fix; record. **Commit** `test(plugins): 8H on macOS, Windows and Linux`.

### Task 41: The specs as built — tier: sonnet — G

**Depends on:** Tasks 1–40.
**Files:** pl §1.3 and §4.2 (`slots` un-cut, `generators` added), §3.9 (the two step numbers and their recorded D39 classes: the slots step additive, the pins step as Task 7's floor test recorded it (additive, or breaking under ruling 3's fallback); its pre-D39 line "newer projects are refused by older code" amended, ruling 3; `sha256` → `treeHash`, ruling 2), §10.4 (points 1, 4, 5 confirmed, ruling 1), §5.3 (#328 as built, with the owner's answers), §10 (each subsection's as-built note), an "8H as built" section with Task 40's results; fc §2.6 (G3, G5 closed), §3.3 and §3.7 status cells; arch D47, D48 statuses; media §5.1. The generated catalogue and SDK set are already current from each task (Global Constraints).
**Contract:** none.
**Failing tests first:** none (docs); verification is `rtk pnpm gates` green and a reread of each edited section against the merged code.
- [ ] Write; verify. **Commit** `docs(specs): sub-project 8H as built`.

## Judge rulings (Fable, 2026-12-03)

Questions 1–4 were technical, so the Fable judge ruled on them at the orchestrator's request; they do not go to the owner. The tasks above follow them.

1. **Stage ABI points: confirmed as written** (option (a)). Offsets 36 `progress: f32` and 40 `duration: f32` follow `seed` at 32 with no padding, and `stage_abi.rs` already zeroes those bytes, so Task 3 adds two constants and two `Header` fields. In the two-input form, sides are bound by `role`, not layer order, so that `mix(a, b, progress)` is `dissolve`, and every pass is `Same`; `progress` runs over the edit span, the one definition that means the same for effects, transitions and generators. *Why it was open:* pl §10.4's 2026-11-23 note marks points 1, 4 and 5 "provisional … for 8H to confirm"; arch D47 and D48 fix only the frame. Question 9 (`sourceTime`) stays separate, and Task 3's freeze still waits on it.
2. **The pin records `treeHash`, the raw full BLAKE3 store tree hash** (option (a)). The name matches the store, `control.db` and `plugin_pins`; keeping `sha256` would leave a wrong name in a persisted format. Raw is safe for content packs: executables come only from `Runtime::Native`, and a content pack with a runtime is already refused (`contentRuntime`, `crates/fin-plugin-api/src/validate/kind.rs:111`), which Task 8 keeps as a regression test. A native-runtime code package is assembled per platform, so its raw hash differs by platform: its pin records the existing platform-free `rest_hash` (`crates/fin-registry/src/package/tree.rs:138`, domain `finisher-tree-rest-v1`) and lookup matches on it; no third hash (Tasks 5, 8, 10). *Why it was open:* pl §10.4's #328 note and §20 row 38 leave it "for 8H's plan to confirm".
3. **Both model steps are additive** (option (a)), by the `upgrade/steps.rs` checklist. Pins: `Project.plugins` is a new optional member that only `plugin.pin|unpin|repin` write, and a schema-14 reader already stores pack-kind `effect.add`, `param.set`, keyframe, `transition.set` and generator records on replay (`notYet` is client policy only: `ops/util/kind_params.rs`, `ops/effect_add.rs:105`). Slots follow schema 12's mask-list precedent; nothing in `model/` uses `deny_unknown_fields`. **Condition 1:** the pin model, ops and spec routing (Tasks 5–7) land as one step, one stack. **Condition 2:** that step's floor test (Task 7, `schema14_reader_replays_pinned_kind_records_identically`) replays a pinned-kind `param.set`, `keyframe.set`, `transition.set` and generator insert on the schema-14 reader and compares state; if a spec-normalised value is stored differently, the pins step is breaking. The slots model and ops (Tasks 12–13) likewise land as one step. pl §3.9's "newer projects are refused by older code" predates D39 and is superseded; Task 41 amends it.
4. **Slot values are a `pluginSlots` map on each target record, travelling with the entity** (option (a)). Split is free (`ops/item_split.rs:115` clones the item); remove and restore are free (the restore snapshot embeds the map, and `overwrite_conflict` already judges nested changes); there is no duplicate or paste primitive, as copies go through `item.insert` (`ops/item_insert.rs`), whose item's `Common` carries the map. The 16 KiB and 1 MiB caps are judged at `slot.set` only, as client policy; a split, restore or copy is never refused for them. Visible consequence: a split gives both halves the plugin's per-item data, as it does effects and masks. *Why it was open:* fc §3.7 fixes targets, ops, caps and survival of plugin removal, not storage (Task 12).

## Open questions for the owner

Questions 5–15 keep their numbers (1–4 are ruled above). They go to the judge next, and reach the owner only where the judge finds a question is not technical. Answer questions 9 and 14 first: Tasks 3 and 4 wait on them, and with them 8K's #924. Each has options and a recommendation; none is decided here. Settled requirements are not reopened: pack transitions (arch D47), a per-window `view` budget (fc §5.13), edit presets in 8H (fc §8.2), and a derived-asset plan written with 8H (fc §14.0 answer 9).

5. **History and retained trees** (#328): a fork from a checkpoint, or an undo restoring an older pin, after a start removed its tree. *Options:* (a) history does not keep trees alive; the restored pin reports `PLUGIN_MISSING` with the reinstall fix, as a project from elsewhere does; (b) the index also counts pins in checkpoints and the undo window. *Recommendation:* (a) (pl §5.3's own). **Blocks** Task 15.
6. **`plugin rm` of a pinned version** (#328): *Options:* (a) `rm` retires the installed row and keeps pinned trees; `--force` deletes them, after which pins render `PLUGIN_MISSING`; the forced deletion happens at the next start (keeps "no runtime removal"); (b) as (a), but `--force` deletes at once; (c) refuse with `PLUGIN_PINNED_REMOVE {projects}` unless confirmed. *Recommendation:* (a). **Blocks** Task 17.
7. **Revoked versions and existing pins** (#328): *Options:* (a) existing pins keep rendering, with a `pluginRevoked` warning in preflight and on export; no new pin or repin onto the version; the fix offers a repin; (b) a revoked version does not render (`PLUGIN_REVOKED` by item) and export is refused. *Recommendation:* (a) for content packs (a validated shader under the GPU watchdog can neither read nor send data), (b) when the advisory is marked security-critical. **Blocks** Task 18.
8. **Developer plugins and pins** (#328: a dev plugin has the `dev` sentinel, a mutable folder): *Options:* (a) not pinnable (`PLUGIN_MANIFEST_INVALID {reason: devPin}`); a developer packs and installs to try a pack in a project; (b) `plugin.pin` of a dev plugin snapshots its folder into the store as a content tree with its hash, retained like any pinned tree, and `plugin.repin` re-snapshots. *Recommendation:* (b): dogfooding parity (fc §2) needs a pack under development to be usable in a real project. **Blocks** Task 19.
9. **`itemTime` for effects across a split** (pl §10.4 point 5: "whether it should be content time is 8H's"): *Options:* (a) keep item time (a time-driven effect restarts at each half); (b) redefine `itemTime` as content time, which changes a published field's meaning before it ships; (c) keep `itemTime` and add `sourceTime: f32` at reserved offset 44 (stage ABI 1 allows header additions in reserved bytes). *Recommendation:* (c). **Blocks** Task 3 (the frozen prelude) and Task 21.
10. **Derived assets: where `machineLocal` data lives** (fc §14.0 answer 9 fixes the concept; the plan is Task 26's): *Options:* (a) a new asset kind for field data beside `matte`, recorded in the project with its recipe and policy; a `machineLocal` asset's file lives in the server's cache, outside `assets/`, and is never synced; (b) the same, but the file lives in `assets/` and sync skips it by policy. *Recommendation:* (a): `assets/` stays exactly what travels. **Blocks** Task 26.
11. **How a pack LUT reaches the built-in `lut` effect** (fc §3.3 says "pinned by hash"; the effect stores an asset id, `params/effects.rs:159–161`): *Options:* (a) applying a pack LUT copies the file into the project as a `lut` asset (as `captionStyles` and `formatTemplates` are copied), so it travels and needs no pin; (b) the LUT stays in the pinned pack, and the `lut` effect gains a pinned-LUT reference (a model step). *Recommendation:* (a). **Blocks** Task 25.
12. **Offline audio processors: how the copy attaches, and conformance** (pl §10.2: "a builder swaps the item's audio to it"): *Options:* (a) the builder relinks an audio item, or the audio item linked to a video item, to the new asset over the processed range with `item.relink`; a video item with embedded audio and no linked audio item is refused, with a fix to detach the audio first; an `audio` conformance profile checks sample count, rate, channels, cancel and crash; (b) a new `Item.audioSource` member (a model step), so a video item's audio can be replaced in place. *Recommendation:* (a), with the profile. **Blocks** Task 37.
13. **What 8H's `editPresets` cover** (fc §3.5 sketches "effect chains, transition defaults, caption timing"; fc §8.2 gives them to 8H): *Options:* (a) effect chains and transition defaults in 8H, with caption timing added once sub-project 11 defines caption-timing presets; (b) all three in 8H, with a caption-timing shape designed in Task 38. *Recommendation:* (a). **Blocks** Task 38.
14. **The `view` per-window pass budget's value** (fc §5.13 requires the budget; it gives no number): *Options:* (a) 16 single-pass views drawn per window per frame; past that, the extra views are not drawn and say so; (b) 8; (c) 32. *Recommendation:* (a), measured against media §14's preview composite budget in Task 40. **Blocks** Task 4.
15. **`mux` in `codecBackends`** (pl §10.1 lists `mux`; media §6.5 defines no `mux.*` protocol, and no export path selects a plugin muxer): *Options:* (a) 8H designs `mux.open|write|close` and an export path that chooses a plugin muxer by container capability, with media §13.5-style conformance; (b) `mux` is refused at validation (`PLUGIN_MANIFEST_INVALID {reason: muxUnsupported}`) until a later batch designs it, and pl §10.1 is amended to say so. *Recommendation:* (b): the built-in muxers cover every v1 template, and no consumer needs a plugin muxer yet. **Blocks** Tasks 27, 31.
