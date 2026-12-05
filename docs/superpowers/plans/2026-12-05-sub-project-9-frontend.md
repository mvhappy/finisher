# Sub-project 9: Frontend and Electron — Implementation Plan

> **For agentic workers:** every task is test-first: write the failing tests named in the task, run them and see
> them fail for the stated reason, then build. Steps use checkbox (`- [ ]`) syntax. Every implementer, fixer and
> reviewer on this plan runs on **Fable** (owner 2026-12-05, spec O21). No task starts before the owner approves
> this plan.

**Goal:** the client and the desktop app of the approved design. After this plan:

- a person installs a DMG on an Apple Silicon Mac, opens the app, answers the privacy screen, and lands on home;
- they cook drafts from a library, watch agents work, answer approvals, compare and review drafts, and merge one;
- they finish it by hand (timeline, transcript, inspector, palette), export it, and arrange the editor freely;
- plugin feature UI renders from the public vocabulary, panels are confined in the desktop app and admitted behind
  a warning in the browser, and a phone gets the companion layout;
- a new interface language is one catalogue file.

**Spec:** `docs/specs/2026-12-05-sub-project-9-frontend-design.md` (*§n*, *On*, *Xn* below are its sections,
owner decisions and design choices). Parents: arch, fc, sp4 to sp8 as that spec names them.

**Branch:** tasks branch from the integration branch `sp4c-edit-breadth` (read at `210be11bc`, 2026-12-05), one
branch a task, `sp9-t<N>-<slug>`, batched for landing as the lane rules say; this plan is on `sp9-plan`. Each
commit of a task carries `Task: #<issue>`.

**Depends on**

- **8K** (`2026-11-28-sub-project-8k-headless-ui.md`): Task 10 surface writes (#919) before Task 44 here; the
  console renderer (#921) as the reference for Task 44; bindings (#924) before Task 45; panel instances (#926)
  before Tasks 52 and 56; the bridge (#927 to #933) before Tasks 52, 53 and 56; the drop shield (#965) before
  Task 54. Absent today in `packages/contracts/src`: `panel/{navigation,transport,memory,watchdog,web-host}.ts`,
  `ui-keys/input-route.ts`, `ui-panels/drop-shield`, and the calls `plugin.ui.act|confirm|open|call|close|acceptEgress`.
- **8G** (its plan, on its own branch until it lands) before Task 48.
- **8I**: its key table and `customise.*` calls are landed; Task 38 extends them.
- Nothing in M0, M1 or M2 waits on 8K or 8G.

**Builds on, as read on `210be11bc`**

- **No client exists.** `apps/` holds `finisherd` only. `pnpm-workspace.yaml` globs `packages/*` and `apps/*`, so
  new packages join without an edit.
- **No JS linter exists.** Rules are hand-written scanners, `scripts/check-*.mjs` on `scripts/walk.mjs`, each
  with a `*.test.mjs`, listed in `scripts/gates.mjs`.
- **Vitest:** one root `vitest.config.ts`; `include` covers `packages/*/{src,test}/**/*.test.ts` and
  `apps/*/test/**/*.test.ts`. No `.test.tsx`, no `apps/*/src`, no DOM environment. Its `globalSetup` builds the
  fin-node test addon.
- **Playwright:** only `packages/preview/harness/playwright.config.ts` (projects `chromium`, `electron`,
  `electron-open-codecs`); pins in `third_party/preview-tools.json` (Playwright 1.65.0, Electron 45.2.3 with
  `shipped: false`, the open-codecs ffmpeg by SHA-256, fetched by `scripts/fetch-electron-ffmpeg.mjs`).
- **`@finisher/preview`** builds with `tsc` only into `dist/` (`scripts/build-preview.mjs`); the wasm lands in
  `packages/preview/dist/wasm/` (`scripts/build-wasm.mjs`). `mount.ts` calls `pageClock()` with no argument
  (`:153`, `:195`), so a player cannot follow another window's clock yet. `COMPOSITOR_BY_DEFAULT = false`
  (`src/provider.ts:161`), pinned by `test/compositor-provider.test.ts:252` only.
- **The wire client** (`packages/preview/src/rpc/ws-client.ts`) has the project, tx, ops, patches, presence and
  media-preview calls. It lacks every `agent.*`, `review.*`, `library.*`, `workspace.*`, `plugin.*`,
  `customise.*`, `diagnostics.*`, `history.*`, `branch.*` and device call, most of `jobs.*`, and `media.render`,
  `.templates`, `.capabilities`, `.thumbs`, `.waveform`, `eval.frame`.
- **`fin-wasm` `Session`** (`crates/fin-wasm/src/bindings/session.rs`): `apply` returns the revision only and
  discards the core's `Diff` (`fin_core::apply_committed` returns `Applied {project, diff, …}`, `tx.rs:168`).
  There is no item-level read: `timelineJson` answers `{rate, end, resolution}`. `patch::flatten`
  (`patch.rs:285`) is the core's entity flattening.
- **Skew pin** (`third_party/skew-client.json`): schema 13, with a seam list naming `PreviewRpc`,
  `SessionHandle`, `PreviewSession` and `Session.{fromSnapshot, apply, rev, generation, frameHash, stateHash,
  writable}`. The model is at `REAL_SCHEMA_VERSION = 14`.
- **Contracts:** the barrel imports `effect`; the preview package imports contracts as types only.
  `error-catalogue.ts` imports `effect`. `errors.json` has 508 codes with class, feature and a details schema,
  and no text. `ServerHelloPayload.ui {surfaces, gestures}` exists. `plugin-ui.ts` has `contributions`,
  `render`, `reveal`, `subscribe` only. `ui-expr.ts` (the expression evaluator), `generated/ui-tables.ts`,
  `ui-keys/{resolve,chords,actions,dispatch}.ts` and `panel/{filter,host-filter,url}.ts` exist.
  `ui-keys/actions.ts` seeds 20 host actions whose `title` is an English string.
- **`finisherd`:** the only static route is the preview harness (`http/harness.ts`), which sets COOP, COEP and
  CORP; no HTML page and no `/pair` page exist; `server.ts` is 582 of 600 lines. `makePanelFront`
  (`http/front.ts:257`) refuses any `Origin` and is mounted nowhere yet. `HOST_APP_ORIGIN = "fin-app://shell"`
  (`crates/fin-plugin-api/src/panel/host_filter.rs:19`), with a TS twin and golden cases. `customise.set` needs
  `settings.admin`, and every key type is a reference. `RECORD_KINDS.ui` is empty and the `ui.action` and
  `preview.stats` payloads are empty structs. `Project` has no settings field and no project-level op exists.
  `run-serve.ts` has no parent-death exit. `MAX_WS_PER_OWNER = 8`. A scripted agent provider exists
  (`agent/fake.ts`, `agent/fake-scripts.ts`).
- **`@finisher/ui`** is on the website branch only (53 files; deps `@base-ui/react` 1.9.0, `clsx` 2.1.1, React
  19.3.1 as a peer). Its editor components are controlled, presentational shells with label props and no
  literals: no drag, trim, virtualisation or multi-select. Its 40-odd tokens share no name with fc's 40
  `themeTokens`, and it has no density tokens.
- **No desktop code** is tracked: no fuses, builder, updater or entitlements; spikes (c) and S-UI1 left prose in
  arch §24 only. Arch D23 says T3 is "reference plus frozen vendored slices, not a fork", so the desktop app is
  written here with T3 as reference (this corrects arch §17's "pruned fork").

**Architecture**

- **`packages/ui`**: landed from the website branch; gains density tokens and the high-contrast dark variant.
- **`packages/i18n`**: `messages/en.json` (`{key: {message, description}}`), `src/{format,locale,direction,pseudo}.ts`,
  `src/generated/keys.ts`.
- **`packages/client-core`** (no React, no `effect`): `src/connect/`, `src/rpc/` (generated call map plus
  per-feature helpers), `src/store/{project,timeline,agents,approvals,reviews,jobs,libraries,presence,plugins}.ts`,
  `src/{skew,errors,limits,context,diagnostics}.ts`.
- **`apps/client`** (Vite, React 19, TanStack Router and Virtual, Tailwind v4): `src/routes/`, `src/panes/<pane>/`,
  `src/dock/`, `src/gestures/`, `src/surfaces/`, `src/trust/`, `src/palette/`, `src/theme/`, `src/companion/`,
  `src/panels/`, `e2e/`.
- **`apps/desktop`** (Electron main and preload, built by Vite): `src/server/`, `src/pair/`, `src/front/`,
  `src/session/`, `src/windows/`, `src/panels/`, `src/bridge/`, `src/update/`, `src/os/{index,darwin,linux,win32}.ts`,
  `build/`, `test/`, `e2e/`.
- **`finisherd`**: `src/http/client-app.ts` and `src/http/pair-page.ts` (new modules; `server.ts` has no room).
- **`fin-core`, `fin-wasm`, `fin-plugin-api`**: the additions of §12, each in its own task.

**Tech stack** (versions as the registry proxy serves them today, each at least 8 days old; every task that adds
one runs `pnpm check:npm-age` and the licence gate):

| Use | Package | Version | Licence |
|---|---|---|---|
| Build | `vite`, `@vitejs/plugin-react` | 8.4.0, 6.3.0 | MIT |
| Styles | `tailwindcss`, `@tailwindcss/vite` | 4.3.5 | MIT |
| UI | `react`, `react-dom`, `@base-ui/react` | 19.3.1, 19.3.1, 1.9.0 | MIT |
| Routing, lists | `@tanstack/react-router`, `@tanstack/react-virtual` | 1.170.46, 3.14.28 | MIT |
| Drag | `@dnd-kit/core`, `dnd-timeline` | 6.3.1, 3.1.1 | MIT |
| Docking (X4) | `dockview-react` | 8.10.0 | MIT |
| Messages (X3) | `@lingui/core` or `intl-messageformat`, settled by Task 3 | 6.12.0 or 12.2.1 | MIT or BSD-3-Clause |
| Desktop | `electron` (unchanged pin), `electron-builder`, `electron-updater`, `@electron/fuses` | 45.2.3, 26.18.1, 6.8.12, 2.1.3 | MIT |
| Tests | `@playwright/test` (unchanged pin), `@axe-core/playwright`, a DOM for vitest | 1.65.0, 4.14.1 (MPL-2.0, dev only), Task 1 | — |

## Global Constraints

- AGENTS.md holds: Conventional Commits, `rtk` prefix, no GPL-family dependency (Electron's runtime excepted),
  source files at most 600 lines and tests 1500, generated model types, no cloud imports, no host names, user
  names or absolute paths in tracked files, one `CARGO_TARGET_DIR` per worktree.
- **No literal text** in `apps/client`, `apps/desktop` or `packages/ui` from Task 4 on; **no `effect` import** in
  `apps/client` or `packages/client-core` from Task 5 on; **no platform test** outside `apps/desktop/src/os/`
  from Task 12 on. Each is a gate.
- **Tests:** no wall-clock waits (`check-test-waits.mjs`); every helper that starts `finisherd` pins
  `FIN_SECRETS=file`; browser outputs and downloaded tools go under the cache root, never the checkout.
- **The skew seam** is not renamed or moved; a task that must touch it moves the pin in the same change.
- **Where things run.** Rust and full gates run on the build hosts through `heavy`. Client and desktop logic
  tests run on Linux in the land queue (headless Chromium and the Linux Electron builds, as the client gates do).
  The desktop app's acceptance suite and packaging run on a Mac (O17). The Linux Electron run keeps the per-OS
  seams honest; it is not a supported product.
- **Security review** (a second Fable reviewer, briefed on the invariants) for Tasks 13, 14, 15, 25, 46, 52 to
  56, 58 and 60.
- **Batching:** tasks of one milestone and one pane land together where the lane rules allow; nothing on the M1
  path waits for a batch.

## Decisions this plan asks the owner to approve

These change tooling or process, so approving the plan approves them.

| # | Decision | Recommendation |
|---|---|---|
| P1 | How the new source rules are enforced | **Scanners in the repository's own style** (`scripts/check-*.mjs`, on the TypeScript compiler's parser for JSX), not the repository's first linter. One more convention is cheaper than a linter's configuration, plugins and age-gated updates. |
| P2 | Component tests | **Extend the root vitest config** with `.test.tsx`, `apps/*/src/**` and a DOM environment as a second project, so `pnpm test` stays the one command. Behaviour that needs a real browser is a Playwright spec. |
| P3 | Electron version | **Stay on 45.2.3** for this sub-project: S-UI1, spike (c) and the client gates were measured on it. `shipped` flips to true in Task 61. A bump is its own change with the panel suite re-run. |
| P4 | Desktop code in the Linux queue | **Yes**, as a test target only (Global Constraints). |
| P5 | T3's desktop | **Reference, not a fork** (arch D23); arch §17's wording is corrected in Task 65. |
| P6 | Who may write a personal interface value (arrangements, interface language) | **Any person's device**, through a narrower rule than `settings.admin`, for keys marked personal in the key table (Task 38). |
| P7 | Which Mac runs the desktop suite and packaging | The reference Mac is the place the brief names and it is off. **The owner names the Mac** before Task 12 starts; until then desktop tasks run their logic tests on Linux only. |

## Milestones and lanes

| Milestone | Tasks | Notes |
|---|---|---|
| M0 Foundations | 1 to 17 | Tasks 1 to 5 in order; then 6 to 9 (core), 10 to 11 (client), 12 to 15 (desktop), 16 to 17 (harness) as four lanes |
| M1 Watch agents cook | 18 to 27 | panes in parallel; 27 closes it |
| M2 Finish by hand | 28 to 41 | 28 and 29 first; 41 is independent and may start in M0 |
| M3 Review, libraries, plugins | 42 to 51 | 44 to 48 follow 8K and 8G |
| M4 Panels and reach | 52 to 59 | 52 to 56 follow 8K's Batch E |
| M5 Package | 60 to 65 | 60 may start as soon as Task 12 lands |

---

## M0: Foundations

### Task 1: Test and build groundwork for React packages — M0

**Files:** `vitest.config.ts`, `tsconfig.base.json` users, `scripts/check-typecheck.mjs` (if it needs the JSX
configs), root `package.json`.

- [ ] Failing tests: a fixture `packages/ui`-shaped package with one `.test.tsx` that renders a component and one
  `apps/*/src/**/*.test.ts`; `pnpm test` does not collect them today.
- [ ] Add a second vitest project with a DOM environment for `*.test.tsx` (P2); extend `include`; keep the node
  project and its `globalSetup` unchanged, and keep the DOM project from paying for the fin-node addon.
- [ ] `land-plan.mjs` selects the new globs by changed package; add its test rows.
- [ ] **Done when** both fixture tests run under `pnpm test`, and a change under `apps/client/src` selects the
  client's tests in the land plan.

### Task 2: Land `packages/ui` (O2) — M0

**Files:** `packages/ui/**` taken from the website branch's newest `packages/ui`; `pnpm-lock.yaml` regenerated,
never copied; `scripts/license-allowlist.json` only if a font licence needs a row.

- [ ] Bring the package over with its history squashed into one commit that names the source commit.
- [ ] Failing tests first for the recorded defects: disabled-button and hint contrast (through `lib/color.ts`
  against WCAG AA), the field's focus colour and read-only look, small buttons at the minimum target size.
- [ ] Add density tokens and a `data-contrast="high"` dark variant (O8), with contrast tests over every text
  role.
- [ ] **Done when** typecheck, file-size, licence and age gates pass and the website branch could rebase onto it
  without a second copy of the package.

### Task 3: `packages/i18n` (O18, X3) — M0

**Files:** `packages/i18n/{package.json,tsconfig.json}`, `messages/en.json`, `src/{format,locale,direction,pseudo}.ts`,
`src/generated/keys.ts`, a generator stage in `scripts/regen.mjs`.

- [ ] Settle the formatter by measurement, recorded in the task issue: ICU plurals, select and nested arguments;
  run-time loading of a catalogue it has never seen (a plugin's); size in the client bundle; no `eval`. The
  candidates are in the stack table.
- [ ] Failing tests: `new_locale_is_one_file` (a fixture `xx.json` appears in `availableLocales()` and renders,
  with no other change); `fallback_chain_pt_br_to_pt_to_en`; `direction_from_locale`; `plural_and_select`;
  `missing_plugin_key_falls_back_to_source_language_not_raw_key`; `pseudo_en_xa_expands_40_percent_and_keeps_arguments`;
  `pseudo_rtl_wraps_and_keeps_arguments`; `timecode_is_locale_independent`.
- [ ] Generate `keys.ts` (the key union and each key's argument types) from `en.json` in `pnpm regen`;
  `check-generated-types.mjs` holds it.
- [ ] `Intl` helpers for numbers, dates, durations, relative times, sizes, lists and collation, each taking the
  active locale.
- [ ] **Done when** a catalogue loads on demand, switching needs no reload, and the fixture-locale test passes.

### Task 4: Language and layout gates (O18, P1) — M0

**Files:** `scripts/check-i18n.mjs`, `scripts/check-logical-css.mjs`, their `*.test.mjs`, `scripts/gates.mjs`,
`scripts/i18n-error-ledger.json`.

- [ ] `check-i18n`: no literal in JSX text, in the attributes that reach a person (`title`, `alt`, `placeholder`,
  `aria-*`, `label`) or in the desktop app's menu, dialog and notification calls; a key used but absent; a key
  present but unused; arguments that differ from the declared ones; a key without a description. Test rows for
  each, with the allowed escapes (test files, `data-*`, keys themselves).
- [ ] `check-logical-css`: refuses physical properties and Tailwind's physical utilities (`ml-`, `pr-`, `left-`,
  `text-left` and their kin) in `apps/client` and `packages/ui`, with rows for the logical forms.
- [ ] **Error wording ledger:** the gate fails when `errors.json` has a code that neither the catalogue nor the
  ledger names. The ledger may only shrink; Task 51 empties it.
- [ ] **Done when** the gates run in `pnpm gates` and pass on the tree, with `packages/ui` clean.

### Task 5: Page-safe contracts — M0

**Files:** `packages/contracts/package.json` (subpath exports), `packages/contracts/src/page/` (re-exports with
no `effect`), `scripts/check-client-imports.mjs` and its test.

- [ ] Failing test: a scanner row proving `apps/client` or `packages/client-core` importing the contracts barrel,
  `effect` or `error-catalogue.ts` is refused.
- [ ] Export what a page needs without `effect`: the generated RPC index and types, error classes and details
  lookup, `ClientContext`, the UI tables, `ui-expr`, `ui-keys`, `panel/*`, `mayCall`.
- [ ] **Done when** a bundle of a file importing every page-safe subpath contains no `effect` module (asserted
  from the bundler's module list in Task 10's test).

### Task 6: `fin-wasm` reads for a client store — M0

**Files:** `crates/fin-wasm/src/bindings/session.rs`, `crates/fin-wasm/src/core/session.rs`,
`crates/fin-wasm/tests/reads.rs`, generated TS for the returned shapes.

- [ ] Failing tests: `changed_ids_after_apply_lists_exactly_the_diff`; `changed_ids_cover_pending_propose_withdraw_and_rebase`;
  `take_changes_clears`; `entities_json_matches_patch_flatten`; `items_json_by_ids_matches_entities`;
  `reads_reflect_speculative_state`; and a 5,000-item project whose single-clip trim reports one changed id.
- [ ] Keep the last `Diff` of every apply, pending change and resync; add `takeChanges()` (changed entity ids by
  kind since the last take, or `all` after a resync), `entitiesJson()` and `entitiesJsonByIds(ids)` built on
  `patch::flatten`. `apply`'s signature does not change, so the skew seam stands.
- [ ] **Done when** the wasm size budgets of `build-wasm.mjs` still hold and `parity.rs` passes.

### Task 7: `client-core` connection — M0

**Files:** `packages/client-core/src/connect/{machine,hello,ticket,backoff}.ts`, `src/limits.ts`, `src/skew.ts`,
tests beside them with the preview package's `ws-server` double.

- [ ] Failing tests: `hello_names_ui_surfaces_and_gestures`; `protocol_mismatch_reports_both_ranges` (the 426
  probe); `reconnect_backs_off_and_resubscribes`; `ticket_comes_from_the_embedder_never_the_page_state`;
  `ninth_socket_is_refused_with_the_limit`; `refused_media_stream_retries_and_reports_poster`; the contract
  states of §9 as a pure function of `Session.writable()`, the hello and the last error.
- [ ] One connection object a window; a state machine other stores subscribe to; no call is replayed after a
  close.
- [ ] **Done when** the states of §9's first table each have a test that produces them.

### Task 8: `client-core` calls — M0

**Files:** `packages/client-core/src/rpc/generated/calls.ts` (generated from the contracts' RPC index),
`src/rpc/{call,stream}.ts`, a generator stage in `scripts/regen.mjs`.

- [ ] Failing tests: `every_rpc_tag_has_a_typed_call`; `unknown_union_members_are_kept_not_thrown` (D49);
  `stream_recovers_by_its_own_rule` with one row a stream (ops refill, `agent.watch` from its last node, jobs
  and reviews re-read, presence skips).
- [ ] One generated, typed `call(tag, payload)` and `stream(tag, payload)` over the wire client, so no wrapper is
  hand-written and a new RPC needs a regen only.
- [ ] **Done when** the missing calls listed in "Builds on" are all reachable and typed.

### Task 9: `client-core` project store — M0

**Files:** `packages/client-core/src/store/{project,timeline,selection}.ts`, tests.

- [ ] Failing tests: `selector_rerenders_only_for_changed_ids` (counting subscriber calls over a 5,000-item
  project); `pending_edit_shows_at_once_and_reverts_with_a_reason_when_dropped`; `resync_rebuilds_without_tearing`;
  `drag_uses_transient_and_proposes_once_on_drop`; `edit_too_new_reverts_that_edit_only`.
- [ ] A store fed by `takeChanges()` and `entitiesJsonByIds`, with structural sharing and
  `useSyncExternalStore`-shaped subscriptions; edits go through `PendingQueue` and `commitGuarded` only.
- [ ] **Done when** applying one op to a 5,000-item project touches one item's subscribers, measured in the test.

### Task 10: `apps/client` skeleton — M0

**Files:** `apps/client/{package.json,tsconfig.json,vite.config.ts,index.html}`, `src/{main.tsx,app.tsx}`,
`src/routes/__root.tsx`, `src/theme/{engine.ts,token-map.ts}`, `src/i18n.ts`.

- [ ] Failing tests: `token_map_covers_every_fc_theme_token` and `locked_tokens_win_over_a_theme` (over
  `generated/ui-tables.ts`); `bundle_has_no_effect_module`; `dev_and_built_pages_are_cross_origin_isolated`;
  `wasm_worker_and_worklet_urls_resolve_in_the_bundle` (the preview package's assets).
- [ ] Vite resolves `@finisher/preview` from source, with its wasm, worker, worklet and vendored player as
  emitted assets; Tailwind reads `@finisher/ui`'s tokens.
- [ ] The theme engine maps fc §5.6's 40 tokens onto the design system's (a table, since no name matches), sets
  the locked tokens last, and generates `/_finisher/base/v1.css` from the same table (served in Task 47).
- [ ] The app frame: router, error boundary drawing a code with its fix, the locale provider, document `lang`
  and `dir`.
- [ ] **Done when** the built app loads a blank home in headless Chromium, isolated, in `en` and both
  pseudo-locales.

### Task 11: `finisherd` serves the client — M0

**Files:** `apps/finisherd/src/http/client-app.ts`, `src/serve-options.ts`, the route mount beside the harness's,
`test/client-app-route.test.ts`.

- [ ] Failing tests, modelled on `harness-route.test.ts`: `client_headers_coop_coep_corp`; `client_no_path_escape`;
  `client_content_types_fixed` (adding css, fonts, images, source maps); `client_hashed_assets_cache_forever_index_never`;
  `client_spa_fallback_serves_index_for_routes_only`; `client_served_on_loopback_and_webpki_routes`;
  `client_absent_dir_answers_404_not_500`.
- [ ] `--client <dir>` (the packaged app passes it; a headless server may too); streams capped as the harness's.
- [ ] **Done when** a browser on the loopback origin loads the built client and opens the socket same-origin.

### Task 12: `apps/desktop` skeleton and the per-OS seams — M0

**Files:** `apps/desktop/{package.json,tsconfig.json,vite.main.config.ts}`, `src/main.ts`, `src/bridge/{preload.ts,api.ts}`,
`src/os/{index,darwin,linux,win32}.ts`, `scripts/check-platform-seams.mjs` and its test.

- [ ] Failing tests: `platform_is_tested_only_in_os_seam` (scanner rows); `bridge_exposes_exactly_the_typed_api`;
  `window_is_sandboxed_context_isolated_no_node`; `seam_lists_every_capability_for_darwin` and
  `linux_and_win32_seams_throw_named_unsupported_for_unbuilt_ones`.
- [ ] The seam interface: key storage, memory metric, launch switches, parent-death signal, update trust root,
  installer steps. macOS is built through this plan; Linux has what the queue's test run needs; Windows is typed
  and unbuilt.
- [ ] The main process is erasable TypeScript bundled by Vite; menus, dialogs and notifications take message
  keys only.
- [ ] **Done when** the app opens one window on a placeholder page on macOS and in the Linux Electron test
  build, with the fuse check of Task 61 stubbed as a test that reads the development build's fuses.

### Task 13: Start, adopt and stop the server — M0 — security review

**Files:** `apps/desktop/src/server/{spawn,adopt,stop}.ts`, `apps/finisherd/src/run-serve.ts` and a new
`src/parent-watch.ts`, tests on both sides.

- [ ] Failing tests: `server_exits_when_parent_dies_without_clean_shutdown` (the parent is killed, not stopped);
  `spawn_environment_is_allow_listed`; `live_server_same_version_is_adopted`; `live_server_other_version_is_stopped_then_started`;
  `stop_as_console_needs_no_code`; `stop_after_deadline_ends_only_the_process_we_started_by_pid`;
  `os_shutdown_path_runs_stop_without_a_dialog`.
- [ ] `finisherd serve --parent-watch` exits when its parent goes away, by a held pipe, with no polling.
- [ ] Development runs use the repository's Node; the packaged layout arrives in Task 61 behind the same
  function.
- [ ] **Done when** no test leaves a `finisherd` behind, checked by process id at teardown.

### Task 14: Console proof, self-pairing, key storage, tickets — M0 — security review

**Files:** `apps/desktop/src/pair/{console,device,keystore,tickets}.ts`, tests.

- [ ] Failing tests: `main_proves_as_console_from_console_key`; `self_pair_is_loopback_only_and_approved_at_redeem`;
  `device_key_never_reaches_the_page` (the bridge has no call that returns it); `ticket_is_bound_to_the_window_environment`
  (a page asking for another environment's ticket is refused); `keystore_falls_back_to_user_only_file_and_says_so`;
  `relaunch_reuses_the_device_and_does_not_hit_device_limit`.
- [ ] The main process loads `finisherd`'s `auth/crypto.ts`, `console/ndjson.ts` and `console/pipe-client.ts` as
  spike (c) did; those files keep to APIs present in Electron's Node.
- [ ] macOS key storage through the seam (the key wrapped by the OS keychain).
- [ ] **Done when** a window gets a ticket and opens the socket with no credential in the page.

### Task 15: The window front and the host session (X6) — M0 — security review

**Files:** `apps/desktop/src/front/{listener,accept,forward,cookie}.ts`, `src/session/{host-filter,resolver}.ts`,
`crates/fin-plugin-api/src/panel/host_filter.rs`, `packages/contracts/src/panel/host-filter.ts` and their tests,
the regenerated `generated/panel-tables.ts`.

- [ ] Failing tests: `front_serves_client_isolated`; `front_refuses_foreign_host` (a rebinding name);
  `front_refuses_foreign_origin`; `front_refuses_missing_window_secret`; `front_forwards_rpc_socket_and_media_ranges`;
  `forward_rewrites_host_and_origin_to_the_server_policy`; `window_a_cannot_reach_window_b_front`;
  `foreign_requests_spend_no_server_pre_auth_budget`; `resolver_rule_acceptance` (a public name is refused, the
  front is reached over `127.0.0.1`, `[::1]` and `localhost`); `host_session_filter_acceptance`.
- [ ] `HOST_APP_ORIGIN` stops being a constant: `hostFilterFor` takes the window's front origin, which is also
  the origin the page reaches the server through; the Rust table, its TS twin and the golden cases change
  together.
- [ ] The front binds `127.0.0.1` on a random port; the secret is an `HttpOnly`, `SameSite=Strict` cookie set by
  the main process in that window's own session.
- [ ] **Measure the front's cost** (§10): media throughput and added latency against a direct connection, as a
  budget row. If it fails, stop and raise spec risk 4 with the numbers; do not tune around it.
- [ ] **Done when** the client, loaded from a front, plays a proxy through it and the acceptance tests pass on
  macOS and in the Linux test build.

### Task 16: The client's end-to-end harness, budgets and visual QA — M0

**Files:** `apps/client/e2e/{playwright.config.ts,fixtures.ts}`, `e2e/budgets/`, `e2e/visual/`,
`.github/workflows/preview.yml` (a `client` job, actions pinned by SHA), `scripts/check-client-gates.mjs` only if
its job check must name the new job.

- [ ] Fixtures start a real `finisherd` (with `FIN_SECRETS=file`) and the scripted agent provider; projects
  `chromium`, `desktop` (the app of Task 12 through a front) and `desktop-open-codecs`.
- [ ] Budget rows with loose and strict bounds, as 6F's: first paint, op to visible, a 5,000-item project (load,
  scroll, zoom, select), and the fallback preview mounted on purpose.
- [ ] Visual QA: every route in `en`, `en-XA` and the right-to-left pseudo-locale, both dark themes; an
  accessibility scan of each; screenshots kept per message key seen, which seeds the translators' kit.
- [ ] The existing client gates keep running untouched.
- [ ] **Done when** the job runs on a push and fails on a literal, a truncation, a contrast breach or a loose
  bound.

### Task 17: Diagnostics from the client — M0

**Files:** `crates/fin-core/src/events/payloads/{reserved.rs → ui.rs}`, `events/kinds.rs`,
`apps/finisherd/src/diagnostics.ts`, `packages/client-core/src/diagnostics.ts`, generated types, tests.

- [ ] Failing tests: `ui_payload_fields_are_all_meta_class`; `ui_kinds_accepted_from_a_device_and_from_no_other_source`;
  `no_free_text_field_exists_in_ui_payloads` (a schema test); `emitter_drops_when_diagnostics_is_off`;
  `emitter_respects_the_rate`; `preview_stats_carries_the_player_report`.
- [ ] Payloads: `ui.session` (client kind, viewport class, locale tag), `ui.action` (registry id, source),
  `ui.view` (workspace, layout name class), `ui.error` (code), `preview.stats`. Versions bumped from 0; the kinds
  admitted in `RECORD_KINDS.ui`.
- [ ] **Done when** an action in the client appears in the journal with only classed metadata.

---

## M1: Watch agents cook

### Task 18: Connect, first run, contract states — M1

**Files:** `apps/client/src/routes/{connect,first-run}.tsx`, `src/chrome/state-banner.tsx`, e2e specs.

- [ ] Failing tests: `first_run_training_has_no_selected_answer`; `decide_later_leaves_undecided_and_is_never_asked_again`;
  `diagnostics_switch_shows_its_basis`; `training_answer_is_refused_from_a_non_device` surfaced as its code; a
  banner test for each state of §9's first table.
- [ ] **Done when** a fresh server data shows the screen once and home after it.

### Task 19: Home (O6) — M1

**Files:** `apps/client/src/routes/home/`, e2e spec.

- [ ] Failing tests: `home_lists_projects_newest_first`; `card_shows_agent_and_approval_dot`; `new_project_creates_and_opens_cook`;
  `relaunch_returns_to_the_open_project`; `setup_card_lines_link_to_their_fix_and_can_be_dismissed`;
  `unavailable_project_is_shown_as_such`.
- [ ] Libraries summary with indexing state; the server switcher with the one local environment (others in
  Task 58).
- [ ] **Done when** the route passes visual QA in the three locales.

### Task 20: Posters and durations in `project.list` — M1

**Files:** `packages/contracts/src/project-rpcs.ts`, `apps/finisherd/src/project-list.ts`, the project index,
tests in `test/project-list.test.ts`.

- [ ] Failing tests: `entry_has_no_poster_until_the_project_was_opened`; `poster_and_duration_update_on_commit_to_main`;
  `list_still_opens_nothing`; `older_client_ignores_the_new_fields`.
- [ ] Optional `poster` (a capability URL to a cached frame) and `duration`, written when a project is open and
  its `main` changes; never computed in the list call.
- [ ] **Done when** home shows a poster after a project has been opened once.

### Task 21: The preview pane, compositor by default (O5) — M1

**Files:** `apps/client/src/panes/preview/`, `packages/preview/src/{provider.ts,mount.ts,player.ts}`,
`packages/preview/test/compositor-provider.test.ts`, sp6's as-built note.

- [ ] Failing tests: the pinned default flipped (`compositor_is_the_default_engine`); `unsupported_mount_falls_back_and_names_what_is_missing`;
  `device_lost_remounts_once_then_falls_back`; `mount_accepts_a_page_scope` (a player driven by another window's
  clock; used by Task 39); pane tests for transport, timecode, fit and zoom, safe zones, notices as status text.
- [ ] `PlayerOptions` gains an optional page scope; with none, behaviour is unchanged.
- [ ] **Done when** the scene row plays on the default with no `providers` passed, and the fallback row still
  runs in CI.

### Task 22: The read-only timeline — M1

**Files:** `apps/client/src/panes/timeline/{pane,tracks,items,ruler,playhead,strips,waves}.tsx`, tests, a budget
row.

- [ ] Failing tests: `playhead_moves_without_rendering_items` (render counts during playback);
  `items_are_virtualised_by_time_and_track`; `strip_and_wave_urls_are_reminted_on_error`; `no_more_than_64_images_without_a_sprite`;
  `other_authors_commit_flashes_changed_items_in_their_hue`; `presence_shows_agent_focus_and_other_playheads`;
  `own_presence_can_be_hidden`.
- [ ] Built with `@finisher/ui`'s timeline maths and tokens; the website's presentational `Timeline` is the
  visual reference, not the implementation.
- [ ] **Done when** the 5,000-item budget row holds at 60 fps scrubbing on the strict host run.

### Task 23: Branch bar and compare — M1

**Files:** `apps/client/src/panes/branch-bar/`, `src/panes/preview/compare.tsx`, tests.

- [ ] Failing tests: `chip_states_cover_running_needs_you_ready_changes_requested_conflict_read_only`;
  `selecting_a_branch_resubscribes_one_store`; `compare_wipe_and_side_by_side_stay_in_step`; `co_writers_show_as_stacked_authors`;
  `chip_menu_actions_are_gated_by_may_call`.
- [ ] **Done when** switching between `main` and an agent branch never shows a frame of the wrong branch.

### Task 24: The conversation — M1

**Files:** `apps/client/src/panes/conversation/{pane,sessions,nodes/*,composer,usage,tx-card}.tsx`,
`packages/client-core/src/store/agents.ts`, tests.

- [ ] Failing tests: a renderer test for each node kind in `agent-events.ts` and `unknown_kind_renders_neutral`;
  `deltas_coalesce_to_20_paints_a_second`; `lagging_watch_resumes_from_last_node`; `box_steers_while_running_prompts_when_idle`;
  `interrupt_is_one_key`; `context_chip_shows_and_can_be_removed`; `tx_card_selects_items_and_seeks`;
  `rollback_conflict_fails_whole_and_names_the_change`; `usage_meter_shows_80_percent_notice_and_budget_stop`;
  `composer_never_interrupts_ime_composition`.
- [ ] **Done when** a scripted session streams, is steered, interrupted and resumed in the e2e run.

### Task 25: Approvals as trust dialogs — M1 — security review

**Files:** `apps/client/src/trust/{frame,approval-card,tray}.tsx`, `apps/desktop/src/bridge/notify.ts`, tests.

- [ ] Failing tests: `approval_text_is_the_servers_subject_never_agent_text`; `card_offers_only_what_the_server_offers`
  (remember scopes `session`, `project`, `projectLocal` as the kind allows; none for a paid call);
  `trust_frame_uses_locked_tokens_under_any_theme`; `trust_actions_are_under_trust_and_unbindable`;
  `no_plugin_surface_can_draw_over_the_frame`; `expiry_counts_down_and_closes`; `answer_from_another_device_closes_this_card`;
  `tray_counts_open_approvals_across_sessions`; `notification_only_when_window_unfocused`.
- [ ] **Done when** the tray and the card agree after any order of answers from two clients.

### Task 26: Cook (O3) — M1

**Files:** `apps/client/src/routes/project/cook/`, `packages/contracts/src/saved-prompts.ts`,
`apps/finisherd/src/agent/` (the saved-prompt run handler), tests.

- [ ] Failing tests, server: `saved_prompt_run_accepts_context_and_delivers_it_as_client_context`;
  `older_server_refuses_the_unknown_field_cleanly`.
- [ ] Failing tests, client: `composer_lists_saved_prompts_with_their_declared_params`; `count_is_bounded_by_the_prompt`;
  `library_picks_become_id_mentions`; `plan_first_starts_plan_then_cook_this_plan_starts_draft`; `gallery_groups_drafts_by_root_session`;
  `card_states_follow_session_and_review`; `one_card_plays_at_a_time`; `empty_project_opens_in_cook_else_edit`;
  `drafts_bin_lists_workspace_files`.
- [ ] **Done when** a cook from the bundled prompt yields draft cards that open in Edit.

### Task 27: Milestone 1 run — M1

**Files:** `apps/client/e2e/m1-cook.spec.ts`, `scripts/e2e/` scenario if the server side needs one.

- [ ] One spec, in the browser and in the desktop app: first run, home, new project, cook with the scripted
  provider, an approval answered, a draft compared with `main`, the conversation steered.
- [ ] Budgets and visual QA green for every M1 route.
- [ ] **Done when** the owner can repeat the run by hand on a Mac from a development build.

---

## M2: Finish by hand

### Task 28: The action registry — M2

**Files:** `packages/contracts/src/ui-keys/actions.ts` (the seed replaced), `packages/contracts/actions.json`
(generated), a drift row in `scripts/check-registry.mjs` or a sibling, `resolve.test.ts`.

- [ ] Failing tests: `every_action_has_id_title_key_palette_flag_while_in_panel`; `title_is_a_message_key_never_text`;
  `actions_json_matches_the_table` (drift); `trust_actions_live_under_trust`; `seed_ids_still_resolve` or the
  seed injected where `resolve.test.ts` pins it.
- [ ] The default chords follow CapCut where it has one; `shell.palette` keeps the reserved chord and gains
  `mod+k` in the default keymap.
- [ ] **Done when** the client dispatches keys only through `resolveUiKeys`.

### Task 29: Selection and the gesture layer — M2

**Files:** `apps/client/src/gestures/{layer,hit,snap,cursors,spaces}.ts`, `packages/client-core/src/store/selection.ts`,
tests.

- [ ] Failing tests: the six gestures with `constrain`, `alternate` and `fine` from pointer, touch and pen
  events; `snap_targets_playhead_edges_markers`; `six_coordinate_spaces_round_trip`; `escape_returns_to_selection_tool`;
  `arrow_keys_nudge_one_frame_and_ten_with_fine`; `a_gesture_commits_one_transaction`.
- [ ] **Done when** kernel tools use the layer and nothing else reads pointer events on the preview or timeline.

### Task 30: Timeline editing: move, trim, split, delete — M2

**Files:** `apps/client/src/panes/timeline/edit/`, tests, e2e.

- [ ] Failing tests: `main_track_closes_up_on_delete_and_makes_room_on_insert`; `trim_snaps_and_respects_media_bounds`;
  `split_at_playhead`; `move_between_tracks`; `duplicate`; `drag_previews_through_transient_and_presence`;
  `drop_proposes_once`; `dropped_pending_edit_reverts_with_notice`; `read_only_branch_refuses_with_its_reason`.
- [ ] **Done when** each operation is one transaction and undo restores it.

### Task 31: Timeline editing: tracks, speed, audio, keyboard — M2

**Files:** `apps/client/src/panes/timeline/{tracks-edit,speed,audio,keyboard}.tsx`, tests.

- [ ] Failing tests: track mute, lock, hide; speed; volume and fades by handle; multi-select edits as one
  transaction; the keyboard model (`move_between_items`, `extend_selection`, `nudge`, `trim_by_key`); screen
  reader names for items and tracks.
- [ ] **Done when** every edit of Task 30 and this task can be made with the keyboard alone.

### Task 32: Direct manipulation in the preview — M2

**Files:** `apps/client/src/panes/preview/{handles,crop,text-edit}.tsx`, tests.

- [ ] Failing tests: move, scale, rotate and crop by handle with `constrain` and `fine`; text edited in place
  with composition left alone; handles hidden during playback; transforms proposed once on release.
- [ ] **Done when** the handles agree with the inspector's numbers to the model's precision.

### Task 33: The inspector and the schema form — M2

**Files:** `apps/client/src/panes/inspector/`, `apps/client/src/forms/schema-form/`, tests.

- [ ] Failing tests: a field renderer for each parameter type in the server's specs; bounds and enums enforced
  as the spec states; `mixed_values_across_a_multi_selection`; `edit_too_new_param_shows_server_update_needed`;
  sections for clip, caption and template slots.
- [ ] One component serves the inspector, the palette's argument forms (Task 35) and plugin settings pages
  (Task 46).
- [ ] **Done when** no inspector section builds a control outside the schema form.

### Task 34: The transcript view — M2

**Files:** `apps/client/src/panes/transcript/`, tests.

- [ ] Failing tests: `words_group_by_speaker`; `click_seeks`; `delete_selected_words_cuts_main_track`;
  `typing_corrects_caption_text_and_keeps_timing`; `selection_is_shared_with_the_timeline`; `paragraphs_are_virtualised`;
  `composition_is_never_interrupted`; `right_to_left_text_renders_in_its_direction`.
- [ ] **Done when** a word-level cut made here is the same transaction the timeline would make.

### Task 35: The command palette (O12) — M2

**Files:** `apps/client/src/palette/`, tests.

- [ ] Failing tests: `lists_registry_actions_and_plugin_commands`; `shows_bound_chords`; `argument_form_from_schema`;
  `writing_plugin_command_is_confirmed_as_anywhere`; `agent_only_commands_are_absent`; `search_matches_in_the_active_locale`.
- [ ] **Done when** a command with no other control runs from the palette end to end.

### Task 36: Undo and redo (D44) — M2

**Files:** `apps/client/src/history/`, tests.

- [ ] Failing tests: `undo_acts_on_my_stack_for_this_branch`; `undo_spans_my_devices`; `agent_work_is_not_on_my_stack`;
  `stack_drops_at_merge`.
- [ ] **Done when** undo after an agent's commit undoes the person's last edit, not the agent's.

### Task 37: Export and the Jobs pane — M2

**Files:** `apps/client/src/export/`, `src/panes/jobs/`, `packages/client-core/src/store/jobs.ts`, tests.

- [ ] Failing tests: `unsupported_template_shows_reason_and_fix`; `dry_run_lists_refusals_and_warnings_before_start`;
  `phases_have_their_own_progress`; `speed_and_time_left_come_from_frames`; `expected_time_from_last_measured_exports`;
  `fell_back_says_it_started_again`; `cancel_within_two_seconds_is_shown`; `lagging_watch_rereads_the_job`;
  `at_1x_realtime_the_estimate_equals_the_duration`.
- [ ] **Done when** an export of the scene on the build host shows honest time left throughout.

### Task 38: Docking and arrangements (O10, P6) — M2

**Files:** `apps/client/src/dock/{zones,arrangement,seed,frame,drag}.ts(x)`,
`crates/fin-plugin-api/src/customise/keys.rs`, `packages/contracts/src/customise.ts`, `rpc/customise.ts`, the
`finisherd` rule, tests.

- [ ] Failing tests, server: `personal_key_holds_an_inline_value_within_the_size_cap`; `personal_key_is_written_by_a_persons_device_without_settings_admin`;
  `personal_key_is_never_project_settable`; `non_personal_keys_keep_settings_admin`.
- [ ] Failing tests, client: `layout_contribution_seeds_an_arrangement`; `arrangement_round_trips`; `drag_tab_to_zone_group_and_float`;
  `maximise_and_reset`; `absent_plugin_surface_is_skipped`; `a_plugin_cannot_move_its_own_surface`;
  `arrangement_follows_the_person_bounds_stay_per_device`.
- [ ] A new value type for personal inline values and two keys: `ui.arrangements` and `ui.locale`.
- [ ] **Done when** an arrangement saved on one client appears on another for the same person.

### Task 39: The second window (O11) — M2

**Files:** `apps/client/src/dock/second-window.tsx`, `apps/desktop/src/windows/second.ts`, tests, a budget row.

- [ ] Failing tests: `second_window_shares_renderer_store_and_connection`; `preview_remounts_on_the_new_windows_clock`;
  `main_window_is_not_throttled_while_second_is_open`; `closing_returns_panes_to_last_zones`; `keys_route_in_the_second_window`;
  `web_popup_fallback_when_popups_are_blocked_says_so`.
- [ ] Budget row: the preview playing in the second window with the main one covered.
- [ ] **Done when** the row holds on the strict host run.

### Task 40: The layout and keymap editors — M2

**Files:** `apps/client/src/routes/settings/{layouts,keys}.tsx`, tests.

- [ ] Failing tests: save, rename, delete and switch named arrangements; `rebind_lists_conflicts`; `reserved_chords_are_fixed`;
  `selected_keymap_may_rebind_taken_chords_never_reserved_ones`; `trust_actions_cannot_be_bound`.
- [ ] **Done when** both editors work with the keyboard alone.

### Task 41: The content language (O19) — M2 (may start in M0)

**Files:** `crates/fin-core/src/model/`, one new op module in `crates/fin-core/src/ops/`, `upgrade/steps.rs`,
generated schema and TS, `third_party/skew-client.json`, `apps/finisherd/src/analysis/run.ts`, tests.

- [ ] Failing tests: `project_content_language_defaults_to_unset`; `set_content_language_validates_a_language_tag`;
  `step_14_to_15_is_additive_and_older_readers_keep_their_bytes`; `analysis_run_uses_the_field_and_a_request_language_still_wins`;
  the skew rows with the pin at schema 14.
- [ ] One op, one module (AGENTS.md); the field optional; the pin moved in the same change.
- [ ] The settings control is Task 49's.
- [ ] **Done when** golden-schema, generated-types, skew-pin and skew-features gates pass.

---

## M3: Review, libraries, plugins

### Task 42: The Review layout (O15) — M3

**Files:** `apps/client/src/panes/changes/`, `src/dock/layouts/review.ts`, `packages/client-core/src/store/reviews.ts`,
tests.

- [ ] Failing tests: `opening_a_draft_switches_to_review`; a row test for each entry status; `reject_asks_then_drops_at_once`;
  `stale_list_refuses_decisions_until_refreshed`; `merge_reports_target_moved_and_archived`; `auto_merge_is_shown_unavailable`;
  `reviews_are_per_author`; `dismiss_closes_without_dropping`.
- [ ] **Done when** the M1 run extends to a merge.

### Task 43: Libraries — M3

**Files:** `apps/client/src/routes/libraries/`, `packages/client-core/src/store/libraries.ts`, tests.

- [ ] Failing tests: list, files with index state, text and semantic search across libraries; add, map and
  remove as person-only calls; `mapping_runs_the_fixed_order`; offline and online with the reason; progress
  from `library.watch`.
- [ ] **Done when** a library added here can be picked in Cook.

### Task 44: Declarative surfaces — M3 (after 8K #919)

**Files:** `apps/client/src/surfaces/{elements/*,bindings,placement,chrome}.tsx`, tests, visual QA rows.

- [ ] Failing tests: a component test for each element of `generated/ui-tables.ts`; `expression_results_match_the_console_renderer`
  on shared fixtures; bindings (`state`, `context`, `live`, `item`; fields to `param`, `slot`, `setting`, `arg`);
  `every_surface_sits_in_named_host_chrome`; `write_goes_through_act_and_confirm_with_plugin_title_and_args`;
  `agent_reveal_never_takes_focus`; `link_opens_system_browser_after_showing_the_address`.
- [ ] Placement for status items, badges, toasts, panes, cards, inspector sections, rail items and menus.
- [ ] **Done when** 8K's example packs render in every locale of visual QA with no plugin code in the client.

### Task 45: Plugin tools, handles, overlays and marks — M3 (after 8K #924)

**Files:** `apps/client/src/surfaces/{tools,handles,overlays,marks}.tsx`, a budget row, tests.

- [ ] Failing tests: tools and handles run through Task 29's layer; `no_plugin_call_before_gesture_end`;
  clip overlays and mark shapes from data; the toolbar zone.
- [ ] Budget row: scrubbing at 60 fps with the largest overlay load of fc §6.4.
- [ ] **Done when** the row holds on the strict host run.

### Task 46: The plugin manager and its trust dialogs — M3 — security review

**Files:** `apps/client/src/routes/plugins/`, `src/trust/{install-plan,permission,project-trust}.tsx`, tests.

- [ ] Failing tests: `install_plan_puts_third_party_code_first`; `permission_diff_shows_added_widened_removed_risk_up`;
  `agents_may_call_unasked_resets_on_net_or_secrets_widening`; `update_is_accepted_by_a_person_only`;
  `bundled_asks_more_notice_shows_once_after_app_update`; per-project enablement with its reason; the "why is
  this the default?" view; profiles; settings pages from schemas through the schema form.
- [ ] **Done when** an install, an update and a removal each pass through a trust dialog a plugin cannot draw
  over.

### Task 47: The default pack and bundled feature UI — M3

**Files:** the `@finisher/ui-defaults` pack (theme, keymap, the Edit and Review layouts), the `ui.railItems` of
the bundled plugins for Templates, Captions, Text and Lottie, Effects, Audio and Generate,
`apps/finisherd/src/plugins/ui/panel/assets.ts` (the base stylesheet's route), tests.

- [ ] Failing tests: `no_bundled_plugin_id_in_client_code` stays green (`check-private-door.mjs`); `rail_shows_kernel_entries_plus_contributed_ones`;
  `base_stylesheet_is_served_and_matches_the_token_table`; the pack validates under the `ui` profile.
- [ ] **Done when** removing a bundled plugin removes its rail entry with no client change.

### Task 48: Generation in the client — M3 (after 8G lands)

**Files:** `apps/client/src/surfaces/host/gen.tsx`, `src/trust/paid-call.tsx`, tests.

- [ ] Failing tests: `button_shows_estimate_and_sends_it_as_ceiling`; `stale_estimate_refreshes_before_send`;
  `charge_shown_when_job_ends`; `cap_state_in_pane_and_settings`; `cancel_says_may_still_be_charged`;
  `disabled_provider_offers_enable_and_set_key`; `agent_paid_call_card_has_cost_and_no_remember`; `provenance_shown_without_prompt`.
- [ ] **Done when** the tests pass against 8G's contracts as landed; if 8G changed a name, the spec's §5.8 is
  amended in the same change.

### Task 49: Settings — M3

**Files:** `apps/client/src/routes/settings/{privacy,what-we-collect,providers,devices,appearance,media,project}.tsx`,
tests.

- [ ] Failing tests: privacy (basis shown, purge, export, the project flag); `what_we_collect_says_conversations_are_kept_for_resume`;
  providers (detection, version, sign-in state, the exact terminal command, no in-app sign-in; key fields; the
  local endpoint test); devices (offer, pending with safety codes, rename, revoke, audit; `gen.spend` as a tick
  box for phone and web pairings); appearance (theme, contrast, reduced motion, interface language listing only
  locales with a catalogue); media (the capability report in plain words with fixes); project (trust with hook
  hashes, enabled plugins, review policy, content language).
- [ ] **Done when** every human-only operation of sp5 §4.6 has a place in the app.

### Task 50: Read-only reasons, takeover and relocate — M3

**Files:** `apps/client/src/chrome/read-only.tsx`, `src/trust/{takeover,relocate}.tsx`, tests.

- [ ] Failing tests: a banner test for each reason of §9's second table, in precedence order; `takeover_confirms_what_the_other_server_loses`;
  `relocate_is_offered_at_open_for_a_moved_folder`; `catching_up_clears_by_itself_and_offers_rebuild_after_failure`.
- [ ] **Done when** no reason of sp4 §3.7 reaches the person as a raw code.

### Task 51: Words for every error — M3 to M5

**Files:** `packages/i18n/messages/en.json`, `scripts/i18n-error-ledger.json`.

- [ ] A message and a fix for every code and reason, written from the specs' own fix text; the ledger empties.
- [ ] **Done when** the ledger file is deleted and the gate enforces full coverage.

---

## M4: Panels and reach

### Task 52: The desktop panel view — M4 (after 8K #926 to #933) — security review

**Files:** `apps/desktop/src/panels/{view,partition,frame-protocol,panel-protocol,stops,lifecycle}.ts`, tests.

- [ ] Failing tests: `panel_cors_loads_acceptance`; `partition_filter_admits_only_the_package`; `navigation_guard_ends_the_instance`
  (`data:` and `blob:` included); `webrtc_goes_nowhere`; `permissions_downloads_and_window_open_are_denied`;
  `longest_legal_id_origin_loads`; `hidden_panel_is_torn_down_after_five_minutes_unless_keep_alive`;
  `panel_moves_to_second_window_without_reload`; `session_growth_under_open_close_churn_is_recorded`.
- [ ] Every rule comes from 8K's shared tables; the main process adds none.
- [ ] **Done when** the tests pass on macOS with real views.

### Task 53: Keys, focus and overlap for panels — M4 — security review

**Files:** `apps/desktop/src/panels/{keys,focus,overlap}.ts`, tests with real key events.

- [ ] Failing tests: `escape_and_reserved_chords_never_reach_a_panel`; `host_takes_focus_back_from_a_panel`;
  `tab_crosses_views_in_order`; `panel_is_hidden_under_menus_popovers_and_trust_dialogs`; `panel_is_never_over_the_preview`;
  `focus_returns_where_it_was_when_a_panel_closes`.
- [ ] **Done when** the tests pass in a key window on macOS.

### Task 54: The drop shield — M4 (with 8K #965) — security review

**Files:** `apps/desktop/src/panels/drop-shield.ts`, tests.

- [ ] Failing tests: `os_file_drop_on_panel_reaches_host_only`; `host_element_drop_on_panel_reaches_host_only`;
  `panel_cannot_read_dropped_file_contents`; `drag_types_not_exposed_to_panel`; `download_url_drag_out_is_refused`.
- [ ] **Done when** the tests pass on macOS. This is the gate for panels leaving `preview` there.

### Task 55: The memory watchdog — M4 — security review

**Files:** `apps/desktop/src/panels/{watchdog,sampler}.ts`, `apps/desktop/src/os/darwin.ts`, a `fin-node` call
for a process's footprint, tests.

- [ ] Failing tests: `sampler_reads_phys_footprint_for_both_renderers_of_an_instance`; `over_1_gib_unloads_largest_first`;
  `then_any_over_256_mib`; `placeholder_names_reason_and_offers_reopen`; `ninth_open_is_refused`; `admission_needs_768_mib_or_less_in_use`;
  `two_os_windows_of_a_project_count_as_one`.
- [ ] The policy is 8K's table; the sampler is the seam's macOS side.
- [ ] **Done when** a test panel that allocates past its budget is unloaded within two samples.

### Task 56: The web panel host and listener (X7) — M4 (after 8K #926) — security review

**Files:** `apps/client/src/panels/{web-host,egress-warning}.tsx`, `apps/finisherd/src/http/front.ts` and the
panel listener's mount, `crates/fin-plugin-api/src/panel/headers.rs`, generated tables, tests.

- [ ] Failing tests, server: `panel_listener_serves_remote_route_only_for_panel_egress_clients`; `web_variant_names_the_client_origin_as_frame_ancestor`;
  `web_variant_is_embeddable_under_cross_origin_isolation`; `api_listener_still_answers_no_panel_path`;
  `desktop_headers_are_unchanged`.
- [ ] Failing tests, client: `panel_marked_required_shows_the_warning_first`; `accept_then_open`; `stale_and_refused_show_their_codes`;
  `unreachable_listener_is_named_with_its_fix`; `keys_forward_runs_only_non_writing_host_actions`; `warning_says_what_cannot_be_stopped`.
- [ ] **Done when** a browser on another machine opens a panel after the warning, and one that cannot reach the
  port is told why.

### Task 57: The companion layout (O7) — M4

**Files:** `apps/client/src/companion/`, tests, visual QA at phone and tablet widths.

- [ ] Failing tests: `under_1024_px_routes_render_companion`; gallery, draft player, conversation, approvals,
  changes with decisions and comments; `no_timeline_editing_docking_or_panels`; `only_cards_toasts_badges_status_items_render`.
- [ ] **Done when** an approval can be answered and a draft merged from a phone-sized browser.

### Task 58: Other servers — M4 — security review

**Files:** `apps/desktop/src/front/verify.ts`, `src/server/environments.ts`, `src/pair/link.ts`,
`apps/finisherd/src/http/pair-page.ts`, `apps/client/src/routes/settings/servers.tsx`, `src/trust/{pair,server-stop}.tsx`,
tests.

- [ ] Failing tests: `identity_route_is_verified_by_pinned_key`; `webpki_route_survives_certificate_renewal`;
  `env_id_is_checked_on_both`; `changed_key_is_tls_pin_mismatch_never_a_silent_reconnect`; `ssh_forward_reaches_the_far_loopback_listener`;
  `pair_link_shows_the_trust_dialog_before_redeeming`; `pair_page_is_served_behind_browser_link_on_webpki_only`;
  `closing_a_remote_window_stops_nothing`; `remote_server_stop_fetches_challenge_and_sends_code`.
- [ ] **Done when** the client reaches a second server through a front with no name in Chromium's resolver.

### Task 59: Quitting (O14) — M4

**Files:** `apps/desktop/src/windows/quit.ts`, `apps/client/src/trust/quit.tsx`, tests.

- [ ] Failing tests: `last_window_close_quits_on_macos_too`; `dialog_lists_agent_runs_and_exports_only`;
  `indexing_proxies_and_analysis_stop_quietly_and_resume`; `dialog_says_when_other_devices_are_connected`;
  `keep_working_cancels_the_quit`.
- [ ] **Done when** quitting during a scripted run and an export leaves the branch intact and no process behind.

---

## M5: Package

### Task 60: Updater spike, then the updater (X5) — M5 — security review

**Files:** `apps/desktop/src/update/{transport,feed,trust,state}.ts`, tests with a loopback feed.

- [ ] First, the spike, recorded in the task issue: does the updater's logic run over a transport of ours on
  Node's HTTP stack; what does macOS need to apply an update; what a Linux manifest check would reuse from the
  registry's verification.
- [ ] Failing tests: `no_named_host_goes_through_chromium` (a scan and a run under the resolver rules);
  `unsigned_or_ad_hoc_build_reports_but_never_applies`; `update_is_offered_never_applied_while_runs_or_exports_live`;
  `hash_from_the_feed_host_is_not_a_trust_root`; `unreachable_feed_is_shown_in_settings`; `proxy_environment_is_honoured`.
- [ ] **Done when** an update is found and staged from a local feed with a test key, and refused on an ad hoc
  build.

### Task 61: The macOS package — M5

**Files:** `apps/desktop/build/{builder.config.ts,entitlements.plist,fuses.ts,layout.ts}`,
`third_party/preview-tools.json` (`shipped: true`, re-recorded), tests on the packaged app.

- [ ] Failing tests: `fuse_run_as_node_is_off` (and `ELECTRON_RUN_AS_NODE` starts the app, not a script);
  `layout_matches_spike_c` (`server/bin/node`, the production tree, `fin-node`, `fin-workers`, `fin-sandbox-exec`);
  `loaded_ffmpeg_is_the_open_codecs_build`; `every_binary_is_signed_inside_out` (ad hoc here); `media_job_runs_end_to_end_from_the_bundle`;
  `first_paint_trace_on_the_reference_mac`.
- [ ] The configuration is a section a target, so Windows and Linux add sections later (O17).
- [ ] **Done when** the DMG installs and the M1 run passes on the installed app.

### Task 62: The release checklist's packaging items — M5

**Files:** `packages/fin-node/native.js`, `apps/finisherd/src/control/db.ts` and its worker, the build layout,
`scripts/check-notices.mjs` or a sibling for npm notices, tests.

- [ ] Failing tests: `release_build_ignores_fin_node_binary_dir`; `checkpoint_worker_ships_and_starts_from_the_bundle`;
  `fin_workers_ships_beside_fin_node`; `packaged_notices_match_the_target_and_feature_closure` (ring, the ONNX
  Runtime binary, the AV1 codecs, model records, and the client's npm closure).
- [ ] Each line of `docs/specs/sub-project-9-release-checklist.md` is ticked in the change that builds it. The
  Windows certificate line stays open, with a note that it moves with the Windows app (O17).
- [ ] **Done when** the checklist has no unticked line that this sub-project owns.

### Task 63: The rename and retire gate (#541) — M5

**Files:** `scripts/check-registry.mjs`, the output-schema history differ, `fin-output-breaks.json`,
`packages/contracts/actions.json`'s gate, tests.

- [ ] As `2026-11-23-arch-fin-commands.md` Task 1 item 4 specifies, with the owner's alias rules; the same gate
  over the action registry.
- [ ] `ALIAS_BEFORE_FIRST_RELEASE` is removed by this change.
- [ ] **Done when** a renamed command or action without an alias fails the gate against the release tag.

### Task 64: The desktop suite on the packaged app; the translators' kit — M5

**Files:** `apps/desktop/e2e/`, the build's artefact step, `docs/reference/` run notes for macOS.

- [ ] The acceptance tests of Tasks 13 to 15 and 52 to 55 run against the installed app; the macOS
  permission-prompt row of pl §24.4 is run and recorded.
- [ ] The kit: the catalogue with descriptions and a screenshot per key from visual QA, built as an artefact.
- [ ] **Done when** the suite passes on the packaged app on a Mac and the kit opens without the repository.

### Task 65: As built — M5

**Files:** the spec (as-built notes), arch §17 (P5's correction, the stack as chosen), arch §24 row 9, the
handbook pages for running the client and the desktop app.

- [ ] **Done when** every "the plan settles" in the spec has its answer written beside it.

---

## Open points settled in this plan

- **fc §5.4's three questions** (spec §6.4): settled with 8K's lane before Task 44 starts, recorded in fc and in
  Task 44's issue. This plan's default, if that lane has no objection: surfaces receive `ClientContext`; host
  context and `context.get` take its shape, the visible range included; a command run from a surface carries
  one.
- **The formatter** (X3): Task 3. **The docking library** (X4): Task 38's first step checks `dockview-react`
  against the zone model; if a zone rule cannot be expressed, the alternative in the stack research is
  `flexlayout-react`.
- **Review of this plan:** one independent Fable review before the owner reads it; its findings are answered
  below.
