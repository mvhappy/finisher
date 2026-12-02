# Sub-project 8H: Media interfaces — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the model steps and their upgrade tables, the pin and slot ops with their inverses and footprints, the prefix conflict rule and array history, the stage ABI and its `naga` checks, the public stage path in the compositor, pin retention under the lifecycle lock, the codec and matte process protocols), `sonnet` for plumbing (manifest tables that copy a pattern, RPC and `fin` wiring, conformance profiles, the reference producer, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** **Batches A and B come first: Tasks 1–10 unblock 8K Task 15 (Gitea #924) and 8K Task 19.** Several tasks wait on an owner answer (see *Open questions for the owner*); each names the question it waits on.

**Goal:** packs and code plugins reach the media engine through public, pinned, validated interfaces. After 8H:
- **`fin-core`** stores pinned packs in `Project.plugins` (qualified kinds with their owned `ParamSpec`s, slot schemas), with the ops `plugin.pin`, `plugin.unpin`, `plugin.repin`, `slot.set`, `slot.remove` (one module each, with inverses and footprints); validation looks up built-ins ∪ pinned specs, so one op log validates the same on every machine; slot writes take an RFC 6901 `path` with the decoded prefix conflict rule, and store-level tests prove array history (fc §3.7 revision 17);
- **`fin-plugin-api`** publishes **stage ABI 1** (the frozen prelude `stage_abi_1.wgsl`, `naga` validation of pack shaders and of 8K's `view`), and types and validates `effects`, `transitions`, `generators`, `luts`, `slots`, `codecBackends`, `matteProducers`, `audioProcessors`, each consumable (its `kind:` id in `HOST_FEATURES`) in the commit that serves it;
- **the compositor and worker** draw pack effects, transitions and generator items through the stage ABI, resolved by pin, with a software-adapter GPU render as their oracle at the T1/T5 numbers; a missing pack is `PLUGIN_MISSING` by item;
- **finisherd** pins from installed packs, resolves short kind names once server-side, and keeps every pinned package version in the store (#328's design: the `plugin_pins` index, removal only at start by exact tree identity);
- **code plugins**: codec backends listed and chosen by capability over the process protocol, matte producers feeding `media.matteEncode`, offline audio processors writing a new audio asset; the `codec`, `matte` and pack-shader conformance profiles; `@finisher/key-matte` as the reference producer.

**Spec:** plugins (*pl §n*) `docs/specs/2026-11-07-sub-project-8-plugins-design.md`: §1.5 row 8H, §3.9, §4.2, §5.3 (#328's gap and design), **§10 whole** (§10.1–§10.4 with the 2026-11-19 and 2026-11-23 #315 notes), Decision 30, §20 rows 9, 30, 35, 38. First-class (*fc §n*) `docs/specs/2026-11-15-plugins-first-class-design.md` revision 17: §2.6 G3, G5, §3.3 (media table, `generators`, `transitions`, `effects`), **§3.7** (slots, path-level writes, array history), §5.13 (`view`), §7.3, **§8.1, §8.2 row 8H**, §9, §14.0 answers 5, 9, 11, §15 row 14. Architecture (*arch*) `docs/specs/2026-11-01-finisher-architecture-design.md`: D24, **D39**, D45, **D47**, **D48**, §14.4, §24. Media (*media §n*) `docs/specs/2026-11-07-sub-project-6-media-engine-design.md`: §5.1 (the stage ABI as built and the #315 notes), §6.5, §11.3, §13.2, §13.5.

**Branch:** implementation branches from the integration branch `sp4c-edit-breadth` (read at `607c1c29`, 2026-12-02), **one branch per task**, `sp8h-t<N>-<slug>`; this plan on `p5-8h-plan`. Each task merges into integration green on Linux x86_64 after its review.

**Depends on:** **8B** (built: plugin host, `fin-shm` rings, the store, `HOST_FEATURES`), **6B** (built: codec registry and the process backend's host side as designed in media §6.5), **6D** (built: `AssetKind::Matte`, `media.matteEncode`, the mask list with schema 12), **6E** (built: the render worker, preflight). **#315** and **#314** (closed: `stage_abi`, `effect_kinds`, the open transition and generator model, schema 9). **The owner's answers** listed per task. **Not waiting for:** 8K (it consumes Batches A and B), 8I, 8J, sub-project 9 (it draws `view` panes).

**Builds on, as built** (read on `607c1c29`):
- **Model** (`crates/fin-core/src/model/mod.rs`, 229 lines): `REAL_SCHEMA_VERSION = 14` (`:84`; `SCHEMA_VERSION` equals it outside the test-skew features, `:76–80`); the doc at `:60–74` lists every step and its D39 class. `Project` (`:102–122`) has `fonts: Fonts` (`:117`, omitted when empty) and **no `plugins`**. Upgrade tables in `crates/fin-core/src/upgrade/steps.rs` (327 lines; `RECORD_STEPS` `:108–123`, last rows `breaking(12, …)`, `breaking(13, identity)`; `SNAPSHOT_STEPS` after), frozen `snapshot_v*.rs`/`record_v*.rs`, goldens `crates/fin-core/tests/upgrade_golden_v13.rs` and earlier.
- **Font pins, the precedent** (`crates/fin-core/src/ops/font_pin.rs` 256 lines, `font_unpin.rs` 204, `font_repin.rs` 118; storage `model/fonts.rs` `Fonts {pins, fallback}`): a pin is plain data, the same pin twice is a no-op, a different pin is refused (`FONT_PINNED`), `font.repin` changes it; the diff records `font/<key>`. `fin fonts pin|repin|unpin` go through `tx.commit` (`crates/fin/src/registry/fonts.rs`, rows `row!("fonts.pin", op!("font.pin"), TX)`), not a dedicated RPC. No retention: the font cache never collects (`crates/fin-fonts/src/cache.rs`).
- **Registering an op** takes four places: `ops/mod.rs`, a variant with `#[serde(rename)]` in `ops/defs.rs` (369 lines), a row in `ops_table!` in `ops/dispatch.rs` (`:251`; 320 lines), the client-op list in `apply.rs` (`:250–262`); `rebase/seen_reads.rs` matches every op.
- **ParamSpec** (`crates/fin-core/src/params/mod.rs`, 191 lines): `ParamSpec {path, scope, ty, animatable, default, unit, fix}` (`:58`), **every field `&'static`**, `Serialize` only; `Scope::Effect {kind: &'static str}`; `ParamType::{Number, Bool, Enum, Color, Vec2, Time, Rational, Size, Text, AssetRef {kinds}}` (`:91`); `ALL` (`:141`), `specs()` (`:171`). Pack kinds: `params/effects.rs` `find` (`:207–229`) answers `PARAM_UNKNOWN {reason: notYet}` for a kind outside `KINDS` except its `enabled` switch (`PACK_ENABLED`); `ops/effect_add.rs:105` refuses a pack kind from a client only (replay and internal applies keep it); `ops/util/kind_params.rs` bounds pack params structurally; tests `crates/fin-core/tests/pack_effect_params.rs`, `generator_params.rs`.
- **Open vocabularies** (#314): `Effect {id, kind: String, enabled, params}` (`model/common_parts.rs:16`); `Transition {kind: TransitionKindName, params}` (`model/timeline.rs:117`, `model/transition_kind.rs`, `MAX_TRANSITION_PARAMS = 64`), `ops/transition_set.rs` (492 lines) refuses a non-built-in kind `INVALID_OP {reason: notYet}`; `ItemBody::Generator` (`model/item.rs:73–80`), its params `notYet` (`params/item.rs:371–382`); `kind_name_strict` and `KindName` (`model/kind_name.rs`, "for 8H's manifest and pin validation").
- **The built-in LUT**: the `lut` effect's table is `lut.asset`, `ParamType::AssetRef {kinds: ["lut"]}` (`params/effects.rs:159–161`), `AssetKind::Lut` (`model/asset.rs:26`); `.cube` parsing `crates/fin-compositor/src/lut_cube.rs` (`parse_cube` `:69`); worker `crates/fin-workers/src/media/luts.rs`.
- **Conflicts** (`crates/fin-core/src/rebase/footprint.rs`, **578 lines**): `Touch::{Exists, Edge, Param(String)}` (`:67`), `Footprint` (`:84`), `entity_conflict` (`:273`); exact-key `SAME_PARAM`, no prefix rule. Ordered lists are entities (`ops/util/lists.rs`); store history in `crates/fin-store/src/history_ops/`, tests `crates/fin-store/tests/undo.rs`.
- **Slots**: nothing of fc §3.7 exists. The name is taken by the graphic item's `slots` (`model/item.rs:59`, `params/item.rs:288–301`, `SLOT_UNKNOWN`) and by `rebase/seen_reads.rs`'s index `SLOT` (`:80`); 8H's slot types use `PluginSlot*` names to stay apart. `ContributionKind::Slots` exists (`crates/fin-plugin-api/src/contribution.rs:88`); 8K's `validate/ui/bindings.rs:85–116` refuses slot bindings until 8H; `manifest/ui/context.rs:18–40` already names the pointer form. `fin-schema-subset` has `CompiledArgs::new` (admission budgets) and `CompiledArgs::pinned` (replay; no production caller yet, fc §3.7).
- **Stage ABI** (`crates/fin-plugin-api/src/stage_abi.rs`, 82 lines): `STAGE_ABI = 1`, `HEADER_BYTES = 64`, `PARAMS_OFFSET = 64`, `offset::{OUT_SIZE 0, IN_SIZE 8, AXIS_SCALE 16, ITEM_TIME 24, FRAME 28, SEED 32}`, `Header`, `encode_header`, `seed` (BLAKE3 over `"fin.stage.seed.v1\0"` and the id); test `tests/stage_abi.rs`. `effect_kinds.rs` (76 lines): `RESERVED_EFFECT_KINDS`, `RESERVED_TRANSITION_KINDS`, `reserved_by`, `transition_reserved_by`. **No `naga`** anywhere in the tree; no prelude file.
- **Compositor** (`crates/fin-compositor/src/stages/mod.rs`, **583 lines**): `common.wgsl` prepended; `@group(0)` binding 0 the block, 1 the picture, 2+ `StageInput`s; `StageShader` (`:70`, static module), `StageKind` (`:92`: `ColourAdjust`, `Lut`, `Blur`, `Matte`, `MaskList`), `StageChain::build` (`:373`); an unknown kind is skipped `LAYER_UNAVAILABLE {reason: notYet}` (`tests/stages.rs:198`). `wgpu 30.0.1` (`Cargo.toml:24`). WARP and lavapipe are already adapters the open path reports (`src/open_tests.rs`, `src/memory.rs:40`); there is **no software-adapter oracle harness** for shaders without a CPU twin.
- **Worker** (`crates/fin-workers/src/media/`): `pictures.rs:182` answers `not_yet()` for `ItemKind::Generator` ("drawn by its pack's stage (8H)").
- **Plugins**: `ContributionKind` `ALL` (44 entries) has `CodecBackends`, `MatteProducers`, `AudioProcessors`, `Luts`, `Effects`, `Transitions`, `Slots` (`contribution.rs:45–50, 88`; 267 lines), **no `Generators`**; none is typed in `Contributes` (`manifest/contributes.rs:228–265`, 516 lines), so each is kept as unsupported; none is in `HOST_FEATURES` (`features.rs:350–404`, 459 lines). `fin-plugin-test` maps the `codec` and `matte` profiles to "8H" (`src/lib.rs:65`).
- **Store and lifecycle**: `crates/fin-registry/src/store.rs` (**533 lines**): `<server-data>/plugins/store/@pub/name/<version>-<treeHash12>/`, keeps no index, `remove` (`:226`, every tree of a version), `sweep_store` (`:328`), `installed_dirs` (`:378`). finisherd `apps/finisherd/src/plugins/lifecycle.ts` (**570 lines**; `replacePlugin`, revoked state, `PLUGIN_REVOKED` `:108`, `:332`), `store-sync.ts` (110), `tables.ts` (469), `host/dev.ts` (developer plugins), `rpc.ts` (257; `plugin.remove` `:224`); `control.db` migrations `apps/finisherd/src/control/migrations/plugins/0001–0013.ts`.
- **Mattes**: `media.matte.encode` (`apps/finisherd/src/media/matte.ts`) runs only the test-hooks producer, else `MATTE_PRODUCER_UNAVAILABLE` (`crates/fin-errors/src/codes/media/checks.rs`); chunk format `crates/fin-media/src/jobs/matte.rs` (`FINALPH1`, ≤ 64 frames a chunk, sides 64–4096).
- **Codecs**: `crates/fin-codecs/src/registry.rs` `DecoderBackend` (`:37`), `EncoderBackend` (`:57`), ranking with `VendorClass::Plugin => 3` (`:118–124`); `crates/fin-media/src/backend.rs` `BACKENDS` (`:214`), `encoder_allowed` (HEVC plugin-only, `:191`).
- **Audio**: real-time effects only (`crates/fin-audio/src/effects/mod.rs`, `trait Effect` `:63`); no offline processor anywhere.
- **Errors**: `crates/fin-errors/src/codes/plugins.rs` (227 lines) with `codes/plugins/`; none of `PLUGIN_PIN_IN_USE`, `PLUGIN_MISSING`, `EFFECT_KIND_AMBIGUOUS`, `SLOT_INVALID`, `SLOT_TOO_LARGE`, `CODEC_BACKEND_NONCONFORMANT` exists.
- **Generated code**: TS model types from `crates/fin-store/examples/export_schema.rs` via `packages/core-types/scripts/generate.mjs`; `fin` commands `crates/fin/src/registry/<feature>.rs`; contract RPCs `packages/contracts/src/rpc/<feature>.ts`; handlers any `rpc.ts`/`*-rpc.ts` exporting `rpcHandlers`; indexes by `pnpm regen` (`scripts/regen.mjs`).
- **Files at or near the limit:** `rebase/footprint.rs` **578**, `stages/mod.rs` **583**, `lifecycle.ts` **570**, `fin-registry/src/store.rs` 533, `manifest/contributes.rs` 516, `ops/transition_set.rs` 492, `features.rs` 459.

**Architecture (8H slice):**
- **`fin-core`**: `params/{owned,lookup}.rs` (owned specs, built-ins ∪ pinned); `model/plugins.rs` (`PluginPin`, `PinnedKind`, `PluginSlotSchema`), `model/plugin_slots.rs` (slot values; placement per owner question 4), `model/slot_path.rs` (decoded RFC 6901); ops `plugin_pin.rs`, `plugin_unpin.rs`, `plugin_repin.rs`, `slot_set.rs`, `slot_remove.rs`; `rebase/footprint/{mod,slot_path}.rs` (split); `upgrade/` two steps (pins, slots).
- **`fin-plugin-api`**: `manifest/media/{mod,params,effects,transitions,generators,luts,codecs,mattes,audio}.rs`, `manifest/slots.rs`; `stage_abi/{mod,header,prelude,validate,passes,view}.rs` with `stage_abi/stage_abi_1.wgsl`; `ContributionKind::Generators`.
- **`fin-compositor`**: `stages/{mod,builtin,public}.rs` (split), `stages/public/{pipeline,passes,transition,generator}.rs`; `tests/oracle/` (software-adapter harness).
- **`fin-workers`**: `media/packs.rs` (pin → store tree → WGSL and textures), `media/pictures.rs` (generators).
- **`fin-node`**: `registry/pins.rs` (pins built from installed packages; `pack_param_specs`).
- **`fin-node`**: `registry/pins.rs` (pins built from installed packs; `pack_param_specs`).
- **`fin-registry`**: `store/{mod,tree,place}.rs` (split; removal and placement by `(version, treeHash)`).
- **finisherd**: `src/plugins/pins/{pin,resolve,index,retain,missing}.ts`, `src/plugins/pins-rpc.ts`, `control/migrations/plugins/0014.ts`; `src/media/{codec-backends,matte-run,audio-process}.ts`; jobs in `src/jobs/kinds/`.
- **`fin`**: `crates/fin/src/registry/{plugin_pins,slots}.rs`.
- **`fin-plugin-test`**: `src/profiles/{codec,matte,shader,audio}.rs`. **`fin-analyze`**: the `key-matte` producer.

**Tech stack:** one new dependency, **`naga`** (MIT OR Apache-2.0, pl §20 "WGSL validation"), at `30.0.1`, the version `wgpu 30.0.1` already resolves in `Cargo.lock`, so the tree keeps one copy; `rtk pnpm check:crate-age` before merge.

## Global Constraints

- MIT; no GPL/LGPL/AGPL/SSPL/EUPL dependency in shipped code. A copyleft **codec plugin** is a separately installed plugin, never linked (pl §10.1; arch D10's exception does not apply to it). **Every dependency ≥ 7 days old at its pin** (`rtk pnpm check:dep-age`).
- **Primitive ops live only in `fin-core`, one module per op** (D24): `plugin.pin`, `plugin.unpin`, `plugin.repin`, `slot.set`, `slot.remove`, each with inverse, footprint and the four registration places above. A plugin defines data, never an op.
- **One model step per change** (owner's bump-per-change rule; fc §3.7, §14.0 answer 5): pins take the next free `REAL_SCHEMA_VERSION` when Task 4 merges, slots the next after when Task 8 merges. No number is reserved; each step records its D39 class in the upgrade tables (owner question 3), with frozen `snapshot_v*`/`record_v*` and goldens.
- **Generated TypeScript types:** every new model or protocol type derives `JsonSchema`, is listed in `crates/fin-store/examples/export_schema.rs` and regenerated with `rtk pnpm --filter @finisher/core-types generate`; never hand-written.
- **Feature ids:** each kind made consumable gets its `kind:<key>` id in `HOST_FEATURES` **in the commit that serves it**; each new model member its `model:` id; each new host call its `call:` id (fc §3.1). Until then a manifest naming the kind stays `PLUGIN_CONTRIBUTION_UNSUPPORTED {kind, feature}`.
- **Errors** are rows in `crates/fin-errors/src/codes/<feature>.rs` with typed details, added in the first task raising each; a row's class fixes the exit. New RPCs, job kinds, `fin` commands and codes go in their feature module, never a generated index (`pnpm regen`; `pnpm regen --merge` in a conflicted merge).
- **File sizes:** non-test ≤ 600 lines, tests ≤ 1,500; re-count with `wc -l` before editing; split first (`footprint.rs`, `stages/mod.rs`, `lifecycle.ts`, `store.rs` each need a split before they grow).
- **Determinism:** built-ins keep their stages, blocks and renders; `RENDER_VERSION` (`crates/fin-media/src/version.rs:16`, 5) moves only if a built-in's pixels change, which no task here does. Pack shaders have no CPU twin; their oracle is the software-adapter GPU render at the T1/T5 numbers (owner, 2026-11-23; pl §10.4 point 6).
- **Disk:** one `CARGO_TARGET_DIR` per worktree, outside the checkout; `df -h` before a full build.
- **Testing:** `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e`; Batch D also runs `rtk cargo test -p fin-compositor --features oracle` on a lavapipe runner.

## Batches

| Batch | Tasks | Needs | Can run beside |
|---|---|---|---|
| **A** Pins and the stage ABI (**unblocks #924**) | 1–6 | integration (now); owner questions 1, 2, 3 | B (7) |
| **B** Slots, path writes, array history (**unblocks #924**) | 7–10 | 7: integration; 8–10: Tasks 4, 6; owner questions 3, 4 | A |
| **C** Pin retention in the store (#328) | 11–14 | Task 6; owner questions 5–8 | D, E |
| **D** Pack shaders drawn (effects, transitions, generators, LUT packs) | 15–20 | Tasks 3, 6; owner questions 1, 9, 10, 11 | C, E |
| **E** Code plugins (codecs, mattes, audio) | 21–26 | integration (8B, 6B, 6D, 6E); 26 also owner question 12 | C, D |
| **F** Conformance, edit presets, docs | 27–30 | D, E; 28 also owner question 13 | — |

**Unblocks 8K:** #924 (8K Task 15) needs Tasks **1–6** (pinned pack `ParamSpec`s the inspector binds, through `fin-node`'s `pack_param_specs`; the stage ABI check `view` uses, Task 3) and Tasks **7–10** (slots consumable, `slot.set|remove` with `path`, the shared pointer vectors, and the array history tests). 8K Task 19 needs Tasks 9 and 10.

**Shared files (serialise the commits that touch them):**
- `crates/fin-core/src/model/mod.rs` and `upgrade/steps.rs`: Task 4 (pins step), Task 8 (slots step). Task 8 rebases on Task 4 and takes the next number.
- `crates/fin-core/src/ops/{mod,defs,dispatch}.rs`, `apply.rs`: Tasks 5, 9.
- `crates/fin-plugin-api/src/features.rs` `HOST_FEATURES`: Tasks 6, 9, 16, 18, 19, 20, 21, 24, 26 (8I, 8J, 8K add theirs; rebased at merge).
- `crates/fin-plugin-api/src/manifest/contributes.rs`: Tasks 2, 7, 21, 24, 26 replace their key's unsupported branch with a typed member.
- `crates/fin-errors/src/codes/plugins.rs`: Tasks 3, 5, 6, 9, 14, 21; split into `codes/plugins/media.rs` in Task 3 if the file would pass 600 lines.
- `crates/fin-compositor/src/stages/`: Task 16 splits `mod.rs` and creates `public/`; Tasks 17–19 add to it.
- `apps/finisherd/src/plugins/lifecycle.ts`: Task 12 splits it first; Tasks 13, 14 edit the split modules.

## Decisions taken here

These are implementation choices inside the specs; owner-level questions are in the last section.

1. **Owned `ParamSpec`s are `Cow`, not a second type** (pl §3.9 row 3): every `&'static` member of `ParamSpec`, `Scope`, `ParamType` and `DefaultValue` becomes `Cow<'static, _>`, built-ins stay `Borrowed` through `const` constructors, and `ParamSpec` gains `Deserialize`. A golden pins the serialised built-in table byte for byte (pl §3.9: "serialisation unchanged").
2. **The pack `ParamSpec` subset** is `Number`, `Bool`, `Enum`, `Color`, `Vec2`, `AssetRef` (asset inputs, pl §10.4 point 3); `Time`, `Rational`, `Size` and `Text` stay kernel-only until a pack needs them (a manifest naming one is `PLUGIN_MANIFEST_INVALID {reason: paramType}`). Each pack param is `vec4f`-packed in `ParamSpec` order (stage ABI 1).
3. **Pack kinds are consumable from Task 6, drawn from Batch D.** Between the two, a pinned pack effect, transition or generator validates and is edited, and renders as today's unknown kinds do (`LAYER_UNAVAILABLE {reason: notYet}`, export refused by preflight), the shape #314 built for transitions and generators. Integration is not a release; sub-project 11 ships only with Batch D in.
4. **The pin ops are modelled on `font.*`** (pl §3.9): the same pin twice is a no-op; a different version or tree is `PLUGIN_PINNED {id, pinned}` (use `plugin.repin`); the diff records `plugin/<id>`; the inverse of `plugin.pin` is `plugin.unpin`, of `plugin.unpin` a `plugin.pin` of the removed pin, of `plugin.repin` a `plugin.repin` back. Footprint: `Touch::Exists` on `plugin/<id>`; `plugin.repin` and `plugin.unpin` also **use** every item, transition and generator whose kind carries the pack's `@pub/name:` prefix (pl §10.4), so an intervening edit of such an item conflicts with a repin rather than being revalidated silently.
5. **Pins are built by the host, checked by the kernel.** `plugin.pin`'s payload is the full `PluginPin` (qualified kinds, specs, slot schemas, tree hash); finisherd builds it from the installed package and the kernel checks structure (kind grammar, spec subset, schema admission via `CompiledArgs::new` at pin and `CompiledArgs::pinned` at replay). A client never authors a pin: `plugin.pin` from a client is accepted only through finisherd's `plugin.pin` path, which replaces the payload with the one it built (as tx normalisation already rewrites short kinds, pl §10.4).
6. **Slot paths are compared decoded, by segment** (fc §3.7): `model/slot_path.rs` parses a pointer into decoded segments once; the footprint stores them; the prefix test compares whole segments. A golden table `crates/fin-core/tests/data/slot-pointers.json` is shared with 8K Task 15 (`pointer_segments_compared_decoded`).
7. **The prefix rule is a new `Touch::Path {slot, segments}`** on the target entity, judged in `rebase/footprint/slot_path.rs`: two path touches on one `(target, slot)` conflict (`SAME_PARAM`) when one segment list is a prefix of the other; a whole-value write is the empty list. Nothing else in `entity_conflict` changes.
8. **Short kind names resolve in finisherd's tx normalisation** (pl §10.4 "one server-side place"): `apps/finisherd/src/plugins/pins/resolve.ts` against the pins of the head the tx applies to; the op records the qualified kind; `EFFECT_KIND_AMBIGUOUS {candidates}` with the exact spelling in `fix`.
9. **The software-adapter oracle** is a test harness, not a product path: `fin-compositor` gains a `oracle` test feature that opens lavapipe (Linux) or WARP (Windows) with `force_fallback_adapter` and compares the platform GPU's render of a fixture plan against it at T1/T5; CI runs it on Linux.

## Batch A: pins and the stage ABI (unblocks #924)

### Task 1: Owned ParamSpecs and the lookup built-ins ∪ pinned — tier: opus — A

**Depends on:** integration.
**Files:** `crates/fin-core/src/params/mod.rs` (`Cow` members, `Deserialize`, `const` constructors), `params/effects.rs` (`find` takes a `&dyn SpecSource`), new `params/lookup.rs` (`SpecSource`, `BuiltinSpecs`, `PinnedSpecs` over a slice of pinned kinds; no model member yet), `params/item.rs` (generator params through the lookup), `ops/util/kind_params.rs`, `crates/fin-store/examples/export_schema.rs`; tests `crates/fin-core/tests/params_owned.rs`, `crates/fin-core/tests/data/builtin-specs.json` (golden).
**Failing tests first:** `builtin_specs_serialise_unchanged` (the golden of `specs()`), `builtin_specs_stay_borrowed`, `owned_spec_round_trips`, `lookup_prefers_builtin_then_pinned`, `unpinned_pack_kind_still_not_yet` (`PARAM_UNKNOWN {reason: notYet}` as today), `pinned_pack_param_found_by_qualified_kind`, `pinned_kind_never_matches_bare` (`glow` does not find `@a/looks:glow`), `pack_spec_subset_enforced` (Decision 2).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `refactor(core): owned ParamSpecs and a pinned spec lookup`.

### Task 2: Pack shader manifests: `effects`, `transitions`, `generators`, `luts` — tier: opus — A

**Depends on:** Task 1.
**Files:** `crates/fin-plugin-api/src/contribution.rs` (`ContributionKind::Generators`, `ALL: [_; 45]`), `manifest/media/{mod,params,effects,transitions,generators,luts}.rs` (entries `{kind, wgsl, params, stageAbi: 1, passes?, bounds?, textures?, inputs?}` per pl §10.4; a transition's every pass `Same`; `luts: [{name, file}]` with `.cube` checked by `fin-compositor`'s `parse_cube` through `ContentChecks`), `manifest/contributes.rs` (typed members replace the unsupported branches; still **not consumable**), `validate/media.rs` (`kind_name_strict`, `reserved_by`, `transition_reserved_by`, duplicate kinds, params against Decision 2, defaults in range); tests `crates/fin-plugin-api/tests/media_manifest.rs`.
**Failing tests first:** `bare_kind_minted_strict` (`[a-z][A-Za-z0-9]{0,63}`), `reserved_effect_kind_refused_at_lowest_host`, `crossfade_reserved_for_packs`, `duplicate_kind_refused`, `params_outside_subset_refused`, `default_outside_range_refused`, `transition_pass_not_same_refused`, `asset_input_names_asset_param` (pl §10.4 point 3, at most 4), `lut_file_parsed_at_validation`, `kinds_still_unsupported_until_served` (each names its `kind:` id).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): typed effects, transitions, generators and luts entries`.

### Task 3: Stage ABI 1 published: the prelude, `naga` validation, pass limits and `view` — tier: opus — A

**Depends on:** Task 2; **owner question 1** (the provisional ABI points), **owner question 14** (the `view` budget value; the constant may land with the recommended value and change before 8K Task 15 merges).
**Files:** `crates/fin-plugin-api/src/stage_abi.rs` → `stage_abi/{mod,header,prelude,validate,passes,view}.rs`, `stage_abi/stage_abi_1.wgsl` (header struct, host-declared bindings, premultiply helpers), `Cargo.toml` (`naga`), `crates/fin-errors/src/codes/plugins.rs` (`PLUGIN_MANIFEST_INVALID` reasons `stageSource`, `stageBinding`, `stagePasses`, `stageTextures`, `stageUniform`), `crates/fin-plugin-cli/src/cmd/validate.rs` (prints `naga`'s span); tests `crates/fin-plugin-api/tests/stage_abi_validate.rs`, `tests/data/stage/*.wgsl`.
**Failing tests first:** `prelude_header_matches_encode_header` (pl §10.4: reflects the prelude's header struct through `naga` against `encode_header`, scalar packing and zeroed reserved bytes included; the first test), `reserved_offsets_named_per_answer` (36 `progress`, 40 `duration`, per question 1), `pack_binding_refused`, `storage_buffer_refused`, `atomic_refused`, `derivative_refused`, `uniform_block_over_limit_refused`, `passes_over_eight_refused`, `pass_finer_than_input_refused`, `pass_graph_cycle_refused`, `static_textures_over_four_or_64mib_refused`, `pad_over_512_refused`, `transition_reads_a_and_b_by_role`, `view_shader_validated_as_single_pass` (fc §5.13: `source: preview | item`, no readback), `view_budget_constant_exported`, `fin_plugin_validate_prints_naga_span`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): publish stage ABI 1 with naga validation`.

### Task 4: `Project.plugins` and the pins model step — tier: opus — A

**Depends on:** Task 1; **owner question 2** (the pin's hash field and which hash), **owner question 3** (the step's D39 class).
**Files:** `crates/fin-core/src/model/plugins.rs` (`PluginPin {version, treeHash (per question 2), kinds: [{kind (qualified), role: effect | transition | generator, params: [ParamSpec]}]}`; `BTreeMap<PluginId, PluginPin>`, omitted when empty), `model/mod.rs` (`Project.plugins`, `REAL_SCHEMA_VERSION` + 1, the doc line), `upgrade/steps.rs` (the step and its class), `upgrade/snapshot_v<N>.rs`, `record_v<N>.rs`, `crates/fin-core/tests/upgrade_golden_v<N>.rs`, `Project::entity_ids` (pins keyed by plugin id, as font pins by face), `features.rs` (`model:project.plugins`), `export_schema.rs`, regenerated TS.
**Failing tests first:** `empty_plugins_omitted` (a project without pins keeps its bytes), `upgrade_from_14_adds_empty_plugins`, `pin_round_trips_owned_specs`, `pin_kinds_must_be_qualified_under_its_id`, `step_class_recorded` (question 3's answer), `older_reader_meets_floor_per_class` (additive: read in part, branch read-only `NEWER_FORMAT {class: additive}`; breaking: refused), `golden_v14_to_vN`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): Project.plugins for pinned packs (schema N)`.

### Task 5: `plugin.pin`, `plugin.unpin`, `plugin.repin` — tier: opus — A

**Depends on:** Task 4.
**Files:** `crates/fin-core/src/ops/{plugin_pin,plugin_unpin,plugin_repin}.rs` (Decision 4), `ops/{mod,defs,dispatch}.rs`, `apply.rs`, `rebase/seen_reads.rs`, `params/lookup.rs` (`PinnedSpecs` from `Project.plugins`), `ops/effect_add.rs`, `ops/transition_set.rs`, `params/item.rs` (a pinned kind validates; the `notYet` refusals stay for unpinned kinds), `crates/fin-errors/src/codes/plugins.rs` (`PLUGIN_PINNED {id, pinned}`, `PLUGIN_PIN_IN_USE {id, uses}`, `PLUGIN_REPIN_INVALID {id, problems}`), `crates/fin/src/registry/plugin_pins.rs` (`fin plugin pins` read-only); tests `crates/fin-core/tests/ops_plugin_pins.rs`.
**Failing tests first:** `pin_same_is_noop`, `pin_other_version_refused`, `pin_inverse_is_unpin`, `unpin_refused_while_kind_used` (an effect, a transition, a generator each), `repin_revalidates_every_user` (a dropped kind or an out-of-range value → `PLUGIN_REPIN_INVALID`, nothing written), `repin_conflicts_with_intervening_item_edit` (Decision 4's `uses`), `effect_add_pinned_kind_from_client`, `transition_set_pinned_kind_validates_params`, `generator_params_validate_against_pin`, `unpinned_kind_still_not_yet`, `same_log_validates_without_pack_installed` (pl §20 "Pins" row: replay needs no package).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): plugin.pin, plugin.unpin and plugin.repin ops`.

### Task 6: Pinning from installed packs, short names, and the kinds consumable — tier: opus — A

**Depends on:** Tasks 3, 5.
**Files:** `crates/fin-node/src/registry/pins.rs` (read the installed package's manifest from its store tree, validate, build `PluginPin`; `pack_param_specs(project, branch)` for 8K's `ContentChecks`, injected as `registry/host.rs` injects today), `apps/finisherd/src/plugins/pins/{pin,resolve}.ts`, `apps/finisherd/src/plugins/pins-rpc.ts` (`plugin.pin {projectId, branch?, id, version?}`, `plugin.repin`, `plugin.unpin`, each committing through the tx path with the host-built payload, Decision 5), `packages/contracts/src/rpc/plugin-pins.ts`, tx normalisation (Decision 8), `crates/fin/src/registry/plugin_pins.rs` (`fin plugin pin|repin|unpin`), `features.rs` (`kind:effects`, `kind:transitions`, `kind:generators`, `call:plugin.pin|repin|unpin`), `crates/fin-errors/src/codes/plugins.rs` (`EFFECT_KIND_AMBIGUOUS {candidates}`, `PLUGIN_NOT_INSTALLED` reused); tests `apps/finisherd/test/plugin-pins.test.ts`, `crates/fin-node/tests/registry_pins.rs`.
**Failing tests first:** `pin_builds_qualified_kinds_and_specs`, `pin_records_tree_hash` (question 2), `pin_of_uninstalled_or_disabled_refused`, `client_supplied_pin_payload_replaced`, `short_name_resolves_once_server_side` (the op records the qualified kind), `ambiguous_short_name_refused_with_candidates`, `builtin_short_name_wins`, `dry_run_returns_resolved_op`, `pack_param_specs_served_for_branch` (8K Task 15's input), `pinned_kind_renders_not_yet_until_batch_d` (Decision 3), `kinds_consumable_with_ids`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): pin effect packs from installed packages`.

## Batch B: slots, path writes and array history (unblocks #924)

### Task 7: The `slots` contribution — tier: sonnet — B

**Depends on:** integration.
**Files:** `crates/fin-plugin-api/src/manifest/slots.rs` (`{name, on: project | timeline | track | item | asset, schema, maxBytes ≤ 16384}`), `manifest/contributes.rs`, `validate/slots.rs` (schema through `fin_schema_subset` with `CompiledArgs::new`'s admission budgets; names `[a-z][A-Za-z0-9]{0,63}`, unique); tests `crates/fin-plugin-api/tests/slots_manifest.rs`. Still **not consumable** (Task 9).
**Failing tests first:** `slot_schema_in_subset`, `slot_schema_budget_refused`, `max_bytes_over_16k_refused`, `slot_on_closed_set`, `duplicate_slot_refused`, `slot_identity_is_qualified` (`@pub/name:<slot>`), `slots_unsupported_until_served`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): typed slots contribution`.

### Task 8: Slot values in the model and the slots model step — tier: opus — B

**Depends on:** Tasks 4, 7; **owner question 3** (class), **owner question 4** (where values live and what entity ops do with them).
**Files:** `crates/fin-core/src/model/plugins.rs` (`PluginPin.slots: [PluginSlotSchema {name, on, schema, maxBytes}]`), `model/plugin_slots.rs` (the storage per question 4), `model/mod.rs` (`REAL_SCHEMA_VERSION` + 1 after Task 4's), `upgrade/` step, frozen files, goldens, the entity ops question 4 names (split, duplicate, paste, remove and restore), id remaps (`refs_mut`), `features.rs` (`model:plugin.slots`), `export_schema.rs`, regenerated TS; tests `crates/fin-core/tests/plugin_slots_model.rs`, `upgrade_golden_v<N+1>.rs`.
**Failing tests first:** `slots_omitted_when_empty`, `upgrade_adds_nothing`, `slot_value_follows_entity_per_answer` (split, duplicate, remove and restore), `slot_data_survives_unpinned_plugin_removal` (fc §3.7), `per_plugin_project_cap_counted` (1 MiB), `step_class_recorded`, `golden_vN_to_vN1`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): plugin slot values (schema N+1)`.

### Task 9: `slot.set` and `slot.remove` with `path`, and the prefix conflict rule — tier: opus — B

**Depends on:** Tasks 6, 8.
**Files:** `crates/fin-core/src/model/slot_path.rs` (Decision 6), `ops/{slot_set,slot_remove}.rs`, `ops/{mod,defs,dispatch}.rs`, `apply.rs`, `rebase/footprint.rs` → `rebase/footprint/{mod,slot_path}.rs` (split first; Decision 7), `rebase/seen_reads.rs`, schema checks through `CompiledArgs::pinned` (its first production caller), `crates/fin-errors/src/codes/core.rs` (`SLOT_INVALID {reason: schema | pathUnknown | pathAppend | arrayStructure | notPinned | target, slot, path}`, `SLOT_TOO_LARGE {limit, bytes}`), `crates/fin-node/src/registry/pins.rs` (slot schemas in the built pin), `features.rs` (`kind:slots`), `crates/fin/src/registry/slots.rs` (`fin slot get|set|remove`, through `tx`), `crates/fin-core/tests/data/slot-pointers.json` (shared with 8K); tests `crates/fin-core/tests/ops_slots.rs`, `crates/fin-core/tests/slot_conflicts.rs`.
**Failing tests first:** `set_whole_value_checked_against_schema`, `set_path_checked_against_sub_schema_then_whole`, `path_unknown_refused`, `append_pointer_refused` (`pathAppend`), `set_index_inside_array_replaces`, `set_index_at_or_past_end_refused` (`arrayStructure`), `remove_with_index_last_segment_refused`, `whole_array_write_at_array_path`, `inverse_restores_or_removes_path`, `slot_needs_pin_and_matching_on`, `value_over_16k_refused`, `plugin_total_over_1mib_refused`, `footprint_prefix_conflicts` (equal and prefix conflict; `/ab` vs `/abc` and siblings do not), `pointer_segments_compared_decoded` (the shared table: `/a~1b` ≠ `/a/b`), `replay_uses_pinned_compile` (no admission budget at replay), `slots_consumable_with_id`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(core): slot.set and slot.remove with path-level writes`.

### Task 10: Store-level array history tests — tier: opus — B

**Depends on:** Task 9.
**Why:** fc §3.7 and §8.2 (revision 17, second review; §15 row 14): the footprint rule alone does not show that history behaves; 8K Tasks 15 and 19 depend on these tests.
**Files:** `crates/fin-store/tests/slot_array_history.rs` (through the op log, the conflict check, rebase and undo of `crates/fin-store/src/history_ops/`, two authors on one branch); fixes in `fin-core` or `fin-store` that the tests expose.
**Failing tests first:** `sibling_index_writes_both_commit` (`/list/1` and `/list/2` from two authors on the same base rev), `sibling_index_writes_rebase_over_each_other` (in both commit orders, each value lands on its own element), `sibling_index_undo_reverts_only_own_element` (both orders), `whole_array_conflicts_with_stale_element_write` (the element write commits first; the whole-array write sent on the older rev is a conflict), `stale_element_write_conflicts_with_whole_array` (the reverse order), `whole_array_undo_restores_array_after_element_edit_is_conflict` (an undo of the whole-array write over a later element write conflicts, never drops it), `different_keys_of_one_object_undo_independently`.
- [ ] Tests → FAIL; fix what they expose; → PASS. **Commit** `test(store): array history for path-level slot writes`.

## Batch C: pin retention in the store (#328)

pl §5.3's design (2026-11-19, #328), built here: an update or downgrade keeps every version a project on this server pins; nothing is removed while the server runs once pins exist; unreferenced versions go at the next start, after a full rebuild of the pin index, by exact tree identity.

### Task 11: The package store by exact tree identity — tier: opus — C

**Depends on:** integration; **owner question 2** (which hash names a tree).
**Files:** `crates/fin-registry/src/store.rs` → `store/{mod,tree,place}.rs` (split first): `remove_tree(id, version, treeHash)` in place of version-wide `remove`, used by `place`'s rollback, the bundled same-version rebuild and `store-sync`; placement never replaces a different tree at its destination (full-hash directory names, or a conflicting destination kept and the new tree placed beside it), lookup verifies the full hash; `apps/finisherd/src/plugins/store-sync.ts` keeps trees by identity; tests `crates/fin-registry/tests/store_tree.rs`.
**Failing tests first:** `remove_tree_leaves_other_tree_of_same_version`, `place_never_replaces_different_tree`, `lookup_verifies_full_hash`, `rollback_removes_only_tree_it_created`, `bundled_rebuild_keeps_old_tree` (until Task 12 can ask whether it is pinned), `store_sync_keeps_by_identity`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(registry): remove and place package trees by exact identity`.

### Task 12: The `plugin_pins` index and updates that keep pinned versions — tier: opus — C

**Depends on:** Tasks 6, 11.
**Files:** `apps/finisherd/src/plugins/lifecycle.ts` (split first: `lifecycle/{install,replace,remove}.ts`), `control/migrations/plugins/0014.ts` (`plugin_pins {projectId, branch, pluginId, version, treeHash}`), `plugins/pins/index.ts` (written as a pin commits, under the lifecycle lock; dropped with a deleted project; a pin commit checks its tree is installed or retained), `replace.ts` (an update or downgrade moves the installed row and keeps the replaced tree), `plugin.list` rows gain `retained: [{version, treeHash, projects}]`; tests `apps/finisherd/test/plugin-pin-retention.test.ts`.
**Failing tests first:** `pin_commit_writes_index_row`, `undo_and_merge_move_index_rows`, `update_keeps_pinned_version_tree`, `downgrade_onto_retained_tree_reuses_it`, `pin_to_retained_version_allowed`, `pin_to_absent_tree_refused`, `deleted_project_drops_rows`, `no_tree_removed_while_running`, `bundled_rebuild_keeps_pinned_tree`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): keep pinned package versions across updates`.

### Task 13: Removal at start after a full pin-index rebuild — tier: opus — C

**Depends on:** Task 12; **owner question 5** (whether history keeps trees alive).
**Files:** `apps/finisherd/src/plugins/pins/retain.ts` (at start, under the lifecycle lock: rebuild `plugin_pins` from every project's every branch head, and, per question 5, nothing else or also checkpoints; remove unreferenced retained trees by identity; a start that cannot read a project or a branch head removes nothing, as #310's plugin data), its call in the start sequence; tests `apps/finisherd/test/plugin-pin-gc.test.ts`.
**Failing tests first:** `start_rebuilds_index_from_heads`, `unreferenced_retained_tree_removed_at_start`, `stale_index_after_crash_repaired_before_removal`, `unreadable_project_blocks_all_removal`, `history_restore_per_answer` (a fork from a checkpoint or an undo restoring a removed pin: `PLUGIN_MISSING` with the reinstall fix, or kept alive), `installed_tree_never_removed`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): remove unpinned package versions at start`.

### Task 14: `plugin rm`, revoked and developer packs against pins; `PLUGIN_MISSING` by item — tier: opus — C

**Depends on:** Task 13; **owner questions 6, 7, 8**.
**Files:** `lifecycle/remove.ts` (question 6), revocation in `lifecycle.ts`/`advisories.ts` (question 7), `host/dev.ts` (question 8), `plugins/pins/missing.ts` (preflight and the worker report `PLUGIN_MISSING {item, plugin, version, treeHash}` with `fix` `fin plugin install <id>@<version>`), `crates/fin-errors/src/codes/plugins.rs` (`PLUGIN_MISSING`; `PLUGIN_PINNED_REMOVE {projects}` only if question 6 picks it), `crates/fin/src/registry/plugin.rs` (`plugin rm` flags per answer); tests `apps/finisherd/test/plugin-rm-pinned.test.ts`, `plugin-missing.test.ts`.
**Failing tests first:** `rm_of_pinned_version_per_answer`, `forced_rm_per_answer` (at once or at next start), `revoked_version_per_answer` (renders with a warning, or `PLUGIN_REVOKED` by item), `no_new_pin_on_revoked`, `dev_plugin_pin_per_answer` (refused, or snapshotted as a content tree), `project_from_elsewhere_reports_missing_by_item`, `missing_fix_names_id_version_and_hash`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): removal, revocation and developer packs respect pins`.

## Batch D: pack shaders drawn

### Task 15: The software-adapter oracle harness — tier: sonnet — D

**Depends on:** Task 3.
**Files:** `crates/fin-compositor/Cargo.toml` (`oracle` test feature), `crates/fin-compositor/tests/oracle/{mod,adapter,compare}.rs` (lavapipe on Linux, WARP on Windows, `force_fallback_adapter`; T1/T5 comparisons of media §13.2), CI job on a lavapipe runner (`.github/workflows/`, actions pinned to SHAs), media spec row 14 amended to name the oracle (owner decision 2026-11-23); tests `oracle_opens_software_adapter`, `oracle_matches_builtin_blur_at_t1` (a built-in against its CPU twin through the harness, to prove the harness), `oracle_reports_t5_failure_with_diff_image`.
**Failing tests first:** as listed.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `test(compositor): software-adapter oracle for pack shaders`.

### Task 16: Pack effects drawn through the stage ABI — tier: opus — D

**Depends on:** Tasks 6, 15; **owner questions 1, 9**.
**Files:** `crates/fin-compositor/src/stages/mod.rs` → `stages/{mod,builtin,public}.rs` (split first; built-ins unchanged), `stages/public/{pipeline,passes}.rs` (prelude + pinned WGSL → module; header via `encode_header` with `seed` over the effect id; params `vec4f`-packed; pass DAG with `Same`/`Level(k)`; static textures; `bounds.pad` growing only the processed picture, capped 512 px per side), `crates/fin-workers/src/media/packs.rs` (pin → store tree by full hash → sources and textures; GPU watchdog kept), the plan's effect state carrying the qualified kind, preflight `PLUGIN_MISSING`; tests `crates/fin-compositor/tests/pack_effects.rs` (oracle), `crates/fin-workers/tests/pack_effects.rs`.
**Failing tests first:** `pack_effect_drawn_matches_oracle`, `header_fields_per_pass` (`outSize`, `inSize`, `axisScale`, `itemTime`, `frame`), `seed_same_for_both_split_halves`, `item_time_over_split_per_answer` (question 9's split fixture), `nonzero_source_in_fixture`, `pad_grows_processed_picture_only`, `multi_pass_dag_levels`, `static_texture_read_raw`, `missing_pack_is_plugin_missing_by_item`, `builtin_renders_unchanged` (golden; `RENDER_VERSION` unchanged), `watchdog_kills_hung_pass`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(render): draw pack effects through stage ABI 1`.

### Task 17: Asset inputs on pack effects — tier: opus — D

**Depends on:** Task 16; **owner question 10** (scope of derived assets).
**Files:** `stages/public/inputs.rs` (up to 4 `AssetRef` params bound after the host's inputs and the static textures, `textureLoad` at the item's source time by the nearest-frame rule), the worker's input decode, the uniform preflight issue for a missing input, `asset.remove` guard through `Effect`'s id walk (already finds asset params, pl §10.4 point 3); tests `crates/fin-compositor/tests/pack_effect_inputs.rs`, `crates/fin-workers/tests/pack_effect_inputs.rs`.
**Failing tests first:** `asset_input_bound_in_order`, `asset_input_nearest_frame_at_source_time`, `missing_input_is_uniform_preflight_issue`, `asset_remove_guarded_by_input_param`, `id_remap_reaches_input_param`, `input_kinds_per_answer`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(render): asset inputs for pack effects`.

### Task 18: Pack transitions drawn through the two-input form — tier: opus — D

**Depends on:** Task 16; **owner question 1**.
**Files:** `stages/public/transition.rs` (bindings: 0 header and params, 1 side A outgoing, 2 side B incoming by the layers' `role`, then earlier passes, static textures, asset inputs; every pass `Same`; `itemTime` from `cut − d/2`, `duration`, `progress` the record's `curve` of the raw position), the frame plan's mapping of the scheduler's accumulations to roles, `ops/transition_set.rs` (a pack kind on an audio track refused by policy, pl §10.4 point 4), `features.rs` (nothing new; `kind:transitions` is Task 6's); tests `crates/fin-compositor/tests/pack_transitions.rs`.
**Failing tests first:** `pack_transition_matches_oracle`, `output_is_a_at_0_and_b_at_1` (T1), `mix_progress_equals_dissolve`, `equal_power_curve_applied`, `sides_by_role_not_layer_order`, `pack_transition_on_audio_track_refused`, `unknown_pack_transition_still_cut_with_not_yet`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(render): draw pack transitions`.

### Task 19: Generator items created and drawn — tier: opus — D

**Depends on:** Task 16; **owner question 1**.
**Files:** `stages/public/generator.rs` (no picture input; first pass `inSize = outSize` = timeline frame; `seed` the item's stored seed; `itemTime` the generator's source time `sourceIn + local`), `crates/fin-workers/src/media/pictures.rs` (`ItemKind::Generator` drawn instead of `not_yet()`), the item-creation op's `notYet` refusal lifted for a pinned generator kind (`params/item.rs`, the item insert path), `features.rs` (`model:item.generator` served); tests `crates/fin-compositor/tests/generators.rs`, `crates/fin-core/tests/generator_params.rs` (extended).
**Failing tests first:** `generator_matches_oracle`, `generator_continuous_over_split` (source time), `generator_nonzero_source_in`, `generator_seed_copied_by_split`, `client_creates_pinned_generator`, `unpinned_generator_still_not_yet`, `generator_effects_and_masks_apply`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(render): generator items from pack shaders`.

### Task 20: LUT packs — tier: sonnet — D

**Depends on:** Task 6; **owner question 11** (how a pack LUT reaches the `lut` effect).
**Files:** per question 11: (a) `plugin.content.get {kind: lut, name}` and `fin effect add lut --from @pub/pack:<name>` copying the file into the project as a `lut` asset through `asset.add` (`apps/finisherd/src/plugins/content.ts`, `crates/fin/src/registry/…`), or (b) a pinned-LUT parameter form; `features.rs` (`kind:luts`); tests `apps/finisherd/test/plugin-luts.test.ts`.
**Failing tests first:** `lut_pack_consumable_with_id`, `lut_applied_per_answer`, `lut_renders_as_builtin_lut`, `lut_travels_without_pack` (answer (a)) or `lut_missing_is_plugin_missing` (answer (b)), `invalid_cube_refused_at_install`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): LUT packs`.

## Batch E: code plugins

### Task 21: `codecBackends`: the contribution, the capability report and selection — tier: opus — E

**Depends on:** integration.
**Files:** `crates/fin-plugin-api/src/manifest/media/codecs.rs` (`{id, decode: [{codec, profiles, bitDepths, chroma}], encode, demux, mux, priority, bitExact, licence}`, pl §10.1; permission `media:file`, high), copyleft acknowledgement and "only from a registry the owner added" in `crates/fin-registry/src/plan/checks.rs`, `crates/fin-codecs/src/registry.rs` and `crates/fin-media/src/backend.rs` (plugin backends listed with `VendorClass::Plugin`; chosen by capability, never by name; a nonconformant one listed but not selectable), `features.rs` (`kind:codecBackends`), `crates/fin-errors/src/codes/plugins.rs` (`CODEC_BACKEND_NONCONFORMANT {id, failures}`); tests `crates/fin-codecs/tests/plugin_backends.rs`, `crates/fin-registry/tests/plan.rs`.
**Failing tests first:** `codec_backend_typed_and_consumable`, `copyleft_backend_needs_acknowledgement`, `copyleft_backend_only_from_owner_registry`, `capability_report_lists_plugin_backend`, `template_never_names_backend`, `nonconformant_backend_listed_not_selectable`, `hevc_export_selects_plugin_encoder_when_conformant`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): codec backends in the capability report`.

### Task 22: The process codec backend: `codec.*` and `demux.*` over `fin-shm` — tier: opus — E

**Depends on:** Task 21.
**Files:** `crates/fin-plugin-api/src/protocol/codec.rs` (`codec.open {kind, stream, config}` → `{session, caps}`, `codec.packets`, `codec.frames`, `codec.flush`, `codec.close`; `demux.open`, `demux.read`), `crates/fin-workers/src/media/codec_plugin.rs` (the media worker as client; the plugin a `HelperSpec {kind: codec, profile: worker}` sibling, media §3.2 item 4), the per-job read grant of one source file (`media:file`), `fin-plugin-sdk` `src/codec.rs`, `@finisher/plugin-sdk` none (Rust only; a TS codec is not useful); tests `crates/fin-workers/tests/codec_plugin.rs` with a test backend in `crates/fin-plugin-test/fixtures/codec-echo/`.
**Failing tests first:** `decode_round_trip_through_rings`, `encode_round_trip_through_rings`, `demux_reads_only_granted_file`, `flush_and_close_release_rings`, `crash_mid_stream_fails_job_typed`, `cancel_within_2s`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(media): the process codec backend protocol`.

### Task 23: The `codec` conformance profile — tier: sonnet — E

**Depends on:** Task 22.
**Files:** `crates/fin-plugin-test/src/profiles/codec.rs` (media §13.5's checks: bit-exactness where `bitExact`, frame count and order, timestamps, profiles and bit depths as declared, cancel, crash recovery), `src/lib.rs` (`codec` maps to a profile, not "8H"), the install-time result feeding Task 21's selectability; tests `crates/fin-plugin-test/tests/codec_profile.rs`.
**Failing tests first:** `codec_profile_passes_reference_backend`, `codec_profile_catches_reordered_frames`, `codec_profile_catches_undeclared_depth`, `failing_backend_marked_nonconformant`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): the codec conformance profile`.

### Task 24: `matteProducers`: the contribution, `matte.run` and the `matte` profile — tier: opus — E

**Depends on:** integration.
**Files:** `crates/fin-plugin-api/src/manifest/media/mattes.rs` (`{id, subjects: [person | foreground | object | key], prompted, temporal, maxSide, resources}`), `protocol/matte.rs` (`matte.run {asset, range, size, prompts?}`; rgb8 in through `in/`, gray8 out through `out/`, one per source frame, in order), `apps/finisherd/src/media/matte-run.ts` and `src/jobs/kinds/media.matte.run.ts` (the producer's output written as `media.matteEncode`'s chunk files; the test-hooks producer stays for tests), `fin-plugin-sdk` `src/matte.rs`, `crates/fin-plugin-test/src/profiles/matte.rs` (frame count and order, value range, size, declared determinism, cancel within 2 s, crash recovery), `features.rs` (`kind:matteProducers`); tests `apps/finisherd/test/matte-run.test.ts`, `crates/fin-plugin-test/tests/matte_profile.rs`.
**Failing tests first:** `matte_producer_typed_and_consumable`, `matte_run_feeds_matte_encode`, `frames_one_per_source_frame_in_order`, `short_output_refused_typed`, `matte_asset_registered_and_usable_as_mask`, `matte_profile_checks`, `no_producer_still_matte_producer_unavailable`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): matte producers`.

### Task 25: `@finisher/key-matte`, the reference producer — tier: sonnet — E

**Depends on:** Task 24.
**Files:** `crates/fin-analyze/src/key_matte/{mod,chroma,luma,spill,edge}.rs` (chroma and luma keying with spill and edge controls, no model; deterministic), `resources/plugins/bundled/key-matte/finisher-plugin.json`, its `BUNDLED_PLUGINS` row (generated by `crates/fin-node/build.rs` from `resources/plugins/bundled/`); tests `crates/fin-analyze/tests/key_matte.rs` (permissively licensed synthetic green-screen fixtures generated in the test, no committed media).
**Failing tests first:** `green_key_matches_expected_alpha`, `luma_key_threshold`, `spill_suppression_bounded`, `edge_softness_monotonic`, `key_matte_passes_matte_profile`, `deterministic_across_runs`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(analyze): key-matte reference producer`.

### Task 26: `audioProcessors`: offline processing to a new audio asset — tier: opus — E

**Depends on:** integration; **owner question 12** (how the processed copy attaches, and the profile).
**Files:** `crates/fin-plugin-api/src/manifest/media/audio.rs` (`{id, process: [denoise | isolateVoice | …], rates, channels, resources}`), `protocol/audio.rs` (`audio.process {asset, range, params}`; PCM in through `in/`, out through `out/`), `apps/finisherd/src/media/audio-process.ts`, `src/jobs/kinds/media.audio.process.ts` (writes a new audio asset, content-addressed), the attach builder per question 12 (`fin-core` `compose`), `crates/fin-plugin-test/src/profiles/audio.rs` (per answer), `features.rs` (`kind:audioProcessors`); tests `apps/finisherd/test/audio-process.test.ts`.
**Failing tests first:** `audio_processor_typed_and_consumable`, `processed_copy_is_new_asset`, `sample_count_and_rate_preserved`, `attach_per_answer`, `undo_restores_original_audio`, `cancel_within_2s`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): offline audio processors`.

## Batch F: conformance, edit presets, docs

### Task 27: The pack shader profile and the effect-pack template — tier: sonnet — F

**Depends on:** Tasks 16–19.
**Files:** `crates/fin-plugin-test/src/profiles/shader.rs` (every entry renders on the software adapter; transitions A at 0 and B at 1 within T1; split and nonzero `sourceIn` fixtures; determinism over two runs), `crates/fin-plugin-cli/src/cmd/new.rs` (`--template effect-pack`), `examples/plugins/effect-pack/` (a glow effect, a wipe transition, a gradient generator, a LUT); tests `crates/fin-plugin-test/tests/shader_profile.rs`, e2e `scripts/e2e/effect-pack.mjs` (install, pin, apply, render, repin, unpin refused while used).
**Failing tests first:** `shader_profile_passes_example_pack`, `shader_profile_catches_transition_not_a_at_0`, `template_pack_validates`, `e2e_effect_pack_round_trip`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): pack shader profile and effect-pack template`.

### Task 28: `editPresets` — tier: opus — F

**Depends on:** Task 6; **owner question 13** (whether 8H builds them, and their shape). On answer (b) this task leaves 8H.
**Files:** per answer: `crates/fin-plugin-api/src/manifest/media/presets.rs`, a `fin-core::compose` builder that expands a preset into ordinary ops (effect chains of kernel or pinned pack kinds, transition defaults), `features.rs` (`kind:editPresets`); tests `crates/fin-core/tests/compose_edit_presets.rs`.
**Failing tests first:** `preset_expands_to_ordinary_ops`, `preset_pack_kinds_need_pins`, `preset_copied_not_referenced`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): edit presets`.

### Task 29: The spec as built and the catalogue — tier: sonnet — F

**Depends on:** Tasks 1–27.
**Files:** pl §1.3 and §4.2 (`slots` un-cut, `generators` added), §3.9 (as built, the two step numbers and classes), §5.3 (#328 as built), §10 (each subsection's as-built note, the owner answers), a §24-style "8H as built" section; fc §2.6 (G3, G5 closed), §3.3 and §3.7 status cells; arch D47, D48 statuses; media §5.1, §13.2 row 14; the generated catalogue (`HOST_FEATURES` drift gate) regenerated; handbook pages for effect packs, slots and codec plugins; tests: `rtk pnpm gates` (drift and doc gates).
**Failing tests first:** `catalogue_drift_gate_green` (the gate fails before the catalogue is regenerated).
- [ ] Gates → FAIL; update; → PASS. **Commit** `docs(specs): sub-project 8H as built`.

### Task 30: Cross-platform validation — tier: sonnet — F

**Depends on:** Tasks 16–27.
**Files:** the oracle and profiles on macOS (Metal) and Windows (D3D12, WARP oracle), the codec backend helper on all three OSes under `fin-sandbox`'s `worker` profile; results recorded in Task 29's as-built section; fixes on the branch.
**Failing tests first:** `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace` and `rtk pnpm e2e` on each OS; any failure is reproduced as a named test before its fix.
- [ ] Run → record → fix. **Commit** `test(plugins): 8H on macOS, Windows and Linux`.

## Open questions for the owner

Answer questions 1–4 first: Tasks 3, 4 and 8 wait on them, and with them 8K's #924. Each has a recommendation; none is decided here.

1. **Stage ABI points left provisional** (pl §10.4 points 1, 4, 5; media §5.1; fc §3.3): offsets 36 `progress: f32` and 40 `duration: f32`; the two-input transition form (sides by role, every pass `Same`, `progress` the record's `curve`); effects and generators under the extension (`progress` over the edit span, a generator's `itemTime` its source time). *Options:* (a) confirm all three as written; (b) confirm 1 and 5, defer pack transitions (no `transitions` kind in 8H); (c) other changes. *Recommendation:* (a); every part has a fixture in Tasks 16–19. **Blocks** Tasks 3, 16, 18, 19.
2. **What a pin records as its hash** (pl §10.4 #328 note, §20 row 38): the field is named `sha256` in pl §3.9 and §10.4 but would hold the BLAKE3 package tree hash, and that hash counts a file's executable class only on unix. *Options:* (a) rename to `treeHash`, pin the raw store tree hash, and refuse content packs that carry executable files (so the hash is the same on every OS); (b) rename, and pin a class-normalised hash with its own lookup rule beside the directory name; (c) keep the name `sha256` with the BLAKE3 value. *Recommendation:* (a). **Blocks** Tasks 4, 6, 11.
3. **The D39 class of the two model steps** (arch D39; fc §2.6 G5 "classed additive or breaking … by their plan"; pl §3.9 still says newer projects are refused by older code). *Options:* (a) both additive: an older reader keeps `plugins` and slot values verbatim, leaves the branch read-only, and already reports a pinned pack kind as `notYet` instead of drawing it differently; slots are opaque to eval; (b) pins breaking, slots additive; (c) both breaking. *Recommendation:* (a), proven by Task 4's and Task 8's floor tests. **Blocks** Tasks 4, 8.
4. **Where slot values live and what entity ops do with them** (fc §3.7 names targets and ops but no storage): *Options:* (a) a `pluginSlots` map on each target record (`Project`, `Timeline`, `Track`, an item's common part, `Asset`) keyed by qualified slot, travelling with the entity: a split copies it to both halves, duplicate and paste copy it, removal takes it and the restore brings it back; (b) one `Project.pluginSlots` table keyed by target id, which entity ops never touch (orphans swept by an internal op; id remaps walk it). *Recommendation:* (a): undo, merge and remaps already follow entities. **Blocks** Task 8.
5. **History and retained trees** (#328): a fork from a checkpoint, or an undo restoring an older pin, after a start removed its tree. *Options:* (a) history does not keep trees alive; the restored pin reports `PLUGIN_MISSING` with the reinstall fix, as a project from elsewhere does; (b) the index also counts pins in checkpoints and the undo window. *Recommendation:* (a) (pl §5.3's own). **Blocks** Task 13.
6. **`plugin rm` of a pinned version** (#328): *Options:* (a) `rm` retires the installed row and keeps pinned trees; `--force` deletes them and pins then render `PLUGIN_MISSING`; the forced deletion happens at the next start (keeps "no runtime removal"); (b) as (a) but `--force` deletes at once; (c) refuse with `PLUGIN_PINNED_REMOVE {projects}` unless confirmed. *Recommendation:* (a). **Blocks** Task 14.
7. **Revoked versions and existing pins** (#328): *Options:* (a) existing pins keep rendering, with a `pluginRevoked` preflight warning and export warning; no new pin or repin onto it; the fix offers a repin; (b) a revoked version does not render (`PLUGIN_REVOKED` by item), export refused. *Recommendation:* (a) for content packs (a validated shader under the GPU watchdog cannot read or send data), (b) for an advisory marked security-critical. **Blocks** Task 14.
8. **Developer plugins and pins** (#328; dev plugins have the `dev` sentinel, a mutable folder): *Options:* (a) not pinnable (`PLUGIN_MANIFEST_INVALID {reason: devPin}`); a developer packs and installs to test in a project; (b) `plugin.pin` of a dev plugin snapshots its folder into the store as a content tree with its hash, kept like any pinned tree, and `plugin.repin` re-snapshots. *Recommendation:* (b): dogfooding parity (fc §2) needs a pack under development to be used in a real project. **Blocks** Task 14.
9. **`itemTime` for effects across a split** (pl §10.4 point 5, "whether it should be content time is 8H's"): *Options:* (a) keep item time (a time-driven effect restarts at each half); (b) redefine `itemTime` as content time (changes the meaning of a published field before it ships); (c) keep `itemTime` and add `sourceTime: f32` at reserved offset 44 (stage ABI 1 allows header additions in reserved bytes). *Recommendation:* (c). **Blocks** Task 16 (and Task 3's prelude if (c)).
10. **Derived assets and asset inputs** (fc §14.0 answer 9: "planned with 8H"; fc §3.3's `artifact` mode): *Options:* (a) 8H binds asset inputs to existing project assets only (`matte`, image and video kinds), and the derived-asset concept (recipe, `project`/`machineLocal` policy, bake, `ARTIFACT_MISSING`) gets its own plan right after 8H, as §14.1 Q9 (a) recommended; (b) 8H builds the derived asset too (a model step of its own). *Recommendation:* (a). **Blocks** Task 17.
11. **How a pack LUT reaches the built-in `lut` effect** (fc §3.3 says "pinned by hash"; the effect stores an asset id, `params/effects.rs:159–161`): *Options:* (a) applying a pack LUT copies the file into the project as a `lut` asset (as `captionStyles` and `formatTemplates` copy), so it travels and needs no pin; (b) a LUT stays in the pinned pack and the `lut` effect gains a pinned-LUT reference (a model change). *Recommendation:* (a). **Blocks** Task 20.
12. **Offline audio processors: how the copy attaches, and conformance** (pl §10.2 "a builder swaps the item's audio to it"): *Options:* (a) the builder relinks an audio item (or the audio item linked to a video item) to the new asset over the processed range with `item.relink`; a video item with embedded audio and no linked audio item is refused with a fix to detach audio first; plus an `audio` conformance profile (sample count, rate, channels, cancel, crash); (b) a new `Item.audioSource` member (a model step) so a video item's audio can be replaced in place. *Recommendation:* (a) with the profile. **Blocks** Task 26.
13. **`editPresets`** (fc §3.5: shape new, "8H and sub-project 11"; fc §8.2 row 8H): *Options:* (a) 8H designs and builds them (Task 28); (b) sub-project 11 owns them with its template packs; 8H ships none. *Recommendation:* (b): no consumer needs them before sub-project 11, and the shape is not designed. **Blocks** Task 28.
14. **The `view` per-window pass budget** (fc §5.13: "8H … gives it a per-window pass budget"; no number in the specs): *Options:* (a) 16 passes per window per frame across all `view` elements, each view a single pass, a view over budget not drawn with a notice; (b) a per-view limit only. *Recommendation:* (a). **Blocks** Task 3's constant (and 8K Task 15's reference to it).
