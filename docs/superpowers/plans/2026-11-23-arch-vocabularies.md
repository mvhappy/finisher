# Architecture decisions: open vocabularies and pinned presets (D47, D48) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

*Written 2026-11-23 (CET) for the owner's architecture decisions of 2026-11-19 (arch §2 rows D47, D48). Issues: #314 (masks, transitions, generator items), #315 (stage ABI, cheap-now part only), #316 (caption presets and safe zones copied into the record). Read for it: arch spec rows D39, D47, D48, §6.2, §12.4, §14.2; sub-project 4 spec §3.2, §4.9.5, §4.9.6, §5.1, §5.5; media spec §4.4, §5.1, §11.3, §11.4, §13.2; plugins spec §10.3, §10.4; plugins-first-class spec §2.5, §3.3, §4.1; plans `2026-11-19-arch-plugins.md` (Task 5, the recorded #315 design) and `2026-11-19-arch-schema9.md` (on branch `arch-d40-schema9`; called "the schema 9 plan" below).*

**Scope.** One Gitea issue per group of tasks, each task on its own branch from the integration branch `sp4c-edit-breadth` unless stated:

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #316 | D48 | `arch-316-frozen-tables` | code, no format change |
| 2 | #315 | D48 | `arch-315-stage-abi-contract` | design amendments + contract constants |
| 3 | #314 | D47 | `arch-314-generator-member`, stacked on `arch-d40-schema9` | code, rides the 8 → 9 step (owner question 2) |
| 4 | #316 | D48 | `arch-316-caption-pins` | code, additive model step |
| 5 | #314 | D47 | `arch-314-transition-kinds` | code, additive model step |
| 6 | #314 | D47 | `arch-314-mask-list` | code, additive model step (model, ops, eval) |
| 7 | #314 | D47 | `arch-314-mask-render`, stacked on Task 6 | code (both compositors) |

**Not in this plan (8H).** Pack effects, pack transitions and pack generators that render: the pack manifest entries, `plugin.pin` and `Project.plugins`, `naga` validation, the frozen prelude `stage_abi_1.wgsl`, the compositor's public stages. Task 2 records their ABI design so 8H builds against one header; #315 stays open until 8H lands.

**Decided, not reopened here.** Primitive ops stay kernel (D24): every new op below is a `fin-core` module. Steps are additive or breaking with the checkable rule of the schema 9 plan Task 1 point 2 (D39). The stage ABI is the only public effect ABI (D48; design in plugins §10.4).

**The persisted-format decision (asked by #314 and #316).** Schema 9 is planned and in progress (`arch-d40-schema9`: plan final, owner answers recorded 2026-11-23, no code yet) and scopes D47 out.

- **Decided (design review, 2026-11-23): masks, transition parameters and caption pins take following additive steps, not schema 9.** Each is expressible as new optional fields, new ops and new union members, so under the schema 9 plan Task 1 point 2 each is additive; adding them to the 8 → 9 step would freeze shapes in a frozen upcaster's neighbourhood before a renderer has used them, and would widen a branch whose step files (`upgrade/mod.rs` 462 lines, `ops/asset_update.rs` 596) are at the size limit. They are also the first real additive steps, which the tolerant reader (schema 9 plan Task 3) and D49's skew test otherwise meet only as synthetic values.
- **The generator item kind is the exception: it cannot be additive.** A reader that does not know an item kind skips its `item.insert`; a ripple or overwrite insert moves or carves items the reader does know, so its known state would be wrong, which Task 1 point 2's third bullet classes as breaking. It therefore rides 8 → 9 as a structural member (Task 3), or needs a second breaking step with 8H. That choice is owner question 2; Task 3 states exactly what changes in the schema 9 plan.
- **Each additive task takes the next free schema number when it lands** ("bump per change", sub-project 4 §3.2): 10, 11, 12 in landing order if nothing else lands between. What one additive step changes, in every task below ("the step files"): `crates/fin-core/src/model/mod.rs` (`SCHEMA_VERSION` and its doc line); `crates/fin-core/src/upgrade/steps.rs` (new in the schema 9 plan Task 1: one `Step {from: n, class: Additive, run: identity}` row in each table, `n` appended to `CLIENT_TX_IDENTITY_FROM`, `MIN_READER_SCHEMA` stays 9); no migration in `crates/fin-store/src/migrations/` (schema 9 plan Task 4 point 2); `crates/fin-plugin-api/src/features.rs` (`HOST_FEATURES` gains one `Feature::Model(..)` row per new op and member); `crates/fin-plugin-sdk/src/model.rs` and `public-api.json` (new names, new entry); `packages/core-types/schema/fin-core.schema.json` and `src/generated/index.ts` (regenerated, never hand-written); fixtures whose records now carry `schemaVersion: n+1, minSchemaVersion: 9`.

**Global constraints.** `AGENTS.md`: non-test files ≤ 600 lines (splits are named per task), one op per module, generated TS only, one `CARGO_TARGET_DIR` per worktree outside the checkout, `df -h` before a full build. Eval stays arithmetic-only where plans are hashed (`scripts/check-eval-floats.mjs`). No built-in render changes: `RENDER_VERSION` (`crates/fin-media/src/version.rs:12`) stays 4 in every task; a task that would move an existing golden stops and reports.

**Review batches.** Each batch ends with a Codex review of its branches against this plan and the cited spec sections; findings are fixed before the next batch starts.

- **Batch 1 (start now):** Tasks 1, 2.
- **Batch 2 (inside the schema 9 stream's batch 3, if owner question 2 is answered 1):** Task 3.
- **Batch 3 (after schema 9 merges into the integration branch):** Task 4, then Task 5 (rebased on 4: both edit the step files).
- **Batch 4 (after 6F, #148, has landed the compositor files it holds):** Tasks 6 and 7, reviewed and landed together so no release holds masks that validate and do not render.

---

## Task 1 (#316, arch D48): names read frozen tables

**Problem.** Three places read the live built-in tables by name, so a release that retunes a table changes committed projects:

- Render: `captions::style_of` (`crates/fin-core/src/captions/mod.rs:44-50`) resolves `preset:<name>` from `presets::PRESETS` (`captions/presets.rs:137`), and `eval/caption_paint.rs:80-82` resolves `CaptionStyle.safe_zone` (`model/caption.rs:78`) from `presets::ZONES` (`captions/presets.rs:40`). Consumers of the resolved style: `eval/caption.rs:49`, `layout.rs:236`, `view/mod.rs:335`, `captions/overflow.rs:37`, `crates/fin-node/src/fonts/scan.rs:37`.
- **Replay** (not in the D48 notes): `style.add {from: "preset:<name>"}` copies the preset inside the op (`ops/util/caption.rs:169-174`, called from `ops/style_add.rs:61`), and a reset `style.set` and `style.add` without `from` start from `CaptionStyle::default()` (`model/caption.rs:90-119`). A log replayed by a release with other tables or defaults builds another state than the writer's, which breaks D5 before any render.
- Block splitting at import reads the preset's `maxChars`, `maxLines`, `gap` (`compose/captions.rs:31`); that is a builder, so reading the live table there is correct.

**Files.** New `crates/fin-core/src/captions/frozen_v1.rs` (the four presets and five zones as of today, the default style, each literal; never edited); `captions/presets.rs` (becomes the **catalogue**: what builders and `fin style ls` offer, free to change); `captions/mod.rs` (`style_of` reads `frozen_v1`; re-exports); `eval/caption_paint.rs` (`zone` reads `frozen_v1`); `ops/util/caption.rs` (`base_style` reads `frozen_v1`); `model/caption.rs` (`Default for CaptionStyle` delegates to `frozen_v1::default_style`); `params/style.rs` (`SAFE_ZONES` documented as the frozen v1 names); tests `crates/fin-core/tests/captions.rs`, new `crates/fin-core/tests/captions_frozen.rs`.

**Open design points** (recommendation first).

1. **How records that name a preset or a zone today read.** (a) *Recommended:* a name written before copying existed means the **frozen v1 values, forever** (D5: nothing existing changes meaning). No upcaster rewrites old records. (b) A breaking step whose upcaster materialises every named preset into a project style and every zone into numbers: rewrites `caption.setStyle`, `item.insert`, `style.add`, `style.set` and their inverses in every stored record for a result (a) gives by a table. (c) Leave the live tables and rely on copying for new writes only: old projects still move.
   - Decided (design review, 2026-11-23): (a). The catalogue and the frozen tables are equal today; a test pins the frozen ones by hash, not their equality.
2. **Animation presets** (`none|pop|karaoke|fade|slideUp`, constants in `eval/caption_animate.rs:26-27` and the spans in its arms). (a) *Recommended:* not copied. An animation is a **kind** (behaviour in code, like an effect kind or a transition kind), not a table of values: its meaning is frozen under D5, a retune ships as a new kind or as new optional parameters whose defaults are today's constants (an additive step), and a golden pins today's output. (b) Copy the constants into the style (`animation: {kind, peak, span, ...}`): the curve's form stays code either way, so the copy pins half of it and makes four constants public parameters nobody asked for.
   - Decided (design review, 2026-11-23): (a); the specs say "animation kinds".
3. **Registry defaults** (`DefaultValue` in `params/style.rs`, what a reset returns to). Same rule as (1): they are part of the frozen set and the golden covers `CaptionStyle::default()`.

**Steps.**

- [ ] 1.1 Failing tests in new `crates/fin-core/tests/captions_frozen.rs`: `frozen_tables_hash` (BLAKE3 of the canonical JSON of `frozen_v1`'s presets, zones and default style equals a committed constant; fails: module missing); `preset_reference_resolves_frozen` and `zone_name_resolves_frozen` (with a new test-only catalogue override `captions::presets::with_catalogue` behind the existing feature `test-work`, a retuned `preset:bold` and a retuned `tiktok` leave `resolve_style`, `caption_origin` and `layout_width` unchanged; fail today: both read the one table); `style_add_from_preset_replays_frozen` (the same override leaves the state after `style.add {from: "preset:bold"}` unchanged); `animation_kinds_golden` (`eval/caption_animate::animate` through `eval_frame` for each kind at five local times equals committed values; passes today, pins point 2).
- [ ] 1.2 Run `rtk cargo test -p fin-core --test captions_frozen`; see the first four fail for the stated reasons.
- [ ] 1.3 Add `frozen_v1.rs`; point `style_of`, `zone`, `base_style` and `Default for CaptionStyle` at it; keep `presets()`, `preset()`, `safe_zones()`, `safe_zone()`, `safe_box()` as the catalogue API (their callers `crates/fin/src/commands/style.rs:201`, `compose/captions.rs`, `crates/fin-media/src/export/template.rs:378-380`, `crates/fin-node/src/test_registry.rs:182` are builders or checks at use, so they stay on the catalogue).
- [ ] 1.4 Module docs of `frozen_v1.rs`: "never edit; a change of a built-in is a catalogue change, and a record reaches it by copy (Task 4)". Add the hash test to the docs as the gate.
- [ ] 1.5 **Spec.** Record "Design (2026-11-23, #316): …" with points 1–3 in sub-project 4 §5.5 (under the D48 note, with the replay finding), media §11.4 and plugins-first-class §2.5, §4.1. No "As built" for copying yet (Task 4).
- [ ] 1.6 **Verify.** `rtk cargo test -p fin-core` (eval corpus `tests/eval_corpus/expected.json` and `tests/eval_frame_golden.json` unchanged: no re-bless); `rtk cargo test -p fin-node -p fin -p fin-media`; `rtk pnpm gates`. Commit: `fix(core): caption preset and safe-zone names read frozen tables (#316)`.

---

## Task 2 (#315, arch D48): the stage ABI contract, fixed now

**Problem.** The public stage ABI is recorded (plugins §10.4; `2026-11-19-arch-plugins.md` Task 5) and is 8H's to build. Nothing of it is in code: `Effect` is `{id, kind, enabled, params}` (`crates/fin-core/src/model/item.rs:283-290`), `EffectPlan` is `{id, kind, params}` (`eval/plan.rs:177-182`), the internal context is `StageContext` (`crates/fin-compositor/src/stages/mod.rs:119`), and `effects` and `transitions` are contribution kinds no host consumes (`crates/fin-plugin-api/src/contribution.rs:137-139`; reserved names in `effect_kinds.rs:17-25`). What would cost a breaking change if 8H found it after packs ship:

**Audit of the record and the contract (what must change now, and what need not).**

| Part | Finding | Now |
|---|---|---|
| `Effect` record | `kind` is already a `String` (a qualified `@publisher/name:kind` fits), `params` already carries `ParamValue::Asset` (`model/item.rs:381-387`), and every later need is an optional field or a new union member | nothing; a round-trip test pins it |
| `stageAbi` | belongs to the pack's entry and to the pin (`Project.plugins[].effects[].stageAbi`, 8H), never to `Effect`: an item names a kind, the pin names its ABI | nothing in the model; the constant below |
| Asset inputs | §10.4 plans a new `Effect.inputs`. Not needed: an input is a parameter whose `ParamSpec` type is asset, stored as `{"asset": id}`, exactly as `lut` stores its table; `Effect::refs_mut` (`model/item.rs:298-302`) already finds it, so `asset.remove` guards and id remaps work with no new field | design amendment |
| Seed inputs | §10.4: BLAKE3 over **item id and effect id**. `item.split` gives the right half a new item id and keeps effect ids (`ops/item_split.rs:4`), so the two halves of a split would render different noise | design amendment: effect id only |
| Header | 64 bytes, `outSize` 0, `inSize` 8, `axisScale` 16, `itemTime` 24, `frame` 28, `seed` 32, reserved to 64. Transitions and generators (Task 5, Task 3) need `progress` and a duration; taking them from the reserved bytes after packs exist is allowed, but two ABIs' headers then differ by history | reserve offsets now |
| Reserved bare kinds | only effect kinds are reserved; transition kinds `crossfade`, `dissolve` and generator kinds have no table | add tables |

**Files.** New `crates/fin-plugin-api/src/stage_abi.rs` (constants and the seed function, below); `crates/fin-plugin-api/src/effect_kinds.rs` (renamed role: gains `RESERVED_TRANSITION_KINDS` and `RESERVED_GENERATOR_KINDS` beside `RESERVED_EFFECT_KINDS`, one `reserved_by(table, required, kind)`); `crates/fin-plugin-api/src/lib.rs`; tests new `crates/fin-plugin-api/tests/stage_abi.rs`, `crates/fin-core/tests/model.rs` (one case). No compositor file, no manifest type, no `HOST_FEATURES` row (nothing is served).

**Open design points** (recommendation first).

1. **One header for effects, transitions and generators.** *Recommended:* `stageAbi: 1`'s 64-byte header gains two named fields from its reserved bytes, the same for all three: `progress: f32` at offset 36 and `duration: f32` at 40 (seconds). For an effect and a generator: `duration` is the item's, `progress` is `itemTime / duration` clamped to 0…1. For a transition: `duration` is the window's, `itemTime` is seconds since the window's start (`cut − d/2`), `progress` is the record's `curve` applied to the raw position (`linear`: `p`; `equalPower`: `3p² − 2p³`, as `eval/plan.rs:234-242` states for video), so `mix(a, b, header.progress)` in linear light is `dissolve`. Offsets 44…63 stay reserved and zero.
   - Decided (design review, 2026-11-23): as recommended.
2. **The two-input transition ABI.** *Recommended:* a pack `transitions` entry is `{kind, wgsl, params: [ParamSpec], stageAbi: 1}` written against the same prelude. Binding 0: the header, parameters from offset 64. Binding 1: side A, the outgoing composite; binding 2: side B, the incoming composite; both the full-frame premultiplied linear `rgba16float` pictures the compositor already builds at a transition (`crates/fin-compositor/src/transition.rs:38-56`: each side composited over the same backdrop as it would be with no transition), read with `textureLoad`. `outSize = inSize` = the frame in texels at the render scale. Static textures and asset inputs follow from binding 3 as for effects. Up to 8 passes (`Same` or `Level(k)`), the last writes the frame. Contract a conformance profile checks (8H): output equals A at `progress` 0 and B at 1 within T1's numbers. The built-in `crossfade` and `dissolve` are bare reserved kinds of the same vocabulary and keep their Rust mix and CPU twin (`transition::mix`, `transition.rs:137`); they are not rewritten as shaders. Audio always mixes by `curve` in the kernel; a pack kind is valid on video tracks only.
   - Decided (design review, 2026-11-23): as recommended, for 8H to confirm.
3. **The generator ABI.** *Recommended:* a pack `generators` entry is `{kind, wgsl, params, stageAbi: 1}`; no picture input (binding 1 absent; textures and asset inputs from binding 1). `outSize` is the timeline frame at the render scale; `itemTime` is the generator's own time `sourceIn + (t − start)`; `seed` is the item's stored `seed` (Task 3). It writes premultiplied linear `rgba16float`, which is then the layer's source: effects, masks, crop, transform and blend apply as to any layer.
   - Decided (design review, 2026-11-23): as recommended, for 8H to confirm.
4. **Seed.** *Recommended:* an effect's seed is the first 4 little-endian bytes of BLAKE3 over the bytes `"fin.stage.seed.v1\0"` followed by the **effect id**; a transition's the same over its transition id; a generator's is its stored `seed`. A pack that wants a user-visible "reseed" declares an ordinary numeric parameter.
   - Decided (design review, 2026-11-23): as recommended. Residual: an id remap during recovery (`crates/fin-store/src/recover/remap.rs`) reseeds; recorded in §10.4.
5. **Determinism tiers.** Kernel masks (Task 6, 7) and the built-in transitions have CPU reference twins: T0 for the reference, T1 and T5 as every built-in. Pack transitions and generators have no twin, exactly as pack effects: they take whatever owner question 1 decides for pack effects, with no separate rule. Caption pins change no pixel (T0 goldens unchanged).

**Steps.**

- [ ] 2.1 Failing tests in new `crates/fin-plugin-api/tests/stage_abi.rs`: `header_layout` (`STAGE_ABI == 1`, `HEADER_BYTES == 64`, the named offsets 0, 8, 16, 24, 28, 32, 36, 40, each field inside 64, no overlap, `PARAMS_OFFSET == 64`); `seed_vectors` (`stage_abi::seed("fx1")`, `("fx12")`, `("tr3")` equal committed values; `seed("fx1") != seed("fx10")`); `split_halves_share_a_seed` (a project whose clip with effect `fx1` is split: both halves' effects give one seed); `reserved_transition_kinds` (`crossfade` and `dissolve` are reserved for every pack; `reserved_by` with a feature-bound row behaves as the effect table's test does). In `crates/fin-core/tests/model.rs`: `effect_record_takes_a_qualified_kind_and_an_asset_param` (an `Effect` with kind `@acme/looks:glow` and a param `{"asset": "a3"}` round-trips byte for byte and `Item::ids` lists `a3`; passes today, pins the audit's first and third rows).
- [ ] 2.2 Run `rtk cargo test -p fin-plugin-api --test stage_abi`; see them fail (module missing).
- [ ] 2.3 Add `stage_abi.rs` (`pub const STAGE_ABI: u32`, `HEADER_BYTES`, `PARAMS_OFFSET`, `pub mod offset { OUT_SIZE, IN_SIZE, AXIS_SCALE, ITEM_TIME, FRAME, SEED, PROGRESS, DURATION }`, `pub fn seed(id: &str) -> u32`; `fin-plugin-api` gains `blake3 = "1"`, the version `fin-core` and `fin-compositor` already lock, so `Cargo.lock` gains no new crate version and `pnpm check:crate-age` has nothing new to judge) and the two reserved tables.
- [ ] 2.4 **Spec.** Record "Design (2026-11-23, #315): …" in plugins §10.4 (header offsets 36 and 40; the seed's inputs with the split reason; asset inputs as asset parameters, no `Effect.inputs`; the two-input ABI; the generator ABI; point 5), media §5.1 (the same in short, under the D47 and D48 notes) and §13.2 (pack transitions and generators share the pack-effect oracle question), plugins-first-class §3.3 (`transitions`, `generators` rows and G3). Mark each "for 8H to confirm". Add a comment on #315 with the summary; the issue stays open.
- [ ] 2.5 **Verify.** `rtk cargo test -p fin-plugin-api`; `rtk cargo test -p fin-core --test model`; `rtk pnpm check:crate-age`; `rtk pnpm gates`. Commit: `feat(plugin-api): stage ABI 1 header offsets, seed and reserved kinds (#315)`.

---

## Task 3 (#314, arch D47): the generator item kind as a structural member of schema 9

*Runs only if owner question 2 is answered 1. Branch `arch-314-generator-member` from `arch-d40-schema9` after that branch's Task 8 and before its Task 10; merged into `arch-d40-schema9`, so schema 9 is published once.*

**Problem.** `ItemBody` is a closed union of six kinds (`crates/fin-core/src/model/item.rs:36-71`), plans name them in `ItemKind` (`eval/plan.rs:36-43`), and ids have one prefix per item kind (`ids.rs:15-17`). A kind added after 9 cannot be an additive step (see "The persisted-format decision").

**Files (26 with a match on the item kind today; `rtk proxy grep -rlE 'ItemBody::Graphic|IdKind::Graphic|ItemKind::Graphic' crates`).** `crates/fin-core/src/model/item.rs` (551 lines: move `Effect`, `Mask`, `AudioParams` to new `model/common_parts.rs` first, re-exported, no wire change), `ids.rs` (`IdKind::Generator`, prefix `gen`), `ops/{item_insert,item_split,item_slip,keyframe_set,param_set}.rs`, `ops/util/{lookup,content,values}.rs`, `params/{item,access}.rs`, `eval/{plan,source,range,frame}.rs`, `view/lines.rs`, `rebase/anchors.rs`; `crates/fin-store/src/counters.rs`; `crates/fin-eval/src/{checks_diff,checks_text}.rs`; `crates/fin-workers/src/media/pictures.rs`; `crates/fin-compositor/src/source.rs`; `crates/fin/src/commands/{item,echo,param,media}.rs`; `crates/fin-plugin-sdk/public-api.json`; regenerated `packages/core-types`.

**Exactly what changes in the schema 9 plan** (`docs/superpowers/plans/2026-11-19-arch-schema9.md`):

- "Out of scope": "Arch D47's persisted parts (mask lists, generator items)" becomes "Arch D47's mask lists, transition parameters and caption pins (additive steps, plan `2026-11-23-arch-vocabularies.md`); the generator item kind is Task 8 point 9".
- Task 1 point 5: "a new item kind are additive" is corrected (see "Spec corrections" 1).
- Task 8 gains point 9, "a member new in 9: `ItemBody::Generator`", and test 8.7 (below). Its step tables do not change: `record_v8.rs`, `snapshot_v8.rs` and `client_ops_v8.rs` are untouched (no value at 8 holds the member), both steps stay `Breaking`, `m0012_schema9` is unchanged.
- Task 8 "Files" gains the list above; Task 10 regenerates types once for both; Task 16.1 adds sub-project 4 §5.1 and media §4.4.

**Open design points** (recommendation first).

1. **The record.** *Recommended:* `{kind: "generator", generator: <kind name>, params: {<name>: ParamValue}, sourceIn, seed}`: `generator` a `String` holding a bare reserved kind or a qualified `@publisher/name:kind` (the grammar of effect kinds, plugins §10.4; `fin_core::analysis::kind::{plugin_id_ok, pack_kind_name_ok}` are the existing checks to share); `params` sparse, omitted when empty, keyframed under the item path `params.<name>`; `sourceIn` omitted at 0 and moved by a split or a start trim exactly as a graphic's (model v4's lesson, `model/item.rs:51-60`); `seed: u32` omitted at 0, copied by a split. No `asset`.
   - Decided (design review, 2026-11-23): as recommended. The shape is `Effect`'s (`kind` + sparse `params`), which was frozen in sub-project 4 and held.
2. **What 9 accepts.** *Recommended:* structurally valid everywhere (replay, internal applies, undo); video tracks only (`TRACK_KIND_MISMATCH`); a **client** `item.insert` of one is policy-refused `INVALID_OP {reason: "notYet"}` until 8H pins exist, because there is no `ParamSpec` to validate `params` against. 8H lifts the refusal in its own additive step: a schema-9 reader replays such a record without policy, so its state is right.
   - Decided (design review, 2026-11-23): as recommended.
3. **Eval and render at 9.** *Recommended:* `ItemKind::Generator`, a layer with no source; `SourceProvider` answers `LAYER_UNAVAILABLE {reason: notYet}` (`crates/fin-workers/src/media/pictures.rs:33-38` already has it) in preview, and export preflight refuses as for any unavailable layer.

**Steps.**

- [ ] 3.1 Failing tests: `crates/fin-core/tests/layers_model.rs` `generator_item_round_trips` (the JSON above decodes, encodes to the same bytes, omits `sourceIn`, `seed` and empty `params`); `crates/fin-core/tests/ops_item.rs` `generator_insert_is_refused_from_a_client_and_replays`, `generator_split_moves_source_in_and_copies_seed`, `generator_on_an_audio_track_is_a_kind_mismatch`; `crates/fin-core/tests/eval_frame.rs` `generator_layer_has_no_source`; `crates/fin-core/tests/props_ops_4c.rs` generators added to the item generator so apply/undo properties cover them; schema 9 plan test 8.7: a schema-8 snapshot and record upcast unchanged apart from Task 8's asset rewrite.
- [ ] 3.2 Run `rtk cargo test -p fin-core --test layers_model --test ops_item --test eval_frame`; see them fail (unknown variant `generator`).
- [ ] 3.3 Split `model/item.rs`; add the member, the id kind and every arm; `rtk cargo build --workspace` until no non-exhaustive match remains.
- [ ] 3.4 Add `Feature::Model("item.generator")` to `HOST_FEATURES`, the SDK public set and regenerate `packages/core-types` (`rtk pnpm --filter @finisher/core-types generate`).
- [ ] 3.5 **Spec.** "Design (2026-11-23, #314): …" in sub-project 4 §5.1 (the record, prefix `gen`), §4.9.6 (it rides stage 1's bump, and why it cannot be additive), media §4.4 and §5.1, plugins §10.4, plugins-first-class §3.3; apply the schema 9 plan edits above.
- [ ] 3.6 **Verify.** `rtk cargo test -p fin-core -p fin-store -p fin-eval -p fin -p fin-workers`; `rtk pnpm gates`. Commit: `feat(core): generator item kind as a member of schema 9 (#314)`.

---

## Task 4 (#316, arch D48): presets and safe zones copied when applied

*After schema 9 has merged. Additive model step.*

**Problem.** After Task 1 nothing can move, but a record still cannot hold a zone or a preset that is not in the frozen v1 tables, and applying a built-in still writes a name: `fin caption import --style preset:bold` writes `style: "preset:bold"` into every caption (`crates/fin-core/src/compose/captions.rs:44`), `caption.setStyle` stores the reference (`ops/caption_set_style.rs:67`), and a style's zone is one of five names (`params/style.rs:45-46`, `:173-174`). Pack styles are already copied: `fin style add --from @pub/pack:<name>` writes a `style.add` whose `set` holds every path (`crates/fin/src/commands/style.rs:79-93`, `:126-169`); built-ins do not use that path.

**Files.** `crates/fin-core/src/model/caption.rs` (`SafeArea`, `CaptionStyle.safe_area`, `CaptionStyle.origin`); `ops/style_add.rs` (`safeArea?`, `origin?`), new `ops/style_set_safe_area.rs` (`style.setSafeArea`), `ops/{defs,dispatch,mod}.rs`; `eval/caption_paint.rs` (`zone`); `captions/presets.rs` (`SafeZone::area()`), `captions/file.rs` (a pack style file may carry `safeArea`); new `compose/style_apply.rs` (`apply_preset`, `apply_zone`); `compose/captions.rs`; `crates/fin/src/commands/{style,caption}.rs`; `crates/fin-core/src/view/mod.rs` and `crates/fin/src/commands/style.rs` `line` (show `origin` and the area); the step files; tests `crates/fin-core/tests/{ops_styles,captions,eval_caption_paint,compose,schema_omitted,strict_input}.rs`, `crates/fin/src/commands/lines_examples_tests.rs`.

**Open design points** (recommendation first).

1. **Where a preset is copied to.** (a) *Recommended:* a **project style**. Applying `preset:<name>` (or a pack style) makes a `style.add` that carries every value, and the caption names the new `st<n>`: the path pack styles already take, one resolution path in eval, and a restyle of fifty captions stays one `style.set`. (b) Into each caption item: every caption carries a full style, and a later tweak is fifty edits. (c) A pinned copy under the key `preset:<name>` in the project: a second kind of style, read-only, that a user must then duplicate to change.
   - Decided (design review, 2026-11-23): (a).
2. **The safe zone's values.** *Recommended:* `CaptionStyle.safeArea?: {zone?, width, height, top, bottom, left, right}`: the insets in px at the reference size `width × height` (integers, the catalogue's own form, so `safe_box` computes bit for bit what the name computed: tested), and `zone`, the catalogue name it was copied from, as provenance only. When present it is what eval uses; when absent the style's `safeZone` name reads the frozen v1 table (Task 1). `safeZone` keeps its five v1 values and stays required on the wire: builders leave it at the matching v1 name when there is one, else unchanged, so a schema-9 reader shows the nearest thing it knows. A typed field, not six `safeArea.*` style paths: an unknown path inside `style.add`'s `set` fails the whole op on an older reader, which then lacks the style and every caption that names it; an unknown **key** is ignored and the style still exists (the additive rule).
   - Decided (design review, 2026-11-23): as recommended. Structural: `width`, `height` ≥ 1, `left + right < width`, `top + bottom < height`, each ≤ 16,384, `zone` ≤ 64 bytes.
3. **Provenance of the style.** *Recommended:* `CaptionStyle.origin?: String`, `preset:<name>` or `@publisher/pack:<name>`, at most 128 bytes, written by `style.add`'s `origin?`, never read by eval, replay or validation; kept when the style is edited. The style's `name` stays the user's.
   - Decided (design review, 2026-11-23): as recommended.
4. **Ops.** `style.add` gains the optional `safeArea` and `origin` (inverse unchanged: `style.remove`). New `style.setSafeArea {style, area?}` sets or clears the area (inverse: itself with the previous value; diff: the style's parameter `safeArea`; footprint: `Touch::Param("safeZone")` so it conflicts with a concurrent `style.set safeZone`). A reset or set of `safeZone` by `style.set` does not touch `safeArea`; `apply_zone` always emits both. Per-caption `overrides` keep `safeZone` by v1 name only (frozen, so it cannot move); a caption that needs another zone takes a style.
   - Decided (design review, 2026-11-23): as recommended.
5. **Builders** (`fin-core::compose`, used by `fin` and the WASM client): `apply_preset(project, reference)` returns an existing project style whose `origin` is the reference and whose values equal the catalogue's now, else a `style.add` with every path in `set`, the catalogue zone's `safeArea` and `origin`; `fin caption import --style`, `fin caption style` and `fin style add --from` go through it for `preset:` and `@pub/pack:` references. `apply_zone(style, name)` emits `style.set safeZone` (when `name` is a v1 name) and `style.setSafeArea`. `fin style set <st> safeZone=<name>` calls it; `fin style set <st> safeArea=<w>x<h>:<top>,<right>,<bottom>,<left>` sets a custom area.
6. **Names sent directly** (`caption.setStyle {style: "preset:bold"}` from a plugin or `fin apply`): stay valid with their frozen meaning (Task 1 point 1); no refusal. A test asserts no builder emits one.
7. **Step class.** Additive: two optional fields, one optional field pair on an existing op (ignored keys on an older reader), one new op that writes only the new member.

**Steps.**

- [ ] 4.1 Failing tests. `tests/captions.rs`: `copied_area_equals_the_named_zone_bit_for_bit` (for each catalogue zone and three resolutions, `safe_box` of `SafeZone::area()` has the bits of the named zone's). `tests/eval_caption_paint.rs`: `safe_area_wins_over_the_name`, `absent_area_reads_the_frozen_zone`. `tests/ops_styles.rs`: `style_add_with_area_and_origin`, `set_safe_area_sets_clears_and_undoes`, `set_safe_area_refuses_insets_wider_than_the_reference`, `style_set_safe_zone_leaves_the_area`. `tests/compose.rs`: `apply_preset_adds_one_style_then_reuses_it`, `apply_preset_after_an_edit_adds_a_second`, `caption_import_with_a_preset_names_a_project_style`, `no_builder_emits_a_preset_reference`. `tests/schema_omitted.rs`: a style without area or origin keeps its bytes. `tests/strict_input.rs`: a typo key inside `safeArea` is refused from a client. Tolerant read (with the schema 9 plan Task 3's reader at target `n`): `older_reader_keeps_the_style_and_reports_ignored_keys` (the `style.add` applies, `Partial {ignoredKeys: 2}`), `older_reader_skips_set_safe_area` (`skippedOps: 1`, every known field equal).
- [ ] 4.2 Run `rtk cargo test -p fin-core --test ops_styles --test compose --test captions --test eval_caption_paint`; see them fail (unknown field `safeArea`, missing op, missing builder).
- [ ] 4.3 Model, ops, eval; the step files (`SCHEMA_VERSION` + 1, `Additive` rows, features `model:captionstyle.safeArea`, `model:captionstyle.origin`, `model:style.setSafeArea`); builders; `fin` commands and their echoes; regenerate types.
- [ ] 4.4 Re-bless only fixtures whose records gained the version pair or whose `fin` output now names `st<n>`; list each in the commit body with the reason.
- [ ] 4.5 **Spec.** "As built (2026-11-23 plan, #316): …" in sub-project 4 §5.5 and decisions row 28, §3.2 (the step and its class), media §11.4, plugins-first-class §2.5 (row done), §4.1 (the table row "Caption style" now covers built-ins; the exception paragraph removed), arch §12.4.
- [ ] 4.6 **Verify.** `rtk cargo test -p fin-core -p fin-store -p fin -p fin-node -p fin-wasm`; `rtk pnpm --filter @finisher/core-types generate` then `rtk node scripts/check-generated-types.mjs`; `rtk pnpm gates`. Commit: `feat(core): caption presets and safe zones are copied into the project when applied (#316)`. Close #316 after the merge, citing the merge commit.

---

## Task 5 (#314, arch D47): a transition is a kind name plus parameters

*After Task 4 lands (same step files). Additive model step.*

**Problem.** `Transition.kind` is the closed `TransitionKind {Crossfade, Dissolve}` and a transition has no parameters (`crates/fin-core/src/model/timeline.rs:108-129`); the type runs through `ops::TransitionSet`, eval's `Window` and `TransitionState` (`eval/transition.rs:20-29`, `eval/plan.rs:245-251`) and the compositor's `Close` (`crates/fin-compositor/src/transition.rs:53-56`). The policy "the kind fits the track" is a match on the enum (`ops/transition_set.rs:11-12`). A pack kind has no place in the record.

**Files.** `crates/fin-core/src/model/timeline.rs` (`Transition.kind: TransitionKindName`, `params`); new `crates/fin-core/src/model/kind_name.rs` (the bare-or-qualified grammar, shared with Task 3's `generator`); `ops/transition_set.rs` (374 lines), `ops/defs.rs`; `eval/{transition,plan}.rs`; `compose/transition.rs`; `view/lines.rs`; `crates/fin-compositor/src/{transition,layer}.rs`, `transition/gpu.rs`, `reference/` (the mix); `crates/fin/src/commands/transition.rs`; `crates/fin-media/src/export/preflight/items.rs`; the step files; tests `crates/fin-core/tests/{ops_transitions,eval_frame,schema_omitted}.rs`, `crates/fin-compositor/tests/reference.rs`.

**Open design points** (recommendation first).

1. **The record.** *Recommended:* `{id, between, kind, duration, curve, params?}`: `kind` a string, `crossfade` or `dissolve` (bare, reserved, `fin-plugin-api` `RESERVED_TRANSITION_KINDS` from Task 2) or a qualified `@publisher/name:kind`; `params: {<name>: ParamValue}` sparse, omitted when empty; no keyframes on a transition (its only time axis is `progress`). The wire bytes of every existing transition are unchanged. In Rust `TransitionKindName` is `Builtin(TransitionKind) | Pack(QualifiedKind)` with a string serde, so built-in matches stay exhaustive.
   - Decided (design review, 2026-11-23): as recommended.
2. **Validation.** Structural: the grammar; `params` empty for a built-in (they have none); at most 64 parameters. Policy: a pack kind needs its pin (8H), so until then a client `transition.set` with one is `INVALID_OP {reason: "notYet"}`; a pack kind on an audio track is `TRACK_KIND_MISMATCH`. 8H replaces the refusal by the lookup built-ins ∪ pinned specs (plugins §10.4) with no model change.
3. **Kind changes across the built-in boundary.** *Recommended:* `transition.set` on an existing transition may not change `kind` from a built-in to a pack kind or back (`INVALID_OP`, fix: remove it and set a new one). An older reader skips a `transition.set` whose kind it cannot decode; were that an update, it would keep showing the old built-in. A remove (which it applies) followed by a create (which it skips) leaves it with a cut, which is right for what it knows. `compose::transition` emits the pair.
   - Decided (design review, 2026-11-23): as recommended; this is what makes the step additive.
4. **Eval and render.** `TransitionState` carries the kind name and resolved `params` (omitted when empty, so every existing plan hash keeps its bytes: asserted by the unchanged eval corpus). The compositor's `Close.kind` becomes the name; a pack kind closes as a plain cut at the window's midpoint with a layer issue `LAYER_UNAVAILABLE {reason: notYet, transition}` on both sides until 8H draws it through Task 2's two-input ABI; export preflight refuses it.
5. **Step class.** Additive: one optional field; new members of a string vocabulary; rule 3.

**Steps.**

- [ ] 5.1 Failing tests. `tests/ops_transitions.rs`: `pack_kind_decodes_and_round_trips`, `pack_kind_is_refused_from_a_client_until_pins` (`notYet`), `pack_kind_replays`, `builtin_kind_takes_no_params`, `kind_change_across_the_boundary_is_refused`, `bad_kind_grammar_is_invalid` (`@a:b`, `Glow!`, 65 characters). `tests/schema_omitted.rs`: a `crossfade` without params keeps its bytes. `tests/eval_frame.rs`: `pack_transition_state_carries_kind_and_params`; the eval corpus unchanged. `crates/fin-compositor/tests/reference.rs`: `pack_transition_is_a_cut_with_an_issue`. Tolerant read: `older_reader_skips_a_pack_transition_and_keeps_the_cut`.
- [ ] 5.2 Run `rtk cargo test -p fin-core --test ops_transitions --test eval_frame`; see them fail (unknown variant for `kind`, unknown field `params`).
- [ ] 5.3 Implement model, ops, eval, compositor arms, `fin transition set --kind <name> [--set p=v]`; the step files (features `model:transition.params`, `model:transition.kind.qualified`); regenerate types.
- [ ] 5.4 **Spec.** "As built (#314): …" in sub-project 4 §5.1 (the transition line), §3.2; media §4.4, §5.1; plugins §10.4; plugins-first-class §3.3 (`transitions`), §10 table row.
- [ ] 5.5 **Verify.** `rtk cargo test -p fin-core -p fin-compositor -p fin -p fin-media`; goldens under `crates/fin-compositor/tests/golden` and `scripts/e2e/reel-golden` unchanged; `rtk pnpm gates`. Commit: `feat(core): transitions are a kind name plus parameters (#314)`.

---

## Task 6 (#314, arch D47): a list of masks per item (model, ops, eval)

*After schema 9 and Task 5; lands with Task 7. Additive model step.*

**Problem.** An item has one optional `mask` naming one matte asset (`crates/fin-core/src/model/item.rs:98-100`, `:312-325`); `mask.set` replaces it whole and `mask.remove` drops it (`ops/mask_set.rs:41-60`, `ops/mask_remove.rs`); its parameters are the item paths `mask.feather|choke|invert` (`params/access.rs:60-65`); eval emits one `MaskPlan` (`eval/plan.rs:79-80`, `:199-222`). No shape, no track matte, no second mask.

**Files.** New `crates/fin-core/src/model/mask.rs` (`MaskEntry`, `MaskSource`, `MaskMode`, `ShapeKind`, `MatteChannel`; `Mask` moves here from `item.rs` or from Task 3's `common_parts.rs`); `model/item.rs` (`Common.masks`, `refs_mut`, `ids`); `ids.rs` (`IdKind::Mask`, prefix `mk`); new ops `ops/mask_add.rs`, `ops/mask_update.rs`, `ops/mask_move.rs`, `ops/mask_drop.rs` (wire names `mask.add`, `mask.update`, `mask.move`, `mask.drop`; `mask.remove` keeps meaning the legacy slot), `ops/{defs_items,dispatch,mod}.rs`, `ops/util/{contents,values}.rs`, `ops/{item_split,item_restore,item_remove,track_remove,asset_remove}.rs` (references); `params/{item,access,mod}.rs` (`masks.<mk>.<param>`); `eval/{plan,frame,resolve}.rs` (`Layer.masks`); `rebase/` footprints; `view/lines.rs`; `crates/fin-store/src/{counters.rs,recover/remap.rs}`; `crates/fin/src/commands/mask.rs`; the step files; tests `crates/fin-core/tests/{ops_mask,eval_frame,props_ops_4c,props_rebase_4c,restore_refs,schema_omitted}.rs`.

**Open design points** (recommendation first).

1. **Beside `mask`, not in place of it.** (a) *Recommended:* `Common.masks: [MaskEntry]`, omitted when empty, **beside** the existing `mask`. The legacy `mask` is defined as the item's first mask (mode `intersect`) and keeps its ops, paths and bytes. (b) Replace `mask` by the list: a breaking step whose upcaster must rewrite `mask.set` and `mask.remove` ops, their inverses, the keyframe paths `mask.feather` in every stored `keyframe.set` and the stored diffs' parameter names.
   - Decided (design review, 2026-11-23): (a). Folding the legacy slot into the list (`mask` → an entry `mk0`, paths `mask.*` → `masks.mk0.*`) is recorded for whichever breaking step comes next for another reason; it is not worth one of its own.
2. **The entry.** *Recommended:* `{id: "mk<n>", kind-tagged source, mode, feather, choke, invert, enabled}`: `mode` `add | subtract | intersect` (default `intersect`, omitted); `feather` ≥ 0 and `choke` −1000…1000 in timeline px, `invert`, as the legacy mask's (same registry ranges, `params/item.rs`); `enabled` default true. Sources:
   - `{kind: "matte", matte: <asset id>}`: a `matte` asset, read at the matte time rule of `eval/plan.rs:214-221`.
   - `{kind: "shape", shape: "rect" | "ellipse", center: [x, y], size: [w, h], rotation, radius}`: `center` and `size` item-normalised over the item's display box before crop (0…1, values outside allowed), `rotation` degrees, `radius` 0…1 of the shorter half-side (rect corners). `center`, `size`, `rotation`, `radius`, `feather` and `choke` are animatable under `masks.<mk>.<param>`. Free paths (polygon, bezier) are a later union member.
   - `{kind: "track", track: <track id>, channel: "alpha" | "luma"}`: the composite of another **video track of the same timeline** at the same timeline time, its items over transparent with their own effects and masks, in frame space; read whether or not that track is hidden (`mute`), so a track can be a matte only.
   A pack-contributed mask source in v1 is a matte producer's `matte` asset (plugins §10.3); a shader mask kind would be one more union member in a later additive step.
   - Decided (design review, 2026-11-23): as recommended.
3. **Order and modes.** *Recommended:* the layer's mask value `m` is computed over the legacy `mask` (if any) then the enabled entries in list order. Each mask's coverage `c` is its source's value after choke, then feather, then invert (the built order, media §11.3). `m` starts at 1 when the first mask's mode is `intersect` or `subtract`, at 0 when it is `add`; then `intersect`: `m·c`; `subtract`: `m·(1 − c)`; `add`: `m + c − m·c`. `m` multiplies the layer's alpha (an adjustment layer's mix weight) at the one place the matte is applied today: after effects, before crop and edge coverage (media §5.1 "As built", 6D Decision 9). Per-mask placement before effects is not offered.
   - Decided (design review, 2026-11-23): as recommended. One matte alone is exactly today's result.
4. **Ops.** `mask.add {item, id: "$name", mask, at?}` (inverse `mask.drop`); `mask.update {item, mask: <id>, source}` replaces the source of an entry without changing its kind's id or its keyframes when the kind is the same (inverse: itself); `mask.move {item, mask, to}`; `mask.drop {item, mask}` (inverse: internal `mask.add` with the literal id, position and its `masks.<mk>.*` keyframes, as `mask.set` restores `mask.*` keys today, `ops/mask_set.rs:56-59`). Scalar parameters go through `param.set` and `keyframe.set` on `masks.<mk>.<param>`. Footprints: each op touches `masks.<mk>` and the group `masks` (order); a `matte` source uses its asset, a `track` source uses its track, so `asset.remove` and `track.remove` conflict or are refused in use (`MASK_SOURCE_IN_USE {item, mask}`), as a matte is today.
5. **Track-matte rules.** Structural: the track exists in the item's timeline, is a video track and is not the item's own (`INVALID_OP`); the graph "track of an item with a track mask → that mask's track" is acyclic (`MASK_CYCLE {tracks}`), checked by `mask.add`, `mask.update`, `item.move` across tracks and `item.restore`. A split copies the entries with their ids (ids are unique per item, as effect ids are per `(item, effect)`).
6. **Eval.** `Layer.masks: [MaskLayerPlan]` beside `Layer.mask`, omitted when empty (existing plan hashes unchanged): each with its resolved numbers at the frame's time, mode, and its source: matte id and time, shape numbers, or the matte track's id. A track matte's layers are planned once per frame as a named sub-plan (`FramePlan.mattes: {<track id>: [Layer]}`, new, omitted when empty), so two users share one composite.
7. **Step class.** Additive: a new optional member and new ops that write only it; `param.set` and `keyframe.set` on a `masks.*` path fail on an older reader and are skipped, touching nothing it knows.

**Steps.**

- [ ] 6.1 Failing tests. `tests/ops_mask.rs`: `add_shape_matte_and_track_masks`, `add_then_drop_restores_keyframes`, `update_keeps_id_and_keyframes`, `move_reorders_and_inverts`, `legacy_mask_set_is_unchanged` (bytes of an item with only `mask`), `track_mask_on_own_track_is_refused`, `track_mask_cycle_is_refused`, `removing_a_matte_track_in_use_is_refused`, `split_copies_masks_and_shifts_their_keyframes`, `param_set_on_a_mask_path`. `tests/eval_frame.rs`: `masks_resolve_in_list_order_after_the_legacy_mask`, `track_matte_is_planned_once`, `disabled_mask_is_absent`; eval corpus unchanged. `tests/props_ops_4c.rs`, `props_rebase_4c.rs`: masks in the generators (apply/undo exactness; concurrent `mask.add` on one item conflicts on order, on two items merges). `tests/restore_refs.rs`: an id remap rewrites `matte` and `track` references. Tolerant read: `older_reader_skips_mask_ops_and_keeps_everything_else`.
- [ ] 6.2 Run `rtk cargo test -p fin-core --test ops_mask --test eval_frame`; see them fail (unknown op `mask.add`, unknown field `masks`).
- [ ] 6.3 Implement model (the split of `item.rs` first if Task 3 did not make it), ids, ops (one module each), params, footprints, eval; `fin mask add|update|move|drop|ls`; the step files (features `model:mask.add`, `model:mask.update`, `model:mask.move`, `model:mask.drop`, `model:common.masks`); regenerate types.
- [ ] 6.4 **Spec.** "As built (#314): …" in sub-project 4 §5.1 (common fields, prefix `mk`), §3.2; media §4.4, §5.1 (order and modes), §11.3; plugins §10.3; plugins-first-class §3.3 (`masks` row).
- [ ] 6.5 **Verify.** `rtk cargo test -p fin-core -p fin-store -p fin`; `rtk pnpm gates`. Commit: `feat(core): a list of masks per item: matte, shape and track matte (#314)`. Do not merge without Task 7.

---

## Task 7 (#314, arch D47): the mask list in both compositors

*Branch stacked on Task 6. Needs the compositor files 6F holds (`pipelines.rs`, `scale*`) to have landed.*

**Problem.** The compositor draws one matte per layer: `Resources::matte` holds a single `MattePicture` (`crates/fin-compositor/src/stages/mod.rs:151-195`), `StageKind::Matte` is one stage (`stages/mod.rs:89-98`, `stages/matte.rs`, 511 lines), and the workers fetch one matte per layer (`crates/fin-workers/src/media/mattes.rs`). Preflight knows one `MATTE_MISSING` per item (`crates/fin-media/src/export/preflight/items.rs`).

**Files.** New `crates/fin-compositor/src/stages/mask_shape.rs` (analytic coverage: GPU pass and CPU twin), new `stages/mask_combine.rs` (the fold of point 3 of Task 6, one pass per mask over an `r16float` accumulator, and its twin); `stages/{mod,matte}.rs` (`Resources.mattes: Vec<…>` keyed by mask, the legacy stage unchanged); new `crates/fin-compositor/src/matte_track.rs` (renders `FramePlan.mattes` sub-plans to a frame-space picture, sampled at the layer's output pixel through its placement inverse, `placement.rs`); `reference/` twins; `crates/fin-workers/src/media/{mattes,pictures}.rs`; `crates/fin-media/src/export/preflight/items.rs`; tests `crates/fin-compositor/tests/{mask,reference,corpus_layers}.rs` with new goldens under `tests/golden`, `crates/fin-workers/src/media/mattes_tests.rs`.

**Open design points** (recommendation first).

1. **Shape coverage.** *Recommended:* the signed distance to the rounded rectangle or ellipse in timeline px, moved by `choke`, then coverage `clamp(d + 0.5, 0, 1)` (the edge-coverage rule of media §5.1) when `feather` is 0, else the Gaussian edge profile of `σ = feather / 3` evaluated analytically on the distance (`0.5·erfc(−d / (σ√2))` with `libm`), so no blur pass and the twin is the same arithmetic. The ellipse uses the scaled-circle distance approximation, stated in the spec, in both compositors.
   - Decided (design review, 2026-11-23): as recommended.
2. **Tier.** Each new pass has a CPU reference twin; reference goldens are T0, GPU against reference T1, exports T5, as every built-in (media §13.2). No software-adapter oracle is involved (kernel shaders).
3. **Cost limits.** At most 16 enabled masks per item and 4 distinct matte tracks per frame; over a limit is a preflight issue and a preview layer issue `MEDIA_LIMIT {limit: masks | matteTracks}`, never a silent drop. A track matte's picture is counted against the frame's memory budget (`crates/fin-compositor/src/memory.rs`).
4. **`RENDER_VERSION`.** Unchanged: a layer with no `masks` runs the code it ran; asserted by the unchanged goldens.

**Steps.**

- [ ] 7.1 Failing tests. `tests/mask.rs`: `rect_and_ellipse_coverage_matches_the_reference`, `feathered_shape_matches_the_reference`, `two_mattes_intersect_like_their_product`, `add_then_subtract_follows_the_fold`, `single_list_matte_equals_the_legacy_mask` (byte-equal reference output to the same matte in `mask`), `track_matte_alpha_and_luma`, `hidden_track_still_mattes`, `over_the_mask_limit_is_an_issue`. `tests/reference.rs`: T0 goldens for six mask plans. `tests/corpus_layers.rs`: every existing golden unchanged. Workers: `missing_matte_of_one_entry_reports_that_mask` (`MATTE_MISSING {item, mask}`).
- [ ] 7.2 Run `rtk cargo test -p fin-compositor --test mask --test reference`; see them fail (plans with `masks` are ignored by the compositor).
- [ ] 7.3 Implement the reference twins first and bless their goldens from a reviewed picture; then the GPU passes until T1 holds on the software adapter and one hardware adapter.
- [ ] 7.4 **Spec.** "As built (#314): …" in media §5.1 (steps 5 and 8), §11.3, §13.2 (the new passes under T0/T1); sub-project 6 decisions (the limits).
- [ ] 7.5 **Verify.** `df -h` first; `rtk cargo test -p fin-compositor -p fin-workers -p fin-media`; `rtk node scripts/e2e.mjs` layers and reel goldens unchanged; `rtk pnpm gates`. Commit: `feat(compositor): shape, matte-list and track-matte masks in both compositors (#314)`. Merge Tasks 6 and 7 together. #314 closes when Task 3 or its replacement, 5, 6 and 7 are merged; the pack parts are tracked by #315 and 8H.

---

## File ownership

| Task | Creates | Edits |
|---|---|---|
| 1 | `fin-core/src/captions/frozen_v1.rs`, `fin-core/tests/captions_frozen.rs` | `fin-core/src/captions/{mod,presets}.rs`, `eval/caption_paint.rs`, `ops/util/caption.rs`, `model/caption.rs`, `params/style.rs` |
| 2 | `fin-plugin-api/src/stage_abi.rs`, `fin-plugin-api/tests/stage_abi.rs` | `fin-plugin-api/src/{effect_kinds,lib}.rs`, `fin-core/tests/model.rs` |
| 3 | `fin-core/src/model/common_parts.rs` | the 26 item-kind files listed in Task 3; the schema 9 plan |
| 4 | `fin-core/src/ops/style_set_safe_area.rs`, `fin-core/src/compose/style_apply.rs` | `model/caption.rs`, `ops/style_add.rs`, `eval/caption_paint.rs`, `captions/{presets,file}.rs`, `compose/captions.rs`, `fin/src/commands/{style,caption}.rs`, the step files |
| 5 | `fin-core/src/model/kind_name.rs` | `model/timeline.rs`, `ops/transition_set.rs`, `eval/{transition,plan}.rs`, `compose/transition.rs`, `fin-compositor/src/transition.rs`, `transition/gpu.rs`, `fin/src/commands/transition.rs`, the step files |
| 6 | `fin-core/src/model/mask.rs`, `ops/mask_{add,update,move,drop}.rs` | `model/item.rs`, `ids.rs`, `params/{item,access,mod}.rs`, `eval/{plan,frame,resolve}.rs`, `ops/{item_split,item_restore,item_remove,track_remove,asset_remove}.rs`, `fin-store/src/{counters.rs,recover/remap.rs}`, `fin/src/commands/mask.rs`, the step files |
| 7 | `fin-compositor/src/stages/{mask_shape,mask_combine}.rs`, `fin-compositor/src/matte_track.rs` | `fin-compositor/src/stages/{mod,matte}.rs`, `reference/`, `fin-workers/src/media/{mattes,pictures}.rs`, `fin-media/src/export/preflight/items.rs` |

Shared by Tasks 3–6 and never edited in parallel: the step files, `ops/{defs,defs_items,dispatch,mod}.rs`, `view/lines.rs`, `packages/core-types` (regenerated by whoever lands last). `eval/plan.rs` (368 lines) is edited by Tasks 3, 5 and 6: Task 6 moves the mask plans to `eval/plan_mask.rs` if it would pass 600.

## Dependencies

- **Start now:** Task 1 (no format change), Task 2 (no model change).
- **Schema 9 (`arch-d40-schema9`) merged:** Tasks 4, 5, 6 (they need `upgrade/steps.rs`, the `Additive` class, the floor fields and the tolerant reader for their tests). Task 3 lands inside it.
- **#300 host-API feature ids:** landed (`crates/fin-plugin-api/src/features.rs` `HOST_FEATURES` holds `Feature::Model("asset.update")`); every step adds its rows there.
- **6F (#148):** Task 7 (and so Task 6's merge).
- **7G's command registry (D54):** Tasks 4–6 add `fin` commands and options; if the registry has landed they register ids and output schemas there, else they follow the current `commands/` layout and 7G adopts them.
- **8H:** lifts the `notYet` refusals of Tasks 3 and 5, builds Task 2's ABI, closes #315.

## Collisions

| Stream or plan | Files in common | Sequence |
|---|---|---|
| A1 schema 9 (`arch-d40-schema9`) | `fin-core/src/model/{mod,asset}.rs`, `ops/{defs,dispatch,mod}.rs`, `upgrade/*`, `strict.rs`, `replay.rs`, `fin-plugin-sdk` public set, `packages/core-types` | Task 1 touches none of its files. Task 3 is stacked on it. Tasks 4–6 start only after it merges |
| L3 6B-2 (`sp6b2-*`), SVG fonts (`svg-fonts`) | `packages/core-types/{schema,src/generated}` (both branches); `svg-fonts` also `fin-compositor/src/{picture,source}.rs`, media spec. Neither touches `fin-core/src/captions` or `eval/caption*` (checked by diff stat against the integration branch) | regenerate types after rebasing on them; Task 3 (`source.rs`) and Task 7 (`picture.rs` users) rebase on `svg-fonts` |
| P4 plugins (`plug-451-artifact-schema`) | `fin-plugin-api/src/features.rs`, `validate/*`, plugins-first-class spec | Task 2 adds no feature row; Tasks 3–6 append rows after it merges (one-line conflicts) |
| P4 (`arch-186-…`, `arch-313-…`) | none found in the diff stats (already merged into the integration branch) | — |
| MD1 media residuals (branch not identified; likely `audio-master`, `sp6c-probe-eof`) | possible: `fin-compositor/src/stages/*`, `fin-workers/src/media/*`, `fin-media/src/export/preflight/*` | Task 7 rebases on whatever of it has landed; Tasks 1–6 touch none |
| L2 7G (`sp7g-*`) | `crates/fin/src/commands/*` | Tasks 4–6 after 7G's registry, or adopted by it |
| L2 7H (`sp7h-*`) | `crates/fin-eval/src/checks_diff.rs`, `checks_text.rs` (item-kind matches) | Task 3 adds an arm; rebase on 7H |
| P3b, AG1, S1, W1, M1, 7E-2 | none | — |
| `2026-11-23-arch-registries.md` (#230) | new error codes (`MASK_CYCLE`, `MASK_SOURCE_IN_USE`), `fin` output codes | register through its per-feature modules if it has landed, else in `crates/fin/src/output_codes_media.rs` |
| `-arch-errors.md` (D51; D54's command registry where it is planned) | the error catalogue; command ids for `fin mask add|update|move|drop`, `fin style set … safeArea=` | new codes get typed details in its catalogue; new commands get stable ids |
| `-arch-client-gates.md` (D49, D50) | the skew test (a client one schema behind); the patch stream's changed values | Tasks 4–6 are the first real additive steps: its skew test should run against one of them, not only a synthetic value |
| `-arch-seen-rev.md` (D41) | footprints of the new ops | each new op defines `footprint`; no shared file |
| `-arch-subject.md`, `-arch-store-seam.md`, `-arch-job-inputs.md` | none | — |

## Spec corrections

1. **Schema 9 plan Task 1 point 5; sub-project 4 §4.9.6; arch §6.2 line "Masks and generators ride … otherwise their own additive step".** A new item kind is not additive under Task 1 point 2: an older reader skips its `item.insert`, and a ripple or overwrite insert changes items it knows. Proposed wording: "a `masks` list beside the existing `mask` is additive; a new item kind is breaking (its insert moves or carves known items), so the generator item kind rides the 8 → 9 step as a structural member or takes a breaking step".
2. **Arch D47 row and §6.2.** "Masks and generators are persisted-format changes" omits two more: a transition's `params` and open `kind`, and D48's caption pins. Proposed: add "transition parameters (additive)" to the D47 row and "caption pins (additive)" to D48's.
3. **Sub-project 4 §5.5 D48 note; plugins-first-class §2.5 correction paragraph; media §11.4.** They describe a render-time problem only. As built, `style.add {from: "preset:…"}` and style resets copy from the live tables inside the op (`ops/util/caption.rs:169-174`, `model/caption.rs:90`), so replay depends on the release too. Proposed: add "and a `style.add` from a preset, or a reset to a default, replays against the running release's tables" to each.
4. **Plugins-first-class §4.1 table, row "Caption style | copied into the project by `style.add`".** True for pack styles only until Task 4. Proposed: "(pack styles; built-in presets with arch D48's plan)".
5. **Plugins §10.4 design note, seed.** "BLAKE3 over the item id and the effect id, so a duplicated or re-imported project renders the same": a split gives the right half a new item id and keeps effect ids (`ops/item_split.rs:4`), so the halves would differ. Proposed: "over the effect id (a split keeps effect ids, so both halves render alike)". The same sentence in media §5.1's design note and plugins-first-class §3.3 G3.
6. **Plugins §10.4 design note, `Effect.inputs`.** Not needed: an asset input is an asset-typed parameter (`ParamValue::Asset`), as `lut`'s table is. Proposed: replace "`Effect.inputs`, the derived asset and its policy are 8H's model plan" by "an asset input is a parameter of asset type; the derived asset and its `project`/`machineLocal` policy are 8H's".
7. **Media §11.3 "Order".** "then multiply into the layer's alpha after crop and edge coverage" contradicts §5.1's "As built (6D)": the matte is applied after effects and **before** crop and coverage (Decision 9). Proposed: §11.3 states the built order and cites Decision 9.
8. **Media §11.4 and decisions.** "animation presets" are kinds, not presets of values (Task 1 point 2). Proposed: "animation kinds; their meaning is frozen, a retune is a new kind or new optional parameters".
9. **Plan `2026-11-19-arch-plugins.md` Task 5 review note.** "additions only in reserved bytes": offsets 36 (`progress`) and 40 (`duration`) are taken by Task 2 before any pack exists; record them there as part of `stageAbi: 1`.

## Owner questions

1. **The oracle for pack shaders** (carried from #315; now also covers pack transitions and generators). Pack effects have no CPU reference twin, while T1 and T5 compare against the CPU reference (media decisions row 14) and plugins-first-class §4.1 promises cross-machine rendering within the media tolerances.
   1. Pack shaders untiered (weakens §4.1).
   2. A software-adapter GPU render (lavapipe or WARP) is their oracle at the same T1/T5 numbers (amends row 14).
   3. A CPU twin per pack (impractical).
   - **Recommendation: 2.** It keeps §4.1's promise with tools CI already runs, and no pack author writes a second implementation.
2. **Where the generator item kind lands.** It cannot be an additive step (an older reader that skips a generator's ripple or overwrite insert shows known items at wrong times), so D47's "otherwise their own additive step" has no additive option for it.
   1. Reserve the structural member in the 8 → 9 step now (Task 3: about 26 files with an item-kind match, stacked on the schema 9 branch, widening its batch 3; creation stays refused until 8H).
   2. A second breaking step with 8H (older readers are refused once more; contradicts D47's wording; no work now).
   3. Do not make generators an item kind: a source-less pack effect on an adjustment-like layer (reopens D47; such a layer has no own alpha compositing, transform or blend).
   - **Recommendation: 1.** Schema 9 is breaking anyway and has no code yet, the member's shape is `Effect`'s proven `kind` + `params`, and it is the last point where the kind costs no reader anything.
