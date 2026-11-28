# Sub-project 8K: Headless UI — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer: `opus` for semantics (the manifest shapes and their validation, the expression form, U7's reach graph, state documents under authority, rate budgets, the confirmation of surface writes, the resolver, panel serving, instances and their authorisation), `sonnet` for plumbing (tables that copy a pattern, RPC and console wiring, profiles, packages, harness, docs). **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.** Batch D waits on 8H; Batch E waits on spike S-UI1 (Gitea #244) passing.

**Goal:** every UI contribution of the first-class spec is a validated, served, console-testable contract, with no pixels. After 8K:
- **`fin-plugin-api`** types and validates all fifteen `ui.*` kinds (the ten in `ContributionKind` plus `ui.handles`, `ui.tools`, `ui.overlays.clip`, `ui.editors`, `ui.surfaces.cards`) over closed tables it owns: the vocabulary (with `meter`, `drop` and the reserved `view`), host-context paths and live sources, the expression form, coordinate spaces, gestures and options (U9), mark shapes, theme tokens with the locked set, dock zones, the chord grammar and reserved chords; every `ui.*` kind is `preview`, and a manifest says so (`"preview": [...]`, plan warning `previewApi`);
- install validation refuses U7 breaches (`UI_AGENT_PARITY {surface, command}`) and unlabelled controls (`UI_LABEL_MISSING {surface}`), warns `lowContrast`; commands gain `audience`, `category`, `icon`, `input`; surfaces gain `revealable`;
- **`finisherd`** serves `plugin.ui.contributions` (one digest, filtered by 8I's per-project enablement and the client's surface kinds), runs the warm `plugin.ui` job kind (`ui.render` → a state document cached under the viewer's authority), serves the host calls `ui.state.set`, `ui.notify`, `ui.reveal` (also an RPC), confirms every `writes: true` command a surface starts unless the person chose "let this plugin's surfaces edit this project";
- **`@finisher/contracts`** has the pure menu and keybinding resolver with `whileInPanel`; the console renders surfaces as text (`finisherd ui show|keys|theme`); `fin-plugin test --profile ui` exists;
- **after S-UI1 passes**, the panel server half: asset serving with fc §5.8's headers, the per-session request filter as a shared predicate, panel instances, `plugin.ui.open|call|close` and the bridge (with `doc.*` after 8H), injected `--fin-<role>` tokens, `@finisher/plugin-ui`, `fin-plugin dev-ui`, and the `panel` profile.

**Spec:** `docs/specs/2026-11-15-plugins-first-class-design.md` (*fc §n*): §3.1 (feature ids), §3.7 (slots, path-level writes), §3.8, **§3.13**, §3.14 (stability marks; owner decision Q6), §4.2–4.6 (layers, precedence, enablement), **§5 whole** (U1–U9, §5.3–§5.17), §6.2, **§6.4**, §7.3 (`ui`, `panel` profiles), §7.4, §8.1 row 8K, **§9** (`UI_*`, `PANEL_*`, `previewApi`, `panelEgress`, `lowContrast`), **§14.0** (2026-11-18 rows 6, 7, 11; **Owner decision (2026-11-28) Q1–Q6** and the judged additions; fixed, not reopened). Plugins (*pl §n*): §3.3 (authority keys, warm processes), §3.4, §3.6 (reach), §3.8, §5.4 (`InstallPlan`), §13. Architecture: D10, D39, D41 (`seenRev`), D50 (`ClientContext`), D51 (one error catalogue).

**Branch:** implementation branches from the integration branch `home/sp4c-edit-breadth` (read at `a6d91d11`, 2026-11-28 10:02 CET), **one branch per task**, `sp8k-t<N>-<slug>`; this plan on `p5-plan-8k`. Each task merges into integration green on Linux x86_64 after its review.

**Depends on:** **8I** (plan `2026-11-28-sub-project-8i-customisation.md`, written in parallel): its per-project enablement (`plugin.project.set|list` and the offered-in-project predicate, fc §4.6), its resolver layers and kernel key table (fc §4.2–4.4; 8I Task 1's table holds the class-V rows `ui.keymap`, `ui.theme`, `ui.layout` with 8K as consumer: Task 4 consumes `ui.theme` and `ui.layout`, Task 11 `ui.keymap`), and `settings` with `PluginContext.settings` (a `field` bound to a setting; `settings.get`). Tasks 7–14 need them; Tasks 1–6 do not, except Task 4's `ui.theme`/`ui.layout` consumer tests, which need 8I Task 1. **8J** (plan `2026-11-28-sub-project-8j-agent-content.md`) Task 4, `default.plugin-egress` and the `default` rule layer (M5), for Task 9. **8C** (built: `analysis.marks`, mark projections). **8H** for Batch D and Task 19 (slots, path-level `slot.set|remove`, pack effects' ParamSpecs, the stage ABI for `view`). **#244** for Batch E. **Not waiting for:** sub-project 9 (it renders; 8K ships seed tables it extends).

**Builds on, as built** (read on `0cb613e8`, which carries integration `a6d91d11`):
- **Kinds** (`crates/fin-plugin-api/src/contribution.rs`, 188 lines): `HOST_API = (1, 6, 0)` (`:19`, fixed for 1.x); `ContributionKind` (`:28–79`), `ALL: [_; 36]` (`:82`) with the ten `ui.*` kinds keyed `ui.<surface>` (`:146–155`); `consumable(features)` filters by `kind:` ids (`:183`). No `stability()`; no `ui.handles|tools|overlays.clip|editors|surfaces.cards`.
- **Manifest** (`manifest/contributes.rs`, 273 lines): `contributes.ui` must be an object; each key becomes an unsupported `ui.<key>` string (`:226–235`), so `ui.nonsense` reaches `PLUGIN_CONTRIBUTION_UNSUPPORTED` like `ui.panels` (`tests/validate.rs:633–687`); `CommandContribution {name, title, args, writes, timeoutS?, aliases}` is `deny_unknown_fields` (`:65–83`): no `audience`, `category`, `icon`, `input`. `Manifest` (`manifest/mod.rs:86–124`) has `requires` but **no `preview` key**; the `previewApi` warning does not exist (`crates/fin-registry/src/plan/types.rs:123` `PlanWarning::new(code, details)`, warnings built in `plan/checks.rs:198` `command_warnings`, `:237` `licence_warning`).
- **Features** (`features.rs`, 276 lines): `Feature {Kind, Field, Call, Model, Wire}` (`:107`), `HOST_FEATURES` (`:182`); field ids are consts (`COMMAND_ALIASES`, `:155`). A consumed kind or served method without exactly one id fails `tests/host_api_features.rs`.
- **Validation** (`validate/mod.rs`, 278 lines): `ContentChecks` (`:65`, injected by fin-node `registry/host.rs:31`), `ValidateCtx {hostApi, features, platform, source, node, contentChecks}` (`:106`), `validate` (`:168`). `fin-plugin-api` depends on `fin-core` (kernel ParamSpecs `fin_core::params::specs()`, `params/mod.rs:171`; `analysis::MarkSet` `analysis/marks.rs:15`, `marks()` `:139`) and re-exports `fin-schema-subset` (`validate_args` `crates/fin-schema-subset/src/lib.rs:170`, `CompiledArgs` `crates/fin-schema-subset/src/lib.rs:186`).
- **Protocol**: `HostMethod` (`protocol/calls.rs:18`), `RESERVED_METHODS = [media.frames, media.file, secret.grant]` (`:223`); no `ui.*` method. `PluginCommandRunRequest {projectId, branch?, name, args, dryRun?, seenRev?, seenGeneration?}` (`protocol/rpc.rs:46–67`, `deny_unknown_fields`): **no `clientContext`**, unlike fc §5.14.
- **Errors**: `crates/fin-errors/src/codes/<feature>.rs` rows with an index generated by `pnpm regen` (`codes/mod.rs`); `plugins.rs` 204 lines, its details types in `codes/plugins/{lifecycle,manifest,workers}.rs`. No `UI_*` or `PANEL_*` row exists. There is no per-code exit table: a row's class fixes its exit (`apps/finisherd/src/console/format.ts:29`, `exitCodeOf(code, class)` from `@finisher/contracts/errors`).
- **Jobs** (finisherd): `plugin.command` v1 (`apps/finisherd/src/jobs/kinds/plugin.command.ts`: family `plugin`, warm, interactive, `maxAttempts: 1`, `start.extra` = `PluginContext`), registered from `plugins/host/command-rpc.ts:107`; `plugin.hook` from `plugins/host/processes.ts:389` (523 lines). Warm processes are keyed by authority (`plugins/host/authority.ts`). `jobs/kinds.ts` is **600 lines** (new kinds go in `jobs/kinds/`).
- **Contracts**: RPC feature modules `packages/contracts/src/rpc/<feature>.ts` with a generated `generated/rpc-index.ts`; `rpc/plugins.ts` (75 lines) has `plugin.commands`, `plugin.command.run`; `ClientContext` (`client-context.ts`, 38 lines, ids only); `server.hello`'s payload carries **no client capabilities** (`auth.ts:90–96`; the answer has `capabilities`, `:101`); `patches.subscribe` (`rpc/project.ts:54`); `analysis.marks` (`rpc/analysis.ts:22`).
- **Console**: `apps/finisherd/src/console/main.ts` (252 lines) dispatches `commands/*.ts`; plan rendering in `console/plugin-render.ts`, confirmation in `console/confirm.ts`.
- **Conformance and CLI**: `fin-plugin-test` `Profile {Command, Hook, Analyzer}` (`src/lib.rs:36`), `src/profiles/`; `fin-plugin-cli` `src/cmd/{new,pack,registry,test,validate}.rs`. **HTTP**: `apps/finisherd/src/http/{front,policy}.ts` (`front.ts:201` routes). Playwright `1.65.0` is a dev dependency of `packages/preview` only.
- **Files at or near the limit:** `jobs/kinds.ts` **600**, `apps/finisherd/src/main.ts` 566, `processes.ts` 523; `manifest/contributes.rs` 273 (the UI types go in a new `manifest/ui/` module).

**Architecture (8K slice):**
- **`fin-plugin-api`**: `manifest/ui/{mod,vocab,expr,context,spaces,marks,handles,tools,overlays,themes,tokens,zones,keys,chords,editors,cards,panels}.rs` (types and closed tables); `validate/ui/{mod,parity,labels,contrast,bindings}.rs`; `protocol/ui.rs` (`UiRender`, `UiRenderOut`, host-call params); `protocol/panel.rs` (Batch E: the bridge messages). `ContributionKind` gains five variants and `stability()`.
- **`fin-errors`**: `codes/plugins.rs` gains the `UI_*` and `PANEL_*` rows (fc §9), their details types in a new `codes/plugins/ui.rs`.
- **`fin-registry`**: `plan/checks.rs` gains `previewApi`, `lowContrast`, `panelEgress`.
- **`finisherd`**: `src/plugins/ui/{contributions,digest,state,render,calls,notify,reveal,confirm,edit-record,subscribe}.ts`, `jobs/kinds/plugin.ui.ts`; Batch E `src/plugins/ui/panel/{assets,headers,instances,bridge,bridge-doc,tokens}.ts`; console `console/commands/ui.ts`, `console/ui-render.ts`.
- **`@finisher/contracts`**: `rpc/plugin-ui.ts` (RPCs, rules, the stream), `ui-keys/{resolve,chords,actions}.ts` (the resolver; the action seed table), `panel-filter.ts` (Batch E).
- **SDKs**: `fin-plugin-sdk` `src/surface.rs` (`Plugin::surface`), `@finisher/plugin-sdk` `defineSurface`; **`@finisher/plugin-ui`** (new package, Batch E); **`fin-plugin-cli`** `cmd/dev_ui.rs`; **`fin-plugin-test`** `profiles/{ui,panel}.rs`.

**Tech stack:** no new crate. Batch E: no new runtime dependency; the `panel` profile and `dev-ui`'s browser run use **Playwright 1.65.0**, already pinned in the tree, as a dev dependency of a new harness package only (fc §7.3: never of the app).

## Global Constraints

- MIT; no GPL/LGPL/AGPL/SSPL/EUPL dependency. **Every dependency ≥ 7 days old at its pin** (`rtk pnpm check:dep-age`); none is added outside Batch E's reuse of Playwright's existing pin.
- **Primitive ops live only in `fin-core`:** 8K adds no op and no model field. Handles, editors and inspectors write through existing ops (`param.set`, `keyframe.*`) and 8H's `slot.set|remove`; no `SCHEMA_VERSION` bump.
- **Generated TypeScript types:** every new Rust type derives `JsonSchema`, is listed in `crates/fin-store/examples/export_schema.rs`, and is regenerated with `rtk pnpm --filter @finisher/core-types generate`; the closed tables the resolver and console need (reserved chords, tokens, zones, spaces, live sources) are exported the same way, never copied into TypeScript by hand. RPC envelopes are Effect schemas in `packages/contracts`.
- **Feature ids:** every kind made consumable and every new field or served method gets exactly one id in `crates/fin-plugin-api/src/features.rs` `HOST_FEATURES` **in the commit that makes the host accept it** (fc §3.1): `kind:ui.<surface>` per kind, `field:commands[].audience|category|icon|input`, `field:preview`, `field:ui.surfaces[].revealable`, `call:ui.state.set|notify|reveal`. A kind typed but not yet served stays refused (`PLUGIN_CONTRIBUTION_UNSUPPORTED {kind, feature}`).
- **Errors** are rows in `crates/fin-errors/src/codes/plugins.rs` (fc §9) with typed details in `codes/plugins/ui.rs`, added in the first task raising each; each row's class fixes the exit (`exitCodeOf`), so no exit table is edited. If `plugins.rs` would pass 600 lines, split it first.
- **New RPCs, job kinds, console commands and error codes go in their feature module**, never in a generated index (`pnpm regen`; `pnpm regen --merge` in a conflicted merge).
- **File sizes:** non-test ≤ 600 lines, tests ≤ 1,500; re-count with `wc -l` before editing; split first.
- **U3/U8 hold by construction:** nothing here executes plugin code in a client or on a frame path; `plugin.ui` jobs run in the plugin's process, never per pointer event.
- **Every `ui.*` kind is `preview`** (owner Q6): `ContributionKind::stability()` returns `Preview` for each, a test pins it, and promotion needs a recorded decision.
- **Testing:** `FIN_REQUIRE_SERVER=1 rtk cargo test --workspace`, `rtk cargo clippy --workspace --all-targets -- -D warnings`, `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e`.

## Batches

| Batch | Tasks | Needs | Can run beside |
|---|---|---|---|
| **A** The declarative manifest: kinds, vocabulary, tables, validation, lints | 1–6 | integration (now) | 8I |
| **B** The server: contributions, `plugin.ui` job, host calls, surface writes | 7–10 | A; 8I (enablement, settings, layers) | C (11) |
| **C** Resolver, console, `ui` profile, examples and e2e | 11–14 | A; 12–14 after B | B |
| **D** Slot and pack-effect bindings in full | 15 | A; **8H** (slots, path writes, pack ParamSpecs) | B, C |
| **E** Panels (server half, SDK, harness, profile) | 16–24 | **#244 passed**; B; Task 19 also 8H and 15 | — |

**Shared files (serialise the commits that touch them):**
- `crates/fin-plugin-api/src/contribution.rs` (`ContributionKind`): Task 1 only adds variants; `features.rs` `HOST_FEATURES`: Task 1 (`field:preview`), Tasks 5, 7, 9, 17 add rows, rebased at merge (8I and 8J add theirs).
- `crates/fin-plugin-api/src/manifest/contributes.rs`: Task 1 replaces the `ui` branch with the typed `UiContributions`; 8I adds `settings`, `profiles`. Additive.
- `crates/fin-registry/src/plan/checks.rs`: Tasks 1 (`previewApi`), 4 (`lowContrast`), 16 (`panelEgress`).
- `crates/fin-errors/src/codes/plugins.rs` and `codes/plugins/ui.rs`: Task 3 adds the first `UI_*` rows and creates `plugins/ui.rs`; Tasks 6, 8, 9, 10, 17, 19 add rows.
- `crates/fin-plugin-api/src/panel_headers.rs` (the header table and request-filter golden cases): created by Task 16; read by Task 21.
- `packages/contracts/src/rpc/plugin-ui.ts`: created by Task 7; Tasks 8–10, 17–19, 23, 24 add RPCs.
- `crates/fin-plugin-api/src/protocol/rpc.rs` (`PluginCommandRunRequest`): Task 10 only.

## Decisions taken here

1. **One typed `UiContributions`.** `contributes.ui` parses into a struct with one optional member per surface key, `deny_unknown_fields`, so `ui.nonsense` becomes a schema error (`PLUGIN_MANIFEST_INVALID {path: /contributes/ui/nonsense, reason: schema}`) instead of an unsupported kind. The two sub-kinds sit inside their parent key (owner question 1 (a)): `ui.overlays: {timeline?, preview?, clip?}` and `ui.surfaces: {statusItems?, badges?, toasts?, panes?, cards?}`; `clip` contributes kind `ui.overlays.clip`, `cards` kind `ui.surfaces.cards`, the rest the parent's kind.
2. **`preview` is enforced, not inferred.** A manifest contributing a `preview` kind must list it in `preview` (else `PLUGIN_MANIFEST_INVALID {path: /preview, reason: previewUndeclared, kinds}`); listing a stable or absent kind is `previewUnused`. The plan warning is `previewApi {kinds}`. `preview` needs `field:preview` in `requires`.
3. **Host context is a closed path table**, `manifest/ui/context.rs`: `selection.kinds`, `selection.count`, `selection.ids`, `playhead`, `project.id`, `branch.id`, `jobs.<kind>.progress`, `artifact.<kind>.present`, `settings.<key>`, `slot.<qualified>.<pointer>`; live sources `transport.time`, `transport.playing`, `audio.levels.<track|master>`, `job.progress`, `render.progress` are a separate table that only `progress`, `meter` and `text` bindings may name (fc §5.13). The expression form is JSON, not a string grammar: `{"path": ...}`, `{"eq"|"ne"|"lt"|"le"|"gt"|"ge": [a, b]}`, `{"and"|"or": [...]}`, `{"not": e}`, literals; at most 32 nodes and depth 8. A pure evaluator `expr::eval(&Expr, &dyn HostContext)` is in `fin-plugin-api` and its TypeScript twin in contracts is tested against the same golden table.
4. **U7's reach graph is computed at validation.** Edges: a `button`'s command, a tool's `commit.command`, a menu entry's command, a card's buttons, a panel's `commands`, a keybinding's command. A reached `writes: true` command whose `audience` lacks `agent` is `UI_AGENT_PARITY {surface, command}`. An op target (handle, inspector, editor) is always agent-reachable (ordinary ops). Menus may name only the pack's own commands or a shell action (fc §5.5); another plugin's command there is `PLUGIN_MANIFEST_INVALID {reason: foreignCommand}`.
5. **`ui-only` commands** (`audience: [ui]`) are refused unless `writes: false`, not a file command or publish, and the plugin holds no `net` permission (`PLUGIN_MANIFEST_INVALID {reason: uiOnlyCommand}`); the "only source" warning is `uiOnlySole {command}`.
6. **State documents are keyed `(plugin, version, surface, authority key, project, branch, context digest)`** in an in-memory LRU in finisherd (1,024 entries, 64 KiB each; not persisted). A person never reads a state an agent's authority made (fc §5.4).
7. **Toasts, reveals and state changes reach clients on one stream**, `plugin.ui.subscribe {projectId}` → `{toast | reveal | stateChanged {surface} | contributionsChanged {digest}}`, rule `project.read` on that project (as `patches.subscribe`), filtered to the subscriber's authority; under an agent's authority a toast goes to the people watching, labelled with the plugin, never into the session.
8. **The surfaces-edit choice** is a `control.db` table `plugin_ui_edit (plugin, project, setBy, setAt)` behind human-only RPCs `plugin.ui.edit.set {projectId, plugin, allow}` and `plugin.ui.edit.list {projectId}`, audited (`plugin.uiEdit`), cleared on uninstall.
9. **The console is the reference renderer.** `finisherd ui show` prints the tree with numbered actions and, for tools, handles, editors and cards, the command or op each ends in, so a person and an agent reach the same effect.

## Batch A: the declarative manifest

### Task 1: The five kinds, typed `contributes.ui`, the `preview` key and `previewApi` — tier: opus — A

**Depends on:** integration.
**Files:** `crates/fin-plugin-api/src/contribution.rs` (five variants, `ALL: [_; 41]`, `stability()`), `manifest/ui/mod.rs` (`UiContributions`, per-surface members typed as `Vec<serde_json::Value>` placeholders that Tasks 2–6 replace), `manifest/contributes.rs` (the `ui` branch), `manifest/mod.rs` (`preview: Option<Vec<ContributionKind>>`), `validate/ui/mod.rs`, `features.rs` (`field:preview`), `crates/fin-registry/src/plan/checks.rs` (`preview_warning`), `crates/fin-store/examples/export_schema.rs`; tests `crates/fin-plugin-api/tests/ui_manifest.rs`, `crates/fin-registry/tests/plan.rs`.
**Failing tests first:** `ui_unknown_surface_is_schema_error` (`ui.nonsense` no longer an unsupported kind; `tests/validate.rs:633–687` updated), `ui_overlays_clip_is_its_own_kind`, `ui_surfaces_cards_is_its_own_kind`, `every_ui_kind_is_preview`, `preview_undeclared_refused`, `preview_unused_refused`, `preview_needs_field_id`, `plan_warns_preview_api`, `ui_kinds_still_unsupported_until_served` (each names its `kind:` feature).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): typed contributes.ui, five new UI kinds and the preview key`.

### Task 2: The closed vocabulary, message keys, host context and the expression form — tier: opus — A

**Depends on:** Task 1.
**Files:** `manifest/ui/{vocab,expr,context}.rs`, `validate/ui/{mod,messages}.rs` (calls `validate/messages.rs`), `ui.surfaces` members (`statusItems`, `badges`, `toasts`, `panes`) with `state?` schemas in the schema subset, `ui.inspectors`, `ui.railItems`; tests `tests/ui_vocab.rs`, `tests/ui_expr.rs`, `packages/contracts/src/ui-expr.test.ts` (golden table shared under `crates/fin-plugin-api/tests/data/ui-expr.json`), `packages/contracts/src/ui-expr.ts`.
**Failing tests first:** `vocab_is_closed` (an unknown element is a schema error), `view_element_reserved` (`PLUGIN_MANIFEST_INVALID {reason: reserved, name: view}` until 8H), `meter_and_drop_parse`, `text_is_key_or_typed_content`, `link_button_url_fixed_under_net_origin` (an origin not declared, or a URL with a binding, refused), `thumb_takes_refs_not_urls`, `field_kinds_are_the_subset` (bool, int, number, string, enum), `message_keys_exist_in_en`, `expr_rejects_calls_and_arithmetic`, `expr_limits_nodes_and_depth`, `live_source_refused_in_when_and_args`, `live_source_allowed_in_meter_progress_text`, `state_schema_in_subset_and_64k`, `expr_eval_golden` (Rust and TS agree), `inspector_kernel_params_keep_host_title` (a message key on a kernel param refused).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): UI vocabulary, host context and the expression form`.

**Open point:** `field` bound to a pending command argument names the argument by JSON pointer into the command's `args` schema. *Recommendation:* yes, checked against the schema at validation; the alternative (by top-level name only) cannot bind nested arguments.

### Task 3: Coordinate spaces, handles, tools, overlays and mark shapes — tier: opus — A

**Depends on:** Task 2.
**Files:** `manifest/ui/{spaces,marks,handles,tools,overlays}.rs`, `validate/ui/bindings.rs` (kernel ParamSpecs through `fin_core::params::specs()`; artifact kinds through `fin_core::analysis` kinds; mark sets through `MarkSet`), `crates/fin-errors/src/codes/plugins.rs` (rows `UI_SPACE_UNKNOWN {space}`, `UI_TOOL_GESTURE_UNSUPPORTED {tool, gesture}`; each row's class fixes the exit) and `codes/plugins/ui.rs` (new: their details); tests `tests/ui_handles_tools.rs`, `tests/ui_overlays.rs`.
**Failing tests first:** `spaces_table_closed` (`canvas item source time itemTime track`; unknown → `UI_SPACE_UNKNOWN`), `gesture_and_options_closed` (`point drag rect path range pick`; `constrain alternate fine`; no key or button name parses), `handle_shape_matches_bind_parts` (`box` needs `x y w h`, `angle` one part), `handle_binds_kernel_param_path`, `handle_binds_unknown_param_refused`, `tool_commit_names_own_command`, `tool_args_bind_geometry_by_name` (the command's `args` schema has `rect` etc., ids and numbers only), `tool_never_default`, `tool_draft_declarative_only` (a draft calling the plugin is reserved), `overlay_mapping_names_known_artifact_and_marks`, `clip_overlay_space_is_item_time`, `clip_marks_capped_apart_from_lane` (`manifest/ui/marks.rs` consts `CLIP_MARKS_MAX = 200`, `LANE_MARKS_MAX = 2_000`, fc §6.4; a clip with 500 marks in a lane with 3,000 yields 200 for the clip overlay and 2,000 for the lane, each through `fin_core::analysis::marks(.., max)`, `marks.rs:139`, and neither budget reduces the other), `mark_shapes_closed` (`marker range heat box path polyline polygon label thumb`), `slot_binding_requires_slots_kind` (a slot target needs the manifest's own `slots`, still `PLUGIN_CONTRIBUTION_UNSUPPORTED {kind: slots}` until 8H).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): coordinate spaces, ui.handles, ui.tools and overlay mappings`.

### Task 4: Theme tokens, the locked set, the contrast lint, zones, layouts and rail items — tier: sonnet — A

**Depends on:** Task 2.
**Files:** `manifest/ui/{themes,tokens,zones}.rs`, `validate/ui/contrast.rs` (WCAG 2.x relative luminance, AA 4.5:1 for text roles, 3:1 for large text and UI roles), `crates/fin-registry/src/plan/checks.rs` (`lowContrast {theme, roles}`), font family checked against installed or declared font catalogs; the consumer of 8I's class-V keys `ui.theme` and `ui.layout` (`manifest/ui/{themes,zones}.rs` resolve the key's `ref` to a `theme` or `layout` contribution, falling back to the base theme or the default layout); tests `tests/ui_themes.rs`, `tests/ui_layouts.rs`.
**Failing tests first:** `token_table_closed` (owner question 2's seed roles), `locked_tokens_unthemeable` (trust dialogs, attribution chrome, destructive, focus ring), `no_css_url_or_font_url`, `missing_tokens_fall_back_to_base`, `contrast_below_aa_warns_low_contrast`, `zones_closed_with_floating_and_secondary_window`, `layout_names_zones_and_surfaces_never_coordinates`, `min_and_preferred_size_in_density_units`, `rail_item_opens_pane_panel_or_browser`, `ui_theme_key_resolves_theme_ref` (a project-layer `ui.theme` naming an installed theme selects it; an unknown ref falls back to the base theme and says so), `ui_layout_key_resolves_layout_ref` (same for `ui.layout`).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): theme tokens, contrast lint, dock zones and layouts`.

### Task 5: Command fields, `revealable`, menus, keybindings, keymaps, chords — tier: sonnet — A

**Depends on:** Task 2.
**Files:** `manifest/contributes.rs` (`CommandContribution.{audience?, category?, icon?, input?}`), `manifest/ui/{keys,chords}.rs` (the chord grammar `mod+shift+k`, platform-neutral `mod`; the reserved table; the trust-action list), `revealable` on panes and panels, `features.rs` (`field:commands[].audience|category|icon|input`, `field:ui.surfaces[].revealable`), `crates/fin-plugin-api/src/icons.rs` (the host icon name table, seeded and marked preview); tests `tests/ui_keys.rs`, `tests/command_fields.rs`.
**Failing tests first:** `audience_defaults_to_both`, `ui_only_needs_read_only_no_net` (Decision 5), `category_and_icon_names_closed`, `input_none_or_selection`, `menu_where_closed` (`palette context:item … toolbar:<zone>`), `menu_names_own_command_or_action` (foreign → `foreignCommand`), `menu_args_bind_ids_only`, `chord_grammar_rejects_key_names_outside_table`, `keybinding_on_reserved_chord_refused_for_plugins`, `trust_actions_unbindable`, `keymap_may_rebind_taken_not_reserved`, `binding_carries_no_label`, `new_fields_need_ids`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): command audience and placement, menus, keybindings and keymaps`.

### Task 6: U7 `UI_AGENT_PARITY`, the accessibility lint, editors, cards and the panel schema — tier: opus — A

**Depends on:** Tasks 3, 4, 5.
**Files:** `validate/ui/{parity,labels}.rs`, `manifest/ui/{editors,cards,panels}.rs` (panels typed, still unconsumed), `crates/fin-errors/src/codes/plugins.rs` and `codes/plugins/ui.rs` (`UI_AGENT_PARITY {surface, command}`, `UI_LABEL_MISSING {surface}`), `crates/fin-plugin-cli/src/cmd/validate.rs` (prints them); tests `tests/ui_parity.rs`, `tests/ui_labels.rs`, `tests/ui_editors_cards.rs`.
**Failing tests first:** `button_reaching_agent_hidden_writer_refused`, `tool_commit_parity`, `panel_commands_parity`, `card_buttons_parity`, `keybinding_parity`, `op_targets_never_breach` (handles, inspectors, editors), `parity_same_for_every_source` (bundled, registry, dev), `icon_only_button_without_label_refused`, `tool_handle_rail_without_label_refused`, `overlay_without_label_projection_warns`, `editor_for_slot_item_or_artifact`, `editor_asset_for_reserved`, `artifact_editor_has_no_write_path`, `card_for_names_own_command_and_result_type`, `panel_entry_in_package_and_uses_closed` (the method list of fc §5.9; `clipboard.writeText` reserved), `panel_placement_never_preview_layer`, `fin_plugin_validate_prints_parity`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): agent parity and accessibility lints for UI contributions`.

## Batch B: the server

### Task 7: `plugin.ui.contributions`, the client's surface kinds, and serving the kinds — tier: sonnet — B

**Depends on:** Task 6; 8I's offered-in-project predicate.
**Files:** `packages/contracts/src/rpc/plugin-ui.ts` (new; `plugin.ui.contributions {projectId, branch?}` → `{digest, plugins: [{id, version, kinds, surfaces, tools, handles, editors, cards, menus, keybindings, themes, layouts, railItems}], skipped: [{surface, reason}]}`, rule `project.read`), `auth.ts` (`ServerHelloPayload.ui?: {surfaces, gestures}`; absent → the console's set), `apps/finisherd/src/plugins/ui/{contributions,digest}.ts`, `features.rs` (`kind:ui.*` for every kind but `ui.panels`); tests `apps/finisherd/test/plugin-ui-contributions.test.ts`, `crates/fin-plugin-api/tests/host_api_features.rs`.
**Failing tests first:** `contributions_filtered_by_project_enablement`, `client_without_kind_skips_it_and_says_so` (`UI_TOOL_GESTURE_UNSUPPORTED` in `skipped`), `digest_stable_and_changes_on_enable`, `revoked_or_crash_loop_hidden`, `fifty_plugins_start_no_process` (fc §6.4: answered from the digest, no plugin process started), plus the fc §6.4 timing budget (50 enabled plugins add ≤ 50 ms) as a bench, `apps/finisherd/bench/plugin-ui-contributions.bench.ts`, on the reference machines; the unit suite asserts only a generous CI bound (≤ 500 ms), `ui_kinds_consumable_but_panels`, `layout_naming_absent_surface_skipped`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): plugin.ui.contributions and the client's surface kinds`.

### Task 8: The `plugin.ui` job kind, `ui.render`, state documents and the SDK entry points — tier: opus — B

**Depends on:** Task 7.
**Files:** `crates/fin-plugin-api/src/protocol/ui.rs` (`UiRender {surface, context}`, `UiRenderOut {state}`), `apps/finisherd/src/jobs/kinds/plugin.ui.ts` (v1: family `plugin`, warm, interactive, `timeoutS: 2`, `maxAttempts: 1`, never by RPC), `apps/finisherd/src/plugins/ui/{state,render}.ts` (Decision 6; one in flight per (surface, viewer), ≥ 250 ms apart, declared dependencies), `crates/fin-node/src/plugin_ui.rs` (state checked against the surface's schema, `UI_STATE_INVALID {problems}`, 64 KiB), `crates/fin-errors/src/codes/plugins.rs` and `codes/plugins/ui.rs` (`UI_STATE_INVALID {problems}`), `crates/fin-plugin-sdk/src/surface.rs`, `packages/plugin-sdk/src/surface.ts`, `crates/fin-core/src/events/` (`plugin.ui` journal row: surface hashed, no state); tests `apps/finisherd/test/plugin-ui-render.test.ts`, `crates/fin-node/tests/plugin_ui.rs`, `crates/fin-plugin-sdk/tests/surface.rs`.
**Failing tests first:** `render_on_visible_returns_state`, `state_over_schema_refused`, `state_over_64k_refused`, `render_timeout_2s`, `one_in_flight_and_debounced`, `agent_state_never_served_to_person`, `content_surface_needs_no_process`, `ui_kind_refused_by_rpc_submit`, `sdk_dispatches_surface_handler` (Rust and TS).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): plugin.ui job kind and state documents`.

### Task 9: Host calls `ui.state.set`, `ui.notify`, `ui.reveal`, the RPC and the stream — tier: opus — B

**Depends on:** Task 8; **8J Task 4** (`default.plugin-egress` and the `default` rule layer, M5) for `agent_reveal_meets_ask_rule`.
**Files:** `protocol/calls.rs` (`HostMethod::{UiStateSet, UiNotify, UiReveal}`), `features.rs` (`call:` ids), `apps/finisherd/src/plugins/ui/{calls,notify,reveal,subscribe}.ts`, `rpc/plugin-ui.ts` (`ui.reveal {projectId, surface, args?}` with rule matching for agents; `plugin.ui.subscribe` stream, rule `project.read`, Decision 7), `crates/fin-errors/src/codes/plugins.rs` and `codes/plugins/ui.rs` (`UI_SURFACE_UNKNOWN`, `UI_RATE_LIMITED {retryAfterMs}`); tests `apps/finisherd/test/plugin-ui-calls.test.ts`.
**Failing tests first:** `state_set_4_per_second_per_surface`, `state_set_same_plugin_only`, `notify_and_reveal_share_budget` (1/10 s, 6/min; excess dropped and counted), `repeated_reveal_collapses`, `reveal_only_enabled_revealable`, `reveal_args_ids_only_schema_checked`, `agent_reveal_is_suggestion_never_focus`, `person_reveal_opens`, `agent_reveal_meets_ask_rule` (M5, M6: an `ask` from a built rule and from 8J's `default.plugin-egress` in the `default` layer), `subscribe_needs_project_read`, `agent_toast_goes_to_watchers_not_session`, `nothing_returns_to_agent`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): ui.state.set, ui.notify and ui.reveal`.

### Task 10: Surface writes: host confirmation, the surfaces-edit record, `clientContext` — tier: opus — B

**Depends on:** Task 9.
**Files:** `protocol/rpc.rs` (`PluginCommandRunRequest.{clientContext?, via?: {surface, instance?}, confirmation?}`, regenerated), `apps/finisherd/src/plugins/ui/{confirm,edit-record}.ts`, `apps/finisherd/src/plugins/host/command-run.ts` (279 lines; confirmation gate), control.db migration (Decision 8), `rpc/plugin-ui.ts` (`plugin.ui.edit.set|list`, human-only), `crates/fin-errors/src/codes/plugins.rs` and `codes/plugins/ui.rs` (`UI_CONFIRMATION_REQUIRED`, `UI_CONFIRMATION_INVALID`), `docs/specs/2026-11-15-plugins-first-class-design.md` (fc §9 row for both codes and fc §5.4's protocol sentence: a spec addition this task makes, since fc §9 names no confirmation code); tests `apps/finisherd/test/plugin-ui-confirm.test.ts`.
**The confirmation protocol.** A `writes: true` (or `publish`) run with `via` set and no edit record, or from a revealed instance, is refused with `UI_CONFIRMATION_REQUIRED {plugin, command, title, args, token}`: `title` is the command's own, `args` the resolved arguments, and `token` a one-use, server-issued random id (128 bits, held in memory, 60 s life) bound to `(instance or surface, plugin, command, digest of the resolved args, seenRev, principal, connection)`. The client draws the host confirmation from those fields and, on the person's yes, resends the same request with `confirmation: token`. The server consumes the token on first use; a replayed, expired, unknown token, or one whose binding differs from the resent request (other args, command, surface, rev or connection), is `UI_CONFIRMATION_INVALID {reason: replayed | expired | mismatch}` and nothing runs; an omitted token on a run that needs one is `UI_CONFIRMATION_REQUIRED` again. The console's `console/confirm.ts` and every client use this one round trip.
**Failing tests first:** `surface_write_needs_confirmation` (refusal carries title, resolved args and a token), `confirmation_shows_command_title_not_button_label`, `confirmed_run_with_token_commits`, `omitted_token_refused_required`, `replayed_token_refused` (`reason: replayed`), `token_bound_to_args_command_surface_rev` (each changed field → `reason: mismatch`), `token_expires`, `token_from_other_connection_refused`, `edit_record_lifts_for_panes`, `reveal_supplied_args_always_confirmed`, `revealed_instance_confirms_every_write_despite_edit_record` (fc §5.15: with the edit record set, every write from an instance marked `revealedBy: agent` still gets `UI_CONFIRMATION_REQUIRED`, for the instance's whole life, also with arguments the plugin passes back), `edit_set_human_only_and_audited`, `edit_record_cleared_on_uninstall`, `stale_seen_rev_refused_with_conflict` (arch D41; a surface-started run, `via` set, confirmed with a valid token whose `seenRev` the head has since passed: the store's `outcome: "conflict"`, not a new path; plain `seenRev` judgment is built and not retested), `client_context_attached`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): host-confirmed surface writes and the surfaces-edit choice`.

## Batch C: resolver, console, profile, examples

### Task 11: The menu and keybinding resolver with `whileInPanel` — tier: opus — C

**Depends on:** Task 5; 8I's layers.
**Files:** `packages/contracts/src/ui-keys/{resolve,chords,actions}.ts` (the action seed table `{id, whileInPanel: host | panel, writes}` for the kernel actions fc §5.16 names: transport, undo, redo, save, escape, palette; sub-project 9 replaces it with its export), reserved chords read from the generated table; the consumer of 8I's class-V key `ui.keymap` (the resolved `ref` selects the keymap the resolver applies; its pin is 8I Task 13's); tests `packages/contracts/src/ui-keys/resolve.test.ts`.
**Failing tests first:** `plugin_fills_free_chords_only`, `selected_keymap_rebinds_taken_not_reserved`, `reserved_rebindable_only_in_user_and_local`, `project_file_binds_nothing`, `trust_actions_bindable_by_none`, `conflicts_listed_not_hidden`, `menu_shell_action_keeps_host_title`, `host_actions_taken_before_panel`, `forwarded_chord_only_for_non_writing_host_actions`, `deterministic_across_input_order`, `ui_keymap_key_selects_keymap` (the `ui.keymap` value from 8I's resolver picks the keymap; an unknown ref leaves the host keymap and is listed as a conflict).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(contracts): menu and keybinding resolver with whileInPanel`.

**Open point:** unknown shell action ids. *Recommendation:* a warning (`actionUnknown`) at validation while the action registry is a seed, a refusal once sub-project 9 exports it; refusing now would freeze the seed.

### Task 12: The console renderer `finisherd ui show|keys|theme` — tier: sonnet — C

**Depends on:** Tasks 9, 10, 11.
**Files:** `apps/finisherd/src/console/commands/ui.ts`, `apps/finisherd/src/console/ui-render.ts`, `console/main.ts` (one dispatch line); tests `apps/finisherd/test/console-ui.test.ts`.
**Failing tests first:** `show_prints_tree_with_numbered_actions`, `choosing_action_runs_command_with_confirmation`, `toasts_print_as_notices`, `tools_handles_editors_cards_list_their_command_or_op`, `plain_text_only` (content typed text escaped; no markup), `keys_prints_resolved_keymap_and_conflicts`, `theme_prints_resolved_tokens_and_locked`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(console): finisherd ui show, keys and theme`.

### Task 13: The `ui` conformance profile — tier: sonnet — C

**Depends on:** Tasks 8, 11.
**Files:** `crates/fin-plugin-test/src/lib.rs` (`Profile::Ui`), `src/profiles/ui.rs`, fixtures for a context; tests `crates/fin-plugin-test/tests/profile_ui.rs`.
**Failing tests first:** `ui_profile_validates_surfaces`, `state_matches_schema_under_fixture_context` (snapshot assertions), `every_button_names_existing_command`, `themes_pass_tokens_and_contrast`, `keybindings_avoid_reserved_chords`, `parity_breach_fails_profile`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): the ui conformance profile`.

### Task 14: Examples, handbook pages and the e2e `ui` scenario — tier: sonnet — C

**Depends on:** Tasks 12, 13; **P0a Task 6** (plan `2026-11-28-sub-project-p0-parity-gates.md`, the handbook generator that creates `docs/plugins/` and `host-features.md` from `HOST_FEATURES`); neither `docs/plugins/` nor kind-page generation exists on integration.
**Files:** `examples/plugins/ui-pack/` (content: a theme, a keymap, a layout, a rail item, a menu), `examples/plugins/ts-tools/` gains a pane with a state document, a tool and a card; `docs/plugins/ui.md` (hand-written: the recipes "a keymap", "a pane"; the kinds' rows come from P0a's generated `host-features.md`, which this task's doc comments on the `ui.*` item types feed; per-kind pages wait for sub-project 11, P0a Task 6's design point);
**Kinds without an example here:** `ui.inspectors`, `ui.keybindings` (the keymap covers chords), `ui.handles`, `ui.overlays` and `ui.overlays.clip` (need an artifact-producing example), `ui.editors` (needs 8H's slots; Task 19), `ui.panels` (Task 22 adds one) and the `statusItems`, `badges`, `toasts` members of `ui.surfaces` beyond the pane (the toast is exercised by `ui.notify`); `scripts/e2e/{ui,ui-lib}.mjs` (+ test).
**Failing tests first:** `ui-lib.test.mjs` `parse_console_tree`, `examples_pass_ui_profile` (CI job), the scenario steps: install, enable for a project, `plugin.ui.contributions`, `finisherd ui show` and run an action through the confirmation, `ui.notify` toast, disable for the project → gone, `fin` (agent) reaches the same command.
- [ ] Tests → FAIL; implement; `rtk pnpm e2e -- ui` → PASS. **Commit** `test(e2e): the ui scenario and UI examples`.

## Batch D: bindings in full (after 8H)

### Task 15: Slot, path and pack-effect bindings validated in full; the `view` hook — tier: opus — D

**Depends on:** Tasks 3, 6; **8H** (slots consumable, `slot.set|remove` with `path`, pack ParamSpecs, the stage ABI).
**Files:** `validate/ui/bindings.rs` (an RFC 6901 pointer against the sub-schema it selects; `-` refused; own qualified slot only for editors), `ContentChecks` gains `pack_param_specs` (fin-node implements over pinned packs), the `view` element un-reserved only by 8H's check (`naga` over the stage ABI), 8H's per-window budget referenced; tests `tests/ui_slot_bindings.rs`.
**Failing tests first:** `handle_slot_path_checked_against_schema`, `path_unknown_is_slot_invalid` (`SLOT_INVALID {reason: pathUnknown}` at validation), `append_pointer_refused`, `inspector_pack_effect_params_bound`, `editor_only_own_slot`, `view_validated_by_stage_abi`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): slot and pack-effect bindings for UI surfaces`.

## Batch E: panels (every task waits on #244 passing)

### Task 16: Panel asset serving, headers, the request-filter predicate and `panelEgress` — tier: opus — E

**Depends on:** #244's result recorded in fc §5.8; Task 6.
**Files:** `crates/fin-plugin-api/src/panel_headers.rs` (the one source: the response header table and the request-filter golden cases `{frameUrl, requestUrl, allowed}`, as a typed const table), `crates/fin-store/examples/export_schema.rs` (exports both as a golden JSON table into `@finisher/core-types`), `apps/finisherd/src/plugins/ui/panel/{assets,headers}.ts` (reads the exported header table, never a copy), `apps/finisherd/src/http/front.ts` (route on the panel asset origin, owner question 3), `packages/contracts/src/panel-filter.ts` (pure: is `(frameUrl, requestUrl)` inside the panel's own package path; what S-UI1 proved, for the shell's `webRequest` and `will-frame-navigate` handlers and `dev-ui`), reserved `base/v1.css` (404 until sub-project 9), `crates/fin-registry/src/plan/checks.rs` (`panelEgress {panels}` for clients that did not prove confinement); tests `crates/fin-plugin-api/tests/panel_headers.rs`, `apps/finisherd/test/plugin-ui-assets.test.ts`, `packages/contracts/src/panel-filter.test.ts`.
**Failing tests first:** `golden_table_exported` (the generated JSON equals the Rust table), `filter_matches_golden_cases` (the TS predicate over every golden case), `finisherd_headers_match_golden_table`, `csp_exact` (`default-src 'none'`, package-only script/style/img/font, `data:`/`blob:` images, `connect-src 'none'`, `frame-src 'none'`, `form-action 'none'`, `base-uri 'none'`, CSP `sandbox allow-scripts allow-forms`, `frame-ancestors` the app), `nosniff_and_dns_prefetch_off`, `permissions_policy_denies_all`, `url_carries_package_hash_no_cross_version_cache`, `only_package_files_served` (traversal, links refused), `filter_refuses_outside_package_path`, `panel_egress_warning_in_plan`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): panel asset serving and the request filter`.

### Task 17: Panel instances, `plugin.ui.open|call|close` and authorisation — tier: opus — E

**Depends on:** Task 16; Task 10.
**Files:** `apps/finisherd/src/plugins/ui/panel/instances.ts`, `rpc/plugin-ui.ts` (`plugin.ui.open {projectId, branch, panel}` → `{instance}`, `plugin.ui.call {instance, method, params}`, `plugin.ui.close`), `crates/fin-errors/src/codes/plugins.rs` and `codes/plugins/ui.rs` (`PANEL_INSTANCE_ENDED`, `PANEL_METHOD_NOT_DECLARED {method}`), `features.rs` (`kind:ui.panels`), `crates/fin-plugin-api/src/protocol/panel.rs`; tests `apps/finisherd/test/plugin-ui-instances.test.ts`.
**Instance marks.** An instance carries `revealedBy: person | agent` (set when `plugin.ui.open` answers a reveal: the reveal id issued by Task 9's stream, checked by the server, never taken from the client's word), and every write it starts passes it to Task 10's gate. **A window is a connection:** each client window opens its own connection with its own `server.hello`, and the live-panel limit counts open instances per connection; a client cannot raise it by declaring window ids.
**Failing tests first:** `instance_bound_to_plugin_version_project_branch_principal_grants`, `revealed_by_agent_bound_into_instance` (an instance opened from an agent's reveal carries `revealedBy: agent` for its life, and its `command.run` hits `UI_CONFIRMATION_REQUIRED` with the edit record set), `revealed_by_unforgeable` (a client claiming a reveal id it was not sent is refused), `ends_on_close_disconnect_disable_grant_change_update`, `ended_calls_fail_closed`, `rights_intersect_grants_intersect_uses`, `undeclared_method_refused`, `calls_50_per_second`, `four_live_panels_per_window` (per connection; a fifth `plugin.ui.open` on the same connection refused, one on a second connection allowed), `hidden_panel_torn_down_after_5_min_without_keep_alive`, `other_connection_cannot_use_instance`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): panel instances and plugin.ui.call authorisation`.

### Task 18: The bridge's read methods, `backend.call`, `project.subscribe` and injected tokens — tier: opus — E

**Depends on:** Task 17; 8I (`settings.get`).
**Files:** `apps/finisherd/src/plugins/ui/panel/{bridge,tokens}.ts`, `crates/fin-plugin-api/src/protocol/ui.rs` (`panel.call` on the `plugin.ui` job), the SDKs' `panel.call` dispatch; tests `apps/finisherd/test/plugin-ui-bridge.test.ts`.
**Failing tests first:** `context_get_ids_only`, `context_subscribe_audio_levels_needs_media_read`, `project_view_paged`, `media_thumb_512px_10_per_second_no_path`, `settings_get_no_secret_refs`, `backend_call_runs_panel_call_job`, `project_subscribe_patches_filtered`, `tokens_injected_without_locked_and_resent_on_theme_change`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): the panel bridge's read methods`.

### Task 19: `doc.get`, `doc.subscribe`, `doc.edit` — tier: opus — E

**Depends on:** Tasks 18, 23 (the 2-a-second write limit); Task 15; **8H** (path-level `slot.set|remove`).
**Files:** `apps/finisherd/src/plugins/ui/panel/bridge-doc.ts`, `crates/fin-errors/src/codes/plugins.rs` and `codes/plugins/ui.rs` (`UI_EDITOR_HIDDEN {editor}`, fc §9, §5.14); tests `apps/finisherd/test/plugin-ui-doc.test.ts`.
**Failing tests first:** `doc_get_bound_value_at_rev`, `doc_edit_is_path_slot_set_as_person`, `doc_edit_own_slot_on_bound_target_only`, `doc_edit_not_host_confirmed`, `doc_edit_refused_while_editor_hidden` (a hidden `keepAlive` panel's `doc.edit` → `UI_EDITOR_HIDDEN {editor}`, nothing written), `doc_edit_counts_against_2_per_second`, `burst_coalesced_into_one_undo_step`, `tx_via_names_plugin`, `stale_seen_rev_conflict`, `artifact_editor_cannot_edit`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): doc.* bridge methods for editors`.

### Task 20: `@finisher/plugin-ui` — tier: sonnet — E

**Depends on:** Tasks 18, 23, 24.
**Files:** `packages/plugin-ui/` (new: the port handshake, typed calls from generated `core-types`, `--fin-<role>` helpers, chord forwarding for the web client, `focus.release` on tab-out), its README; tests `packages/plugin-ui/src/*.test.ts`.
**Failing tests first:** `accepts_one_port_once`, `calls_typed_and_rejected_when_undeclared`, `forwards_unhandled_chords`, `reads_injected_tokens`, `no_network_api_used` (a lint over the package).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-ui): the panel SDK`.

### Task 21: `fin-plugin dev-ui <dir>` — tier: sonnet — E

**Depends on:** Tasks 16, 20.
**Files:** `crates/fin-plugin-cli/src/cmd/dev_ui.rs` (a local page serving the panel with Task 16's headers, read from `fin-plugin-api`'s `panel_headers.rs` table, the same one finisherd reads through the export, and a request filter over the same golden cases; a fake bridge over fixtures); tests `crates/fin-plugin-cli/tests/dev_ui.rs`.
**Failing tests first:** `serves_same_headers_as_finisherd` (asserted against Task 16's golden table, not against finisherd's output), `filter_matches_golden_cases`, `fake_bridge_answers_declared_methods`, `binds_loopback_only`, `not_in_app_bundle` (`check-bundled-native` or the packaging list).
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-cli): fin-plugin dev-ui`.

### Task 22: The `panel` conformance profile — tier: sonnet — E

**Depends on:** Tasks 19, 21.
**Files:** `crates/fin-plugin-test/src/profiles/panel.rs`, `packages/plugin-ui-harness/` (dev-only; Playwright `1.65.0`, Chromium), `examples/plugins/ts-tools/ui/panel.html`, `docs/plugins/ui.md` (the recipe "a panel": manifest entry, `uses`, `@finisher/plugin-ui`, `fin-plugin dev-ui`, the `panel` profile); tests `crates/fin-plugin-test/tests/profile_panel.rs` (skips with a notice unless the browser is installed; `FIN_REQUIRE_BROWSER=1` in CI makes it fail).
**Failing tests first:** `loads_with_no_csp_violation_reports`, `calls_only_declared_methods`, `survives_instance_end`, `writes_only_by_commands_or_doc_edit` (U7), `navigation_outside_package_is_refused`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugin-test): the panel conformance profile`.

### Task 23: The bridge's write methods: `command.run`, `storage.*`, `ui.set*` — tier: opus — E

**Depends on:** Task 18; Task 10 (the confirmation protocol).
**Files:** `apps/finisherd/src/plugins/ui/panel/bridge-write.ts`; tests `apps/finisherd/test/plugin-ui-bridge-write.test.ts`.
**Failing tests first:** `command_run_own_commands_only_confirmed_2_per_second` (through Task 10's token round trip), `command_run_from_revealed_instance_always_confirmed`, `storage_1mib_in_plugin_data`, `ui_set_title_badge_notify_close_rate_limited`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): the panel bridge's write methods`.

### Task 24: The bridge's drag, drop and focus methods — tier: sonnet — E

**Depends on:** Task 18.
**Files:** `apps/finisherd/src/plugins/ui/panel/bridge-dnd.ts`; tests `apps/finisherd/test/plugin-ui-bridge-dnd.test.ts`.
**Failing tests first:** `drag_offer_host_performs_drop`, `drop_accept_delivers_ids_only`, `focus_release`.
- [ ] Tests → FAIL; implement; → PASS. **Commit** `feat(plugins): the panel bridge's drag, drop and focus methods`.

## Decided here (2026-11-28)

The plan's three open points are implementation choices inside fc §3.13, §5.6 and §5.8; none is an owner question.

1. **`ui.overlays.clip` and `ui.surfaces.cards`** are sub-keys of their parent (`"overlays": {"timeline", "preview", "clip"}`, `"surfaces": {…, "cards"}`), each its own kind: the shape the built `ui.<surface>` keys and fc §5.3's sub-lists already have.
2. **The seed tables** (theme token roles, the locked set and the reserved chords listed in Task 4 and Task 5) are adopted as written, as `preview` like every `ui.*` kind (fc §3.14, owner decision Q6); sub-project 9 may change them in a minor.
3. **Panel assets are served from a separate origin** (their own listener or host name), so the web client's `frame-src` names only it; a path on the app's origin would let a panel navigate to app pages and still match `frame-src`. S-UI1 (#244) tests it.
