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
- [ ] **2.5 Create without a folder:** blocked on E-5 (owner question on #318).
- [ ] **2.6 Console.** `finisherd project list [--json]` (dispatched before the target check).
- [ ] **2.7 Spec.** Control-plane §1.2, §4.4 stage 3, §4.5 scope table, §5.7, §9, the Decision 20
  row; arch §6.6 and §17 "not built" notes.
- [ ] **2.8 Verify.** `cargo test -p fin-core -p fin-journal`, the fin-node rebuild, contracts and
  finisherd tests, typecheck, gates, the full set, `pnpm e2e`.
