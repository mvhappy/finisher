# Arch D49: the client contract gates before sub-project 9 — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run
> them and see them fail for the stated reason, then implement.**

*Written 2026-11-23 (CET) for the owner's architecture decision D49 of 2026-11-19 (Gitea #317,
blocked by #148). Read for it: arch spec `docs/specs/2026-11-01-finisher-architecture-design.md`
rows D39, D49, D50, §6.6, §24; control-plane spec §3.6, §9; media spec §4.1, §12; plans
`2026-11-15-sub-project-6f-preview.md` (Tasks 11, 13, 16, 20, 23), `2026-11-19-arch-client-contract.md`
(#299, #318, #320), `2026-11-19-arch-schema9.md` (branch `arch-d40-schema9`: step classes, Tasks
1–3) and `2026-11-21-arch-test-infra.md` (Task 2, fresh binaries). The D50 residuals are in
`2026-11-23-arch-client-additions.md`.*

## Scope

Two runs that must pass before sub-project 9 starts, and the machinery that keeps them honest.

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #317 | D49 | `arch-317-ws-client` | code: the browser's RPC client over the wire `fin` speaks |
| 2 | #317 | D49 | `arch-317-client-path` | test: the headless client-path run, stage 1 (plan hash) |
| 3 | #317 | D49 | `arch-317-client-path-frame` | test: stage 2, a composited preview frame (after 6F Task 16) |
| 4 | #317 | D49, D39 | `arch-317-skew-next` | code (test-only feature): a server one synthetic step ahead |
| 5 | #317 | D49, D39 | `arch-317-skew-pin` | tooling: the pinned N−1 client build and its gate |
| 6 | #317 | D49, D39 | `arch-317-skew-rows` | test: the skew rows, additive and breaking |
| 7 | #317 | D49 | `arch-317-gates` | CI, static gate, specs |

Not here: pending ops, presence and `ClientContext` delivery (the D50 plan; each adds its own row
to Task 2's spec file when it lands). The remaining 6F tasks (#148) are 6F's.

**What exists today (verified).**
- The client's copy of a branch: `fin-wasm` `Session` (`crates/fin-wasm/src/core/session.rs:92`
  `from_snapshot`, `:118` `apply`; bindings in `src/bindings/session.rs`), kept current by
  `PreviewSession` (`packages/preview/src/session/snapshot.ts:122`) through the `PreviewRpc`
  interface (`packages/preview/src/session/rpc.ts:40`). Tests bring a fake
  (`packages/preview/test/support/fake-rpc.ts`).
- The harness: `packages/preview/harness/{fixtures.ts, harness.ts, specs/smoke.spec.ts}` starts
  `finisherd --preview-harness <dist>` (`apps/finisherd/src/http/harness.ts`) and mints tickets
  (`fixtures.ts` `RunningHarness.ticket`).
- **No RPC client runs in a browser.** `packages/preview` holds none (`rpc.ts:2-5`: "the test
  harness passes an Effect RPC client over `ws`", never written); the only WebSocket clients are
  Node test helpers (`apps/finisherd/test/support/ws-client.ts`, `scripts/e2e/device-lib.mjs:173-220`).
  `fin` (Rust) is the one real caller, pinned by `crates/fin/tests/rpc_contract.rs` against
  `crates/fin/tests/fixtures/rpc/*.ndjson`.
- Skew today: `SCHEMA_VERSION` is 8 (`crates/fin-core/src/model/mod.rs:44`); the step tables carry
  no class; a client's snapshot above its version fails in its own `upcast_snapshot`
  (`core/session.rs:100`); `PreviewSession` retries only the codes of `RETRYABLE`
  (`snapshot.ts:78`), so `NEWER_FORMAT` is final. Nothing tests any of it across two builds.

## Global constraints

- `AGENTS.md`. Shell commands with `rtk`. Non-test sources ≤ 600 lines, tests ≤ 1,500.
- One `CARGO_TARGET_DIR` per worktree, outside the checkout. Tasks 4 and 5 build second trees:
  each into its **own subdirectory of that target dir** (`<target>/skew-next/`,
  `<target>/skew-client/<commit>/`), never the default profile dirs (a stale-binary hazard,
  test-infra plan Task 2). Check `df -h` before either build (25 GB floor); both are removed by
  the worktree's clean-up.
- No committed binaries: an N−1 build is rebuilt from its pinned commit, never checked in.
- Playwright and Chromium are test tooling (6F Decision 24); no new npm dependency in this plan.
  If one turns out to be needed: `rtk pnpm check:dep-age` first.
- GitHub Actions pinned to commit SHAs (`scripts/check-action-pins.mjs`).
- Parked files (client-contract plan): `apps/finisherd/src/handlers.ts` (596 lines),
  `packages/contracts/src/{index,rpc}.ts`, `crates/fin/tests/rpc_contract.rs` and the captured RPC
  fixtures are **not edited** by this plan.

## Review batches

- **Batch 1 (Tasks 1–2):** the wire client and the stage-1 run. Can start now. Ends with a Codex
  review of both branches.
- **Batch 2 (Tasks 4–6):** skew. Task 4 after schema-9 plan Tasks 1–3 land; Task 5 any time after
  Task 2; Task 6 after both. Ends with a Codex review.
- **Batch 3 (Tasks 3, 7):** the composited frame (after 6F Tasks 9 and 16) and the gate wiring
  (after 6F Task 23). Ends with a Codex review; #317 closes with the merge of Task 7.

Each task is its own branch from `sp4c-edit-breadth`, landed before the next of its batch starts.

---

## Task 1 (#317, arch D49): the browser's RPC client

**Problem.** D49's run must drive "the real client path", and there is no client: `PreviewRpc`
is an interface (`packages/preview/src/session/rpc.ts:40-49`) with a fake behind it. The build
has no bundler and no bare specifiers (6F Decision 30, `scripts/build-preview.mjs:1-5`), and
`rpc.ts` loads nothing of Effect, so Effect's `RpcClient` cannot be imported by the page as it is.

**Files.** New `packages/preview/src/rpc/{wire.ts, ws-client.ts}`,
`packages/preview/test/{wire.test.ts, ws-client.test.ts}`,
`packages/preview/test/support/ws-server.ts`. Modify `packages/preview/src/index.ts` (two export
lines), `packages/preview/src/session/rpc.ts` (the header comment; `PreviewRpc` gains
`txCommit`, `projectOpen`, `projectCreate`, `patchesSubscribe` as optional-free members of a new
wider interface `ClientRpc extends PreviewRpc`, so `PreviewSession`'s `Pick` is unchanged).

### Open design points (recommendation first)

1. **Which client.** (a) *Recommended:* a small client in `@finisher/preview` that speaks the
   wire directly (request, `Chunk`, `Ack`, `Exit` frames, as `fin` does in Rust and
   `device-lib.mjs:173-220` does in Node), typed by `@finisher/contracts` types only. It is what
   sub-project 9 ships, so the gate proves the shipped path. (b) Effect's `RpcClient` with
   `FinRpcs`, bundled for the page: the gate would then prove a bundle no other code uses, and
   6F Decision 30 would need a bundler. (c) A harness-only client: the gate proves test code.
   - Decided (design review, 2026-11-23): (a). The wire is already a contract with a second
     implementation (`fin`) and captured fixtures; a third reader of the same fixtures is cheap
     and keeps the page free of Effect.
2. **Conformance.** The client's encoder and decoder are tested against the frames `fin` is
   tested against: `wire.test.ts` reads `crates/fin/tests/fixtures/rpc/*.request.ndjson` and
   `*.response.ndjson` (read-only) and checks byte-equal requests for `server.hello`,
   `ops.subscribe` and the stale-subscribe error, and decoded answers.
   - Decided (design review, 2026-11-23): as written; a fixture the client cannot produce
     byte-equal (key order) is compared as parsed JSON, and the test says which.
3. **Connection.** One WebSocket to `/rpc` offering one `finisher.v<n>` per version of
   `{PROTOCOL_MIN..PROTOCOL_VERSION}` and `finisher.ticket.<ticket>` (the upgrade picks the
   highest, client-contract plan D-5). A refused upgrade (426) is read as
   `PROTOCOL_MISMATCH {serverRange, clientRange}` from its body. After a close the client opens
   a new socket (a new ticket) on the next call and never replays a call or a stream:
   `PreviewSession` already owns re-snapshot and backoff (`snapshot.ts:72-78`).
   - Decided (design review, 2026-11-23): as written. The ticket comes from the embedder
     (`ticket: () => Promise<string>`): the page never holds a credential.
4. **Streams.** `opsSubscribe` and `patchesSubscribe` are `AsyncIterable`s that acknowledge each
   chunk after the consumer took it (back-pressure reaches the server), end normally on a clean
   `Exit`, throw the `FinErrorLike` of a failed one, and stop on `signal`.
5. **Unknown members (arch D39).** A frame of an unknown `_tag` is skipped and counted
   (`stats().skipped`); an unknown field is ignored.

### Steps

- [ ] **1.1 Failing tests.** `wire.test.ts`: `hello_request_matches_fixture`,
  `subscribe_request_matches_fixture`, `stale_subscribe_error_decodes`, `unknown_frame_skipped`.
  `ws-client.test.ts` (against `test/support/ws-server.ts`, a scripted `ws` server; `ws` is
  resolved from `apps/finisherd` as `device-lib.mjs:15` does): `offers_each_protocol_version`,
  `refused_upgrade_is_protocol_mismatch`, `stream_acks_after_consumer`,
  `stream_error_exit_throws_fin_error`, `abort_ends_stream`, `socket_close_is_transport_error`.
  Run `rtk pnpm --filter @finisher/preview test` → FAIL: the modules do not exist.
- [ ] **1.2 Implement** `wire.ts` (pure encode and decode) and `ws-client.ts`
  (`connect({url, ticket, WebSocket?}) → ClientRpc`); tests pass.
- [ ] **1.3 Spec.** Media spec §12 "Test harness" bullet and control-plane §3.6:
  "Design (2026-11-23, #317): the browser client is `@finisher/preview`'s own wire client
  (`rpc/ws-client.ts`), tested against the RPC fixtures `fin` is tested against; Effect is not
  loaded by a page."
- [ ] **1.4 Verify.** `rtk pnpm --filter @finisher/preview test`, `rtk pnpm test`,
  `rtk pnpm gates`. **Commit** `feat(preview): the browser's RPC client over the wire fin speaks (#317)`.

## Task 2 (#317, arch D49): the headless client-path run, stage 1

**Problem.** Nothing connects a browser to a server and edits: the harness's only spec is
`specs/smoke.spec.ts`; `fixtures.ts:5-6` says the fixture project "is added by the first spec
that reads one". D49's five steps (connect, open, subscribe, edit, preview frame) have never run
together outside `fin`.

**Depends on:** Task 1. 6F Tasks 4, 11, 20 (landed, `7b9cdfade`).

**Files.** New `packages/preview/harness/client-path.ts` (the page side, namespace
`window.__harness.clientPath`), `packages/preview/harness/specs/client-path.spec.ts`,
`packages/preview/harness/project.ts` (the fixture project, by RPC). Modify
`packages/preview/harness/harness.ts` (registers the namespace: `Harness` gains `clientPath`),
`packages/preview/harness/fixtures.ts` (`RunningHarness.fin(args)`: runs the freshly built `fin`
against this server; binary resolved as the test-infra plan Task 2 resolves it),
`scripts/build-preview.mjs` only if `client-path.ts` is not picked up by the harness build as is.

### Open design points (recommendation first)

1. **Where the run lives.** (a) *Recommended:* a harness spec (it needs a browser), run by
   `pnpm --filter @finisher/preview harness`; (b) a `pnpm e2e` scenario (`scripts/e2e.mjs`),
   which 6F Task 23 already plans for `preview` and which skips without Chromium.
   - Decided (design review, 2026-11-23): (a). Task 7 makes it a gate; 6F Task 23's scenario
     stays about playback.
2. **What is checked at each step.** One spec, steps in order, each a named `test.step`:
   - `connect`: a ticketed socket; `server.hello` answers a `protocolVersion` in the client's
     range and `capabilities` names `patches.subscribe` and `project.list`.
   - `open`: `project.create` without a folder (#318) then `project.open` by id; `project.list`
     shows it.
   - `subscribe`: `PreviewSession.start` with the wasm `Session.fromSnapshot`; `ready`
     resolves; `patchesSubscribe` is opened beside it from the same rev and generation.
   - `edit`: the page commits three txs through `ClientRpc.txCommit` (an `asset.add` of a
     generated clip registered by the fixture, an `item.insert`, an `item.trim`), each with a
     `$placeholder` id and `baseRev` the session's rev. Each comes back on `ops.subscribe` and
     is applied by the wasm core (`applied` events at `rev + 1`); the patch stream names the same
     item in an upsert at the same rev. A fourth edit is made by `fin` (another writer) and
     arrives the same way.
   - `state`: the session's `stateHash()` equals that of a fresh `Session.fromSnapshot` of a
     second `snapshot.get` (replay equals snapshot; no RPC exposes a head hash,
     `core/session.rs:196-199` `state_hash`).
   - `frame` (stage 1): `Session.frameHash(timeline, t)` (`plan_hash`, `core/session.rs:192`)
     at three times equals the server's plan for the same times: the per-frame `plan` that
     `media.previewFrames` answers (`packages/contracts/src/media.ts:255`). Stage 2 (Task 3)
     adds a drawn frame.
   - `resync`: the spec closes the socket under the session, then `fin undo` and one more
     `fin` edit are committed; the session takes a new snapshot (`snapshot` event,
     `reason: "reconnect"`), follows again, and its hash equals the head's. (A rewind cannot be
     asked for by any command; `HISTORY_REWOUND` stays covered by
     `packages/preview/test/snapshot.test.ts`.)
   - `close`: no page error, no `unhandledrejection`, `stats().skipped === 0`.
   - Decided (design review, 2026-11-23): as written. A step that cannot run where the spec
     runs fails; nothing in this spec skips.
3. **Shells.** Chromium (headless, SwiftShader) is the gate; the two Electron projects of
   `playwright.config.ts` run the same spec and are reported, required from Task 7 on.

### Steps

- [ ] **2.1 Failing test.** `client-path.spec.ts` with the eight steps → FAIL at `connect`
  (`window.__harness.clientPath` is undefined). Command:
  `rtk pnpm --filter @finisher/preview harness -- client-path`.
- [ ] **2.2 Implement** `project.ts`, `client-path.ts`, `fixtures.ts` `fin`; pass step by step.
- [ ] **2.3 Mutation check (recorded in the handoff, not committed).** Break one thing per step
  and see that step fail: offer only `finisher.v1`; open an unknown id; subscribe with a wrong
  generation; drop one committed record in the page; compare against another time's plan; never
  reopen the socket.
- [ ] **2.4 Spec.** `packages/preview/harness/README.md`: the client-path run and how to run it.
  Media spec §12 and control-plane §9 D49 bullets: "Design (2026-11-23, #317): the client-path
  run is the harness spec `client-path.spec.ts`: connect, open by id, subscribe (ops and
  patches), three own edits and one by `fin`, state equal to a fresh snapshot, frame plans equal
  to the server's, a dropped socket survived. Stage 2 draws the frame."
- [ ] **2.5 Verify.** `rtk pnpm --filter @finisher/preview harness -- client-path` three times
  in a row and once under load (`stress`, test-infra plan's rule); `rtk pnpm test`;
  `rtk pnpm gates`. **Commit** `test(preview): the headless client-path run (#317, arch D49)`.

## Task 3 (#317, arch D49): stage 2, a composited preview frame

**Problem.** A plan hash proves evaluation, not a picture. The player (`packages/preview/src/player.ts`)
does not exist yet: 6F Task 16, on 6F Tasks 8–9 and 13.

**Depends on:** 6F Tasks 9, 13, 16 (Batch C and D of #148), Task 2.

**Files.** Modify `packages/preview/harness/client-path.ts` and `specs/client-path.spec.ts`.

- Decided (design review, 2026-11-23): the `frame` step mounts the player on the session of the
  run, seeks to the three times, and compares what 6F Task 23 compares (the frame id of
  `fin look` at that time) plus T0 parity where the 6F parity suite (Task 21) has landed. After
  the `edit` step's trim the frame at the trimmed time differs from the one before it (the edit
  reached the picture). The plan-hash check stays as the first half of the step.

- [ ] **3.1 Failing test:** the `frame` step's new half → FAIL (no canvas output). **3.2**
  implement. **3.3 Spec:** the Task 2 notes gain "a drawn frame equal to `fin look`'s".
  **3.4 Verify:** as 2.5. **Commit** `test(preview): the client-path run draws its frame (#317)`.

## Task 4 (#317, arch D49, D39): a server one synthetic step ahead

**Problem.** D39 has two classes of step, and D49's skew test must cover both. The one real step
in sight (8 → 9) is breaking, and no additive step exists (schema-9 plan Task 1 point 3). The
schema-9 plan tests tolerance with hand-made future records inside `fin-core` and `fin-store`
(its steps 3.1–3.5); nothing runs a **server** that writes them, so no client has ever met one.

**Depends on:** schema-9 plan Tasks 1–3 (`StepClass`, `MIN_READER_SCHEMA`, floors on records and
snapshots, the tolerant read, `crates/fin-wasm` on the same path).

**Files.** `crates/fin-core/Cargo.toml` (features `test-skew-additive`, `test-skew-breaking`),
`crates/fin-core/src/model/mod.rs` (`SCHEMA_VERSION` one higher under either feature),
`crates/fin-core/src/upgrade/steps.rs` (new in the schema-9 plan: one more row under either
feature, `Additive` or `Breaking`), new `crates/fin-core/src/ops/skew_probe.rs` (one op module,
compiled only under the features), `crates/fin-node/Cargo.toml` (forwards the two features),
new `scripts/build-skew-next.mjs` and `scripts/build-skew-next.test.mjs`,
new `scripts/check-skew-features.mjs` (a gate).

### Open design points (recommendation first)

1. **How a newer writer exists.** (a) *Recommended:* test-only features that make the build one
   model step newer: the real step table, the real floors, a real server. (b) Foreign segments
   with future records dropped into the project folder: the server is then itself a partial
   reader and read-only, so "an older client may write while it understood everything" cannot
   be tested, and it depends on the U2 layout. (c) Mocks of the RPC answers: tests the test.
   - Decided (design review, 2026-11-23): (a).
2. **What the synthetic step contains.** Under `test-skew-additive`: a new op `skew.probe`
   that writes only a new optional project member `skewProbe` (absent at its default), and a
   new enum member nobody writes by default; the step row is `Additive` with identity upcasts.
   Under `test-skew-breaking`: the same version with a `Breaking` row, so the floor is the new
   version. Both satisfy the schema-9 plan's checkable rule (its Task 1 point 2).
   - Decided (design review, 2026-11-23): as written. `skew_probe.rs` is one module in
     `fin-core` (the `AGENTS.md` op rule holds); it is absent from the generated schema and TS
     types, which are generated without the features.
3. **Keeping it out of every shipped build.** A gate (`check-skew-features.mjs`) fails when
   any manifest, script or workflow names either feature outside `scripts/build-skew-next.mjs`,
   `crates/fin-core`, `crates/fin-node/Cargo.toml` and the skew specs; and `fin-core` refuses to
   compile with both features at once.
   - Decided (design review, 2026-11-23): as written; no runtime switch exists.
4. **The build.** `scripts/build-skew-next.mjs --class additive|breaking` builds `fin-node` (and
   the workers the server needs) with the feature into `<target>/skew-next/<class>/` and prints
   the directory of the addon; the harness starts `finisherd` with `FIN_NODE_BINARY_DIR` set to it
   (`packages/fin-node/native.js:11`). Nothing in the default profile dirs
   changes.

### Steps

- [ ] **4.1 Failing tests.** `crates/fin-core`: with `--features test-skew-additive`,
  `upgrade::steps` tests `skew_row_is_additive_and_floor_stays` and
  `skew_probe_writes_only_its_member`; with `test-skew-breaking`, `skew_row_raises_floor`;
  `build-skew-next.test.mjs` `refuses_default_target_dirs`, `refuses_both_classes`;
  `check-skew-features` self-test `feature_named_elsewhere_fails`. Run
  `rtk cargo test -p fin-core --features test-skew-additive upgrade` → FAIL: unknown feature.
- [ ] **4.2 Implement**; `rtk cargo test -p fin-core` (no feature) shows no golden change and
  `rtk pnpm gates` passes (`check-generated-types.mjs` unchanged).
- [ ] **4.3 Spec.** Sub-project 4 spec §4.9.5 (beside the schema-9 plan's class rule):
  "Design (2026-11-23, #317): two test-only features of `fin-core` make a build one synthetic
  model step newer, additive or breaking; a gate keeps them out of shipped builds."
- [ ] **4.4 Verify.** `rtk cargo test -p fin-core`, the two feature runs, `rtk pnpm test:gates`,
  `rtk pnpm gates`. **Commit** `test(fin-core): a synthetic next model step, additive or breaking, for skew runs (#317)`.

## Task 5 (#317, arch D49): the pinned N−1 client build

**Problem.** "A client one schema version behind" has no artefact. Nothing is published (every
package is `private`, `0.0.0`: `packages/preview/package.json`), so there is no older package
to pin; a client built from today's tree with a lowered constant shares every new line of code
and is not an older client.

**Files.** New `third_party/skew-client.json` (the pin), `scripts/build-skew-client.mjs`,
`scripts/build-skew-client.test.mjs`, `scripts/check-skew-pin.mjs` (a gate, registered in
`scripts/gates.mjs`).

### Open design points (recommendation first)

1. **What N−1 is.** (a) *Recommended:* a build of the client (`scripts/build-wasm.mjs` and
   `scripts/build-preview.mjs`) from a **pinned commit of this repository** whose
   `SCHEMA_VERSION` is one below the tree's. (b) A pinned older package: none exists. (c) A
   downgraded step table in today's tree: not older code.
   - Decided (design review, 2026-11-23): (a). The pin is
     `{commit, schemaVersion, firstClientSchema, distSha256?}`: `commit` is the last commit of
     the integration branch at `schemaVersion` that contains Task 2's `clientPath` namespace.
2. **Before an N−1 client exists.** The client path first exists at the schema Task 2 lands
   on. If that is already the tree's schema, there is no older client to build.
   - Decided (design review, 2026-11-23): then `commit` is `null` and `firstClientSchema` equals
     `schemaVersion`; row S1 of Task 6 reports "no N−1 client yet" and only then may be absent.
     `check-skew-pin.mjs` fails when: `SCHEMA_VERSION` (read from
     `packages/core-types/schema/fin-core.schema.json` `x-schemaVersion`) is more than one above
     `pin.schemaVersion`; it is one above and `commit` is `null`; `commit` is not an ancestor of
     `HEAD`; or the schema file at `commit` does not say `pin.schemaVersion`. So a model bump
     cannot merge without moving the pin to the last commit before it. *Sequencing note:* if
     Task 2 lands before the schema-9 step merges, S1 is real from the first day (schema 8
     against 9, breaking).
3. **How it is built.** `git worktree add --detach <target>/skew-client/<commit>/src <commit>`,
   `pnpm install --frozen-lockfile --offline` there, its own `CARGO_TARGET_DIR`
   (`<target>/skew-client/<commit>/target`), then that tree's two build scripts; the result is
   `<…>/src/packages/preview/dist`, cached by commit (a second run only checks it). The script
   removes the worktree registration on failure and has `--clean`.
   - Decided (design review, 2026-11-23): as written. CI fetches the pinned commit explicitly
     (a shallow clone does not have it). `distSha256` is recorded when wasm builds are
     reproducible on the CI image, else omitted (not asserted across hosts).

### Steps

- [ ] **5.1 Failing tests.** `build-skew-client.test.mjs`: `null_pin_builds_nothing`,
  `builds_into_target_subdir_only`, `second_run_reuses_cache`, `failed_build_leaves_no_worktree`
  (a temp repository with two commits and a stub build script). `check-skew-pin` tests:
  `two_steps_behind_fails`, `one_step_with_null_commit_fails`, `non_ancestor_fails`,
  `schema_at_commit_mismatch_fails`. Run `rtk pnpm test:gates` → FAIL: files missing.
- [ ] **5.2 Implement**; write the first pin (see point 2).
- [ ] **5.3 Spec.** Arch §24 D49 paragraph: "Design (2026-11-23, #317): the N−1 client is a
  build of a pinned commit (`third_party/skew-client.json`); a gate fails a model bump that does
  not move the pin."
- [ ] **5.4 Verify.** `rtk pnpm test:gates`, `rtk pnpm gates`. **Commit**
  `test(skew): the pinned N-1 client build and its pin gate (#317)`.

## Task 6 (#317, arch D49, D39): the skew rows

**Problem.** No test runs two builds against each other. What an older client shows is whatever
falls out: a retry loop, "damaged history", or the right "update needed".

**Depends on:** Tasks 2, 4, 5; schema-9 plan Tasks 1–3.

**Files.** New `packages/preview/harness/specs/skew.spec.ts`,
`packages/preview/harness/skew.ts` (starts the harness with another dist or another addon).
Modify `packages/preview/harness/fixtures.ts` (`startHarness({dist?, binaryDir?})`; today the dist is fixed
and the server's environment is the runner's, `fixtures.ts`), `packages/preview/harness/client-path.ts` (a `probe()` that
reports what the client ended with: last event, error code and details, frames drawn).

### The rows

| Row | Client | Server | Class | Must hold |
|---|---|---|---|---|
| S1 | pinned N−1 dist (Task 5) | this tree | the real last step's (read from the schema file's `x-minReaderSchema`, schema-9 plan Task 1) | the expectations of that class, below |
| S2 | this tree | `skew-next` additive (Task 4) | additive | see below |
| S3 | this tree | `skew-next` breaking (Task 4) | breaking | see below |
| S4 | this tree, offering only `finisher.v<PROTOCOL_VERSION+1>` | this tree | protocol | the upgrade is refused 426; the client reports `PROTOCOL_MISMATCH` naming both ranges |

**Additive expectations.** The older client connects, opens and subscribes. Records the newer
server writes that use nothing new replay in full; the client commits an edit at its own schema
version and it is accepted (owner decision 2026-11-23 on #298). After a `skew.probe` commit (the
spec asks the server's `fin` for it) the client still follows and draws frames, its state is
`Partial` from that record, and its next commit is refused `NEWER_FORMAT {class: "additive"}`
by its own core before anything is sent. Never: `REPLAY_FAILED`, `INVALID_FORMAT`, a re-snapshot
loop (`snapshot` events ≤ 1 after the first).

**Breaking expectations.** The older client's first read ends with `NEWER_FORMAT` naming both
versions (from its own core, `core/session.rs:100`), `PreviewSession` reports it once as a final
`error` event (`snapshot.ts:78`, `:120`) and `snapshot.get` is called once; a commit it sends is
refused `SCHEMA_VERSION` naming both. The server is unharmed: head rev unchanged,
`project.verify` ok, no journal event of a damage kind. A current client opened afterwards on the
same project works.

### Open design points (recommendation first)

1. **A frozen client's wording.** S1 runs code that can no longer be changed.
   - Decided (design review, 2026-11-23): S1 asserts codes and behaviour (one final error, no
     loop, no damage code, server unharmed), never message text or detail keys newer than the
     pin; S2 and S3 assert the full details (`class`, both versions).
2. **Should the hello name the server's model schema, so a client knows before reading?**
   (a) *Recommended:* no: the floor is per record and snapshot (schema-9 plan Task 1 point 4),
   so only the data can say; the client's own core answers at the first read. (b) An optional
   `modelSchema {version, minReader}` in `ServerHelloSuccess`: a hint that can disagree with the
   project's data, on a parked contract file.
   - Decided (design review, 2026-11-23): (a).
3. **Skew in the other direction** (a client one step ahead of the server): out of D49's
   wording; recorded as a follow-up issue when Task 6 lands, not built here.

### Steps

- [ ] **6.1 Failing tests.** `skew.spec.ts` `s1_real_previous_client`, `s2_additive_keeps_working`,
  `s2_partial_after_unknown_op`, `s3_breaking_is_update_needed_once`, `s3_server_unharmed`,
  `s4_protocol_outside_range` → FAIL: `startHarness` takes no dist or binary directory. Command:
  `rtk pnpm --filter @finisher/preview harness -- skew`.
- [ ] **6.2 Implement** `skew.ts` and the fixture options; make the rows pass. A row that
  exposes a client or server defect is fixed in its own commit on this branch when it is in
  `packages/preview` or `crates/fin-wasm`, else filed as an issue that blocks #317.
- [ ] **6.3 Spec.** Media spec §12 and control-plane §9 D49 bullets: "Design (2026-11-23, #317):
  the skew test is four rows: the pinned N−1 client against this tree, this tree against a server
  one synthetic step ahead (additive, breaking), and a client outside the protocol range. An
  older client is never told its history is damaged."
- [ ] **6.4 Verify.** The command of 6.1 twice; `rtk pnpm test`; `rtk pnpm gates`. **Commit**
  `test(preview): the skew rows, additive and breaking (#317, arch D49)`.

## Task 7 (#317, arch D49): both runs are gates

**Problem.** A harness spec that nothing requires is not a gate: browser rows skip without
Chromium unless `FIN_REQUIRE_BROWSER=1` (6F Task 23), and `scripts/gates.mjs` cannot start one.

**Depends on:** Tasks 2, 3, 6; 6F Task 23 (the Linux CI job that installs the pinned Chromium).

**Files.** `.github/workflows/ci.yml` (the 6F browser job runs `client-path` and `skew` with
`FIN_REQUIRE_BROWSER=1` and `FIN_REQUIRE_BROWSER_GPU=1`; a step fetches the pinned commit and
runs `build-skew-client.mjs` and `build-skew-next.mjs`, cached by commit and by `Cargo.lock`),
new `scripts/check-client-gates.mjs` and its test (registered in `scripts/gates.mjs`; extends
what `scripts/check-ci-tests.mjs` checks), `docs/specs` notes.

- Decided (design review, 2026-11-23): the static gate fails when either spec file is missing,
  contains `test.skip`, `test.fixme` or `.only`, lacks a row of Task 6's table or a step of
  Task 2's list (matched by name), or when no workflow job runs both with the two `REQUIRE`
  variables. The specs run on every push to the integration branch and every pull request, not
  nightly. Electron rows are required in the same job from this task on.

- [ ] **7.1 Failing test:** `check-client-gates.test.mjs` `skipped_row_fails`,
  `missing_step_fails`, `workflow_without_require_fails` → FAIL. **7.2** implement, wire CI.
- [ ] **7.3 Spec.** Arch §24 D49 paragraph, control-plane §9 and §11, media §12, §21: "Built
  (2026-11-23, #317)" with the two spec files and the gate; media spec §12 line on where the
  design lives corrected (Spec corrections 1).
- [ ] **7.4 Verify.** `rtk pnpm test:gates`, `rtk pnpm gates`, the CI job green on the branch.
  **Commit** `ci: the client-path and skew runs are gates (#317, arch D49)`. Close #317 citing
  the merge commit.

---

## File ownership

| Task | Creates | Edits |
|---|---|---|
| 1 | `packages/preview/src/rpc/*`, `test/{wire,ws-client}.test.ts`, `test/support/ws-server.ts` | `packages/preview/src/{index.ts, session/rpc.ts}` |
| 2 | `packages/preview/harness/{client-path.ts, project.ts, specs/client-path.spec.ts}` | `harness/{harness.ts, fixtures.ts, README.md}` |
| 3 | — | `harness/{client-path.ts, specs/client-path.spec.ts}` |
| 4 | `crates/fin-core/src/ops/skew_probe.rs`, `scripts/{build-skew-next,check-skew-features}.mjs` (+ tests) | `crates/fin-core/{Cargo.toml, src/model/mod.rs, src/upgrade/steps.rs, src/ops/mod.rs}`, `crates/fin-node/Cargo.toml`, `scripts/gates.mjs` |
| 5 | `third_party/skew-client.json`, `scripts/{build-skew-client,check-skew-pin}.mjs` (+ tests) | `scripts/gates.mjs` |
| 6 | `harness/{skew.ts, specs/skew.spec.ts}` | `harness/{fixtures.ts, client-path.ts}` |
| 7 | `scripts/check-client-gates.mjs` (+ test) | `.github/workflows/ci.yml`, `scripts/gates.mjs` |

## Collisions

- **6F remaining tasks (#148).** `packages/preview/harness/fixtures.ts` is also edited by 6F
  Task 13 (the fixture project) and `harness.ts` by every 6F harness task (namespaces). Task 2
  adds its own namespace file and one registration line; whoever lands second merges the
  registration. Task 2's `project.ts` is the RPC-made project; if 6F Task 13 lands first, reuse
  its generator and drop the duplicate.
- **A1 schema 9 (`arch-d40-schema9`).** Task 4 edits `upgrade/steps.rs` (created there) and
  `model/mod.rs` `SCHEMA_VERSION`: strictly after that branch merges. Task 6's expectations use
  its error details.
- **`2026-11-23-arch-client-additions.md`.** Its pending-op and presence tasks edit
  `packages/preview/src/session/rpc.ts` and `harness/client-path.ts` (their gate rows). Order:
  this plan's Tasks 1–2 first; they then add rows.
- **`2026-11-23-arch-registries.md` (#230).** If gates become per-feature registrations,
  Tasks 4, 5 and 7 register their checks that way instead of editing `scripts/gates.mjs`.
- **`2026-11-23-arch-vocabularies.md` (D47).** A real additive step (a `masks` list, generator
  items) moves the pin (Task 5) and makes S1 additive; nothing else changes.
- **`2026-11-23-arch-errors.md` (D51).** If `NEWER_FORMAT`, `SCHEMA_VERSION` and
  `PROTOCOL_MISMATCH` details move into the generated catalogue, Task 6 asserts the catalogue's
  types.
- **`audio-master`, `sp6b2-w`** edit `.github/workflows/{ci,nightly}.yml`; `sp6b2-c-fix` edits
  `scripts/e2e.mjs` (not touched here). Task 7 rebases on whatever has landed.
- **`svg-fonts`** edits `crates/fin-wasm/src/core/rasters.rs` only: no overlap.
- **`2026-11-23-arch-seen-rev.md` (D41).** Its Task 1 adds `Tx.seenRev`; the txs Task 2's page
  commits may omit it (optional). No shared file.
- No overlap with P4 plugins, P3b sandbox rows, 7G, 7H, 7E-2, W1, M1 (checked by
  `git diff --name-only` of each branch against the integration branch).

## Dependencies

- **Can start now:** Task 1, Task 2 (stage 1), Task 5.
- **After schema-9 plan Tasks 1–3 land:** Task 4, then Task 6.
- **After 6F Tasks 9, 13, 16:** Task 3. **After 6F Task 23:** Task 7. #317 stays blocked by
  #148 for these two only.
- Test-infra plan Task 2 (`apps/finisherd/test/support/fresh-bins.ts`, landed): the `fin` binary
  Task 2 runs is resolved as it resolves it.

## Spec corrections

1. **Media spec §12, the arch D49 bullet:** "Design: where each run lives … in the 6F plan."
   The 6F plan has no such task, and arch §24 says "in the plan that precedes sub-project 9".
   Proposed: "… in `docs/superpowers/plans/2026-11-23-arch-client-gates.md`."
2. **Arch §21 (product plumbing), the "Updates" row** ("protocol version and capabilities prevent mismatches"): since
   the client-contract plan's D-1 only a breaking *protocol* step moves the protocol number, so a
   model-schema mismatch is not caught there. Proposed addition: "a model-schema mismatch is
   answered per project by the reader's own core (`NEWER_FORMAT`, arch D39)."
3. **`packages/preview/src/session/rpc.ts:2-5`** (code comment, corrected by Task 1): the
   harness does not pass an Effect RPC client; the package ships its own.

## Owner questions

1. **From when do the two runs block merges?**
   1. From the day Task 7 lands: required checks on the integration branch.
   2. Only before sub-project 9 starts: run on every push, reported, required later.
   *Recommended: 1.* A gate that is only reported is red by the time it is needed.
2. **S1 without an N−1 client.** If schema 9 merges before Task 2, the first real N−1 row comes
   only with the step to 10 (S2 and S3 cover both classes synthetically meanwhile).
   1. Accept that.
   2. Hold the schema-9 step's merge until Task 2 is in, so the 8-against-9 row exists.
   *Recommended: 1.* The synthetic rows test the same code paths; holding A1 costs more than the
   row gives.
