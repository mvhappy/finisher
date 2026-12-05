# Sub-project 9: Frontend and Electron — Implementation Plan

> **For agentic workers:** every task is test-first: write the failing tests named in the task, run them and see
> them fail for the stated reason, then build. Steps use checkbox (`- [ ]`) syntax. Every implementer, fixer and
> reviewer on this plan runs on **Fable** (owner 2026-12-05, spec O21), on the `claude-oleh` account.
>
> **Approved by the owner on 2026-12-05,** with P1 to P12 as recommended and P7 answered: the MacBook the work
> runs on. The owner's execution rules of the same day: subagents drive the tasks, one implementer and one
> reviewer a task; agents, builds and tests run on that MacBook only; the land queue is the one thing that runs
> elsewhere; and the test practice below holds for every task.

**Goal:** the client and the desktop app of the approved design. After this plan:

- a person installs a DMG on an Apple Silicon Mac, opens the app, answers the privacy screen, and lands on home;
- they cook drafts from a library, watch agents work, answer approvals, compare and review drafts, and merge one;
- they finish it by hand (media, timeline, transcript, inspector, palette), export it, and arrange the editor;
- plugin feature UI renders from the public vocabulary, panels are confined in the desktop app and admitted behind
  a warning in the browser, and a phone gets the companion layout;
- a new interface language is one catalogue file.

**Spec:** `docs/specs/2026-12-05-sub-project-9-frontend-design.md` (*§n*, *On*, *Xn* below are its sections,
owner decisions and design choices). Parents: arch, fc, sp4 to sp8 as that spec names them.

**Branch:** tasks branch from the integration branch `sp4c-edit-breadth` (read at `210be11bc`, 2026-12-05), one
branch a task, `sp9-t<N>-<slug>`, batched for landing as the lane rules say; this plan is on `sp9-plan`. Each
commit of a task carries `Task: #<issue>`.

**Depends on** (each task also has its own `Depends on` line; issues are made from the headings)

- **8K** (`2026-11-28-sub-project-8k-headless-ui.md`), by its task: Task 10 surface writes (#919) → Task 55 here;
  Task 12 the console renderer (#921), the reference for Task 53; Task 15 bindings (#924, which waits on 8H) →
  Task 56; Task 17 panel instances and the memory watchdog (#926) → Tasks 69, 73, 74; Task 20 the bridge
  transport and `panel/web-host.ts` (#929) → Tasks 70, 75; Task 24 the chord table and `ui-keys/input-route.ts`
  (#933) → Tasks 71, 75; Task 25 the drop shield (#965) → Task 72. Issue numbers above #925 are as the brief
  lists them; the lane checks each before it starts.
- **8H** (`2026-12-03-sub-project-8h-media-interfaces.md`): before Task 56 (through 8K Task 15) and the Effects
  rail entry, Task 61a.
- **8G** (its plan, on its own branch until it lands) before Task 62.
- **8I**: its key table and `customise.*` calls are landed; Task 46 extends them.
- **Nothing in M0, M1 or M2 waits on 8K, 8H or 8G.** Task 16 edits files 8K's lanes also edit (Shared files).

**Builds on, as read on `210be11bc`**

- **No client exists.** `apps/` holds `finisherd` only. `pnpm-workspace.yaml` globs `packages/*` and `apps/*`.
- **No JS linter exists.** Rules are hand-written scanners, `scripts/check-*.mjs` on `scripts/walk.mjs`, each
  with a `*.test.mjs`, listed in `scripts/gates.mjs`. They scan `.ts` and `.js` only:
  `check-private-door.mjs:44` has `CODE = /\.(?:[cm]?js|[cm]?ts)$/` and its `CLIENT` list (`:38`) does not name
  `packages/client-core`. `typescript` is 7.0.2, whose package exports only `tsc` and an unstable API that talks
  to its native binary; no script imports it as a library.
- **Vitest:** one root `vitest.config.ts`; `include` covers `packages/*/{src,test}/**/*.test.ts` and
  `apps/*/test/**/*.test.ts`. No `.test.tsx`, no `apps/*/src`, no DOM environment. Its `globalSetup` builds the
  fin-node test addon.
- **Playwright:** only `packages/preview/harness/playwright.config.ts` (projects `chromium`, `electron`,
  `electron-open-codecs`); pins in `third_party/preview-tools.json` (Playwright 1.65.0, Electron 45.2.3 with
  `shipped: false`, the open-codecs ffmpeg by SHA-256, fetched by `scripts/fetch-electron-ffmpeg.mjs`).
- **`@finisher/preview`** builds with `tsc` only (`scripts/build-preview.mjs`); the wasm lands in
  `packages/preview/dist/wasm/`. `mount.ts` calls `pageClock()` with no argument (`:153`, `:195`) though
  `pageClock` takes a `PageScope` (`clock/page-clock.ts:21`). `COMPOSITOR_BY_DEFAULT = false`
  (`src/provider.ts:161`), pinned by `test/compositor-provider.test.ts:251`; the rows that pass no `providers`
  are `scripts/e2e/preview.mjs:339` and `harness/player-rows.ts:75`. `player.ts` is 588 of 600 lines.
- **The wire client** (`packages/preview/src/rpc/ws-client.ts`) exports `connect` and typed helpers for the
  project, tx, ops, patches, presence and media-preview calls; it has no generic call. It lacks every `agent.*`,
  `review.*`, `library.*`, `workspace.*`, `plugin.*`, `customise.*`, `diagnostics.*`, `history.*`, `branch.*`
  and device call, most of `jobs.*`, and `media.render`, `.templates`, `.capabilities`, `.thumbs`, `.waveform`,
  `eval.frame`. All of those exist on the server.
- **`fin-wasm` `Session`:** `apply` returns the revision only (`bindings/session.rs:74`) and discards the core's
  `Diff`, which is `{changes, shifts}` (`crates/fin-core/src/tx.rs:160`): a ripple is one `Shift {track, from,
  by}`, not a change per item. `EntityKind` has ten kinds (`tx.rs:80`), `PatchKind` six (`patch.rs:35`).
  There is no item-level read: `timelineJson` answers `{rate, end, resolution}`. `patch::flatten`
  (`patch.rs:285`) flattens entities but `Flat` is not serialisable. `core/session.rs` is 583 of 600 lines.
- **Skew pin** (`third_party/skew-client.json`): schema 13, with a seam list naming `PreviewRpc`,
  `SessionHandle`, `PreviewSession` and `Session.{fromSnapshot, apply, rev, generation, frameHash, stateHash,
  writable}`. The model is at `REAL_SCHEMA_VERSION = 14`.
- **Contracts:** nearly every module imports `effect` as a value: the barrel, every `rpc/*.ts` (so
  `generated/rpc-index.ts`, `scopes.ts` and `mayCall` at `scope-checks.ts:78`), `client-context.ts`,
  `generated/errors.ts`, `agent-events.ts`, `error-catalogue.ts`. The preview package copies what it needs
  (`packages/preview/src/rpc/wire.ts:17`). `errors.json` has 508 codes with class, feature and a details schema,
  and no text. `ServerHelloPayload.ui {surfaces, gestures}` exists; `panelEgress` does not yet.
  `rpc/plugin-ui.ts` has `contributions`, `render`, `reveal`, `subscribe`, `subscribe.update`;
  `plugin.commands` and `plugin.command.run` exist. `ui-expr.ts`, `generated/ui-tables.ts` (40 theme tokens, 11
  locked), `ui-keys/{resolve,chords,actions,dispatch}.ts` and `panel/{filter,host-filter,url}.ts` exist.
  `ui-keys/actions.ts` seeds 20 host actions whose `title` is an English string; nothing consumes them yet.
- **`finisherd`:** the only static route is the preview harness (`http/harness.ts`), which sets COOP, COEP and
  CORP; no HTML page and no `/pair` page exist; `server.ts` is 582 of 600 lines. `makePanelFront`
  (`http/front.ts:257`) refuses any `Origin` and is used only in tests. `HOST_APP_ORIGIN = "fin-app://shell"`
  (`crates/fin-plugin-api/src/panel/host_filter.rs:19`), with a TS twin and golden cases.
  `/_finisher/base/v1.css` is reserved and answers 404. `customise.set` needs `settings.admin`, every key type
  is a reference, and the `user` layer is one per server data. `RECORD_KINDS.ui` is empty
  (`diagnostics.ts:47`, a 552-line file) and the `ui.action` and `preview.stats` payloads are empty structs in
  `events/payloads/reserved.rs`, which also holds another sub-project's `RenderSample`; `events/kinds.rs` is 567
  lines. `Project` has no settings field and no project-level op exists. `run-serve.ts` has no parent-death
  exit. `MAX_WS_PER_OWNER = 8`. The scripted agent provider (`agent/fake.ts`, `agent/fake-scripts.ts`) runs
  only in a test-hooks build with `FIN_TEST_HOOKS=1`; `packages/fin-node/native.js:12` reads
  `FIN_NODE_BINARY_DIR` unconditionally.
- **Bundled plugins** (`resources/plugins/bundled/`): `agents`, `captions-basic`, `formats`, `speech`. No
  `@finisher/ui-defaults`, and no plugin that owns Text and Lottie, Effects, Audio or Generate.
- **`@finisher/ui`** is on the website branch only (53 files; deps `@base-ui/react` 1.9.0, `clsx` 2.1.1, React
  19.3.1 as a peer; fonts are `@fontsource-variable/*` 5.3.0 in the website app, OFL-1.1). Its editor components
  are controlled, presentational shells with label props: no drag, trim, virtualisation or multi-select. Its
  tokens share no name with fc's 40 `themeTokens`, it has no density tokens, and three components use physical
  CSS utilities.
- **No desktop code** is tracked: no fuses, builder, updater or entitlements. Arch D23 says T3 is "reference plus
  frozen vendored slices, not a fork", so the desktop app is written here with T3 as reference (this corrects
  arch §17's "pruned fork").
- **The rename gate (#541):** `2026-11-23-arch-fin-commands.md` says there is no rename gate and no alias until
  the first public release; `ALIAS_BEFORE_FIRST_RELEASE` in `check-registry.mjs` holds that. No release tag
  exists; the release is sub-project 11's.

**Architecture**

- **`packages/ui`**: landed from the website branch; gains density tokens, the high-contrast dark variant, the
  font stack by script, and the fc token map (data only).
- **`packages/i18n`**: `messages/en/<area>.json` (`{key: {message, description}}`, merged by the generator; a
  translation is one file, `messages/<locale>.json`), `src/{format,locale,direction,pseudo}.ts`,
  `src/generated/keys.ts`.
- **`packages/client-core`** (no React, no `effect`): `src/connect/`, `src/rpc/` (generated call map),
  `src/store/{project,timeline,selection,agents,approvals,reviews,jobs,libraries,presence,plugins}.ts`,
  `src/{skew,errors,limits,context,diagnostics,rendered}.ts`.
- **`apps/client`** (Vite, React 19, TanStack Router with code-based routes and no generated route tree,
  TanStack Virtual, Tailwind v4): `src/routes/`, `src/frame/`, `src/panes/<pane>/`, `src/dock/`, `src/gestures/`,
  `src/keys/`, `src/surfaces/`, `src/trust/`, `src/palette/`, `src/theme/`, `src/companion/`, `src/panels/`,
  `src/device/`, `e2e/`.
- **`apps/desktop`** (Electron main and preload, built by Vite): `src/server/`, `src/pair/`, `src/front/`,
  `src/session/`, `src/windows/`, `src/menu/`, `src/store/`, `src/panels/`, `src/bridge/`, `src/update/`,
  `src/os/{index,darwin,linux,win32}.ts`, `build/`, `test/`, `e2e/`.
- **`finisherd`**: `src/http/client-app.ts` and `src/http/pair-page.ts` (new modules; `server.ts` has no room).
- **`fin-core`, `fin-wasm`, `fin-plugin-api`**: the additions of §12, each in its own task and its own new module
  where the file it would grow is near the limit.

**Tech stack** (versions as the registry proxy serves them today; every task that adds one runs
`pnpm check:npm-age` and the licence gate, and takes the newest version that is old enough):

| Use | Package | Version | Licence |
|---|---|---|---|
| Build | `vite`, `@vitejs/plugin-react` | 8.4.0, 6.3.0 | MIT |
| Styles | `tailwindcss`, `@tailwindcss/vite` | 4.3.5 | MIT |
| UI | `react`, `react-dom`, `@base-ui/react` | 19.3.1, 19.3.1, 1.9.0 | MIT |
| Fonts | `@fontsource-variable/*` as the website uses | 5.3.0 | OFL-1.1 (an allow-list row) |
| Routing, lists | `@tanstack/react-router`, `@tanstack/react-virtual` | 1.170.46, 3.14.28 | MIT |
| Docking (X4) | `dockview-react` | 8.10.0 | MIT |
| Messages (X3) | `@lingui/core` or `intl-messageformat`, settled by Task 3 | 6.12.0 or 12.2.1 | MIT or BSD-3-Clause |
| Pairing code | `qrcode-generator` | 2.0.4 | MIT |
| Desktop | `electron` (unchanged pin), `electron-builder`, `electron-updater`, `@electron/fuses` | 45.2.3, 26.18.1, 6.8.12, 2.1.3 | MIT |
| Bundled runtime | Node 26.13.1, pinned by hash in `third_party/` by Task 83 | — | MIT |
| Component tests | `happy-dom`, `@testing-library/react` | 21.0.4, 16.3.3 | MIT |
| Browser tests | `@playwright/test` (unchanged pin), `@axe-core/playwright` | 1.65.0, 4.14.1 | Apache-2.0, MPL-2.0 (dev only) |
| Scanner parser (P1) | `@babel/parser`, dev only | 8.1.3 | MIT |

Drag on the timeline and preview is the plan's own gesture layer (Task 36); no drag library is used there.

## Global Constraints

- AGENTS.md holds: Conventional Commits, `rtk` prefix, no GPL-family dependency (Electron's runtime excepted),
  source files at most 600 lines and tests 1500, generated model types, one op per module, no cloud imports, no
  host names, user names or absolute paths in tracked files, one `CARGO_TARGET_DIR` per worktree. Spikes and
  measurements go in `archive/`; only their conclusions go into the spec.
- **No literal text** in `apps/client`, `apps/desktop` or `packages/ui` from Task 4 on; **no `effect` import** in
  `apps/client` or `packages/client-core`, test files included, from Task 5 on; **no platform test** outside
  `apps/desktop/src/os/` from Task 12 on. Each is a gate.
- **Words travel with the feature.** A task that shows a message adds its keys; a task that can surface an error
  code writes that code's message and fix and removes it from the ledger (Task 4).
- **Diagnostics travel with the feature.** A task that owns an emitter's source wires it; the task names it.
- **Tests:** no wall-clock waits (`check-test-waits.mjs`); every helper that starts `finisherd` pins
  `FIN_SECRETS=file`; browser outputs and downloaded tools go under the cache root, never the checkout.
- **The skew seam** is not renamed or moved; a task that must touch it moves the pin in the same change.
- **Where things run (owner 2026-12-05).**
  - Every implementer, fixer and reviewer works on the MacBook of P7. Builds and tests run there through
    `heavy`, one Rust build at a time. The land queue (its presubmit and runner) is the only thing on the build
    hosts.
  - The queue runs the client and desktop logic tests on Linux: headless Chromium and the Linux Electron builds,
    as the client gates do. Budget rows run there with loose bounds on software rendering.
  - **Mac run.** A task marked so also has acceptance tests that need macOS. Its implementer runs
    `pnpm desktop:accept <task>` (added by Task 12a) on the MacBook before the task is reviewed, and the run's
    log is attached to the issue. Desktop GUI runs take one lock, one run at a time. A task whose budget row has
    a strict bound is a Mac run for that row.
  - The Linux Electron run keeps the per-OS seams honest; it is not a supported product (O17).
- **Test practice (owner 2026-12-05: fast to iterate, no garbage tests).**
  - **The cheapest level that can fail for the reason.** Pure logic is a `.test.ts` with no server and no DOM.
    Component behaviour is a `.test.tsx` in the DOM project, found by role and accessible name. A real browser
    (Playwright) is for what a DOM double cannot show: layout, canvas, pointer gestures, focus order, axe and
    pictures. macOS behaviour is a Mac run. A behaviour is tested at one level, not copied to the next.
  - **A test names one behaviour and fails when it breaks.** The implementer's report holds the red run and why
    it failed; the reviewer refuses a test that would still pass with the behaviour removed.
  - **Refused:** a test without an assertion; one that only asserts a double received what the test gave it; a
    snapshot of a rendered tree or a large object (Task 20 is the one place for pictures); a test of a library
    or of the type system; an assertion on class names, DOM structure or private state where a role or an output
    exists; an assertion inside a condition; `.only`; a `.skip` without an issue; a method in shipped code that
    only tests call; a double of the repository's own module where the real one is cheap.
  - **Doubles sit at the boundary only:** the wire (the preview package's `ws-server` double), the desktop
    bridge (one fake), the clock. Test data comes from builders in the package's `test/support`, not from a
    literal blob in each test.
  - **Quiet output.** A warning or an error on the console fails a DOM test (React's `act` and key warnings
    included).
  - **Fast to iterate.** The client's tests never pay for a native build: they run in projects without the node
    project's `globalSetup` (Task 2). `pnpm test:client` runs them all and `pnpm test:client --changed` only
    those a change reaches; a file or a name filter narrows further. The budget at M0's end, on the MacBook: the
    whole of `pnpm test:client` under 30 s and one DOM test under 300 ms. Playwright shares one built client and
    one server a worker and has a `@smoke` set under two minutes; the full set runs once before review.
  - An implementer runs the tests of what it changed while it works and the task's full set once before it
    reports; the full gates run once per landing, in the queue.
- **Security review:** a second Fable reviewer, briefed on the invariants, for Tasks 11 to 16, 18, 18a, 32, 46,
  48, 53, 55, 58, 62, 65, 67, 69 to 75, 77 to 80 (79a included) and 82 to 84.
- **Batching:** tasks of one milestone and one pane land together where the lane rules allow; nothing on the M1
  path waits for a batch.

**Shared files (serialise the commits that touch them; a lane rebases, never merges around another's edit):**

- `packages/i18n/messages/en/<area>.json` (one area a pane, so lanes seldom meet) and the generated `keys.ts`.
- `scripts/i18n-error-ledger.json`: any lane, 8K's and 8G's included, that adds a code to `errors.json` adds its
  ledger line in the same commit; the sp9 lead tells those lanes when Task 4 lands.
- `packages/contracts/src/ui-keys/actions.ts` and `packages/contracts/actions.json`, from Task 35 on.
- `packages/client-core/src/rendered.ts` (the surfaces and gestures the hello names; each renderer task appends).
- `apps/desktop/src/bridge/{api,preload}.ts` (every desktop task that adds a call, each also extending the
  declared list of Task 12) and `apps/desktop/src/os/darwin.ts` (Tasks 12, 14, 73).
- `apps/client/src/frame/panes.ts` (pane registration; a pane task adds one line),
  `apps/client/e2e/visual/routes.ts`, `apps/client/e2e/budgets/rows.ts` and `scripts/check-client-imports.mjs`
  (Tasks 5, 23, 36, 41 add rows).
- `apps/finisherd/src/config.ts` and `serve-options.ts` (Tasks 11, 13, 74).
- `crates/fin-plugin-api/src/panel/*`, its TS twins and `generated/panel-tables.ts` (Tasks 16 and 74, and 8K's
  Tasks 17, 22 and 25): the sp9 lead agrees the order with 8K's lanes before Task 16 starts.
- `scripts/gates.mjs`, `scripts/regen.mjs`, `pnpm-lock.yaml`, `vitest.config.ts`, `apps/client/src/routes/tree.ts`.

## Decisions this plan asks the owner to approve

These change tooling, process or scope, so approving the plan approves them. **All twelve are approved as
recommended (owner 2026-12-05).**

| # | Decision | Recommendation |
|---|---|---|
| P1 | How the new source rules are enforced | **Scanners in the repository's own style** (`scripts/check-*.mjs`), not the repository's first linter. JSX needs a real parser, and TypeScript 7 offers none in-process, so the scanners use `@babel/parser` as a dev-only dependency. |
| P2 | Component tests | **Extend the root vitest config** with `.test.tsx`, `apps/*/src/**` and a DOM environment (`happy-dom`) as a second project, so `pnpm test` stays the one command. Behaviour that needs a real browser is a Playwright spec. |
| P3 | Electron version | **Stay on 45.2.3** for this sub-project: S-UI1, spike (c) and the client gates were measured on it. `shipped` flips to true in Task 83. A bump is its own change with the panel suite re-run; Task 87 hands it to sub-project 11. |
| P4 | Desktop code in the Linux queue | **Yes**, as a test target only. |
| P5 | T3's desktop | **Reference, not a fork** (arch D23); arch §17's wording is corrected in Task 87. |
| P6 | Who may write a personal interface value (arrangements, interface language) | **Any person's device**, through a narrower rule than `settings.admin`, for keys marked personal in the key table (Task 46). |
| P7 | Which Mac runs the Mac-run tests, strict budgets and packaging | **Answered (owner 2026-12-05): the MacBook the work runs on.** It runs every agent, build and test of this plan; see "Where things run". |
| P8 | The rail entries of spec §5.8. The contract lets a rail item open a host-drawn browser of four kinds only (styles, templates, effects, presets); a content pack has no commands and no state, so it cannot draw its own. No bundled plugin owns Text and Lottie or Audio, and Lottie templates are sub-project 11's. | **Build the four host-drawn browsers in the client (Task 60). Ship the entries that have content today: Captions (`@finisher/captions-basic`, styles) and Templates (`@finisher/formats`, its format templates); Effects when 8H's plugin lands (Task 61a); Generate with 8G (Task 62). Text and Lottie, and Audio, get no rail entry in this sub-project:** text is added by a kernel action and edited in the preview and inspector (Task 40), audio files live in Media (Task 37). Their entries come with sub-project 11's Lottie templates and presets. This amends spec §1 item 4 and §5.8. The alternative is two new browser kinds, a contract change on fc and 8K's lane. |
| P9 | What runs on the packaged app | **A smoke without agents** (first run, home, new project, import, preview, export, quit) plus the desktop acceptance tests. The scripted provider needs a test-hooks build, which is never packaged; the full M1 run stays on development builds. |
| P10 | The rename gate (#541) before a release tag exists | **Build it now, switched by the tag:** with no tag the pre-release rule (`ALIAS_BEFORE_FIRST_RELEASE`) stays; from the first tag the comparison runs. Sub-project 11 cuts the tag. |
| P11 | The interface language before a server is known | **A device-local choice** (the desktop app's per-device store, the browser's storage), with the person's synced `ui.locale` as the default on a device that has none, and the system language before either. |
| P12 | fc §5.4's two open questions (spec §6.4, risk 6): do surfaces receive `ClientContext`, and do host context and `context.get` take its shape, the visible range included | **Yes to both.** fc already says the host attaches the viewer's `ClientContext` to a command run from a surface. The sp9 lead tells 8K's lane and records it in fc before Task 53 starts. |

## Milestones and lanes

A lane below is a line of work in its own worktree, driven by the sp9 lead with one Fable implementer at a time
and a fresh Fable reviewer after each task (owner 2026-12-05); it is not a standing lane thread.

| Milestone | Tasks | Order |
|---|---|---|
| M0 Foundations | 1 to 22a | 1 to 5 in order. Then lanes: core 6 → 9 → 22a, with 7 and 8 beside 6; client 10 → 11; desktop 12 → 12a → 13 → 14 → 15 → 16 → 17, 18 → 18a; harness 19 → 20, 21 after 11 and 15; 22 after 8 and 10 |
| M1 Watch agents cook | 23 to 34 | 23 first. Then 24, 25, 26, 27, 28, 30, 32 in parallel; 29 after 27; 31 after 30; 33 after 30 and 32; 33a after 29 and 33; 34 closes it |
| M2 Finish by hand | 35 to 50 | 35 and 36 first; 37 before 37a and 38; 41 before 40 and 43; 44 after 39; 46 before 47; 50 is independent and may start in M0 |
| M3 Review, libraries, plugins | 51 to 68 | 59 before 51; 53 → 54 → 55; 54 → 60 → 61; 57 → 58; 55, 56, 61a and 62 follow 8K, 8H and 8G |
| M4 Panels and reach | 69 to 81 | 69 to 75 follow 8K's Batch E; 76 to 81 do not |
| M5 Package | 82 to 87 | 82 may start when Task 16 lands |

---

## M0: Foundations

### Task 1: Land `packages/ui` (O2) — M0

**Depends on:** nothing. **Files:** `packages/ui/**` from the website branch's newest `packages/ui`;
`pnpm-lock.yaml` regenerated, never copied; `scripts/license-allowlist.json` (the fonts' OFL row).

- [ ] One commit that is the copy and nothing else and names the source commit, so
  `git diff <that commit> -- packages/ui` shows every later drift until the website branch rebases onto this.
  No test pins the tree: a recorded hash would fail on every edit and say nothing about behaviour (test
  practice).
- [ ] Failing tests first (plain `.test.ts` over `tokens.css` and `lib/color.ts`) for the recorded defects:
  disabled-button and hint contrast against WCAG AA, the field's focus colour and read-only look, small buttons
  at the minimum target size.
- [ ] Add density tokens, a `data-contrast="high"` dark variant (O8) with contrast tests over every text role,
  and a font stack with fallbacks by script (`font_stack_names_a_fallback_for_cjk_arabic_hebrew_devanagari`).
- [ ] Add `src/theme/fc-token-map.ts`: fc §5.6's 40 tokens mapped onto this package's, data only
  (`token_map_covers_every_fc_theme_token`, `locked_tokens_are_marked`).
- [ ] **Done when** typecheck, file-size, licence and age gates pass.

### Task 2: Test and build groundwork — M0

**Depends on:** 1. **Files:** `vitest.config.ts`, `scripts/land-plan.mjs`, `scripts/check-private-door.mjs`,
`check-file-size`, `check-test-waits`, `check-test-secrets`, `check-typecheck` and their tests, root
`package.json`.

- [ ] Failing tests: a fixture `.test.tsx` that renders a `packages/ui` component and a fixture
  `apps/*/src/**/*.test.ts`, neither collected today; scanner rows proving each existing gate above reads
  `.tsx` and names `packages/client-core`, `apps/client` and `apps/desktop` (a `.tsx` file breaking each rule
  passes today).
- [ ] A second vitest project with a DOM environment for `*.test.tsx` (P2); the node project and its
  `globalSetup` unchanged; the DOM project does not build the fin-node addon.
- [ ] A third project, `client`, for the `.test.ts` files of `packages/{ui,i18n,client-core}`, `apps/client`
  and `apps/desktop`: node environment, no `globalSetup`, so none of them waits for a native build
  (`client_projects_start_no_global_setup`, which fails while one of these files is collected by the node
  project).
- [ ] The test practice as settings on the two client projects, each with a fixture that fails for it: a test
  with no assertion fails (`expect.requireAssertions`); `.only` fails the run; doubles, stubbed globals and
  environment values are restored after each test; a console warning or error fails a DOM test; a test slower
  than 300 ms is reported.
- [ ] Root scripts `test:client` (both client projects) and `test:client:watch`; `--changed` and a file or name
  filter pass through.
- [ ] `docs/engineering/testing-client.md`: the test practice of this plan's Global Constraints as the standing
  rule for client and desktop code, with the commands, in under 60 lines; AGENTS.md gains one line that names it.
- [ ] `land-plan.mjs` selects the new globs by changed package, with test rows.
- [ ] **Done when** both fixture tests run under `pnpm test` and under `pnpm test:client`, the latter with no
  native build, and every extended scanner has a failing-then-passing `.tsx` row.

### Task 3: `packages/i18n` (O18, X3) — M0

**Depends on:** 2. **Files:** `packages/i18n/{package.json,tsconfig.json}`, `messages/en/core.json`,
`src/{format,locale,direction,pseudo,intl}.ts`, `src/generated/keys.ts`, a stage in `scripts/regen.mjs`.

- [ ] Settle the formatter by measurement (notes in `archive/`, the conclusion in the spec's X3): ICU plurals,
  select and nested arguments; run-time loading of a catalogue it has never seen (a plugin's); size in a bundle;
  no `eval`.
- [ ] Failing tests: `new_locale_is_one_file` (a fixture `xx.json` appears in `availableLocales()` and renders,
  with no other change); `fallback_chain_pt_br_to_pt_to_en`; `direction_from_locale`; `plural_and_select`;
  `missing_plugin_key_falls_back_to_source_language_not_raw_key`;
  `pseudo_en_xa_expands_40_percent_and_keeps_arguments`; `pseudo_rtl_wraps_and_keeps_arguments`;
  `timecode_is_locale_independent`; `switching_locale_notifies_subscribers_without_reload`;
  `area_files_merge_and_duplicate_keys_fail`.
- [ ] Generate `keys.ts` (the key union and each key's argument types) in `pnpm regen`;
  `check-generated-types.mjs` holds it.
- [ ] `Intl` helpers for numbers, dates, durations, relative times, sizes, lists and collation.
- [ ] **Done when** the tests pass and a catalogue loads on demand.

### Task 4: Language and layout gates (O18, P1) — M0

**Depends on:** 3. **Files:** `scripts/check-i18n.mjs`, `scripts/check-logical-css.mjs`, their `*.test.mjs`,
`scripts/gates.mjs`, `scripts/i18n-error-ledger.json`, the three `packages/ui` components with physical
utilities.

- [ ] First step: confirm the parser (P1) reads the repository's TSX, with a test over one file of each package.
- [ ] `check-i18n` rows: no literal in JSX text, in attributes that reach a person (`title`, `alt`,
  `placeholder`, `aria-*`, `label`) or in the desktop app's menu, dialog and notification calls; **no message
  built by joining pieces** (a template or `+` whose parts are messages); a key used but absent; a key present
  but unused; arguments that differ from the declared ones; a key without a description. Allowed escapes (test
  files, `data-*`, keys themselves) each have a row.
- [ ] `check-logical-css`: refuses physical properties and Tailwind's physical utilities (`ml-`, `pr-`, `left-`,
  `text-left` and their kin) in `apps/client` and `packages/ui`.
- [ ] **Error ledger:** the gate fails when `errors.json` has a code that neither the catalogue nor the ledger
  names, and when the ledger names a code the catalogue has. Task 68 deletes it.
- [ ] **Done when** the gates run in `pnpm gates` and pass on the tree.

### Task 5: Page-safe contracts — M0

**Depends on:** 2. **Files:** a stage in `scripts/regen.mjs`, `packages/contracts/src/page/generated/*.ts`,
`packages/contracts/package.json` (a `./page` export), `scripts/check-client-imports.mjs` and its test.

- [ ] Failing tests: `page_export_import_graph_has_no_effect` (walks the import graph from `./page`);
  scanner rows refusing `effect`, the contracts barrel or any non-page contracts path in `apps/client` and
  `packages/client-core`, test files included.
- [ ] The generator emits effect-free data and type-only maps from the schemas: payload and success types by
  RPC tag, stream tags, the rule by tag (what `mayCall` reads) with a page-safe `mayCall`, node and approval
  kind lists, error class and details by code, `ClientContext`, the UI tables. `ui-expr`, `ui-keys` and
  `panel/*` are re-exported if their own import graphs are clean, else generated the same way.
- [ ] **Done when** `check-generated-types.mjs` holds the output and the graph test passes.

### Task 6: `fin-wasm` reads for a client store — M0

**Depends on:** nothing. **Files:** `crates/fin-wasm/src/core/changes.rs` (new; `core/session.rs` has 17 lines
of room), `crates/fin-wasm/src/bindings/session.rs`, `crates/fin-core/src/patch.rs` only if `Flat` needs a
serialisable view, `crates/fin-wasm/tests/reads.rs`, generated TS for the returned shapes.

- [ ] Failing tests: `take_changes_lists_exactly_the_diff_changes_and_shifts`;
  `changed_kinds_map_ten_entity_kinds_to_the_read_shape`;
  `changes_cover_pending_propose_withdraw_and_rebase`; `take_changes_clears`; `resync_reports_all`;
  `entities_json_matches_patch_flatten`; `entities_by_ids_matches_entities`;
  `reads_reflect_speculative_state`; `non_ripple_trim_at_5000_items_reports_one_change`;
  `ripple_delete_at_5000_items_reports_one_change_and_one_shift`.
- [ ] Keep the `Diff` of every apply, pending change and resync; add `takeChanges()` (changed ids by kind plus
  shifts since the last take, or `all`), `entitiesJson()` and `entitiesJsonByIds(ids)`. `apply`'s signature does
  not change, so the skew seam stands.
- [ ] **Done when** the wasm size budgets of `build-wasm.mjs` hold and `parity.rs` passes.

### Task 7: `client-core` connection — M0

**Depends on:** 5. **Files:** `packages/client-core/src/connect/{machine,hello,ticket,backoff}.ts`,
`src/{limits,skew,rendered}.ts`, tests with the preview package's `ws-server` double.

- [ ] Failing tests: `hello_names_exactly_the_registered_renderers` (empty registry, empty lists);
  `protocol_mismatch_reports_both_ranges` (the 426 probe); `reconnect_backs_off_and_resubscribes`;
  `ticket_comes_from_the_embedder_never_the_page_state` (the embedder is the desktop bridge, the browser key
  module of Task 79, or a test fixture); `ninth_socket_is_refused_with_the_limit`;
  `refused_media_stream_retries_and_reports_poster`; the contract states of §9's first table as a pure function
  of `Session.writable()`, the hello and the last error, one test a state.
- [ ] One connection a window; a state machine other stores subscribe to; no call is replayed after a close.
- [ ] **Done when** every state of §9's first table has a test that produces it.

### Task 8: `client-core` calls — M0

**Depends on:** 5. **Files:** `packages/preview/src/rpc/ws-client.ts` (export a generic `call` and `stream`;
the typed helpers and the skew seam stay), `packages/client-core/src/rpc/{call,stream}.ts`,
`src/rpc/generated/calls.ts`, a stage in `scripts/regen.mjs`.

- [ ] Failing tests: `every_rpc_tag_has_a_typed_call`; `unknown_union_members_are_kept_not_thrown` (D49);
  `stream_recovers_by_its_own_rule`, one row a stream (ops refill, `agent.watch` from its last node, jobs and
  reviews re-read, presence skips).
- [ ] **Done when** the calls listed as missing in "Builds on" are reachable and typed with no hand-written
  wrapper.

### Task 9: `client-core` project store — M0

**Depends on:** 6, 7, 8. **Files:** `packages/client-core/src/store/{project,timeline,selection}.ts`, tests.

- [ ] Failing tests: `selector_rerenders_only_for_changed_ids` (counting subscriber calls over a 5,000-item
  project); `shift_notifies_the_track_once_not_each_item`;
  `pending_edit_shows_at_once_and_reverts_with_a_reason_when_dropped`; `resync_rebuilds_without_tearing`;
  `drag_uses_transient_and_proposes_once_on_drop`; `edit_too_new_reverts_that_edit_only`.
- [ ] A store fed by `takeChanges()` and `entitiesJsonByIds`, with structural sharing and
  `useSyncExternalStore`-shaped subscriptions; item positions under a shift are derived, so a ripple touches the
  track's subscribers, not every item's. Edits go through `PendingQueue` and `commitGuarded` only.
- [ ] **Done when** the two 5,000-item tests hold their subscriber counts.

### Task 10: `apps/client` skeleton — M0

**Depends on:** 1, 3, 4, 7. **Files:** `apps/client/{package.json,tsconfig.json,vite.config.ts,index.html}`,
`src/{main.tsx,app.tsx,i18n.ts}`, `src/routes/{tree.ts,root.tsx}`, `src/theme/engine.ts`, `src/device/locale.ts`.

- [ ] Failing tests: `locked_tokens_win_over_a_theme`; `bundle_has_no_effect_module` (from the bundler's module
  list); `built_page_is_cross_origin_isolated_under_its_csp`;
  `wasm_worker_and_worklet_urls_resolve_in_the_bundle`; `document_lang_and_dir_follow_the_locale`;
  `first_paint_uses_the_device_locale_before_any_server` and
  `with_no_device_choice_the_system_language_is_used_if_it_has_a_catalogue` (P11);
  `error_boundary_draws_code_and_fix`.
- [ ] Vite resolves `@finisher/preview` from source, with its wasm, worker, worklet and vendored player as
  emitted assets; Tailwind reads `@finisher/ui`'s tokens.
- [ ] The theme engine applies Task 1's token map and sets the locked tokens last.
- [ ] The page's Content-Security-Policy, as a meta tag the server's header repeats (Task 11): no inline script,
  `frame-src` open only to what §7.2 names.
- [ ] **Done when** the built app loads a blank home in headless Chromium, isolated, in `en` and both
  pseudo-locales.

### Task 11: `finisherd` serves the client and the base stylesheet — M0 — security review

**Depends on:** 10. **Files:** `apps/finisherd/src/http/client-app.ts`, `src/serve-options.ts`, `src/config.ts`,
the route mount beside the harness's, `apps/finisherd/src/plugins/ui/panel/assets.ts`, a stage in
`scripts/regen.mjs` emitting `resources/panel/base-v1.css` from Task 1's token map,
`test/client-app-route.test.ts`.

- [ ] Failing tests, modelled on `harness-route.test.ts`: `client_headers_coop_coep_corp_and_csp`;
  `client_no_path_escape`; `client_content_types_fixed` (adding css, fonts, images, source maps);
  `client_hashed_assets_cache_forever_index_never`; `client_spa_fallback_serves_index_for_routes_only`;
  `client_served_on_loopback_and_webpki_routes`; `client_absent_dir_answers_404_not_500`;
  `base_stylesheet_is_served_without_a_client_dir_and_matches_the_token_table`.
- [ ] `--client <dir>` (the packaged app passes it; a headless server may too); streams capped as the harness's.
- [ ] **Done when** a browser on the loopback origin loads the built client and opens the socket same-origin.

### Task 12: `apps/desktop` skeleton, seams and bridge — M0 — security review — Mac run

**Depends on:** 2, 4. **Files:** `apps/desktop/{package.json,tsconfig.json,vite.main.config.ts}`, `src/main.ts`,
`src/bridge/{preload.ts,api.ts}`, `src/os/{index,darwin,linux,win32}.ts`, `scripts/check-platform-seams.mjs`
and its test.

- [ ] Failing tests: `platform_is_tested_only_in_os_seam` (scanner rows);
  `bridge_exposes_exactly_the_declared_api` (against a declared list each later task extends);
  `window_is_sandboxed_context_isolated_no_node`; `seam_lists_every_capability_for_darwin`;
  `linux_and_win32_seams_throw_named_unsupported_for_unbuilt_ones`; `main_process_text_comes_from_keys`.
- [ ] The seam interface: key storage, memory metric, launch switches, parent-death signal, update trust root,
  installer steps. macOS is built through this plan; Linux has what the queue's run needs; Windows is typed and
  unbuilt.
- [ ] The main process is erasable TypeScript bundled by Vite.
- [ ] **Done when** the app opens one window on a placeholder page on macOS and in the Linux Electron test build.

### Task 12a: The device store and the Mac acceptance command — M0 — Mac run

**Depends on:** 12. **Files:** `apps/desktop/src/store/device.ts`, `src/bridge/device.ts`, the `desktop:accept`
script and its lock, `docs/reference/` (how a Mac run is made and attached).

- [ ] Failing tests: `device_store_round_trips_and_is_per_device` (window bounds, last open project, interface
  language; the page origin changes each launch, so this is the only per-device memory);
  `device_store_survives_a_corrupt_file`; `accept_runs_only_the_named_tasks_mac_tests`;
  `two_accept_runs_do_not_overlap` (the lock).
- [ ] `pnpm desktop:accept <task>` runs the named task's Mac-run tests against a development build and writes
  the log a lane attaches to its issue.
- [ ] **Done when** the tests pass and Task 12's own Mac run is made with the command.

### Task 13: Start, adopt and stop the server — M0 — security review — Mac run

**Depends on:** 12. **Files:** `apps/desktop/src/server/{spawn,adopt,stop}.ts`, `apps/finisherd/src/run-serve.ts`,
a new `src/parent-watch.ts`, `src/config.ts`, tests on both sides.

- [ ] Failing tests: `server_exits_when_parent_dies_without_clean_shutdown` (the parent is killed, not stopped);
  `spawn_environment_is_allow_listed`; `live_server_same_version_is_adopted`;
  `live_server_other_version_is_stopped_then_started`; `stop_as_console_needs_no_code`;
  `stop_after_deadline_ends_only_the_process_we_started_by_pid`;
  `os_shutdown_path_runs_stop_without_a_dialog`.
- [ ] `finisherd serve --parent-watch` exits when its parent goes away, by a held pipe, with no polling.
- [ ] Development runs use the repository's Node; the packaged layout arrives in Task 83 behind the same
  function.
- [ ] **Done when** no test leaves a `finisherd` behind, checked by process id at teardown.

### Task 14: Console proof, self-pairing, key storage, tickets — M0 — security review — Mac run

**Depends on:** 13. **Files:** `apps/desktop/src/pair/{console,device,keystore,tickets}.ts`,
`src/os/darwin.ts`, tests.

- [ ] Failing tests: `main_proves_as_console_from_console_key`;
  `self_pair_is_loopback_only_and_approved_at_redeem`; `device_key_never_reaches_the_page` (the declared bridge
  API has no call that returns it); `ticket_is_bound_to_the_window_environment`;
  `keystore_falls_back_to_user_only_file_and_reports_which_store`;
  `relaunch_reuses_the_device_and_does_not_hit_device_limit`.
- [ ] The main process loads `finisherd`'s `auth/crypto.ts`, `console/ndjson.ts` and `console/pipe-client.ts`
  (they import only `node:` modules); a test pins that.
- [ ] macOS key storage through the seam (the key wrapped by the OS keychain).
- [ ] **Done when** a window gets a ticket and opens the socket with no credential in the page.

### Task 15: The window front (X6) — M0 — security review — Mac run

**Depends on:** 11, 14. **Files:** `apps/desktop/src/front/{listener,accept,forward,cookie}.ts`, tests.

- [ ] Failing tests: `front_serves_client_isolated`; `front_refuses_foreign_host` (a rebinding name);
  `front_refuses_foreign_origin`; `front_refuses_missing_window_secret`;
  `front_forwards_rpc_socket_and_media_ranges`; `forward_rewrites_host_and_origin_to_the_server_policy`;
  `window_a_cannot_reach_window_b_front`; `foreign_requests_spend_no_server_pre_auth_budget`;
  `front_answers_only_at_its_own_address_and_port`.
- [ ] The front binds `127.0.0.1` on a random port; the secret is an `HttpOnly`, `SameSite=Strict` cookie set by
  the main process in that window's own session.
- [ ] **Done when** the preview harness page, loaded through a front, plays its proxy row.

### Task 16: The host session, the resolver rules and the host origin — M0 — security review — Mac run

**Depends on:** 15; order agreed with 8K's lanes (Shared files). **Files:**
`apps/desktop/src/session/{host-filter,resolver}.ts`, `crates/fin-plugin-api/src/panel/host_filter.rs`,
`packages/contracts/src/panel/host-filter.ts`, their tests and golden cases, `generated/panel-tables.ts`.

- [ ] Failing tests: `host_filter_takes_the_window_front_origin` (Rust and TS, same golden cases);
  `host_session_filter_acceptance` (8K's owed test: the installed filter admits the front and refuses the
  rest); `resolver_rule_acceptance` for the host page (loopback literals resolve, a public name does not, by
  `fetch` and by WebSocket; the front is reached only at its own `127.0.0.1:<port>`). The panel half of that
  test, the `dns-prefetch` row, is Task 69's.
- [ ] `HOST_APP_ORIGIN` stops being a constant: `hostFilterFor` takes the window's front origin.
- [ ] **Done when** the acceptance tests pass on macOS and in the Linux test build.

### Task 17: What the front costs — M0 — Mac run

**Depends on:** 15. **Files:** `apps/desktop/test/front-cost.test.ts`, the budget table of §10.

- [ ] Measure media throughput and added latency through a front against a direct connection, as a budget row
  with loose and strict bounds (notes in `archive/`).
- [ ] **Done when** the row passes; if it fails, stop and raise spec risk 4 with the numbers, and do not tune
  around it.

### Task 18: Windows (O13) — M0 — security review — Mac run

**Depends on:** 12a, 15. **Files:** `apps/desktop/src/windows/{registry,project,home,open-handler}.ts`,
`src/bridge/window.ts`, tests.

- [ ] Failing tests: `a_window_is_home_or_one_project`; `opening_an_open_project_focuses_its_window`;
  `each_window_has_its_own_front_session_and_secret`; `bounds_restore_from_the_device_store`;
  `window_open_is_denied_except_the_second_window_of_task_48`; `closing_a_window_closes_its_front`.
- [ ] **Done when** two project windows and a home window run side by side, each on its own front.

### Task 18a: The application menu and file dialogs — M0 — security review — Mac run

**Depends on:** 18. **Files:** `apps/desktop/src/menu/{build,roles}.ts`, `src/bridge/dialogs.ts`, tests.

- [ ] Failing tests: `menu_is_built_from_the_action_registry_and_the_resolved_keymap` (the seed registry today,
  Task 35's later); `menu_relabels_on_language_switch_without_restart`;
  `menu_items_follow_the_focused_windows_state`; `file_dialogs_return_paths_only_to_the_asking_window` (library
  add, export destination); `reveal_in_file_manager_takes_only_paths_the_server_named`.
- [ ] **Done when** every menu item is a registry action or an OS role, in the active language.

### Task 19: End-to-end fixtures and the CI job — M0

**Depends on:** 11, 15. **Files:** `apps/client/e2e/{playwright.config.ts,fixtures.ts}`,
`.github/workflows/preview.yml` (a `client` job, actions pinned by SHA), `scripts/check-client-gates.mjs` if its
job check must name the new job.

- [ ] Fixtures start a real `finisherd` from a test-hooks build with `FIN_SECRETS=file`, `FIN_TEST_HOOKS=1` and
  the scripted provider's scripts, pair a device, and hand the page its ticket; projects `chromium`, `desktop`
  (the app through a front) and `desktop-open-codecs`.
- [ ] Failing test: one spec that loads home in each project and asserts isolation and a live socket.
- [ ] The existing client gates keep running untouched.
- [ ] **Done when** the job runs on a push.

### Task 20: Visual QA and the accessibility scan — M0

**Depends on:** 19. **Files:** `apps/client/e2e/visual/{routes.ts,capture.ts,axe.ts}`.

- [ ] Every registered route in `en`, `en-XA` and the right-to-left pseudo-locale, both dark themes: fails on
  truncation, overlap, a contrast breach or an axe violation; `directional_icons_mirror_in_rtl`.
- [ ] Screenshots are kept per message key seen, which seeds the translators' kit (Task 86).
- [ ] A route joins by one line in `routes.ts`; each UI task adds its own.
- [ ] **Done when** the blank home passes and a planted truncation fails.

### Task 21: The budget harness — M0

**Depends on:** 19. **Files:** `apps/client/e2e/budgets/{harness.ts,rows.ts}`.

- [ ] Rows with loose and strict bounds, as 6F's; the first row is first paint. A row arrives with the task that
  builds what it measures (Tasks 17, 28, 48, 56, 69) and the fallback preview row with Task 27.
- [ ] **Done when** the first-paint row runs loose in the queue and a planted regression fails it.

### Task 22: Diagnostics from the client — M0

**Depends on:** 8, 10. **Files:** `crates/fin-core/src/events/payloads/ui.rs` (new; `reserved.rs` keeps
`RenderSample`), a new kinds module if `events/kinds.rs` would pass 600 lines, a new
`apps/finisherd/src/diagnostics-ui.ts` (`diagnostics.ts` has no room), `packages/client-core/src/diagnostics.ts`,
generated types, tests.

- [ ] Failing tests: `ui_payload_fields_are_all_meta_class`;
  `ui_kinds_accepted_from_a_device_and_from_no_other_source`; `no_free_text_field_exists_in_ui_payloads`;
  `emitter_drops_when_diagnostics_is_off`; `emitter_respects_the_rate`;
  `a_client_core_emit_is_journalled_with_classed_metadata_only`; `ui_error_is_emitted_by_the_error_boundary`.
- [ ] Payloads: `ui.session` (client kind, viewport class, locale tag), `ui.action` (registry id, source),
  `ui.view` (workspace, layout name class), `ui.error` (code), `preview.stats`. Versions bumped from 0.
- [ ] Emitters wired later, each by its source's task: `ui.session` and `ui.view` (23), `ui.action` (23's
  dispatcher), `preview.stats` (27).
- [ ] **Done when** the tests pass.

### Task 22a: `client-core` feature stores — M0

**Depends on:** 8, 9. **Files:**
`packages/client-core/src/store/{agents,approvals,reviews,presence,plugins,jobs,libraries}.ts`, tests.

- [ ] Failing tests, one set a store, against the `ws-server` double: the store's snapshot after its list call;
  its stream's recovery by the rule of Task 8 (`agent.watch` from the last node, jobs and reviews re-read,
  presence skips, library progress re-read); `unknown_kinds_are_kept`;
  `approval_answered_elsewhere_leaves_the_store`; `selectors_notify_only_on_their_own_slice`.
- [ ] **Done when** each store has its tests and no React import.

---

## M1: Watch agents cook

### Task 23: The project route, the Edit frame and key dispatch — M1

**Depends on:** 10, 18, 19, 22, 22a. **Files:** `apps/client/src/routes/project/{route,workspace-switch}.tsx`,
`src/frame/{edit-frame,panes,pane-contract,title-bar,status}.tsx`, `src/keys/dispatch.ts`, tests.

- [ ] Failing tests: `project_route_opens_one_branch_store`; `cook_and_edit_switch_keeps_the_connection`;
  `pane_contract_has_id_title_key_and_minimum_size`; `fixed_frame_places_panes_as_arch_17` (Task 47 replaces the
  frame with the dock, the contract stays); `title_bar_shows_connection_state_and_approvals_count`;
  `keys_dispatch_only_through_resolve_ui_keys` (the seed registry) with a scanner row refusing `keydown`
  listeners elsewhere; `dispatcher_ignores_keys_during_ime_composition`;
  `ui_session_view_and_action_are_emitted`.
- [ ] **Done when** an empty project opens into the frame with placeholder panes, in the browser and the app.

### Task 24: Connect, first run, contract and read-only states — M1

**Depends on:** 23. **Files:** `apps/client/src/routes/{connect,first-run}.tsx`,
`src/frame/{state-banner,read-only-banner}.tsx`, e2e specs.

- [ ] Failing tests: `first_run_training_has_no_selected_answer`;
  `decide_later_leaves_undecided_and_is_never_asked_again`; `diagnostics_switch_shows_its_basis`;
  `first_run_renders_in_the_device_locale`; `training_answer_refused_from_a_non_device_shows_its_code`; a banner
  test for each state of §9's first table and each reason of its second table, in precedence order (the
  takeover and relocate dialogs are Task 67).
- [ ] **Done when** a fresh server data shows the screen once and home after it.

### Task 25: Home (O6) — M1

**Depends on:** 23. **Files:** `apps/client/src/routes/home/`, e2e spec.

- [ ] Failing tests: `home_lists_projects_newest_first`; `card_shows_agent_and_approval_dot`;
  `new_project_creates_and_opens_cook`; `relaunch_returns_to_the_open_project` (from the device store in the
  app, from browser storage on the web); `setup_card_lines_link_to_their_fix_and_can_be_dismissed`;
  `unavailable_project_is_shown_as_such`; `libraries_summary_shows_indexing_state`.
- [ ] The server switcher shows the one local environment (others in Task 80).
- [ ] **Done when** the route passes visual QA in the three locales.

### Task 26: Posters and durations in `project.list` — M1

**Depends on:** nothing. **Files:** `packages/contracts/src/project-rpcs.ts`,
`apps/finisherd/src/project-list.ts`, the project index, `test/project-list.test.ts`.

- [ ] Failing tests: `entry_has_no_poster_until_the_project_was_opened`;
  `poster_and_duration_update_on_commit_to_main`; `list_still_opens_nothing`;
  `payload_decodes_with_and_without_the_new_fields`.
- [ ] Optional `poster` (a capability URL to a cached frame) and `duration`, written when a project is open and
  its `main` changes; never computed in the list call.
- [ ] **Done when** the tests pass.

### Task 27: The preview pane, compositor by default (O5) — M1

**Depends on:** 23. **Files:** `apps/client/src/panes/preview/`, `packages/preview/src/{provider.ts,mount.ts}`,
a new options module if `player.ts` would pass 600 lines, `test/compositor-provider.test.ts`,
`harness/player-rows.ts`, `scripts/e2e/preview.mjs`, sp6's as-built note.

- [ ] Failing tests: the pinned default flipped (`compositor_is_the_default_engine`);
  `unsupported_mount_falls_back_and_names_what_is_missing`; `device_lost_remounts_once_then_falls_back`;
  `mount_accepts_a_page_scope` (used by Task 48); pane tests for transport, timecode, fit and zoom, safe zones,
  notices as status text; `preview_stats_are_emitted`.
- [ ] The harness rows that meant the fallback now pass `providers: ["serverFrames"]` explicitly; the budget row
  for the fallback mounted on purpose is added.
- [ ] **Done when** the scene row plays on the default with no `providers` passed, and the fallback row still
  runs in CI.

### Task 28: The read-only timeline — M1 — Mac run

**Depends on:** 23. **Files:** `apps/client/src/panes/timeline/{pane,tracks,items,ruler,playhead,strips,waves}.tsx`,
tests, budget rows.

- [ ] Failing tests: `playhead_moves_without_rendering_items` (render counts during playback);
  `items_are_virtualised_by_time_and_track`; `strip_and_wave_urls_are_reminted_on_error`;
  `no_more_than_64_images_without_a_sprite`; `other_authors_commit_flashes_changed_items_in_their_hue`;
  `presence_shows_agent_focus_and_other_playheads`; `own_presence_can_be_hidden`;
  `items_and_tracks_have_screen_reader_names`.
- [ ] Built with `@finisher/ui`'s timeline maths and tokens; the website's `Timeline` is the visual reference.
- [ ] Budget rows: the 5,000-item project (load, scroll, zoom, select) and scrubbing at 60 fps.
- [ ] **Done when** the rows hold loose in the queue and strict on the Mac of P7.

### Task 29: Branch bar and compare — M1

**Depends on:** 27. **Files:** `apps/client/src/panes/branch-bar/`, `src/panes/preview/compare.tsx`, tests.

- [ ] Failing tests: `chip_states_cover_running_needs_you_ready_changes_requested_conflict_read_only`;
  `selecting_a_branch_resubscribes_one_store`; `compare_wipe_and_side_by_side_stay_in_step`;
  `co_writers_show_as_stacked_authors`; `chip_menu_actions_are_gated_by_may_call`;
  `after_a_switch_every_drawn_frame_carries_the_selected_branch_and_revision` (asserted on the frame's own
  branch tag, not on timing).
- [ ] **Done when** the tests pass.

### Task 30: The conversation: stream and nodes — M1

**Depends on:** 23. **Files:** `apps/client/src/panes/conversation/{pane,sessions,nodes/*}.tsx`, tests.

- [ ] Failing tests: a renderer test for each node kind of the page-safe kind list and
  `unknown_kind_renders_neutral`; `deltas_coalesce_to_20_paints_a_second`;
  `lagging_watch_resumes_from_last_node`; `long_sessions_are_virtualised`; `sessions_list_groups_by_root`.
- [ ] **Done when** a scripted session streams and resumes in the e2e run.

### Task 31: The conversation: composer, steering, usage, transaction cards — M1

**Depends on:** 30. **Files:** `apps/client/src/panes/conversation/{composer,usage,tx-card}.tsx`, tests.

- [ ] Failing tests: `box_steers_while_running_prompts_when_idle`; `interrupt_is_one_key`;
  `context_chip_shows_and_can_be_removed`; `tx_card_selects_items_and_seeks`;
  `rollback_conflict_fails_whole_and_names_the_change`; `usage_meter_shows_80_percent_notice_and_budget_stop`;
  `composer_never_interrupts_ime_composition`.
- [ ] **Done when** a scripted session is steered and interrupted in the e2e run.

### Task 32: Approvals as trust dialogs — M1 — security review

**Depends on:** 23. **Files:** `apps/client/src/trust/{frame,approval-card,tray}.tsx`,
`apps/desktop/src/bridge/notify.ts`, tests.

- [ ] Failing tests: `approval_text_is_the_servers_subject_never_agent_text`;
  `card_offers_only_the_remember_scopes_the_server_offers` (`session`, `project`, `projectLocal`);
  `trust_frame_uses_locked_tokens_under_any_theme`; `trust_actions_are_under_trust_and_unbindable`;
  `no_plugin_surface_can_draw_over_the_frame`; `expiry_counts_down_and_closes`;
  `answer_from_another_device_closes_this_card`; `tray_counts_open_approvals_across_sessions`;
  `notification_only_when_window_unfocused`. (The paid-call card is Task 62's.)
- [ ] **Done when** the tray and the card agree after any order of answers from two clients.

### Task 33: Cook: starting a cook (O3) — M1

**Depends on:** 30, 32. **Files:** `apps/client/src/routes/project/cook/{route,composer,picks}.tsx`,
`packages/contracts/src/saved-prompts.ts`, the saved-prompt run handler in `apps/finisherd/src/agent/`, tests.

- [ ] Failing tests, server: `saved_prompt_run_accepts_context_and_delivers_it_as_client_context`;
  `payload_without_context_still_decodes`.
- [ ] Failing tests, client: `composer_lists_saved_prompts_with_their_declared_params`;
  `count_is_bounded_by_the_prompt`; `library_picks_become_id_mentions`;
  `free_text_start_carries_role_mode_budget_and_client_context`; `default_format_is_9_16`;
  `plan_first_starts_plan_then_cook_this_plan_starts_draft`; `empty_project_opens_in_cook_else_edit`.
- [ ] **Done when** a cook from the bundled prompt starts its sessions with the picked libraries as context.

### Task 33a: Cook: the gallery and the drafts bin — M1

**Depends on:** 29, 33. **Files:** `apps/client/src/routes/project/cook/{gallery,draft-card,bin}.tsx`, tests.

- [ ] Failing tests: `gallery_groups_drafts_by_root_session`; `card_states_follow_session_and_review`;
  `card_actions_open_edit_compare_and_archive` (the card's review action opens the draft's branch in Edit; Task
  51 turns that into the Review layout); `one_card_plays_at_a_time`; `drafts_bin_lists_workspace_files`.
- [ ] **Done when** a finished cook shows draft cards that play and open in Edit.

### Task 34: Milestone 1 run — M1 — Mac run

**Depends on:** 24 to 33a. **Files:** `apps/client/e2e/m1-cook.spec.ts`, `docs/reference/` (the run's command).

- [ ] One spec, in the browser and in the desktop app: first run, home, new project, cook with the scripted
  provider, an approval answered, a draft compared with `main`, the conversation steered.
- [ ] Budgets and visual QA green for every M1 route.
- [ ] **Done when** the spec passes in the queue and on the Mac of P7, and the documented command starts the
  same run by hand from a development build.

---

## M2: Finish by hand

### Task 35: The action registry — M2

**Depends on:** 23. **Files:** `packages/contracts/src/ui-keys/actions.ts` (the seed replaced),
`packages/contracts/actions.json` (generated), a drift row in `scripts/check-registry.mjs` or a sibling,
`resolve.test.ts`.

- [ ] Failing tests: `every_action_has_id_title_key_palette_flag_while_in_panel_aliases_and_retired`;
  `title_is_a_message_key_never_text`; `actions_json_matches_the_table` (drift);
  `trust_actions_live_under_trust`; `no_alias_may_exist_before_the_first_release` (the same rule as commands);
  `seed_ids_still_resolve`.
- [ ] The default chords follow CapCut where it has one; `shell.palette` keeps the reserved chord and gains
  `mod+k` in the default keymap.
- [ ] **Done when** the native menu and the dispatcher read the new table with no change of their own.

### Task 36: Selection and the gesture layer — M2

**Depends on:** 23. **Files:** `apps/client/src/gestures/{layer,hit,snap,cursors,spaces}.ts`, tests, a row in
`scripts/check-client-imports.mjs`.

- [ ] Failing tests: the six gestures with `constrain`, `alternate` and `fine` from pointer, touch and pen
  events; `snap_targets_playhead_edges_markers`; `six_coordinate_spaces_round_trip`;
  `escape_returns_to_selection_tool`; `arrow_keys_nudge_one_frame_and_ten_with_fine`;
  `a_gesture_commits_one_transaction`; a scanner row refusing pointer listeners under `panes/preview` and
  `panes/timeline` outside the layer; the gestures appended to `rendered.ts`.
- [ ] **Done when** the tests and the scanner row pass.

### Task 37: The Media pane and the rail — M2

**Depends on:** 36. **Files:** `apps/client/src/panes/media/{pane,assets,bins,library}.tsx`,
`src/frame/rail.tsx`, tests.

- [ ] Failing tests: `rail_shows_media_and_plugins_as_kernel_entries`; `project_assets_and_bins_list`;
  `library_media_lists_and_use_in_project_adds_an_asset`;
  `drag_from_media_to_timeline_goes_through_the_gesture_layer_as_one_transaction`;
  `asset_states_show_offline_proxy_pending_and_failed_with_reason`; `thumbnails_are_virtualised`.
- [ ] **Done when** a library file can be used in the project and placed on the timeline.

### Task 37a: Importing media — M2

**Depends on:** 37, 18a. **Files:** `apps/client/src/panes/media/{import,drop}.tsx`, tests.

- [ ] Failing tests: `import_runs_ingest_and_shows_progress_from_the_jobs_store`;
  `os_file_drop_imports_in_the_app_and_in_the_browser`; `file_dialog_import_in_the_app`;
  `a_refused_file_shows_its_code_and_fix`; `import_into_a_read_only_branch_is_refused_with_its_reason`.
- [ ] **Done when** a file dropped on the pane becomes an asset and can be placed on the timeline.

### Task 38: Timeline editing: move, trim, split, delete — M2

**Depends on:** 28, 36, 37. **Files:** `apps/client/src/panes/timeline/edit/`, tests, e2e.

- [ ] Failing tests: `main_track_closes_up_on_delete_and_makes_room_on_insert`;
  `trim_snaps_and_respects_media_bounds`; `split_at_playhead`; `move_between_tracks`; `duplicate`;
  `drag_previews_through_transient_and_presence`; `drop_proposes_once`;
  `dropped_pending_edit_reverts_with_notice`; `read_only_branch_refuses_with_its_reason`.
- [ ] **Done when** each operation is one transaction.

### Task 39: Timeline editing: tracks, speed, audio, keyboard — M2

**Depends on:** 38. **Files:** `apps/client/src/panes/timeline/{tracks-edit,speed,audio,keyboard}.tsx`, tests.

- [ ] Failing tests: track mute, lock, hide; speed; volume and fades by handle; multi-select edits as one
  transaction; the keyboard model (`move_between_items`, `extend_selection`, `nudge`, `trim_by_key`);
  `every_edit_of_tasks_38_and_39_has_a_keyboard_path` (a table test over the registry).
- [ ] **Done when** the table test passes.

### Task 40: Direct manipulation in the preview — M2

**Depends on:** 27, 36, 41. **Files:** `apps/client/src/panes/preview/{handles,crop,text-edit}.tsx`, tests.

- [ ] Failing tests: move, scale, rotate and crop by handle with `constrain` and `fine`;
  `add_text_is_a_registry_action_that_places_a_text_item_at_the_playhead` (P8); text edited in place with
  composition left alone; handles hidden during playback; transforms proposed once on release;
  `handle_values_equal_inspector_values_to_model_precision`.
- [ ] **Done when** the tests pass.

### Task 41: The inspector and the schema form — M2

**Depends on:** 23. **Files:** `apps/client/src/panes/inspector/`, `apps/client/src/forms/schema-form/`, tests, a
scanner row.

- [ ] Failing tests: a field renderer for each parameter type in the server's specs; bounds and enums enforced
  as the spec states; `mixed_values_across_a_multi_selection`;
  `edit_too_new_param_shows_server_update_needed`; sections for clip, caption and template slots;
  `field_never_interrupts_ime_composition`; a scanner row refusing form controls under `panes/inspector`
  outside the schema form.
- [ ] One component serves the inspector, the palette's argument forms and plugin settings pages.
- [ ] **Done when** the tests and the scanner row pass.

### Task 42: The transcript view — M2

**Depends on:** 36. **Files:** `apps/client/src/panes/transcript/`, tests.

- [ ] Failing tests: `words_group_by_speaker`; `click_seeks`; `delete_selected_words_cuts_main_track`;
  `typing_corrects_caption_text_and_keeps_timing`; `selection_is_shared_with_the_timeline`;
  `paragraphs_are_virtualised`; `composition_is_never_interrupted`;
  `right_to_left_text_renders_in_its_direction`; the keyboard model (`move_by_word`, `extend_selection`,
  `delete_by_key`); `word_cut_equals_the_timelines_transaction`.
- [ ] **Done when** the tests pass.

### Task 43: The command palette (O12) — M2

**Depends on:** 32, 35, 41. **Files:** `apps/client/src/palette/`, tests; a line in fc §5.4 naming the palette
as a caller of `plugin.command.run`, beside the console, agents and `fin`.

- [ ] Failing tests: `lists_registry_actions_and_plugin_commands` (`plugin.commands`); `shows_bound_chords`;
  `argument_form_from_schema`; `writing_plugin_command_shows_the_host_confirmation_then_runs`
  (`plugin.command.run`, the confirmation drawn in the trust frame); `agent_only_commands_are_absent`;
  `search_matches_in_the_active_locale`.
- [ ] **Done when** a command with no other control runs from the palette end to end.

### Task 44: Undo and redo (D44) and the client's actor — M2

**Depends on:** 39. **Files:** `apps/client/src/history/`, tests.

- [ ] Failing tests: `undo_restores_each_operation_of_tasks_38_and_39` (a table test);
  `undo_acts_on_my_stack_for_this_branch`; `undo_spans_my_devices`;
  `agent_work_is_not_on_my_stack`; `stack_drops_at_merge`; `commits_from_the_client_carry_the_ui_as_actor`.
- [ ] **Done when** undo after an agent's commit undoes the person's last edit, not the agent's.

### Task 45: Export and the Jobs pane — M2

**Depends on:** 23, 18a. **Files:** `apps/client/src/export/`, `src/panes/jobs/`, tests.

- [ ] Failing tests: `unsupported_template_shows_reason_and_fix`;
  `dry_run_lists_refusals_and_warnings_before_start`; `phases_have_their_own_progress`;
  `speed_and_time_left_come_from_frames`; `expected_time_uses_the_capability_reports_measured_speed`;
  `fell_back_says_it_started_again`; `cancel_within_two_seconds_is_shown`; `lagging_watch_rereads_the_job`;
  `at_1x_realtime_the_estimate_equals_the_duration`;
  `time_left_is_within_20_percent_after_the_first_tenth_of_a_scripted_job`.
- [ ] **Done when** the tests pass and an export of the scene completes from the dialog.

### Task 46: Personal customise keys (P6) — M2 — security review

**Depends on:** nothing. **Files:** `crates/fin-plugin-api/src/customise/keys.rs`,
`packages/contracts/src/customise.ts`, `rpc/customise.ts`, the `finisherd` rule and layer write, tests.

- [ ] Failing tests: `personal_key_holds_an_inline_value_within_the_size_cap`;
  `personal_key_is_written_by_a_persons_device_without_settings_admin`;
  `personal_key_is_never_project_settable_and_never_written_by_an_agent_or_plugin`;
  `non_personal_keys_keep_settings_admin`; `oversize_value_is_refused_with_its_code`.
- [ ] A value type for personal inline values and two keys: `ui.arrangements` and `ui.locale`.
- [ ] **Done when** the tests and the registry gates pass.

### Task 47: Docking and arrangements (O10) — M2

**Depends on:** 23, 46. **Files:** `apps/client/src/dock/{zones,arrangement,seed,frame,drag}.ts(x)`, tests.

- [ ] First step: check `dockview-react` against the zone model (notes in `archive/`, the conclusion in the
  spec's X4); if a zone rule cannot be expressed, stop and report before choosing another library.
- [ ] Failing tests: `layout_contribution_seeds_an_arrangement`; `arrangement_round_trips`;
  `drag_tab_to_zone_group_and_float`; `maximise_and_reset`; `absent_plugin_surface_is_skipped`;
  `a_plugin_cannot_move_its_own_surface`; `arrangement_follows_the_person_through_ui_arrangements`;
  `bounds_stay_per_device`; `docking_works_with_the_keyboard_alone`.
- [ ] The dock replaces Task 23's fixed frame; the pane contract does not change.
- [ ] **Done when** an arrangement saved on one client appears on another for the same person.

### Task 48: The second window (O11) — M2 — security review — Mac run

**Depends on:** 27, 47, 18. **Files:** `apps/client/src/dock/second-window.tsx`,
`apps/desktop/src/windows/second.ts`, tests, a budget row.

- [ ] Failing tests: `second_window_shares_renderer_store_and_connection`;
  `open_handler_admits_only_the_second_window_url`; `preview_remounts_on_the_new_windows_clock`;
  `main_window_is_not_throttled_while_second_is_open`; `closing_returns_panes_to_last_zones`;
  `keys_route_in_the_second_window`; `web_popup_fallback_when_popups_are_blocked_says_so`.
- [ ] Budget row: the preview playing in the second window with the main one covered.
- [ ] **Done when** the row holds strict on the Mac of P7.

### Task 49: The layout and keymap editors — M2

**Depends on:** 35, 47. **Files:** `apps/client/src/routes/settings/{layouts,keys}.tsx`, tests.

- [ ] Failing tests: save, rename, delete and switch named arrangements; `rebind_lists_conflicts`;
  `reserved_chords_are_fixed`; `selected_keymap_may_rebind_taken_chords_never_reserved_ones`;
  `trust_actions_cannot_be_bound`; `both_editors_work_with_the_keyboard_alone`.
- [ ] **Done when** the tests pass.

### Task 50: The content language (O19) — M2 (may start in M0)

**Depends on:** nothing. **Files:** `crates/fin-core/src/model/`, one new op module in
`crates/fin-core/src/ops/`, `upgrade/steps.rs`, generated schema and TS, `third_party/skew-client.json`,
`apps/finisherd/src/analysis/run.ts`, tests.

- [ ] Failing tests: `project_content_language_defaults_to_unset`;
  `set_content_language_validates_a_language_tag`;
  `the_next_schema_step_is_additive_and_older_readers_keep_their_bytes` (14 → 15 today; the next free step if
  another lane took 15); `analysis_run_uses_the_field_and_a_request_language_still_wins`; the skew rows with the
  pin moved.
- [ ] One op, one module (AGENTS.md); the field optional; the pin moved in the same change. The control is Task
  66's.
- [ ] **Done when** golden-schema, generated-types, skew-pin and skew-features gates pass.

---

## M3: Review, libraries, plugins

### Task 51: The Review layout (O15) — M3

**Depends on:** 29, 47, 59 (the layout itself comes from the default pack). **Files:**
`apps/client/src/panes/changes/`, tests.

- [ ] Failing tests: `opening_a_draft_switches_to_review`; a row test for each entry status;
  `changed_items_are_marked_on_the_timeline`; `comment_on_an_entry_and_on_the_review`;
  `request_changes_returns_the_review_to_the_agent`; `reject_one_asks_then_drops_at_once`;
  `reject_whole_review`; `stale_list_refuses_decisions_until_refreshed`;
  `merge_reports_target_moved_and_archived`; `auto_merge_is_shown_unavailable`; `reviews_are_per_author`;
  `dismiss_closes_without_dropping`.
- [ ] **Done when** the M1 run extends to a merge.

### Task 52: Libraries — M3

**Depends on:** 23, 18a. **Files:** `apps/client/src/routes/libraries/`, tests.

- [ ] Failing tests: list, files with index state, text and semantic search across libraries; add, map and
  remove as person-only calls; `mapping_runs_the_fixed_order`; offline and online with the reason; progress
  from `library.watch`; `a_library_added_here_can_be_picked_in_cook`.
- [ ] **Done when** the tests pass.

### Task 53: Declarative surfaces: elements and expressions — M3 — security review

**Depends on:** 23; P12 recorded in fc. **Files:**
`apps/client/src/surfaces/{elements/*,bindings}.tsx`, tests, visual QA rows.

- [ ] Failing tests: a component test for each element of `generated/ui-tables.ts`;
  `expression_results_match_the_console_renderer` on fixtures shared with 8K Task 12; bindings (`state`,
  `context`, `live`, `item`; fields to `param`, `slot`, `setting`, `arg`); `plugin_text_is_never_html`;
  each element appended to `rendered.ts`.
- [ ] **Done when** 8K's example packs' read-only surfaces render in every locale of visual QA.

### Task 54: Declarative surfaces: placement and chrome — M3

**Depends on:** 53, 47. **Files:** `apps/client/src/surfaces/{placement,chrome}.tsx`, tests.

- [ ] Failing tests: placement for status items, badges, toasts, panes, cards, inspector sections, rail items
  and menus; `every_surface_sits_in_named_host_chrome`; `agent_reveal_never_takes_focus`;
  `subscribe_update_repaints_only_the_changed_surface`; `a_surface_kind_not_in_rendered_is_never_requested`.
- [ ] **Done when** the tests pass with no plugin id in client code.

### Task 55: Declarative surfaces: writes and links — M3 — security review

**Depends on:** 54, 8K Task 10 (#919). **Files:** `apps/client/src/surfaces/act.tsx`,
`src/trust/command-confirm.tsx`, tests.

- [ ] Failing tests: `write_goes_through_act_and_confirm_with_plugin_title_and_args`;
  `confirmation_is_drawn_in_the_trust_frame_and_names_the_plugin`;
  `host_attaches_seen_rev_generation_and_client_context`;
  `link_shows_its_address_then_opens_the_system_browser`; `a_link_never_navigates_the_window`;
  `stale_action_reference_is_refused_with_its_code`.
- [ ] **Done when** a writing control in an example pack commits through the confirmation.

### Task 56: Plugin tools, handles, overlays and marks — M3 — Mac run

**Depends on:** 36, 54, 8K Task 15 (#924, after 8H). **Files:**
`apps/client/src/surfaces/{tools,handles,overlays,marks}.tsx`, a budget row, tests.

- [ ] Failing tests: tools and handles run through Task 36's layer; `no_plugin_call_before_gesture_end`; clip
  overlays and mark shapes from data; the toolbar zone.
- [ ] Budget row: scrubbing at 60 fps with the largest overlay load of fc §6.4.
- [ ] **Done when** the row holds strict on the Mac of P7.

### Task 57: The plugin manager — M3

**Depends on:** 41, 54. **Files:** `apps/client/src/routes/plugins/`, tests.

- [ ] Failing tests: `installed_plugins_show_state_and_reason`; `per_project_enablement_with_its_reason`;
  `registries_list_add_and_remove`; `why_is_this_the_default_names_the_layer`; `profiles`;
  `settings_pages_come_from_schemas_through_the_schema_form`;
  `bundled_asks_more_notice_shows_once_after_app_update`.
- [ ] **Done when** the tests pass.

### Task 58: Plugin trust dialogs — M3 — security review

**Depends on:** 32, 57; the surface-edit grant's row also on 8K Task 10 (#919). **Files:**
`apps/client/src/trust/{install-plan,permission,project-trust,surface-edit}.tsx`, tests.

- [ ] Failing tests: `install_plan_puts_third_party_code_first`;
  `permission_diff_shows_added_widened_removed_risk_up`;
  `agents_may_call_unasked_resets_on_net_or_secrets_widening`; `update_is_accepted_by_a_person_only`;
  `project_trust_shows_hook_hashes_and_what_runs`;
  `let_this_plugins_surfaces_edit_this_project_is_a_person_only_grant`;
  `no_plugin_surface_can_draw_over_any_of_them`.
- [ ] **Done when** an install, an update and a removal each pass through a trust dialog.

### Task 59: The `@finisher/ui-defaults` pack — M3

**Depends on:** 35, 47. **Files:** `resources/plugins/bundled/ui-defaults/` (theme, keymap, the Edit and Review
layouts, messages), its conformance test, the `BUNDLED_PLUGINS` row in
`crates/fin-core/src/events/plugin_names.rs`.

- [ ] Failing tests: `pack_validates_under_the_ui_profile`; `default_theme_passes_the_contrast_lint`;
  `default_keymap_binds_no_reserved_chord`; `edit_and_review_layouts_seed_arrangements`;
  `removing_the_pack_falls_back_to_the_kernel_frame`.
- [ ] **Done when** the client's defaults come from the pack and no default lives in client code.

### Task 60: Host-drawn rail browsers (P8) — M3

**Depends on:** 36, 54. **Files:** `apps/client/src/panes/browsers/{styles,templates,effects,presets}.tsx`, tests.

- [ ] The four browsers a rail item may open (`RailBrowser` in `manifest/ui/surfaces.rs`): each lists the
  owning plugin's content of that kind and applies it through kernel calls; the plugin supplies data only.
- [ ] Failing tests, each kind: `browser_lists_the_owning_plugins_content_only`;
  `apply_or_drag_commits_one_transaction_through_the_gesture_layer`; `empty_and_loading_states`;
  `content_names_come_from_the_plugins_catalogue_with_fallback`; `browser_items_are_virtualised`; each kind
  appended to `rendered.ts`. A kind with no content in the tree yet (effects, presets) is tested on a fixture
  pack.
- [ ] **Done when** a fixture pack with a rail item of each kind opens its browser with no plugin id in client
  code.

### Task 61: Bundled rail entries: Captions and Templates (P8) — M3

**Depends on:** 60. **Files:** `resources/plugins/bundled/captions-basic/` and `formats/` (a `ui.railItems`
entry each with `opens: {browser}`, messages), their conformance tests.

- [ ] Failing tests, each entry: `rail_item_opens_its_browser`; `entry_disappears_with_its_plugin`;
  `manifest_stays_a_valid_content_pack`; `no_bundled_plugin_id_in_client_code` (now scanning `.tsx`, Task 2).
- [ ] **Done when** both entries work in the three locales of visual QA.

### Task 61a: The Effects rail entry — M3

**Depends on:** 60, 8H's effects plugin landed. **Files:** that plugin's `ui.railItems`, its conformance test.

- [ ] Failing tests as Task 61's.
- [ ] **Done when** the entry opens the effects browser on 8H's content.

### Task 62: Generation in the client — M3 — security review

**Depends on:** 32, 54, 8G landed. **Files:** `apps/client/src/surfaces/host/gen.tsx`,
`src/trust/paid-call.tsx`, the Generate rail entry in 8G's plugin, tests.

- [ ] Failing tests: `button_shows_estimate_and_sends_it_as_ceiling`; `stale_estimate_refreshes_before_send`;
  `charge_shown_when_job_ends`; `cap_state_in_pane_and_settings`; `cancel_says_may_still_be_charged`;
  `disabled_provider_offers_enable_and_set_key`; `agent_paid_call_card_has_cost_and_no_remember`;
  `provenance_shown_without_prompt`.
- [ ] **Done when** the tests pass against 8G's contracts as landed; if 8G changed a name, the spec's §5.8 is
  amended in the same change.

### Task 63: Settings: privacy — M3

**Depends on:** 24. **Files:** `apps/client/src/routes/settings/{privacy,what-we-collect}.tsx`, tests.

- [ ] Failing tests: `basis_is_shown_for_each_switch`; `purge_and_export`; `project_flag`;
  `training_answer_can_be_changed_here_and_only_by_a_person`;
  `what_we_collect_says_conversations_are_kept_for_resume`.
- [ ] **Done when** the tests pass.

### Task 64: Settings: providers and media — M3

**Depends on:** 41. **Files:** `apps/client/src/routes/settings/{providers,media}.tsx`, tests.

- [ ] Failing tests: `provider_detection_version_and_sign_in_state`;
  `shows_the_exact_terminal_command_and_offers_no_in_app_sign_in`; `key_fields_never_echo_a_stored_key`;
  `local_endpoint_test`; `capability_report_in_plain_words_with_fixes`.
- [ ] **Done when** the tests pass.

### Task 65: Settings: devices and pairing — M3 — security review

**Depends on:** 32. **Files:** `apps/client/src/routes/settings/devices.tsx`, `src/trust/pair.tsx`, tests.

- [ ] Failing tests: `offer_shows_code_and_qr`; `pending_shows_safety_codes_on_both_sides`;
  `rename_revoke_and_audit`; `gen_spend_is_a_tick_box_for_phone_and_web_pairings`;
  `shows_which_store_holds_this_devices_key`; `approval_is_drawn_in_the_trust_frame`.
- [ ] **Done when** an offer made here is listed as pending and can be approved, renamed and revoked against the
  server double; pairing a real second browser is Task 79's.

### Task 66: Settings: appearance and project — M3

**Depends on:** 46, 50, 58. **Files:** `apps/client/src/routes/settings/{appearance,project}.tsx`, tests.

- [ ] Failing tests: `theme_contrast_and_reduced_motion`;
  `language_picker_lists_only_locales_with_a_catalogue`;
  `choosing_a_language_writes_the_device_and_ui_locale` (P11);
  `a_device_with_no_choice_takes_the_persons_ui_locale`; `follow_the_system_is_an_option_and_the_default`;
  project page: trust with hook hashes, enabled plugins, review policy, content language.
- [ ] **Done when** the tests pass.

### Task 67: Takeover and relocate — M3 — security review

**Depends on:** 24, 32. **Files:** `apps/client/src/trust/{takeover,relocate}.tsx`, tests.

- [ ] Failing tests: `takeover_confirms_what_the_other_server_loses`;
  `relocate_is_offered_at_open_for_a_moved_folder`;
  `catching_up_clears_by_itself_and_offers_rebuild_after_failure`.
- [ ] **Done when** no reason of sp4 §3.7 reaches the person as a raw code.

### Task 68: Words for the remaining errors — M3 to M5

**Depends on:** 4. **Files:** `packages/i18n/messages/en/errors-<feature>.json`, `scripts/i18n-error-ledger.json`.

- [ ] The codes no UI task worded, in batches by the `feature` field of `errors.json`, one commit a feature,
  each written from the specs' own fix text.
- [ ] Failing test: `error_ledger_is_gone` (the file does not exist and the gate needs none).
- [ ] **Done when** the ledger is deleted and the gate enforces full coverage.

---

## M4: Panels and reach

### Task 69: The desktop panel view — M4 — security review — Mac run

**Depends on:** 16, 48, 8K Tasks 17 and 22 (#926, #931). **Files:**
`apps/desktop/src/panels/{view,partition,frame-protocol,panel-protocol,stops,lifecycle}.ts`, tests, a budget row.

- [ ] Failing tests: `panel_cors_loads_acceptance`; `partition_filter_admits_only_the_package`;
  `navigation_guard_ends_the_instance` (`data:` and `blob:` included); `webrtc_goes_nowhere`;
  `permissions_downloads_and_window_open_are_denied`; `panel_dns_prefetch_makes_no_system_lookup` (the panel
  half of `resolver_rule_acceptance`); `longest_legal_id_origin_loads`;
  `hidden_panel_is_torn_down_after_five_minutes_unless_keep_alive`;
  `panel_moves_to_second_window_without_reload`.
- [ ] Budget row, added to §10's table: after 200 open-and-close cycles the main process and the window's
  renderer are within 10% of their figures after the first ten cycles, and no partition is left on disk; a
  breach raises spec risk 3 with the figures.
- [ ] Every rule comes from 8K's shared tables; the main process adds none.
- [ ] **Done when** the tests pass on macOS with real views.

### Task 70: The panel bridge relay and the client's panel host — M4 — security review — Mac run

**Depends on:** 69, 8K Task 20 (#929). **Files:** `apps/desktop/src/panels/{relay,frame-preload}.ts`,
`apps/client/src/panels/{desktop-host,geometry,placeholder}.tsx`, tests.

- [ ] Failing tests: `bridge_port_round_trips_through_the_frame_preload`;
  `relay_carries_only_the_declared_methods`; `geometry_follows_the_pane_through_resize_scroll_and_dock_moves`;
  `placeholder_names_plugin_and_reason_and_offers_reopen`; `panel_content_is_reachable_by_voiceover`.
- [ ] **Done when** an example panel calls a bridge method and the pane's placeholder appears when it ends.

### Task 71: Keys, focus and overlap for panels — M4 — security review — Mac run

**Depends on:** 70, 8K Task 24 (#933). **Files:** `apps/desktop/src/panels/{keys,focus,overlap}.ts`, tests with
real key events.

- [ ] First step: settle how real key events are made on macOS for these tests (notes in `archive/`).
- [ ] Failing tests: `escape_and_reserved_chords_never_reach_a_panel`; `host_takes_focus_back_from_a_panel`;
  `tab_crosses_views_in_order`; `panel_is_hidden_under_menus_popovers_and_trust_dialogs`;
  `panel_is_never_over_the_preview`; `focus_returns_where_it_was_when_a_panel_closes`.
- [ ] **Done when** the tests pass in a key window on macOS.

### Task 72: The drop shield — M4 — security review — Mac run

**Depends on:** 70, 8K Task 25 (#965). **Files:** `apps/desktop/src/panels/drop-shield.ts`, tests.

- [ ] First step: settle how an OS file drag is made on macOS for these tests (notes in `archive/`).
- [ ] Failing tests: `os_file_drop_on_panel_reaches_host_only`; `host_element_drop_on_panel_reaches_host_only`;
  `panel_cannot_read_dropped_file_contents`; `drag_types_not_exposed_to_panel`;
  `download_url_drag_out_is_refused`; `drag_ghost_over_a_panel_view_is_the_hosts`.
- [ ] **Done when** the tests pass on macOS. This is the gate for panels leaving `preview` there.

### Task 73: The memory watchdog — M4 — security review — Mac run

**Depends on:** 70, 8K Task 17 (#926). **Files:** `apps/desktop/src/panels/watchdog.ts`,
`apps/desktop/src/os/darwin.ts`, tests.

- [ ] The policy is 8K's `panel/{memory,watchdog}.ts`; the sampler is 8K's `processMemory(pids)`. This task
  supplies `sample` and `end` for an instance's processes and adds no native code.
- [ ] Failing tests, with the names 8K's plan says this sub-project owes: `panel_hog_unloaded_with_placeholder`;
  `window_budget_ends_largest`; `window_admission_refused_with_reason`; and
  `two_os_windows_of_a_project_count_as_one`; `ninth_open_is_refused`.
- [ ] **Done when** the tests pass on macOS.

### Task 74: The panel listener's remote route and web headers (X7) — M4 — security review

**Depends on:** 8K Task 17 (#926); Shared files. **Files:** `apps/finisherd/src/http/front.ts`, the panel
listener's mount, `src/config.ts`, `crates/fin-plugin-api/src/panel/headers.rs`, generated tables, tests.

- [ ] Failing tests: `panel_listener_serves_remote_route_only_for_panel_egress_clients`;
  `web_variant_names_the_client_origin_as_frame_ancestor`;
  `web_variant_is_embeddable_under_cross_origin_isolation`; `api_listener_still_answers_no_panel_path`;
  `desktop_headers_are_unchanged`; `hello_carries_panel_egress_only_when_the_client_declares_it`.
- [ ] **Done when** the tests and the panel table gates pass.

### Task 75: The web panel host — M4 — security review

**Depends on:** 74, 8K Tasks 20 and 24 (#929, #933). **Files:**
`apps/client/src/panels/{web-host,egress-warning}.tsx`, tests.

- [ ] Failing tests: `panel_marked_required_shows_the_warning_first`; `accept_then_open`;
  `stale_and_refused_show_their_codes`; `unreachable_listener_is_named_with_its_fix`;
  `keys_forward_runs_only_non_writing_host_actions`; `warning_says_what_cannot_be_stopped`.
- [ ] **Done when** a browser on another machine opens a panel after the warning, and one that cannot reach the
  port is told why.

### Task 76: The companion layout (O7) — M4

**Depends on:** 31, 32, 33a, 51. **Files:** `apps/client/src/companion/`, tests, visual QA at phone and tablet
widths.

- [ ] Failing tests: `under_1024_px_routes_render_companion`;
  `crossing_1024_px_reconnects_with_the_other_hello`; gallery, draft player, conversation, approvals, changes
  with decisions and comments; `no_timeline_editing_docking_or_panels`;
  `only_cards_toasts_badges_status_items_are_named_in_the_hello`.
- [ ] **Done when** an approval can be answered and a draft merged from a phone-sized browser.

### Task 77: Other servers through the front — M4 — security review — Mac run

**Depends on:** 15. **Files:** `apps/desktop/src/front/verify.ts`, `src/server/environments.ts`, tests.

- [ ] Failing tests: `identity_route_is_verified_by_pinned_key`; `webpki_route_survives_certificate_renewal`;
  `env_id_is_checked_on_both`; `changed_key_is_tls_pin_mismatch_never_a_silent_reconnect`;
  `no_server_name_enters_chromiums_resolver`; `closing_a_remote_window_stops_nothing`.
- [ ] **Done when** the client reaches a second server through a front.

### Task 78: SSH environments — M4 — security review

**Depends on:** 77. **Files:** `apps/desktop/src/server/ssh.ts`, tests.

- [ ] The main process spawns the system `ssh` with a local forward; no dependency is added.
- [ ] Failing tests, against an `sshd` the fixture starts on a loopback port with a throwaway key (skipped with a
  named reason where no `sshd` exists): `ssh_forward_reaches_the_far_loopback_listener`;
  `forward_ends_with_the_window`; `ssh_arguments_are_built_from_a_fixed_list_never_a_shell_string`;
  `host_key_change_is_reported_not_accepted`.
- [ ] **Done when** the tests pass on the build host.

### Task 79: The pair page and the browser's device key — M4 — security review

**Depends on:** 65, 11. **Files:** `apps/finisherd/src/http/pair-page.ts`, `apps/client/src/device/key.ts`,
`apps/client/src/routes/pair.tsx`, tests.

- [ ] Failing tests: `pair_page_is_served_behind_browser_link_on_webpki_only`;
  `browser_key_is_non_extractable_and_proves_tickets`; `a_lost_key_means_pairing_again_and_says_so`;
  `pair_page_shows_the_trust_dialog_before_redeeming`; `the_code_never_enters_the_page_url_history`.
- [ ] **Done when** a second browser pairs from the Devices page's link in the e2e run, reloads, and reconnects
  with its stored key.

### Task 79a: Pairing links in the desktop app — M4 — security review — Mac run

**Depends on:** 77, 79. **Files:** `apps/desktop/src/pair/link.ts`, `src/os/darwin.ts` (the link's
registration), tests.

- [ ] Failing tests: `desktop_handles_a_pair_link_in_the_main_process`;
  `link_shows_the_trust_dialog_with_the_servers_identity_before_redeeming`;
  `a_link_for_a_known_server_focuses_its_window`; `a_malformed_link_is_refused_without_a_request`.
- [ ] **Done when** a link opened on the Mac pairs the app with a second server after the dialog.

### Task 80: The Servers page and stopping a server — M4 — security review

**Depends on:** 67, 77, 78, 79a. **Files:** `apps/client/src/routes/settings/servers.tsx`,
`src/trust/server-stop.tsx`, the home switcher, tests.

- [ ] Failing tests: `lists_local_remote_and_ssh_environments_with_state`; `add_by_link_or_address`;
  `remote_server_stop_fetches_challenge_and_sends_code`; `switcher_opens_a_window_per_environment`.
- [ ] `every_human_only_operation_of_sp5_4_6_has_a_control`: a table test over the page-safe rule list, placed
  here because this is the last task that adds such a control.
- [ ] **Done when** the tests pass.

### Task 81: Quitting (O14) — M4 — Mac run

**Depends on:** 13, 18, 45. **Files:** `apps/desktop/src/windows/quit.ts`, `apps/client/src/trust/quit.tsx`,
tests.

- [ ] Failing tests: `last_window_close_quits_on_macos_too`; `dialog_lists_agent_runs_and_exports_only`;
  `indexing_proxies_and_analysis_stop_quietly_and_resume`; `dialog_says_when_other_devices_are_connected`;
  `keep_working_cancels_the_quit`; `quit_during_a_run_and_an_export_leaves_the_branch_intact_and_no_process`.
- [ ] **Done when** the tests pass on macOS.

---

## M5: Package

### Task 82: The updater (X5) — M5 — security review — Mac run

**Depends on:** 16. **Files:** `apps/desktop/src/update/{transport,feed,trust,state}.ts`, tests with a loopback
feed.

- [ ] First, the spike (notes in `archive/`, conclusions in the spec's X5): does the updater's logic run over a
  transport of ours on Node's HTTP stack; what macOS needs to apply an update; what a later Linux manifest check
  would reuse from the registry's verification.
- [ ] Failing tests: `no_named_host_goes_through_chromium` (a scan and a run under the resolver rules);
  `a_build_not_signed_with_a_developer_id_checks_and_reports_but_never_downloads_or_applies`;
  `a_signed_test_build_stages_an_update_from_a_local_feed`;
  `update_is_offered_never_applied_while_runs_or_exports_live`; `hash_from_the_feed_host_is_not_a_trust_root`;
  `unreachable_feed_is_shown_in_settings`; `proxy_environment_is_honoured`;
  `update_prompts_come_from_the_catalogue`.
- [ ] **Done when** the tests pass; the staging test runs where a signing identity exists and is otherwise
  reported as not run, never as passed.

### Task 83: The macOS package — M5 — security review — Mac run

**Depends on:** 13, 82. **Files:** `apps/desktop/build/{builder.config.ts,entitlements.plist,fuses.ts,layout.ts}`,
`third_party/preview-tools.json` (`shipped: true`, re-recorded), the Node pin, tests on the packaged app.

- [ ] Failing tests: `fuse_run_as_node_is_off` (and `ELECTRON_RUN_AS_NODE` starts the app, not a script);
  `layout_matches_spike_c` (`server/bin/node`, the production tree, `fin-node`, `fin-workers`,
  `fin-sandbox-exec`); `loaded_ffmpeg_is_the_open_codecs_build`; `every_binary_is_signed_inside_out` (ad hoc
  without an identity); `entitlements_are_the_listed_minimum`; `media_job_runs_end_to_end_from_the_bundle`;
  `package_contains_no_test_hooks_build`.
- [ ] The configuration is a section a target, so Windows and Linux add sections later (O17).
- [ ] **Done when** the DMG installs on the Mac of P7 and the installed app starts its bundled server.

### Task 84: The release checklist's packaging items — M5 — security review

**Depends on:** 83. **Files:** `packages/fin-node/native.js`, `apps/finisherd/src/control/db.ts` and its worker,
the build layout, a notices check for the npm closure, tests.

- [ ] Failing tests: `release_build_ignores_fin_node_binary_dir`;
  `checkpoint_worker_ships_and_starts_from_the_bundle`; `fin_workers_ships_beside_fin_node`;
  `packaged_notices_match_the_target_and_feature_closure` (ring, the ONNX Runtime binary, the AV1 codecs, model
  records, and the client's npm closure with its fonts).
- [ ] Each line of `docs/specs/sub-project-9-release-checklist.md` is ticked in the change that builds it. The
  Windows certificate line stays open, with a note that it moves with the Windows app (O17).
- [ ] **Done when** the checklist has no unticked line that this sub-project owns.

### Task 85: The rename and retire gate (#541, P10) — M5

**Depends on:** 35. **Files:** `scripts/check-registry.mjs`, the output-schema history differ,
`fin-output-breaks.json`, the action registry's gate, tests.

- [ ] Failing tests, over fixture histories: `with_no_release_tag_the_pre_release_rule_still_holds`;
  `with_a_tag_a_renamed_command_without_an_alias_fails`; `with_a_tag_a_renamed_action_without_an_alias_fails`;
  `with_a_tag_a_removed_output_field_needs_a_breaks_entry`; `an_alias_past_its_major_release_fails`.
- [ ] As `2026-11-23-arch-fin-commands.md` Task 1 item 4 specifies. `ALIAS_BEFORE_FIRST_RELEASE` stays until a
  tag exists; the gate switches itself.
- [ ] **Done when** the tests pass and the gate is in `pnpm gates`.

### Task 86: The packaged smoke and the desktop suite — M5 — Mac run

**Depends on:** 83, 84, and every Mac-run task. **Files:** `apps/desktop/e2e/`, `docs/reference/` run notes for
macOS.

- [ ] Failing test: `packaged_smoke` on the installed app (P9): first run, home, new project, import, preview,
  export, quit, with no process left.
- [ ] The Mac-run acceptance tests of Tasks 12 to 18a, 48, 69 to 73, 77, 79a, 81 and 82 run against the
  installed app, with the strict budget rows of Tasks 17, 28, 48, 56 and 69; the macOS permission-prompt row of
  pl §24.4 and the first-paint trace are run and recorded.
- [ ] **Done when** the suite passes on the packaged app.

### Task 86a: The translators' kit — M5

**Depends on:** 20, 68. **Files:** the build's artefact step, `scripts/build-translators-kit.mjs` and its test.

- [ ] Failing tests: `kit_has_a_screenshot_or_a_named_gap_for_every_key`;
  `kit_carries_every_description_and_argument_list`; `kit_names_no_path_inside_the_repository`.
- [ ] **Done when** the kit opens without the repository and a fixture locale made from it loads (Task 3's
  one-file test).

### Task 87: As built — M5

**Depends on:** all. **Files:** the spec (as-built notes), arch §17 (P5's correction, the stack as chosen), arch
§24 row 9, the handbook pages for running the client and the desktop app.

- [ ] Hand to sub-project 11 in writing: the Electron bump (P3), the first release tag (P10), the Windows and
  Linux apps (O17), translations (O18).
- [ ] **Done when** every "the plan settles" in the spec has its answer written beside it.

---

## Open points and who settles them

- **fc §5.4's questions** (spec §6.4, risk 6): P12.
- **The formatter** (X3): Task 3. **The docking library** (X4): Task 47's first step. **The updater's transport**
  (X5): Task 82's spike. **The front's cost** (risk 4): Task 17.
- **Input synthesis on macOS** for key and drag tests: the first steps of Tasks 71 and 72.

## Review record

One independent Fable review of draft 1 (2026-12-05) found 4 blockers and 22 further items; all are answered in
this draft.

- **Blockers:** the Media pane and a way to bring media in (Task 37); the project route, frame and stores M1's
  panes mount in (Task 23); rail entries resting on plugins that do not exist (P8, Tasks 59 to 61); the M1 run
  on a packaged app, which cannot carry the scripted provider (P9, Task 86).
- **Order:** a Shared files section; a `Depends on` line a task; M0's lanes re-ordered (the harness after the
  front; diagnostics ends at the journal); M1's stores and key dispatch moved into Task 23; read-only banners
  back in M1; 8H named; the palette's confirmation on `plugin.command.run`, so M2 waits on nothing.
- **Facts:** page-safe contracts are generated, not re-exported (Task 5); changes carry shifts (Tasks 6, 9);
  existing scanners extended to `.tsx` and the new packages (Task 2); files near the limit get new modules; the
  watchdog and sampler are 8K's (Task 73); the resolver test reworded and split (Tasks 16, 69).
- **Scope and rules:** the rename gate switches on the tag (P10); the stack table lost its unused drag packages
  and gained what tasks need; the error ledger no longer blocks other lanes; Mac-run tasks have a landing rule;
  the security-review list is longer.
- **Splits:** the front (15 to 17), the harness (19 to 21), the conversation (30, 31), docking (46, 47),
  surfaces (53 to 55), plugins (57, 58), the default pack and rail (59 to 61), settings (63 to 66), panels (69,
  70; 74, 75), other servers (77 to 80).
- **Not taken:** none.

A re-check of draft 2 by the same reviewer found one blocker and nine further items; all are answered in draft 3.

- **Blocker:** P8's rail browsers could not be drawn by content packs, which have no commands and no state. The
  browsers are host-drawn (Task 60), the packs only name them (Tasks 61, 61a), and P8 now asks the owner about
  the two entries with no browser kind and no content.
- **Order:** four Done-whens that needed a later task were moved (Tasks 38 → 44, 65 → 79, 66 → 80, 83 → 86);
  missing dependencies added; the feature stores moved to M0 (Task 22a).
- **Splits:** Tasks 12a, 18a, 33a, 37a, 61a, 79a, 86a.
- **Rules:** fc §5.4's questions are an owner decision (P12); Tasks 28 and 56 are Mac runs for their strict
  rows; Tasks 53, 67 and 80 joined the security list; the Shared files list is longer.
