# Arch stream A: the client contract — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking.

*Written 2026-11-19 (CET) for the owner's architecture decisions of 2026-11-19 (arch D39, D50).
One task per Gitea issue, worked in this order, each on its own branch from the integration
branch `sp4c-edit-breadth` and landed before the next starts: #299 (D39), #318, #320, #319
(D50). Read for it: arch spec §2 rows D39 and D50, §6.6, §16, §17; control-plane spec
`docs/specs/2026-11-07-sub-project-5-control-plane-design.md` §3.6, §4.2, §9, §11 (Decision 20).*

**Parked work.** Branches the owner continues elsewhere touch `apps/finisherd/src/handlers.ts`,
`packages/contracts/src/{index,rpc}.ts`, `crates/fin/tests/rpc_contract.rs` and the captured
RPC fixtures (`crates/fin/tests/fixtures/rpc/*.response.ndjson`). Edits there stay the smallest
additive ones; a task says so where it makes one.

## Task 1 (#299, arch D39): the client's protocol range in the hello; readers skip unknown stream members

**Today.** `server.hello` carries nothing from the client and answers one `protocolVersion`
(`PROTOCOL_VERSION`, 2, `packages/contracts/src/index.ts`). `fin` refuses any answer but exactly
2 (`crates/fin/src/auth.rs` `handshake`, `PROTOCOL_MISMATCH`, exit 6, before the proof). A
WebSocket client offers one subprotocol `finisher.v2`; the upgrade (`apps/finisherd/src/upgrade.ts`)
and the plain-HTTP front (`http/front.ts`, `upgrade.ts` `plain`) answer 426 with
`{protocol: {min: 2, max: 2}}` built from `PROTOCOL_VERSION` twice, while `env.describe` and
`/.well-known/finisher` advertise `{min: PROTOCOL_MIN, max: PROTOCOL_VERSION}` with
`PROTOCOL_MIN` private to `env/descriptor.ts`. Stream readers in this repository: `fin`
(`jobs.watch` in `commands/render_follow.rs`, which shows any `type` but `progress` as a state
change) and the console (`agent.watch` in `agent/console.ts`, `auth.pair.pending` in
`console/commands/pair.ts`), both reading raw JSON.

**Goal.** A client states `{min, max}` in its hello and on the WebSocket; the server picks a
version both speak or refuses with an "update needed" answer naming both ranges; every stream
reader here skips a union or enum member it does not know, with a test each.

### Open design points (recommendations; decided by the design review)

- **D-1 Additive changes and the protocol number.** (a) Any wire change bumps it; (b) only a
  breaking step bumps it; a new RPC, an optional field, a new union or enum member does not.
  *Recommend (b)*: that is what D39's "additive or breaking" means, and readers now tolerate
  unknown members.
- **D-2 The hello's range field.** (a) `protocol: {min, max}` (the descriptor's shape);
  (b) `protocolMin`/`protocolMax`. *Recommend (a)*, optional: absent means `{min: 2, max: 2}`,
  what every client sent before this change (a constant, not `PROTOCOL_VERSION`, so a later
  bump does not reinterpret old clients).
- **D-3 The chosen version.** The highest version in both ranges, answered as the existing
  `protocolVersion` (no new answer field when they overlap, so the captured hello fixture and
  `fin` stay as they are).
- **D-4 No overlap.** (a) A hello error `PROTOCOL_MISMATCH` with `details {server, client}`;
  (b) a success answer with `protocolVersion` the server's highest, the server's
  `protocol: {min, max}` and no handshake fields, after which the connection refuses
  `auth.prove` (and everything but the hello) with `PROTOCOL_MISMATCH`. *Recommend (b)*: a
  client cannot believe an unproved server's error (fin drops it as `helloFailed` and would
  report `SERVER_UNTRUSTED`), but every client already checks the version number before the
  proof, so an older client still says "update needed" (fin's own `PROTOCOL_MISMATCH` names
  both). Clients with a range read `protocol` from that answer for their message.
- **D-5 The WebSocket.** The client offers one `finisher.v<n>` per version of its range; the
  server answers the highest it speaks (426 with `{protocol: {min: PROTOCOL_MIN, max:
  PROTOCOL_VERSION}}` when there is none). The hello on that socket negotiates again within the
  upgrade's version (its range intersected with `{v, v}`).
- **D-5b Where the constants live.** `PROTOCOL_MIN` moves to `@finisher/contracts` beside
  `PROTOCOL_VERSION`; one `negotiateProtocol(server, client)` there is used by the hello and the
  upgrade; the 426 bodies and the descriptor read the same range.
- **D-6 Features in `capabilities`.** (a) Also name features for additive steps now; (b) keep the
  RPC tags and add feature names when the first additive change a client must detect lands.
  *Recommend (b)*: no additive step needs detection yet; an optional field or member is
  tolerated by construction.
- **D-7 `fin`.** Sends `protocol: {min: 2, max: 2}` and keeps its exact check (it ships with
  the server). Its stream readers skip unknown members.
- **D-8 Tolerance tests.** One per reader: `fin`'s `jobs.watch` follow skips an unknown `type`
  (and a state event without `job`); the console's `agent.watch` line and `--nodes` reading and
  `auth.pair.pending` skip an unknown `type`/`kind`; plus a contracts-level rule in
  `@finisher/contracts` docs that stream item schemas are open unions for readers.

### Decisions (design review, 2026-11-19)

- **D-1** Decided (design review, 2026-11-19): (b), only a breaking step bumps the protocol; new
  RPCs stay detectable through `capabilities`.
- **D-2** Decided (design review, 2026-11-19): (a), optional `protocol: {min, max}`, integers
  ≥ 1; absent is the constant `{2, 2}`; `min > max` is no overlap. Negotiation also runs for a
  hello without `clientNonce` or on a dead connection.
- **D-3** Decided (design review, 2026-11-19): as written; no per-connection version is stored.
- **D-4** Decided (design review, 2026-11-19): (b). The refusal is on `auth.prove` only (an
  unproved connection already gets `UNAUTHENTICATED` elsewhere), `PROTOCOL_MISMATCH` with
  `details {serverRange, clientRange}` (disjoint from fin's numeric `{server, client}`), counted
  toward `MAX_PROVE_FAILURES`, no `auth.fail` audit entry. The console client
  (`console/client.ts`) also sends its range and checks `protocolVersion` before `envId`.
- **D-5** Decided (design review, 2026-11-19): the upgrade picks the highest offered
  `finisher.v<n>` (strict parse `^finisher\.v[1-9]\d*$`) inside the server range; the 426
  header names the highest. No re-negotiation of the hello within the upgrade's version (not
  built; recorded in §3.6).
- **D-5b** Decided (design review, 2026-11-19): `PROTOCOL_MIN`, `HELLO_DEFAULT_PROTOCOL`,
  `ProtocolRangeSchema`, `negotiateProtocol` go in `contracts/src/auth.ts` (no import from
  `index.ts`: cycle). finisherd builds the server range once in `src/protocol-range.ts`.
- **D-6** Decided (design review, 2026-11-19): (b), `capabilities` stays the RPC tags.
- **D-7** Decided (design review, 2026-11-19): `fin` sends `{min: 2, max: 2}`, keeps its exact
  check and does not read the answer's `protocol`.
- **D-8** Decided (design review, 2026-11-19): real fixes in `render_follow.rs` (match
  `state` explicitly, skip the rest) and `pair.ts` (`else if (kind === "ended")`); `itemLine`,
  `show`, `--json` and `nodeLine` (shown generically) are pinned by tests. The open-union rule
  goes in §3.6 and a contracts comment.
- Limits recorded in the spec: discovery (`finisherd.json`) is still exact in `fin`; the range is
  not under the handshake MACs (a downgrade within the common range is possible; nothing below
  `PROTOCOL_MIN` is chosen).

### Steps

- [ ] **1.1 Contracts (test first).** `contracts/src/auth.test.ts`: `negotiateProtocol` (absent
  → 2, overlap → highest, disjoint and `min > max` → `undefined`), `PROTOCOL_MIN <=
  PROTOCOL_VERSION`, the hello payload accepts `protocol`. Implement in `auth.ts`; fix its two
  stale doc comments. `index.ts`, `rpc.ts` untouched.
- [ ] **1.2 Server hello (test first).** `HandshakeDeps.protocol?` (defaults to the server
  range) so a `{2,3}` server can be tested against `{2,2}` and absent clients; a disjoint
  hello answers `protocolVersion` = server max, `protocol`, no handshake fields; `auth.prove`
  then fails `PROTOCOL_MISMATCH {serverRange, clientRange}`, no audit entry. `handshake.ts`,
  `auth/connections.ts`; `handlers.ts` unchanged (the handshake's spread overrides).
- [ ] **1.2b Console client.** `console/client.ts` sends its range and checks
  `protocolVersion` first: `PROTOCOL_MISMATCH` (exit 6), fix "restart the Finisher server".
- [ ] **1.3 WebSocket (test first).** `test/tickets.test.ts` (`makeUpgradeCheck`): `v2,v3` →
  `finisher.v2`; `v3` only → 426 `{protocol:{min:2,max:2}}`; malformed offers ignored; no
  ticket consumed on 426. `upgrade.ts`, `http/front.ts`, `env/descriptor.ts`,
  `src/protocol-range.ts`.
- [ ] **1.4 fin (test first).** `tests/cli_auth.rs`: the hello carries `protocol`;
  `tests/cli_render.rs`: an unknown event type is skipped. `auth.rs` (≤ 600 lines),
  `commands/render_follow.rs`. Fixtures and `rpc_contract.rs` untouched.
- [ ] **1.5 Console readers (test first).** `pair.ts` fix; pin `itemLine`, `show`, `--json`,
  `nodeLine` for unknown members.
- [ ] **1.6 Spec.** Control-plane §3.6 "Design (2026-11-19, #299)", §4.2, the §11 row; arch §4
  rule 5 and §16; the two limits.
- [ ] **1.7 Verify.** Contracts, finisherd and `fin` tests, clippy, typecheck, gates, then the
  full set; `handlers.ts` stays 590 lines.

## Task 2 (#318, arch D50): `project.list`, and open and create by project id

**Today.** `project.create {dir, name, rate, idemKey?}` and `project.open {dir, relocate?,
challenge?}` take an absolute server folder (`packages/contracts/src/rpc.ts`; handlers in
`apps/finisherd/src/handlers.ts`), and no RPC lists projects (control-plane Decision 20, "no
project lists", reopened by D50). The chain resolves `project.open.dir` (`openDir`,
`chain/resolve.ts`) to the canonical folder and the id its `finisher.project.json` names;
`authorize.ts` answers a folder outside a limited principal's reach like one with no project,
and a device's folder is checked against its roots (5B Decision 32). `app.db` already indexes
`projects(id, dir, last_opened)` (`project-index.ts`), touched at every open and create;
`ProjectRegistry` has `isOpen`, `dirOf`, `indexedDirOf`, `knownDirs` (`projects.ts`, 598 lines).
`rpc.ts` (583 lines), `handlers.ts` (590) and `contracts/src/index.ts` are on parked branches;
`projects.ts`, `project-index.ts`, `chain/*`, `scopes.ts` and the console are not. `fin`'s
command registry (`crates/fin/src/registry*.rs`) is parked (7G, arch D54).

### Open design points (recommendations; decided by the design review)

- **E-1 The list's source and fields.** Source: the `app.db` index, plus the registry's open
  state. Fields per entry: `projectId`, `name`, `open` (open on this server now),
  `lastOpenedAt` (ms), `dir` (the server folder: a local-server convenience, D50). Options for
  `name`: (a) a nullable `name` column in `app.db`, written at create and at each open from the
  engine's project name (an additive `ALTER TABLE`; a rename is seen at the next open); (b) read
  each project's snapshot per list call (opens engines: no); (c) no name. *Recommend (a).*
- **E-2 Stale rows.** A row whose folder no longer holds that project (moved, deleted,
  unmounted). Options: (a) listed with `available: false` (the folder is read at list time,
  `projectIdIn`, bounded by the existing 64 KiB no-follow read); (b) left out; (c) listed as is.
  *Recommend (a)*: a client can offer "locate" without the server forgetting the project.
- **E-3 Reach and scope.** `project.list` needs `project.read`; a principal limited to projects
  sees only those ids (the rest is not hinted at); an agent session sees its own project. A
  device sees every project (it is the owner), but `dir` is answered to every principal that
  reaches the project. *Recommend as written.* Order: `lastOpenedAt` descending; no paging (one
  server's projects; a `limit` can come later additively).
- **E-4 Open by id.** `project.open` takes exactly one of `dir` or `projectId` (both or neither:
  `INVALID_REQUEST`). By id the chain resolves the folder (`dirOf`, else `indexedDirOf`; none:
  `PROJECT_NOT_FOUND`), then runs today's `openDir` checks on it (canonical, the id it names
  must be `projectId`, else `PROJECT_NOT_FOUND {reason: changed}`; a device's roots). `relocate`
  with `projectId` is `INVALID_REQUEST` (a relocation names the new folder). *Recommend as
  written.*
- **E-5 Create without a folder ("create by id").** Options: (a) `dir` becomes optional; without
  it the server creates the project in `<projects root>/<folder name>` and answers its id, the
  projects root a setting `projects.root` defaulting to `<server-data>/projects`, the folder
  name the project's id; (b) as (a) but the default root is the OS documents folder
  (`~/Documents/Finisher` or the platform's equivalent) and the folder name is the project name
  made safe, de-duplicated; (c) not now: create keeps `dir` until the cloud needs it.
  *Recommend (a)*, with the id as folder name (no collisions, no name sanitising) and the root
  under server data, since a client without a path has no use for a friendly folder name; a
  person who wants a chosen folder still passes `dir`. **Possibly an owner question** (where a
  user's project folders land is user-visible).
- **E-6 Contract placement.** `ProjectListPayload/Success` in a new
  `packages/contracts/src/project-rpcs.ts` (a `ProjectRpcs` group merged into `FinRpcs` as the
  other `*-rpcs.ts` are); `ProjectOpenPayload` and `ProjectCreatePayload` stay in `rpc.ts` with
  the smallest edit (`dir` optional, `projectId` optional on open). The handler for
  `project.list` in a new `apps/finisherd/src/project-list.ts`, spread into `handlers.ts` (one
  line); the by-id open and folderless create change the two existing handler bodies (a few
  lines) or move into `project-list.ts`. `scopes.ts` gains the `project.list` rule and an
  `openId` resolver (or `openDir` learns `projectId`).
- **E-7 Clients.** The console gains `finisherd project list [--json]`; `fin` gets no command now
  (its registry is parked, 7G): a follow-up issue. *Recommend as written.*

### Decisions (design review, 2026-11-19)

- **E-1** Decided (design review, 2026-11-19): source the `app.db` index plus the registry's open
  state; `name` from `finisher.project.json` (one bounded read with the id, `projectIdIn`
  generalised), a nullable `name` column only as the last-known name (written at create, refreshed
  by the list). Entry `{projectId, name?, open, available, lastOpenedAt, dir?}` (`dir` optional
  in the schema, always sent by the local server); empty payload; `lastOpenedAt` descending; no
  paging; file reads at bounded concurrency.
- **E-2** Decided (design review, 2026-11-19): (a), `available: false`; an open project is
  available without a read; list never deletes rows.
- **E-3** Decided (design review, 2026-11-19): rule `project.list: {scopes: ["project.read"]}`
  without a resolver; the handler filters by the caller's `projects`. A session lists its own
  project; no per-subject filter (D53). A device lists every project; opening one by id whose
  folder is outside its roots stays `PATH_NOT_ALLOWED` (5B Decision 32).
- **E-4** Decided (design review, 2026-11-19): `openDir` learns `projectId` and never fails on an
  unknown id (stage 3 runs before the scope check): unknown, out of reach and moved answer alike
  for a limited principal; the handler answers `PROJECT_NOT_FOUND {projectId}` (or `reason:
  changed`). Exactly one of `dir`/`projectId`, no `relocate` with an id: `INVALID_REQUEST`.
- **E-5** ESCALATED to the owner (design review, 2026-11-19): where a project created without a
  folder lands and what its folder is called. `<server-data>/projects/<id>` is the store's own
  database folder, the id is minted after the folder is chosen, and a device's paths must lie in
  `server.projectRoots`. Options: (1, recommended) `<first server.projectRoots entry>/<name made
  safe>`, de-duplicated " 2" … " 99"; (2) a hidden server-data folder and a new setting; (3) the
  OS documents folder; (4) defer to the cloud's segment store. Decided whatever the answer: the
  folder is chosen in the handler after authorisation (`project-place.ts`), a folderless create
  needs `projects: "*"`, idempotency per candidate folder. Create keeps `dir` required until then.
- **E-6** Decided (design review, 2026-11-19): `project-rpcs.ts` holds the list schemas; `rpc.ts`
  gets one import, one `Rpc.make` row and `projectId?`/`dir?` on open; the handler in
  `project-list.ts`, spread into `handlers.ts`; `RPC_METHODS` (`fin-core` `names_rpc.rs`) and
  `RPC_ONLY` (`agent/command-of.ts`) gain `project.list`; `scopes.ts` stays at 600 lines.
- **E-7** Decided (design review, 2026-11-19): console `project list [--json]`; `fin` gets a 7G
  follow-up issue.
- **Review (2026-11-19):** the `openDir` resolver looks nothing up for a caller without the
  rule's scopes or the id in reach, and still never fails on an id (an early refusal would skip
  the device roots and the session refusal); the `changed` answer names no folder. Reopen by
  id passes `expectId`; concurrent opens share an engine only for the same expectation
  (`open-share.ts`): a waiter with another expectation checks a successful open against its
  own, and reopens from the top after a failed one; `project.list`'s `open` is a live engine;
  by-id refusals name no folder (a device's root refusal shows the recorded folder, a late
  store or registry refusal is `projectIdMoved`).

### Steps (as corrected by the design review)

- [ ] **2.1 Contracts (test first).** `contracts/src/project-rpcs.test.ts`: the list schemas,
  `project.open` with `projectId`, `project.list` in `FinRpcs` and its rule. `project-rpcs.ts`
  (new); `rpc.ts` one import, one row, `projectId?`/`dir?` on open; `index.ts` one export;
  `scopes.ts` net zero lines. `RPC_METHODS` (`fin-core` `events/names_rpc.rs`) and `RPC_ONLY`
  (`agent/command-of.ts`) gain `project.list` beside the other `project.*` entries.
- [ ] **2.2 Index (test first).** `test/project-index.test.ts`: a `name` column is added to an
  old `app.db` (guarded by `PRAGMA table_info`), written at create, `list()` newest first,
  `setName()`. `projects.ts` exposes the index in two lines.
- [ ] **2.3 `project.list` (test first).** `test/project-list.test.ts` on a real server: two
  projects, one open (available without a read), one moved away (`available: false`), a rename
  shown at once; a limited principal sees only its own; no `project.read`: `SCOPE_DENIED`.
- [ ] **2.4 Open by id (test first).** Same file: open by id after a restart; an unknown id, an
  out-of-reach id and a folder that now names another project answer alike for a limited
  principal, with no id in details; `dir` and `projectId` together, neither, and `relocate` with
  an id: `INVALID_REQUEST`; an open project attaches by id; a device outside its roots:
  `PATH_NOT_ALLOWED` (`device-roots.test.ts`).
- [x] **2.5 Create without a folder:** owner decision 2026-11-20 (E-5 option 1); built on branch `arch-318-create` (`project-place.ts`, `allProjects` on the rule, tests in `project-place.test.ts`, `project-list.test.ts`, `device-roots.test.ts`).
- [ ] **2.6 Console.** `finisherd project list [--json]` (dispatched before the target check).
- [ ] **2.7 Spec.** Control-plane §1.2, §4.4 stage 3, §4.5 scope table, §5.7, §9, the Decision 20
  row; arch §6.6 and §17 "not built" notes.
- [ ] **2.8 Verify.** `cargo test -p fin-core -p fin-journal`, the fin-node rebuild, contracts and
  finisherd tests, typecheck, gates, the full set, `pnpm e2e`.

## Task 3 (#320, arch D50): a patch-stream subscribe mode that carries changed values

**Today.** `ops.subscribe {projectId, branch, fromRev, generation}` streams `CommittedTx`
records (`packages/contracts/src/rpc.ts`; `apps/finisherd/src/op-stream.ts`: the backlog from the
log in pages, then live commits from the registry's hubs, every rev once and in order, batches
of ≤ 256 records / 1 MiB, ended by `HISTORY_REWOUND`, `ENGINE_CLOSED`, `WATCH_LAGGING`). A
record's `diff` (`fin-core` `tx.rs` `Diff`) names the entities each op changed
(`{kind, id, change: added|removed|updated, op, track?, edge?, path?, by?}`, kinds `asset`,
`track`, `timeline`, `item`, `transition`, `link`, …) and the ripple `shifts` (`{track, from, by,
op}`), but no values: a client that cannot replay ops through `fin-wasm` (arch §6.6) refetches
`snapshot.get` after each commit. Building blocks: `fin-store` `Store::project_at(branch, rev)`
(the project after a rev, replayed from the nearest snapshot or rewound from the head) and
`fin-core` `replay::apply_committed`. `crates/fin-node/src/lib.rs` and
`crates/fin-core/src/model/mod.rs` are on parked branches (additive edits only); `op-stream.ts`,
`hubs.ts`, `fin-node/src/engine.rs` and `fin-store/src/project_at.rs` are not. `rpc.ts` is parked.

### Open design points (recommendations; decided by the design review)

- **P-1 The patch shape.** (a) **Entity-level replace**: per rev, `upserts: [{kind, id, value}]`
  (the entity's whole JSON after the rev) and `removes: [{kind, id}]`, plus the project's own
  scalar fields when they change; (b) RFC 6902 JSON Patch against the snapshot's JSON (paths into
  `timelines[i].tracks[j].items[k]`: array indices shift under inserts, so a client must apply
  every patch in order against the exact same JSON); (c) a field-level merge patch per entity.
  *Recommend (a)*: ids are stable keys, an upsert is idempotent, it matches what `diff` already
  names, and a client keeps an id-indexed store; the cost is sending a whole item when one field
  changed (items are small).
- **P-2 What is upserted.** The entities the diff names (added/updated → upsert the post-state
  value, removed → remove), and every item a `shift` moved (all items on `track` at or after
  `from`, whose times changed without a `change` entry), and the containers whose order changed
  (a track's item order, a timeline's track order: the container is upserted with its id list).
  *Recommend*: upsert containers by value only as ordered id lists, never their children inline
  (an item is its own entity), so a timeline upsert does not resend every item.
- **P-3 Where it is computed.** (a) **fin-node**: an additive `Engine.patchesSinceAt(branch, rev,
  limit)` that reads the records after `rev` (as `opsSinceAt`), takes `project_at(rev)` once,
  replays each record with `apply_committed` and extracts the named entities' values (an
  entity-lookup function in `fin-core`, a new module, not an op); (b) TypeScript: keep a model per
  subscriber and apply the diff (would need the op semantics in TS: no); (c) TypeScript from the
  head snapshot after each commit (wrong for a batch of several revs). *Recommend (a)*, the
  extraction in a new `fin-core` module (`patch.rs`), the napi method in `engine.rs`, the store
  call in a new `fin-node` task arm.
- **P-4 The stream contract.** (a) `ops.subscribe` gains `mode?: "ops" | "patches"` and its
  element becomes a union of `CommittedTx` and `PatchRecord` (a reader of the default mode sees
  no change); (b) a new stream RPC `patches.subscribe` with its own element. The issue says "a
  subscribe mode". *Recommend (a)* if the RPC element union stays readable for older readers
  (D39: they never ask for patches, so they never see one), else (b).
- **P-5 A patch record.** `{rev, txId, generation?, kind (edit|undo|…, from `link`), upserts,
  removes, project?}`: `rev` and `txId` let a client match its own commit; the source record's
  `tx` is left out (a patch client does not replay).
- **P-6 Resync after lag and rewinds.** The patch stream ends exactly as the op stream does
  (same endings, same `generation` rule: `HISTORY_REWOUND` when `generation` is not the branch's,
  `WATCH_LAGGING` for a slow reader, `ENGINE_CLOSED`); the client re-reads `snapshot.get` and
  subscribes from its rev, as today. *Recommend*: reuse `op-stream.ts`'s follower and endings
  and map each batch of records to patches with one engine call (`patchesFor(branch, fromRev,
  toRev)`: `project_at(fromRev)` once a batch), so ordering and lag stay one implementation.
- **P-7 Bounds.** A batch of patches is bounded as op batches are (records and characters); a
  `project_at` per batch is bounded by the store's snapshot interval. A lone huge upsert goes
  alone.

### Decisions (design review, 2026-11-19)

- **P-1** Decided (design review, 2026-11-19): (a) entity-level replace; values are the generated
  model types themselves. Upsert kinds `asset`, `bin`, `style`, `item` (`{track, value}`),
  `track` (`{timeline, value` without `items`, `items: [ids]}`), `timeline` (`{value` without
  `tracks`, `tracks: [ids]}`); `project?` (without `timelines`, `assets`, `bins`, `styles`, with
  `timelines: [ids]`) when its own fields or the timeline order change. Markers and transitions
  stay inline in their timeline or track; effects, keyframes and links inside their item.
- **P-2** Decided (design review, 2026-11-19): the patch is derived from the two states
  (`fin_core::patch::between(pre, post)`), not from the diff (which names sub-entities, carries
  no shifted items and is not a complete value index); the diff is only cross-checked in tests.
- **P-3** Decided (design review, 2026-11-19): Rust. `fin-core/src/patch.rs` is pure (`between`,
  and `flatten`/`apply`/`unflatten` for tests and clients; not an op); the page read is
  `fin-store/src/patches_at.rs` `Store::patches_page_at(branch, after, limit, max_bytes) ->
  (Generation, Vec<PatchRecord>)`, replaying with `db::replay_row` in one transaction as
  `ops_page_at`; fin-node adds a `Call` arm and a napi method. No op semantics in TS.
- **P-4** Decided (design review, 2026-11-19): its own stream RPC **`patches.subscribe`**
  (payload `OpsSubscribePayload`, element `PatchRecord`), not a `mode` field on
  `ops.subscribe`: an older server drops an unknown field and would send op records to a patch
  client, while an unknown RPC is refused and `capabilities` names it (D39). Not an owner
  question: same capability, payload and scope as D50's "subscribe mode"; the spec says the
  mode is delivered as its own stream.
- **P-5** Decided (design review, 2026-11-19): `PatchRecord {rev, txId, author, branch, kind?,
  upserts, removes: [{kind, id}], project?, resync?}`; no generation, `tx`, `diff` or
  `bindings`. The sub-project 9 WASM client stays on `ops.subscribe` (pending-op rebase needs
  ops); patches are for clients without the core.
- **P-6** Decided (design review, 2026-11-19): one implementation: `op-stream.ts` generalised
  over its element and page reader; in patch mode a live hub item only moves the fill target
  and the page read supplies the patch. Endings as `ops.subscribe` (`HISTORY_REWOUND` incl.
  `GENERATION`/`TOO_FAR_BEHIND`, `ENGINE_CLOSED`, `BASE_REV_AHEAD`; no `WATCH_LAGGING`: a slow
  reader is refilled from the log), plus `REV_UNAVAILABLE {reason: folded}` when the state at
  the start can no longer be rebuilt (fix: read `snapshot.get` and subscribe from its rev).
- **P-7** Decided (design review, 2026-11-19): a store page stops at `limit` records or
  `max_bytes` (at least one); batches as op batches; one rev whose patch exceeds 4 MiB is sent
  as `{rev, txId, author, branch, resync: true}` (read `snapshot.get`); `patch-stream.ts`
  coalesces identical in-flight page reads per `(project, branch)`. *Review (2026-11-20): no
  sharing (a read shared by cursor alone can miss a rev or answer another generation; #346);
  a catch-up holds about one batch of bytes; a page at a new generation reconciles the hub's
  queued rewinds first.*

### Steps

- [ ] **3.1 fin-core (test first).** `src/patch.rs` (`between`, `flatten`/`apply`/`unflatten`,
  `PatchRecord`, `Upsert`, `Removed`, `JsonSchema`); `tests/patch.rs`: round trip
  `unflatten(apply(flatten(pre), between(pre, post))) == post` over add, update, remove, ripple,
  track move, timeline add/remove/restore, link, effect and keyframe edits, marker, style, font
  pin, bin; idempotence; every entity the diff names appears. `lib.rs` (parked) one `pub mod`;
  `schema.rs` one `subschema_for`; `events/names_rpc.rs` (parked) `patches.subscribe`.
- [ ] **3.2 fin-store, fin-node (test first).** `fin-store/src/patches_at.rs` + one `mod` line
  (`lib.rs`, parked); tests: a page equals `between` of consecutive `project_at` states, across
  a fork, generation read together, `REV_UNAVAILABLE folded`, the `max_bytes` cut, `resync`.
  `fin-node` `tasks.rs` arm and `engine.rs` method; `packages/fin-node/index.js`/`index.d.ts`
  wrappers (parked, additive) and a `storage.test.ts` case.
- [ ] **3.3 Generated types.** `core-types/scripts/generate.mjs` `OPAQUE` gains `PatchRecord`;
  regenerate (drift gate).
- [ ] **3.4 finisherd (test first).** `op-stream.ts` generic (its tests unchanged);
  `patch-stream.ts` (page reader, coalescing, `REV_UNAVAILABLE` fix text, the registry wiring);
  `handlers.ts` one entry; `command-of.ts`, `payloads.ts`, engine fakes.
  `test/patch-stream.test.ts`: a TS applier equals `snapshot.get` after each commit (edit,
  ripple, undo, merge); backlog then live; a slow reader refilled; rewinds; close; coalescing;
  `ops.subscribe` unchanged.
- [ ] **3.5 Contracts.** `rpc.ts` one `Rpc.make` + import; `scopes.ts` rule (net zero lines);
  `diagnostics.ts` `STREAM_RPCS`; `index.test.ts` streams and tags.
- [ ] **3.6 Spec.** Arch §6.6 and §17; control-plane §9 "Design (2026-11-19, #320)" and the live
  streams list.
- [ ] **3.7 Verify.** `cargo test -p fin-core -p fin-store -p fin-node`, the fin-node rebuild,
  `packages/fin-node`, contracts and finisherd tests, gates (drift, file sizes), the full set,
  `pnpm e2e`.

## Task 5 (#346, follow-up of #320): share patch page reads safely; cut replay and read amplification

**Today (after #320).** Each `patches.subscribe` subscriber reads its own pages
(`apps/finisherd/src/patch-stream.ts` `PATCH_SOURCE`: `engine.patchesPageAt(branch, after, 256,
1 MiB)`), because a read shared by `(branch, after)` alone could answer a subscriber that started
after it (an empty or short page cleared its fill target: a rev missed until the next commit) or
at another generation. N subscribers of a branch cost N engine reads (each a `project_at` plus a
replay) per commit. `fin-store` `patches_page_at` (`crates/fin-store/src/patches_at.rs`): one
transaction; `project_at(after)`; `records_between(after, through)` loads up to `limit` decoded
commits (with their diffs), then `rows_of` reads their raw rows again; each row is replayed with
`db::replay_row`, flattened and diffed; the page stops at `max_bytes` after the fact (so a page cut
after one large patch has replayed and diffed up to 256 records for nothing, and the next read
rebuilds the start state again). A live fill reads up to 256 records although it needs only up to
the rev the hub named. The op stream's loop (`op-stream.ts`, `take`) clears the fill target when a
page brings nothing new (`got === 0`).

### Open design points (recommendations; decided by the design review)

- **S-1 Safe sharing.** (a) A page answers its head: `patches_page_at` returns the branch head it
  read (`through`'s bound) with the generation; `take` clears a fill target only when the page's
  head is at or past it (else the page was read before the target existed: read again, unshared).
  Reads are then shared by `(engine, branch, after)` while in flight, and a subscriber that gets a
  page older than its target reads again. Generation: a shared page at another generation already
  goes through the held-page path (#320), so it is never applied blindly. (b) Share only reads that
  started after the joiner's target was committed (a per-read hub sequence stamp). (c) Keep per-
  subscriber reads; only cut amplification. *Recommend (a)*: one rule in `take` makes any page
  (shared or not, ops or patches) safe against "older than its target", and sharing becomes a
  plain in-flight map again.
- **S-2 Bounded work per page.** `patches_page_at` reads raw rows only (no decoded commits and
  diffs), lazily, and stops replaying once the page is full (`max_bytes`, `limit`), so work is
  bounded by what is sent; the `PatchRecord` metadata (`rev, txId, author, branch, kind`) comes
  from the raw row. *Recommend*; needs the row→`CommittedTx`-metadata read in `db` (crate-private;
  `db/mod.rs` is on a parked branch: a new function in a new module instead, e.g.
  `patches_at.rs` reading the columns it needs).
- **S-3 Live reads capped.** `patchesPageAt(branch, after, limit, maxBytes, upTo?)`: a fill reads
  only up to the rev it needs (`fillTo`), the backlog up to the head. *Recommend*; an additive
  optional argument on the napi method and `index.js`.
- **S-4 Start-state reuse.** Keep the last page's end state in fin-node per `(branch, rev,
  generation)` so the next page (the same subscriber's or another's) starts from it instead of
  `project_at` again. (a) Now, an LRU of one entry per open branch; (b) later. *Recommend (a)* only
  if S-1 sharing does not already make the common case one read per commit; otherwise (b).
- **S-5 Tests.** Two subscribers in step share one engine read per commit; a subscriber whose
  shared page is older than its target reads again and gets the rev (no further commit); a page
  cut at `max_bytes` replays no record past the cut (a counting hook or timing-free assertion on
  rows read); a live fill reads only to its target.

### Decisions (design review, 2026-11-20)

- **S-1** Decided (design review, 2026-11-20): share in-flight reads in `patch-stream.ts`, keyed
  `(engine, branch, after, limit)`; a subscriber that joins a read started before its own call uses
  the answer only if it is non-empty and at exactly the generation it expects (incarnation and a
  defined `n`); otherwise it reads again (starts one, or joins one started after its call), at
  most two awaits per call. Not the draft's "page head" rule in `take` (a target above the head is
  legitimate after a rewind: it would spin), and a first read must never join another
  generation's page (it would end with `HISTORY_REWOUND`). `op-stream.ts` only passes
  `want: {generation, to}` to `StreamSource.page` (three spots); `ops.subscribe` ignores it.
- **S-2** Decided (design review, 2026-11-20): `patches_page_at` reads raw lineage rows only, in
  chunks of 16, and stops at the first record that does not fit; no decoded commits or diffs (and
  no pending-diff fill on this read path); metadata from the `Record` `replay_row` parses.
- **S-3** Decided (design review, 2026-11-20): a live read is capped through `limit`
  (`clamp(to - after, 1, 256)`); no new argument, no fin-node or `index.js` change.
- **S-4** Decided (design review, 2026-11-20): start-state reuse later (follow-up issue).
- **S-5** Decided (design review, 2026-11-20): bounded work asserted by damaging a row past the
  cut through a second connection; sharing and its fallbacks with a fake engine.

### Steps

- [ ] **5.1 fin-store and fin-core (test first, delegated).** `branch/lineage.rs`
  `rows_between`; `db/records.rs` `replay_row_record` (`replay_row` delegates); `fin-core`
  `patch.rs` a constructor from `&Record`; `patches_at.rs` chunked rows, early stop, `rows_of`
  removed. Tests: damage past the cut, `limit = 1`, non-edit `kind` equals `ops_page_at`'s.
- [ ] **5.2 finisherd (test first).** `op-stream.ts` `want` (three spots); `patch-stream.ts` share
  map, join rule, `limit` from `want.to`. Tests: two subscribers in step share one read per
  commit; an empty joined page before the target reads again and gets the rev; a first read
  never joins another generation; a joined rejection leads to an own read; a target above the
  head costs at most two reads; a live fill calls with `limit = to - after`. Existing op-stream and
  patch-loop tests unedited.
- [ ] **5.3 Spec.** Control-plane §9 #320 bullet: the share rule, the live cap, the work bound.
- [ ] **5.4 Verify.** `cargo test -p fin-core -p fin-store`, the fin-node rebuild, finisherd tests,
  the full set; a follow-up issue for start-state reuse.

## Task 4 (#319, arch D50): a `ClientContext` on agent prompts

**Today.** `agent.session.prompt {sessionId, text, attachments?}` (`packages/contracts/src/agent.ts`;
also `agent.session.start {…, prompt?, attachments?}`, `agent.session.steer {sessionId, text}`,
`agent.session.resume {…, prompt?}`) carries text and content blocks (`ContentBlock`: text or
image, `agent-events.ts`) only, so "caption the selected clips" cannot resolve. The handler
(`apps/finisherd/src/agent/rpc.ts`, not parked) calls `runtime.prompt(sessionId, text, by,
attachments)` (`agent/runtime.ts`, parked on the 7G branches). `promptIn` stores `{text, trigger,
attachments?}` in the run's `userMessage` node and hands the provider only `text + suffix`
(`#limits.enter(s, run.id, text + suffix)`, the suffix being hook context): attachments are stored
but reach no provider today. The first-class plugins spec (§5.9 `context.get`: selection ids and
kinds, playhead, project and branch ids; ids only, never paths or names) leaves to the
sub-project 9 plan whether plugin surfaces receive `ClientContext`.

### Open design points (recommendations; decided by the design review)

- **C-1 Fields.** `ClientContext {timeline?: id, selection?: [{kind: item|track|asset|marker|
  transition, id}], playhead?: Rational (timeline time), visible?: {from, to}}`; the project and
  branch are the session's (not repeated). Ids only, never names or paths (as `context.get`).
  Times as the model's rational strings. *Recommend as written*; `rev?` (the client's snapshot
  rev the ids refer to) optional, so the agent can tell a stale selection.
- **C-2 Bounds.** `selection` ≤ 256 entries, ids ≤ 64 characters; unknown fields tolerated
  (D39). *Recommend*; a larger selection is a client-side summary problem.
- **C-3 Which RPCs.** `prompt`, `steer`, `start` (with its first prompt) and `resume` (with its
  prompt) all take `context?`. *Recommend*: all four (a steer is "now do the same for these").
- **C-4 How it reaches the provider.** (a) At the RPC boundary (`agent/rpc.ts`): validate it and
  render it into a short, deterministic text preamble of the prompt text (`[client context:
  timeline tl1 · selection item c1, item c2 · playhead 12.5 · visible 10–20]`), so every
  provider sees it today without runtime edits; stored as part of the text. (b) A typed field
  through the runtime (`promptIn(…, clientContext)`), stored in the `userMessage` node as
  `context` and rendered by the runtime into the provider input: needs edits in the parked
  `runtime.ts` (and the node payload schema), so its delivery waits for 7G. (c) The contract,
  validation and plumbing to the runtime boundary now; delivery as in (b) with 7G.
  *Recommend (c)* as the task brief says ("contract and plumbing up to the runtime boundary;
  delivery blocked on 7G if it needs substantive runtime edits"), unless the review judges (a)
  acceptable as the delivery (it changes the stored user text).
- **C-5 Validation against the project.** (a) None: ids are hints, the agent reads the project
  with `fin`; (b) check each id exists at the session's branch head (an engine read per prompt).
  *Recommend (a)*: the agent resolves them, and a stale id is the agent's to report.
- **C-6 Plugin surfaces.** Not in this task: the first-class plugins spec leaves it to the
  sub-project 9 plan; `ClientContext`'s shape is chosen to match `context.get` so that plan can
  adopt it. *Recommend*: record that in the plugins spec row.
- **C-7 `fin`.** `fin` drives sessions as `local`; it has no selection. No `fin` flag now.

### Decisions (design review, 2026-11-20)

- **C-1** Decided (design review, 2026-11-20): `ClientContext {timeline?: Id, selection?: [{kind:
  item|track|asset|marker|transition, id}], playhead?: Rational, visible?: {from, to}}`, times the
  generated `RationalSchema`, ids only (markers and transitions have ids of their own); `rev` is
  not in it (E-1). **Decided (owner, 2026-11-20; E-1):** optional `branch?` and `rev?` are added
  together with arch D41's seen-rev reads, not before.
- **C-2** Decided (design review, 2026-11-20): `selection` ≤ 256 entries; ids 1–128 characters, no
  control, whitespace or angle-bracket characters; unknown fields tolerated (D39); no `from ≤ to`
  check; the rendered block does not count against `AGENT_TEXT_MAX`.
- **C-3** Decided (design review, 2026-11-20): `context?` on `prompt`, `steer`, `start` and
  `resume`; on `start`/`resume` without a prompt it is ignored.
- **C-4** Decided (design review, 2026-11-20): (c). Delivery form: the node keeps the typed text and
  `payload.clientContext`; the provider gets `text`, then `"\n\n" + clientContextBlock(ctx)` when it is not empty, then the hook suffix (a steer carries its own block), a
  host-authored `<client-context>` block with a fixed note and one line per field, ids escaped as
  hook text is. The runtime edits (`runtime.ts`, parked on 7G) wait: until then `context` is
  accepted and validated but neither stored nor delivered.
- **C-5** Decided (design review, 2026-11-20): no validation of the ids against the project.
- **C-6** Decided (design review, 2026-11-20): plugin surfaces and the `UserPrompt` hook input do not
  get it (the sub-project 9 plan decides surfaces).
- **C-7** Decided (design review, 2026-11-20): no `fin` or console flag.

### Steps

- [ ] **4.1 Contracts (test first).** `contracts/src/client-context.ts` (`ClientContext`,
  `CLIENT_SELECTION_MAX = 256`, `CLIENT_ID_MAX = 128`), exported (`index.ts`, parked: one line);
  `context?` on the four payloads (`agent.ts`). Tests: bounds, a bad rational, an unknown kind
  refused, an unknown field tolerated, payloads without `context` unchanged.
- [ ] **4.2 The block (test first).** `apps/finisherd/src/agent/client-context.ts`
  `clientContextBlock(ctx?)` (`""` for none or empty, a fixed field order, escaped ids); unit
  tests, an id trying to close the block among them. `builtin/loop-history.ts` joins the block back
  from `userMessage.payload.clientContext` (test with hand-built nodes).
- [ ] **4.3 Delivery: blocked on 7G** (`runtime.ts`: `prompt`/`promptIn`/`start`/`steer`/`resume`
  pass it, the node gains `clientContext`, the provider text gains the block; `agent/rpc.ts` passes
  `context`). Recorded on #319; the issue stays open.
- [ ] **4.4 Spec.** Control-plane §9 `ClientContext` bullet "Design (2026-11-20, #319)" and the
  owner decision; agent-runtime spec (prompt payload rows, the block beside hook context); arch
  §17 note; plugins spec ~562 a pointer.
- [ ] **4.5 Verify.** Contracts and finisherd agent tests, typecheck, gates, the full set.

## Task 6 (#347, follow-up of #320): the op stream after a rebuild, and a commit's notice lost to the sliding hub

**Today.** The stream loop shared by `ops.subscribe` and `patches.subscribe` (`apps/finisherd/src/op-stream.ts`)
tracks the generation it accounts for as `known: {incarnation, n?}`. A rebuild's ending produces
`{incarnation}` without `n` (`hubs.ts` `Ending.produces`), and `sameAs(g, known)` with `n` undefined
accepts every generation of that incarnation: after the rebuild marker passes, a later rewind whose
marker is still pending lets a record (or a patch) of the new history through against revs reported
under the old one. Separately, the hub is a sliding `PubSub` (`Channel`, capacity per hub): older
items (a retried commit's republished record, a duplicate) can push out the last commit's notice,
`look` drops the survivors as duplicates (`rev <= last`), and the subscriber waits with that rev in
the log until another commit. The hub already numbers every publication (`Stamped.n`, `gapless`,
used by `project.events` to end on a lost item).

### Open design points (recommendations; decided by the design review)

- **R-1 After a rebuild.** (a) When an ending without `n` passes, force a log read (`fillTo` to the
  head, or a sentinel "read now") and take `n` from that read's generation (`take`: `known.n`
  undefined and the same incarnation → `known = read.generation`); until then live records of that
  incarnation are not delivered directly but read from the log (as with a generation not yet
  accounted for). (b) Have the store's rebuild ending carry the new generation's `n` (fin-node event
  payload): exact, but touches the engine event and every producer. *Recommend (a)*: confined to
  the loop.
- **R-2 A lost notice.** (a) Track publication numbers with `gapless` per subscriber; when an item
  shows a gap (`lost(item)`), read the log from `last` to the head (a fill with an open target,
  cleared when a page brings nothing new) instead of trusting the survivors; (b) on a run of only
  duplicates, read the head. *Recommend (a)*: exact, the counter exists, and a gap is the only way a
  notice is lost.
- **R-3 Parity.** Both changes are in the shared loop, so `ops.subscribe` changes too: it reads the log
  after a rebuild and after a gap where it trusted the hub before. *Recommend*: accept (both are
  correctness fixes; the extra reads are rare).
- **R-4 Tests.** Fake hub/engine tests for each (`test/op-stream.test.ts` style): a rebuild then a
  pending rewind no longer lets a new-history record through; a burst of old duplicates that
  evicts the last notice still delivers that rev without another commit; both for ops and patches.

### Decisions (design review, 2026-11-20)

- **R-1** Decided (design review, 2026-11-20): (a) as a lazy pin. "Unpinned" is `known.n` absent (only
  after a rebuild ending passed). While unpinned no record is sent from the hub (`look` only raises
  `fillTo`), and the first log read of the same incarnation sets `known` to its generation (`take`),
  even an empty one; a rewind marker pins as before. Nothing is sent while unpinned.
- **R-2** Decided (design review, 2026-11-20): `gapless` per subscriber (made right after subscribing);
  an item that shows a gap marks the subscriber `behind`; once its inbox is empty and no page is held,
  it reads the head (on the engine open now, never reopening) and fills to it when it is past `last`.
- **R-3** Decided (design review, 2026-11-20): both sources change (`ops.subscribe` too): the same
  records in the same order; the bug case now ends with `GENERATION` before the wrong record, and a
  lost rev arrives without another commit.
- **R-4** Decided (design review, 2026-11-20): tests for both cases on ops and patches, plus guards (a
  pinned read does not end a healthy subscriber; a gap with nothing new costs no page read).

### Steps

- [x] **6.1 Tests first** (`test/op-stream.test.ts`, `test/patch-stream-loop.test.ts`).
- [x] **6.2 `op-stream.ts`** only (`hubs.ts` unchanged).
- [x] **6.3 Spec**: control-plane §9, the #320 design bullet.
- [ ] **6.4 Verify**: finisherd tests, the full set.

## Task 7 (#366, follow-up of #346): a patch page starts from the previous page's end state

**Today.** `Store::patches_page_at(branch, after, limit, max_bytes)` (`crates/fin-store/src/patches_at.rs`)
rebuilds its start state with `self.project_at(&id, after)` on every call (rewound from the head's
state or replayed from the nearest snapshot, up to `SNAPSHOT_EVERY` = 200 replays). A live read
starts one record behind the head (cheap); a deep catch-up cut by `max_bytes` rebuilds the start
state again for every page. After the page the loop holds the end state (`project`, `flat`) and drops
it. The store runs short calls on the libuv pool (`fin-node` `engine.rs` `with_store`, under the
engine's state mutex), so calls of one engine are serialized but may run on different threads.
`crates/fin-store/src/lib.rs` (the `Store` struct) is on a parked branch (additive edits only); the
one construction site is `open.rs` (not parked); `import/mod.rs` destructures `Store`.

### Open design points (recommendations)

- **K-1 Where the end state lives.** (a) A `Store` field `patch_end: RefCell<Option<PageEnd>>`
  (`PageEnd {branch_id, rev, generation, project, flat}`), set at the end of each non-empty page,
  read at the start of the next; two additive lines in `lib.rs`, one in `open.rs`, and the
  `import/mod.rs` destructure; (b) a process-wide `static Mutex<Vec<PageEnd>>` LRU in
  `patches_at.rs` keyed also by `db_path` (no `lib.rs` edit, but a global cache outliving stores);
  (c) a `thread_local!` (split across the libuv pool's threads: misses and N copies). *Recommend (a)*.
- **K-2 When it may be used.** Only when `after == end.rev`, the branch id is the same and the
  generation read at the start of this call's transaction equals `end.generation` (incarnation and
  `n`): within one generation the state after a rev of a branch's lineage is fixed (a rewind, an
  import replacing records or a rebuild bumps it). Otherwise `project_at` as today, and the entry is
  replaced at the end. *Recommend*; also drop it on any write that bumps the generation (not needed:
  the generation check covers it) and keep it for one branch only (the subscribed one; several
  branches' subscribers would thrash: acceptable, or one entry per branch, capped at 4?).
- **K-3 Memory.** One `Project` (plus its flat map) per store, or per branch with a cap. *Recommend*
  one per branch, at most 4 (an LRU `Vec`), so two subscribed branches do not evict each other.
- **K-4 Tests.** A store test: two consecutive pages, the second never calls `project_at` (a counter
  in a test hook, or a timing-free proof: damage a snapshot row / an inverse the rebuild would need
  after the first page, and the second page still answers); a page after a rewind (generation bump)
  rebuilds and equals `between` of `project_at` states; an entry for another branch is not used.

### Decisions (design review, 2026-11-20)

- **K-1** Decided (design review, 2026-11-20): (a), a private `Store` field `patch_ends:
  RefCell<patches_at::PageEnds>` (a list, not one `Option`): (b) outlives stores and (c) splits
  across the libuv pool; calls are serialized under the engine's state mutex, so a `RefCell` is
  enough. `lib.rs` gets the field and its doc, `open.rs` its init; `import/mod.rs` ends its
  destructure with `..` (no edit), fin-node is unchanged.
- **K-2** Decided (design review, 2026-11-20): a hit needs the same branch id, `after == end.rev`, the
  generation read at the start of the call's transaction equal to the entry's, and the txHash at
  `after` on the lineage equal to the one stored with the entry (a vanished row then misses and
  `project_at` answers as today; it also guards a path that forgets to bump). A hit takes the entry
  out (no clone); an entry is stored only for a non-empty page that ends below the head (at the head
  `project_at` is a clone). Checked: every `DELETE FROM txs` records a rewind; rebuilds and restored
  backups mint a new incarnation; nothing replaces a record in place. On a hit, damage at or below
  `after` is not reported for that page (its records are not decoded again; documented).
- **K-3** Decided (design review, 2026-11-20): at most 4 entries per store across branches, keyed
  `(branch id, rev)`, oldest evicted (tighter than the issue's "one per open branch": two catch-ups on
  one branch do not thrash, and the bound does not grow with branches). A page that reaches the head it sees keeps none.
- **K-4** Decided (design review, 2026-11-20): no test hook; proved by damage below the end rev, which
  only a rebuild reads: a hit; take-on-hit; a generation bump misses; a changed txHash misses;
  another branch misses; a `max_bytes` catch-up over ≥ 3 pages equals one uncut page; a page reaching
  the head stores nothing.

### Steps

- [x] **7.1 Tests first** (`crates/fin-store/tests/patches_at.rs`).
- [x] **7.2** `patches_at.rs` (`PageEnd`, `PageEnds` with `take`/`put`, the lookup and store),
  `lib.rs` (the field), `open.rs` (its init).
- [x] **7.3 Spec**: control-plane §9, the #346 sentence "Start-state reuse across pages is not built".
- **Review (2026-11-20, Codex, two rounds).** The head is refreshed fallibly (`head_of` answered the
  cached head on a read error); an end state replayed across a snapshot of the lineage is not kept
  (a seeded `.fsnap` is trusted where the log's replay may differ, so another reader's first page
  could start from a state its snapshot never had); that guard was withdrawn after round 3 showed it
  partial (K-5). Damage at the cursor on a hit: accepted.
- **K-5** Decided (design review, 2026-11-20): a seed that disagrees with its log is a store `verify`
  fails (`replay_matches_live`), and there the cold path has no single state per rev either
  (`state_near_head` flips between rewind and replay as the head moves): kept end states stay the
  replay's, documented on the method and in the spec; no snapshot-crossing guard (it cost healthy
  stores an end state at every multiple of 200 and was partial). Seeded-rebuild checking: follow-up issue.
- [ ] **7.4 Verify**: `cargo test -p fin-store`, clippy, fin-node compile, gates, the full set.
