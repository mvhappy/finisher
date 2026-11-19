# Architecture decisions, stream C: plugin runtime and contract — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking. **Every task is test-first: write the failing tests, run them and see them fail for the stated reason, then implement.**

**Scope.** The plugin rows of the owner's architecture decisions of 2026-11-19 (arch §2, D45, D46, D48, D53) and the lifecycle gap found with D48, one Gitea issue per task, each on its own branch from the integration branch, landed before the next starts:

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 | #310 | D53 | `arch-310-plugin-data-key` | code |
| 2 | #328 | (gap, plugins §5.3) | `arch-328-pinned-versions` | code or rule |
| 3 | #311 | D45 | `arch-311-sdk-surface` | code |
| 4 | #312 | D46 | `arch-312-315-design` | design only |
| 5 | #315 | D48 | `arch-312-315-design` | design only |

Not in this stream: #300 (host API feature ids, waits for 7G and 6E), #313 (waits for 8C).

**Global constraints.** `AGENTS.md`; parked branches are not touched (only the smallest additive edit in a file on their list, named in the handoff); host-API version numbers stay as they are (Task 3 records the bump it needs for whoever lands after `sp7g-d9-model` and `sp6e-j`).

---

## Task 1: plugin data keyed by plugin + project + holder (#310, arch D53)

**Problem.** `pluginData` lives in `plugins/data/@pub/name/<project|_>/` for uniform `person`/`system` rights and otherwise in `plugins/authdata/@pub/name/<project|_>/<class>.<rightsHash>.<generation>/` (`apps/finisherd/src/plugins/host/authority.ts`). A class's generation bumps on every credential mint or end in an agent tree, so an agent's data is deleted when it spawns a child (`processes.ts` `drain` → `removeClassAuthData`), and a child with other rights never sees it. D53: key by plugin + project + subject or session, not by a rights hash. There is no `subject` on the principal yet (#309): key by session for agents and by the principal for people now, shaped so a subject slots in later. Process memory and per-key temp keep the authority key (plugins spec §3.3's D53 note).

**Files.** New `apps/finisherd/src/plugins/host/plugin-data.ts` (holder, path, migration, removal, sweep), `authority.ts` (data code moves out), `family.ts` (`pluginDataFor`), `processes.ts` (*parked file, additive call-site edits only*: imports, the drain no longer removes data, the credential watch removes ended holders, `bind` runs the migration), `dev.ts` (`devDataDir`), `crates/fin-sandbox/src/spawner/grants.rs` + `grants_data_tests.rs` (`PLUGIN_DATA_ROOTS`), `crates/fin-registry/src/store.rs` (`data_root`, purge), `crates/fin-plugin-api` doc comments (`context.rs`, `permission.rs`; regenerate TS types), tests `apps/finisherd/test/plugins-data.test.ts` (new), `plugins-authority.test.ts`, `plugins-host-family.test.ts`; specs: plugins §3.3, §5.1, §16.1, §19 row 37; plugins-first-class §6.1.

**Open design points** (recommendation first):

1. **The holder per caller.** (a) *Recommended:* the holder follows the class part of the process key, so one warm process always serves one holder: `owner` for every person principal (`local`, `console`, `device`; a local server has one person, its owner); `session-<root session id>` for an agent tree; `system` work (see 2); `<kind>-<id>` for any other principal (MCP). (b) Per principal id for people (`local`, `console`, `device-<id>`): the CLI, the console and a phone stop sharing a plugin's data, a user-visible change.
2. **`system` work.** (a) *Recommended:* shares `owner` (today `system` and `person` share `data/`; library stages keep what person-run work stored). (b) Its own `system` holder: the existing shared data goes to one of them only.
3. **A child session narrower than its root.** (a) *Recommended:* the tree's holder (`session-<root>`): the child reads and writes what its tree stored; it still runs in its own warm process (other rights hash) and every host call is narrowed to its rights. This is D53's trade: persistent state is not separated by rights any more. (b) Its own `session-<id>`: the process key would then have to carry the session too, else a warm process shared by two sessions of equal rights holds one data grant fixed at spawn.
4. **Lifetime.** *Recommended:* a holder's directories are removed when nobody can reach them any more: `session-<root>` when the root session's credential ends, `<kind>-<id>` when that credential ends; `owner` and `system` only by `plugin rm --purge-data`. Generation bumps never touch data. At start (`watch`), holders of credentials that are no longer live are swept (an end recorded while the host was down).
5. **Layout and migration.** (a) *Recommended:* one new root, `plugins/pdata/@pub/name/<project|_>/<holder>/` (a new name, so old and new layouts are never confused). At host start, before anything is served: each `data/@pub/name/<project>/` is renamed to `pdata/@pub/name/<project>/owner/` (atomic per directory; a target that already exists is kept and the source left with a warning); `authdata/` is removed (its contract was deletion at every generation change, so nothing relied on it); empty `data/` levels are removed. (b) Keep `data/` and add the holder level under a layout marker file: a crash between marker and moves leaves a mixed tree. (c) Carry `authdata/` agent directories to `session-<root>`: several rights hashes per tree make the choice arbitrary.
6. **Subject later.** *Recommended:* `dataHolder(owner, rootSessionOf)` is the one function; when #309 gives principals a `subject`, a person principal with a subject maps to `subject-<id>` (and the person class of the process key splits by subject in #309's plan), while `owner` stays the data of the server's owner, as D44 makes records written before a subject the owner's.

**Steps.**
- [ ] **1.1 Failing tests (TS).** `plugins-data.test.ts`: `dataHolder` per owner kind (local/console/device → `owner`, system → per decision 2, an agent with a root → `session-<root>`, without → `session-<id>`, MCP → `mcp-<id>`); `pluginDataPath` under `plugins/pdata/…/<holder>`; **the bug:** a root session's data survives `authorityChanged` (a child minted) and the child of the same tree gets the same directory; data of `session-<root>` is removed when the root's credential ends, an MCP holder at its end; the start sweep removes holders whose credential is not live and keeps `owner`; the migration moves `data/@p/n/<proj>` to `pdata/@p/n/<proj>/owner`, removes `authdata/`, is idempotent and keeps an existing target. Run: fail (no module).
- [ ] **1.2 Failing tests (Rust).** `grants_data_tests.rs`: `plugins/pdata/@acme/tool/p1/owner` maps in both modes; the old roots, the root itself, one level above or below, and a non-plain holder are refused. `fin-registry` store: `remove(…, purge_data)` deletes `pdata/@pub/name` (and a legacy `data/@pub/name`). Run: fail.
- [ ] **1.3 Implement** `plugin-data.ts`; move `PLUGIN_DATA`, `pluginDataPath`, `jobDataDir`, `pluginDataAccess` there; delete `uniformClassRights`, `PLUGIN_AUTHDATA`, `removeClassAuthData`, `raiseFromAuthData`, `sweepAuthData` (generations no longer need raising from data). `processes.ts`: drain stops removing data; `watch` removes ended holders and runs the start sweep; `bind` runs the migration. `grants.rs`, `store.rs`, doc comments; regenerate types.
- [ ] **1.4 Update** `plugins-authority.test.ts` (data assertions move to the new file; the generation and process assertions stay), `plugins-host-family.test.ts` (an agent's grant is under `pdata/…/session-<root>`), `plugins-dev.test.ts` if `devDataDir` is asserted.
- [ ] **1.5 Specs**: "Design (2026-11-19, #310): …" in plugins §3.3, §5.1, §16.1 (and the as-built lines), §19 row 37, plugins-first-class §6.1.
- [ ] **1.6 Verify**: `pnpm --filter finisherd test plugins`, `cargo test -p fin-sandbox -p fin-registry`, clippy, typecheck, gates; full set before landing.
