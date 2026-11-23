# Arch D53 and D44: a subject on the principal, named predicates, undo per person — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking.

*Written 2026-11-23 (CET) for the owner's architecture decisions of 2026-11-19 (arch D53, D44).
Issues: #309 (D53 and D44), #242 (person checks outside the chain). Read for it: arch spec
`docs/specs/2026-11-01-finisher-architecture-design.md` rows D38, D39, D44, D53 and §6.4, §16,
§17; control-plane spec §3.2, §4.4; sub-project 4 spec §4.5 (Decisions 22, 25); agent spec §3.5,
§5.3, §7.5; plugins spec §6.1; plan `2026-11-19-arch-plugins.md` Task 1 decision 6; the schema-9
plan (`2026-11-19-arch-schema9.md` on branch `arch-d40-schema9`) Tasks 1–3.*

**State on 2026-11-23.** `sp7d-t20` has landed (`38af44ffd`), so #309's wait is over. U2 stage 1
has landed (`9415e2ac0`); `SCHEMA_VERSION` is 8 and the schema-9 branch holds only its plan.
`2026-11-19-arch-identity-gateway.md` names "Task D53 (#309)" but has no body for it: this plan
is that task. `auth.whoami`'s optional `author` (#339) is built (`packages/contracts/src/auth.ts`
`AuthWhoamiSuccess`, `chain/policy.ts` `whoamiAuthor`) and is unchanged here.

**Decided, not reopened here.** The principal gains an optional `subject`; UI and handlers gate
on scopes; kind checks sit behind named predicates; no roles or membership tables (D53). Undo is
per person across devices; records without a subject are the owner's; agent sessions keep their
own stacks; a person undoes an agent's work through rollback, recorded as the person acting
(D44). The owner's plugin data holder stays `owner`, another subject's is `subject-<id>`
(plugins plan Task 1 decision 6).

**Out of scope.** The identity seam's interface (who mints non-owner subjects; D38, #327, plan
`2026-11-23-arch-job-inputs.md` and `2026-11-23-arch-store-seam.md`). Roles, membership, per-subject project lists. Splitting the
plugin person process class by subject. A `subject` column on devices or credentials (every
paired device is the owner, control-plane §1.2).

## Scope

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 Contracts: `subject`, predicates, rule predicates | #309 | D53 | `arch-309-subject-contracts` | contracts (additive) |
| 2 Server binds the owner's subject | #309 | D53 | `arch-309-subject-bind` | server |
| 3 Call sites outside parked files | #309 | D53 | `arch-309-predicates` | refactor, no behaviour change |
| 4 Call sites in parked files; the gate | #309 | D53 | `arch-309-predicates-parked` | refactor + gate |
| 5 Person checks outside the chain | #242 | D53 | `arch-242-person-present` | fix |
| 6 Stack key in `fin-core`; record members `subject`, `stack` | #309 | D44, D39 | `arch-309-stack-key` | model step 10 (additive) |
| 7 Store and server: undo per person | #309 | D44 | `arch-309-undo-person` | store + server + `fin` |
| 8 Rollback recorded as the person acting | #309 | D44 | `arch-309-rollback-person` | server |
| 9 Specs | #309, #242 | D44, D53 | on each task's branch | docs |

Every branch is cut from `sp4c-edit-breadth`; Tasks 7 and 8 stack on Task 6's branch until it
merges.

## Review batches

- **Batch A (start now): Tasks 1, 2, 3, 5.** Ends with a Codex review of the four branches
  together (one diff against `sp4c-edit-breadth`), fixes, then merge in order 1, 2, 3, 5.
- **Batch B (after `sp7g-f21-plan-reach` lands): Task 4.** Codex review, merge.
- **Batch C (after schema 9 lands, see Dependencies): Tasks 6, 7, 8.** One Codex review of the
  stack, fixes, merge in order.

Task 9's spec edits ride each task's branch and are reviewed with its batch.

## Global constraints

- `rtk` prefixes every shell command. Conventional Commits; no `wip`.
- Non-test source files ≤ 600 lines. At the cap today: `apps/finisherd/src/handlers.ts` (596).
  Near it: `packages/contracts/src/scopes.ts` (445), `agent/reach.ts` (417). No task may grow
  `handlers.ts`; a predicate call must not be longer than the comparison it replaces there.
- Principal types stay hand-written Effect schemas in `packages/contracts`; record types
  (`Tx`) are generated from `fin-core` (`pnpm gates` runs `scripts/check-generated-types.mjs`).
- No new dependency.
- A wire change is additive (D39): an optional member, no protocol bump.
- One `CARGO_TARGET_DIR` per worktree, outside the checkout; `df -h` before a full build.

## Design (decided here unless marked for the owner)

1. **What a subject is.** The person a principal *is*, as an opaque id. Only person principals
   carry one: `local`, `console`, `device`. `agent`, `mcp` and `plugin` principals carry none:
   they are not a person, and who started them is on their session or credential row.
   - Decided (design review, 2026-11-23): as above. A `subject` on an agent principal would
     make "has a subject" useless as "is a person" and would pull an agent's records into a
     person's stack, against D44.
2. **Id format and where it is minted.** `SubjectId`: 1–64 characters of `[a-z0-9_-]`, starting
   with a letter or digit (a plain path part, so `subject-<id>` is a directory name without
   hashing). The open core mints none: it has one subject, the constant `OWNER_SUBJECT =
   "owner"`, reserved. Options: (a) *recommended:* the constant; (b) a ULID minted per server
   into server data.
   - Decided (design review, 2026-11-23): (a). Nothing that travels names the owner (point 4:
     records omit it), so a per-server id would identify nothing and would need a store, a
     backup rule and a "which server's owner" answer for a folder opened elsewhere. A cell's
     identity seam (D38) returns `"owner"` for the person who owns that server and its own ids
     for everyone else.
3. **What a local single-user server sets.** `LOCAL`, `CONSOLE` and every device principal
   (`Devices.principalOf`) carry `subject: "owner"`. `ANONYMOUS`, agent, MCP and plugin
   principals carry none. `auth.prove` and `auth.whoami` answer it inside `principal`.
4. **Author stamp.** Unchanged: the author stays the writer's label (`fin` or `$FIN_AUTHOR` for
   a person's `fin`, `device:<id>`, `agent:<role>:<session>`), stamped as today
   (`chain/policy.ts` `stampedAuthor`). `own` branch limits, 5E's agent-branch rules, the
   idempotency check `same_author` and `auth.whoami`'s `author` keep reading the exact author.
   The person is a separate, optional record member, `Tx.subject`, set only by the server and
   **omitted when the subject is the owner**. Options: (a) *recommended:* this; (b) stamp a
   person's author as `subject:<id>` and key stacks by author as today.
   - Decided (design review, 2026-11-23): (a). (b) loses which device wrote a record, changes
     every `own` limit, and still needs a non-equality rule for legacy authors. With (a) the
     legacy rule is the encoding: no `subject` means the owner, before and after.
5. **Undo-stack key.** A pure function in `fin-core`, `stack_key(subject, author)`:
   - `subject` present → `Subject(id)` (written `subject:<id>`);
   - else an author `<kind>:<rest>` with `kind` in `agent`, `mcp`, `plugin`, `policy`,
     `system` → `Own(author)` (written as the author);
   - else → `Owner` (written `owner`): `fin`, any `$FIN_AUTHOR`, `device:<id>`, every legacy
     person author.
   Stacks stay per branch (sub-project 4 Decision 22 is unchanged in that).
   - Decided (design review, 2026-11-23): as above. Consequence stated for the owner under
     Owner questions 2: `$FIN_AUTHOR` no longer separates a person's undo stacks.
6. **An undo or redo acting on another stack** (a phone undoing the desktop's edit; a rollback).
   The record carries `stack: "<key>"`, the stack it acts on, whenever a unit it names was not
   written under the record's own author; absent otherwise, so every record written today
   keeps its bytes. Stack derivation reads an undo/redo record's stack from `stack`, else from
   `stack_key` of its own subject and author.
   - Decided (design review, 2026-11-23): the marker is required, not decoration. A reader
     from before this step derives stacks by exact author; without a member it does not know,
     it would read such a record in full, keep the undone unit on its author's stack and offer
     to undo it again. With the member it goes partial and read-only from that record
     (schema-9 plan Task 3 points 2–4), which is the safe answer.
7. **Persisted format.** `Tx.subject` and `Tx.stack` are two optional members, absent at their
   defaults: one **additive** step, 9 → 10 (`minSchemaVersion: 9`), the first real one.
   - It cannot be done without a step: point 6. It needs nothing from schema 9's content (the
     asset record), only its Tasks 1–3 (step classes, the floor on a record, tolerant replay).
   - It *could* ride 9 (9 is breaking, so two optional members cost nothing there), if Task 6
     landed on `arch-d40-schema9` before that plan's Task 8. Not recommended: Owner question 1.
8. **Rollback as the person acting.** The rollback's `undo` and `redo` records carry the
   *caller's* author (`stampedAuthor(by) ?? authorOf(by)`) and subject, and `stack:
   "agent:<role>:<session>"`. They pop and push the session's stacks exactly as today's records
   under the session's author do, so `rollback-plan.ts` and a later rollback are unchanged.
   Only the server sets `stack` (the internal `registry.history` call, as `afterSeq` today);
   the chain strips `subject` and `stack` from every client payload, as it strips `via`.
   The outcome row keeps `details.rollback {toRun, by}`.
   - Decided (design review, 2026-11-23): as above. Residual, unchanged from today: the
     session's own `fin redo` can still redo a rollback's undo while the session is live.
9. **Predicates.** One module in contracts, pure functions over `{kind, id, human, subject?}`;
   the server adds two that need its stores. An RPC rule's `kinds` list becomes a named rule
   predicate, and a client asks `mayCall(principal, tag)` instead of reading `kind`.

---

## Task 1 (#309, D53): `subject`, the predicate module and rule predicates in contracts

**Problem.** `PrincipalSchema` is `{kind, id, scopes, projects, branches, human}`
(`packages/contracts/src/auth.ts:12-19`). Eighteen RPC rules gate on a kind list
(`packages/contracts/src/scopes-agent.ts:12,19` `SESSION_DRIVERS`, `CHILD_DRIVERS`, and the
`kinds:` rows at `:38-86`), enforced at `apps/finisherd/src/chain/authorize.ts:87-88`. Contracts
compare kinds inline at `scope-checks.ts:53` and `jobs.ts:64`. A client has no call that answers
"may this principal call this RPC" without reading `kind`.

**Files.** `packages/contracts/src/auth.ts`; `packages/contracts/src/principal-is.ts` (new);
`packages/contracts/src/scopes.ts` (`RpcRule`), `scopes-agent.ts`, `scope-checks.ts`, `jobs.ts`,
`index.ts`; tests `packages/contracts/src/principal-is.test.ts` (new),
`packages/contracts/src/scopes.test.ts`; `apps/finisherd/src/chain/authorize.ts` and
`chain/fixes.ts` (`wrongKind`) only for the renamed rule member.

**Open design points.**
1. **Predicate set.** *Recommended* (each a one-line function; names say the reason, not the
   kind): `isProved` (not `anonymous`; moves from `apps/finisherd/src/principal.ts:37`),
   `isPerson` (`subject !== undefined`), `isOwner` (`subject === OWNER_SUBJECT`), `isLocalCli`
   (`local`), `isConsole`, `isDevice`, `isAgentSession` (`agent`), `actsForAgent` (`agent` or
   `mcp`: today's `confinedPrincipal`, `media/render.ts:134`), `isCredential` (`agent`, `mcp`,
   `device`, `plugin`: `chain/policy.ts:59` `CREDENTIAL_KINDS`), `isRevocable` (`agent`, `mcp`,
   `device`: `connections.ts:300`), `samePrincipal(a, b)` (kind and id), `agentSessionIdOf(p)`
   (`p.id` for an agent, else `undefined`).
   - Decided (design review, 2026-11-23): this set; a predicate is added only with a second
     call site, a single-use check takes the nearest one.
2. **Rule predicates.** (a) *Recommended:* `RpcRule.kinds?: PrincipalKind[]` becomes
   `RpcRule.only?: RuleWho` with `RuleWho = "people" | "peopleOrParent"`, evaluated by
   `RULE_WHO[who](principal)` in `principal-is.ts` (`people`: `isLocalCli || isConsole ||
   isDevice`; `peopleOrParent`: that or `isAgentSession`). `agent.approval.wait`'s inline
   `[...SESSION_DRIVERS, "agent"]` (`scopes-agent.ts:60`) is `peopleOrParent`. (b) Replace
   them by scopes only: an agent session holds `agent.run` for its children, so a scope
   cannot tell a person from a parent today without a new scope per row.
   - Decided (design review, 2026-11-23): (a). `SESSION_DRIVERS` and `CHILD_DRIVERS` stay
     exported for one release as the lists `RULE_WHO` is tested against, marked deprecated.
     The refusal stays `SCOPE_DENIED {reason: "principalKind"}` with the same details.
3. **Client gate.** `mayCall(principal, tag, payload?, facts?)` in `scope-checks.ts`: the
   rule's scopes held, `only` satisfied, human-only scopes need `human`. It is what a UI greys
   a control by; the server's chain stays the authority.
4. **Schema.** `subject: Schema.optionalKey(SubjectIdSchema)` on `PrincipalSchema`;
   `SubjectIdSchema` a pattern-checked string; `OWNER_SUBJECT` exported.

**Steps.**
- [ ] 1.1 Failing tests. `principal-is.test.ts` (new): a table of all seven kinds against every
  predicate; `RULE_WHO.people` equals membership in `SESSION_DRIVERS` and `peopleOrParent` in
  `CHILD_DRIVERS` for every kind; `SubjectIdSchema` accepts `owner`, `u_1`, refuses ``, `A`,
  `a/b`, 65 characters. `scopes.test.ts`: case "no rule names a kind list" (no rule has
  `kinds`), case "`mayCall` agrees with the chain's three checks" over every tag for a local, a
  device, an agent and an MCP principal; a principal with and without `subject` both decode,
  and one encoded without it has no `subject` key. Run
  `rtk pnpm vitest run packages/contracts/src/principal-is.test.ts packages/contracts/src/scopes.test.ts`:
  fails because the module, `only` and `mayCall` do not exist.
- [ ] 1.2 Implement the module, the schema member, `RpcRule.only`, the 18 rows, `mayCall`;
  `scope-checks.ts:53` → `isDevice`, `jobs.ts:64` → `isAgentSession`.
- [ ] 1.3 `chain/authorize.ts:87-88` reads `only` through `RULE_WHO`; `fixes.ts` `wrongKind`
  takes the `RuleWho` and lists the same kinds in `details` as before (a test in
  `apps/finisherd/test/chain.test.ts` pins the unchanged error body).
- [ ] 1.4 Verify (below). Commit `feat(contracts): optional subject on the principal and named principal predicates (#309)`.

**Verify.** `rtk pnpm vitest run packages/contracts apps/finisherd/test/chain.test.ts apps/finisherd/test/agent-reach.test.ts`;
`rtk pnpm gates`.

## Task 2 (#309, D53): the server binds the owner's subject

**Problem.** `LOCAL` and `CONSOLE` (`apps/finisherd/src/principal.ts:18-35`) and a device's
principal (`apps/finisherd/src/auth/devices.ts:355-357`) name no person, so nothing can say that
a phone and the desktop `fin` are one person. A paired device's subject can only be the owner
today: pairing has no account to choose from (`auth/pairing.ts`).

**Files.** `apps/finisherd/src/principal.ts`, `apps/finisherd/src/auth/devices.ts`,
`apps/finisherd/src/plugins/host/plugin-data.ts` (`dataHolder`); tests
`apps/finisherd/test/pairing.test.ts`, `apps/finisherd/test/plugins-data.test.ts`,
`apps/finisherd/test/handshake-vectors.test.ts`; `crates/fin/src/commands/whoami.rs` only if
1.x's check below fails.

**Open design points.**
1. **Devices store.** *Recommended:* no column; `principalOf` sets the constant. A column
   arrives with the identity seam, when a device can be someone else's.
   - Decided (design review, 2026-11-23): as recommended.
2. **`dataHolder`.** *Recommended:* keep its result for every principal that exists today
   (`owner` for local, console, device) and add the branch the plugins plan reserved: a person
   principal whose subject is not the owner maps to `subject-<id>`. Reachable only from a test
   until a seam mints such a subject; it pins the layout so no migration follows.
   - Decided (design review, 2026-11-23): as recommended.
3. **Audit and diagnostics.** The audit row's principal stays `{kind, id}`; `subject` is added
   to it only when it is not the owner (so today's rows keep their bytes).

**Steps.**
- [ ] 2.1 Failing tests. `pairing.test.ts`: case "a paired device proves as the owner's
  subject" (`auth.prove` and `auth.whoami` answer `principal.subject === "owner"`); a new case
  in `handshake-vectors.test.ts`: local and console principals carry it, an agent and an MCP
  credential's principal has no `subject` key. `plugins-data.test.ts`: `dataHolder` of a device
  principal with `subject: "u_1"` is `subject-u_1`, with `owner` is `owner`. Run them: fail
  because no principal has a subject.
- [ ] 2.2 Check `fin` tolerates the new member: `rtk cargo test -p fin --test cli_history` and
  the `whoami` unit tests against a server answer with `subject` (add one case to
  `crates/fin/src/commands/whoami.rs`'s tests); fix the reader only if it is strict.
- [ ] 2.3 Implement. Commit `feat(finisherd): local, console and device principals carry the owner's subject (#309)`.

**Verify.** `rtk pnpm vitest run apps/finisherd/test/pairing.test.ts apps/finisherd/test/plugins-data.test.ts apps/finisherd/test/handshake-vectors.test.ts apps/finisherd/test/stamped-author.test.ts`;
`rtk cargo test -p fin whoami`.

## Task 3 (#309, D53): call sites outside parked files

**Problem.** `apps/finisherd/src` compares a principal's kind inline on 69 lines in 37 files
(grep of 2026-11-23, below), plus two identity comparisons in `jobs/`. The console
(`apps/finisherd/src/console/`) has none: the six `kind ===` lines in
`console/commands/agent.ts` compare a credential-kind argument, not a principal.

Re-run before starting, since counts drift:
`rtk proxy grep -rnE 'kind\s*(===|!==)\s*"(anonymous|local|console|device|agent|mcp|plugin)"' apps/finisherd/src packages/contracts/src --include='*.ts' | grep -v '\.test\.'`

**Sites of this task, with the predicate each takes** (53 comparison lines in 32 files, plus
`chain/policy.ts`'s kind set and the two identity comparisons in `jobs/`).

| File | Lines | Predicate |
|---|---|---|
| `diagnostics.ts` | 156, 443 | `isLocalCli`, `isConsole` |
| `diagnostics.ts` | 506 | `isDevice` |
| `upgrade.ts` | 223 | `isLocalCli` |
| `net/settings-rpc.ts` | 100 | `isDevice` |
| `chain/authorize.ts` | 89, 120 | `isDevice` |
| `chain/resolve.ts` | 358, 468 | `isDevice` |
| `chain/chain.ts` | 80 | `actsForAgent` |
| `chain/chain.ts` | 253, 297 | `isDevice` |
| `chain/chain.ts` | 255 | `isProved` |
| `chain/chain.ts` | 294 | `isConsole` |
| `chain/policy.ts` | 59-67 (`CREDENTIAL_KINDS`) | `isCredential` |
| `auth/device-rpc.ts` | 69 | `isDevice` |
| `auth/pairing.ts` | 262 | `isConsole` |
| `auth/revoke.ts` | 86 | `samePrincipal` |
| `auth/revoke.ts` | 212 | `isDevice` |
| `auth/challenges.ts` | 93 | `isConsole`, `isDevice` |
| `auth/tickets.ts` | 44, 84 | `isLocalCli` |
| `connections.ts` | 300-301 | `isRevocable`, `isDevice` |
| `principal.ts` | 38 | re-export of `isProved` |
| `plugins/host/commands.ts` | 48 | `actsForAgent` |
| `plugins/host/keys.ts` | 36 | `isAgentSession` (an owner ref; `:35` `system` is not a principal kind and stays) |
| `agent/job-policy.ts` | 57, 71 | `isAgentSession` |
| `agent/credentials.ts` | 167 | `isLocalCli` |
| `agent/child-resume.ts` | 26, 32 | `isAgentSession` |
| `agent/rpc.ts` | 65, 116, 165, 233 | `agentSessionIdOf` |
| `agent/context.ts` | 124 | `agentSessionIdOf` |
| `agent/notes.ts` | 101 | `agentSessionIdOf` |
| `agent/approvals-rpc.ts` | 47, 73 | `isAgentSession` |
| `agent/approvals.ts` | 477, 522 | `isAgentSession` |
| `agent/outcomes.ts` | 245, 246 | `isAgentSession`, `actsForAgent` |
| `agent/rules.ts` | 430 | `isAgentSession` |
| `agent/review-link.ts` | 161 | `agentSessionIdOf` |
| `media/render.ts` | 134 | `confinedPrincipal` becomes an alias of `actsForAgent` |
| `media/render.ts` | 214 | `agentSessionIdOf` |
| `hooks/engine.ts` | 361 | `isAgentSession` |
| `hooks/credential.ts` | 161 | `isAgentSession` |
| `hooks/chain.ts` | 85, 92 | `agentSessionIdOf`, `isProved` |
| `reviews/workflow.ts` | 394 | `actsForAgent` |
| `reviews/verdicts.ts` | 42 | `actsForAgent` |
| `jobs/submit.ts` | 120 | `samePrincipal` |
| `jobs/access.ts` | 23 | `samePrincipal` |

Not sites (leave): `plugins/lifecycle.ts:232`, `plugins/registries.ts:211` (plugin kind);
`agent/credentials.ts:282`, `hooks/credential.ts:111`, `auth/handshake.ts:224` (credential
rows and refs); `media/render-hooks.ts:26`, `hooks/jobs.ts:46`, `reviews/workflow.ts:264`,
`reviews/verdicts.ts:41` (`system` and `policy` owners); `agent/codex/*`, `library/*`,
`media/template-gate.ts`, `jobs/kinds/media.matteEncode.ts` (other unions).

**Open design points.**
1. **String keys built from a kind** (`${p.kind}:${p.id}`: `chain/policy.ts:55` `authorOf`,
   `plugins/tables.ts:19` `actorOf`, `diagnostics.ts:156`, `chain/chain.ts:286`). Not kind
   checks; they stay.
   - Decided (design review, 2026-11-23): as stated.
2. **Server-only predicates.** `sessionOf(p, store)` is `store.get(agentSessionIdOf(p))` at
   each site; no shared helper, the stores differ.

**Steps.**
- [ ] 3.1 Characterisation first: run the suites that cover these files and record them green:
  `rtk pnpm vitest run apps/finisherd/test/chain.test.ts apps/finisherd/test/tickets.test.ts apps/finisherd/test/upgrade-limits.test.ts apps/finisherd/test/diagnostics-principals.test.ts apps/finisherd/test/pairing.test.ts apps/finisherd/test/device-revoke.test.ts apps/finisherd/test/challenges-device.test.ts apps/finisherd/test/agent-rollback.test.ts apps/finisherd/test/hooks-chain.test.ts apps/finisherd/test/reviews-authors.test.ts`.
- [ ] 3.2 Replace the table's sites, one commit per directory (`chain`, `auth`, `agent`,
  `hooks`, `media`+`reviews`+`jobs`, the rest). No behaviour change: 3.1's suites stay green
  after each commit. Subject `refactor(finisherd): principal kind checks in <dir> go through named predicates (#309)`.
- [ ] 3.3 The grep above lists only Task 4's files and the "not sites".

**Verify.** 3.1's command; `rtk pnpm vitest run apps/finisherd`; `rtk pnpm gates`.

## Task 4 (#309, D53): call sites in parked files, and the gate

**Problem.** Sixteen lines sit in files `sp7g-f21-plan-reach` changes: `handlers.ts:226, 235,
287, 590` (`agentSessionIdOf` ×2, `isDevice` ×2), `agent/reach.ts:152, 259, 270`
(`agentSessionIdOf`) and `:319-321` (`isAgentSession`), `plugins/host/reach.ts:30`
(`agentSessionIdOf`), `:61, 96` (`isAgentSession`), `plugins/host/hooks.ts:186`
(`actsForAgent`), `:253` (`isAgentSession`), `plugins/host/rights.ts:139` (`isAgentSession`).
Nothing stops a new inline comparison.

**Files.** Those five; `scripts/check-principal-kind.mjs` and its `.test.mjs` (new);
`scripts/gates.mjs`.

**Steps.**
- [ ] 4.1 Failing gate test (`scripts/check-principal-kind.test.mjs`): a fixture file with
  `p.kind === "device"` fails naming file and line; the same inside
  `packages/contracts/src/principal-is.ts` passes; a line ending `// kind-check: <reason>`
  passes (the escape for the "not sites" unions that share a member name, e.g. a credential
  ref's `agent`). Run `rtk pnpm test:gates`: fails, no script.
- [ ] 4.2 Replace the sixteen lines (line numbers will have moved: use the grep).
  `handlers.ts` must not grow.
- [ ] 4.3 Write the gate, mark the "not sites" that it would match, add it to `gates.mjs`.
- [ ] 4.4 Commit `refactor(finisherd): the last principal kind checks go through predicates, with a gate (#309)`.

**Verify.** `rtk pnpm test:gates`; `rtk pnpm gates`;
`rtk pnpm vitest run apps/finisherd/test/agent-reach.test.ts apps/finisherd/test/plugins-rights.test.ts apps/finisherd/test/plugins-hooks.test.ts apps/finisherd/test/plugins-commands-server.test.ts`.

## Task 5 (#242, D53): person checks outside the chain ask whether a person is present

**Problem.** The chain refuses human-only scopes to a human principal whose connection comes
from an agent's process (`chain/authorize.ts:41-51`, `Connections.agentOriginOf`,
`connections.ts:221`). Checks outside it read `principal.human` alone:
`plugins/plans.ts:111` (`allowDowngrade`), `plugins/plans.ts:170` (the plan row's `human`,
which `plugins/lifecycle.ts:122` then trusts), `handlers.ts:526` (`diagnostics.export` with
`content: true`).

**Files.** `apps/finisherd/src/principal.ts` (`personPresent`), `plugins/plans.ts`,
`plugins/rpc.ts` (`Asker`), `plugins/lifecycle.ts`, `handlers.ts` (one line; parked, see
Collisions); tests `apps/finisherd/test/plugins-lifecycle.test.ts`,
`apps/finisherd/test/diagnostics.test.ts`.

**Open design points.**
1. (a) *Recommended:* one server predicate `personPresent(p, origin)` = `p.human` and
   `origin()` is `undefined`, used by `authorize.ts:51` and the three sites; `Asker` gains
   `present: boolean`, computed where the RPC is received, and the plan row stores that.
   (b) Make each a human-only scope: `plugin.plan` and `diagnostics.export` are also called by
   agents without these options, so the scope would have to escalate on payload, which is the
   same check in another place.
   - Decided (design review, 2026-11-23): (a).

**Steps.**
- [ ] 5.1 Failing tests. `plugins-lifecycle.test.ts`: cases "a console principal from a
  session's process cannot plan a downgrade", "a plan it makes is not a person's plan and
  apply refuses it (`reason: planMaker`)". `diagnostics.test.ts`: case "`content: true` from a
  session's process exports without content". Run: all three pass the check today, so fail.
- [ ] 5.2 Implement; `authorize.ts` uses the same predicate (no behaviour change there).
- [ ] 5.3 Commit `fix(finisherd): person checks outside the chain refuse a console principal from an agent's process (#242)`.

**Verify.** `rtk pnpm vitest run apps/finisherd/test/plugins-lifecycle.test.ts apps/finisherd/test/diagnostics.test.ts apps/finisherd/test/chain.test.ts`.

## Task 6 (#309, D44, D39): the stack key in `fin-core`, and step 10

**Problem.** Stacks are derived per exact author: `derive_stacks(own, author, …)` skips every
record with `r.author != author` (`crates/fin-core/src/history/undo.rs:117-131`), and
`StackRec.author` is `intent.author` (`:107`). A phone (`device:<id>`) and the desktop (`fin`)
have two stacks. `Tx` (`crates/fin-core/src/tx.rs:14-60`) has no member for a person or for the
stack an undo acts on.

**Files.** `crates/fin-core/src/history/stack_key.rs` (new: `StackKey`, `stack_key`, parse and
display), `history/undo.rs`, `history/checkpoint.rs`, `history/mod.rs`; `crates/fin-core/src/tx.rs`
(two members beside `via`); `crates/fin-core/src/upgrade/` (the 9 → 10 `Additive` rows in the
tables the schema-9 plan's Task 1 creates) and `model/mod.rs` (`SCHEMA_VERSION`); generated
types in `packages/core-types`; tests `crates/fin-core/tests/undo.rs`,
`crates/fin-core/tests/undo_redo_props.rs`, `crates/fin-core/tests/undo_to_props.rs`.

**Open design points.**
1. **Signature.** `derive_stacks(own, key: &StackKey, merged_away)`; `StackRec` gains `key:
   StackKey` (filled in `StackRec::of`: an undo/redo record's `intent.stack`, else
   `stack_key(intent.subject, intent.author)`) and keeps `author` for messages. `plan_undo`,
   `plan_redo`, `plan_undo_to` take the key for the stack and the author for the record.
2. **When `stack` is written.** By the planner, never the caller: when the request names a
   stack, or when a unit it takes was written under another author than the record's. A person
   undoing their own author's unit writes no `stack` (bytes as today).
3. **Reserved author kinds** for `Own`: `agent`, `mcp`, `plugin`, `policy`, `system`. Step
   6.2 checks the list against every author the server chooses (`chain/policy.ts` `authorOf`,
   `agent/reach.ts:72` `sessionAuthor`, `reviews/auto-merge.ts:164` `policy:autoMerge`,
   `media/reprobe.ts`, `media/idem-author.ts`, `media/matte.ts`).
   - Decided (design review, 2026-11-23): a person's `fin` may still send such an author
     (`FIN_AUTHOR=agent:batch`) and then keeps a stack of its own; that is the supported way
     for a script to stay out of the person's undo.
4. **Class.** Additive under the schema-9 plan's Task 1 point 2: identity steps, two optional
   members, nothing existing changes meaning for a record that lacks them.

**Steps.**
- [ ] 6.1 Failing tests (`crates/fin-core/tests/undo.rs`): `stack_key` table (`fin`, `alice`,
  `device:d1` → owner; `agent:editor:s1`, `mcp:m1`, `policy:autoMerge` → own; any author with
  `subject: u_1` → `subject:u_1`); "two person authors share one stack" (edit by `fin`, edit
  by `device:d1`, undo as `device:d1` takes the device's, the next takes `fin`'s and the
  record carries `stack: "owner"`); "an edit by the other device clears the redo stack";
  "an agent's units are not on the owner's stack and the owner's are not on the agent's";
  "two subjects have two stacks"; "an undo with `stack` of a session, written under a person's
  author, pops the session's stack and lands on the session's redo stack"; "a record without
  `subject` or `stack` serialises as before" (byte equality with a schema-9 fixture apart from
  the version members). Run `rtk cargo test -p fin-core --test undo`: fails to compile
  (`StackKey` missing), then fails on the shared stack.
- [ ] 6.2 Implement `stack_key.rs`, the derivation, the planners; check point 3's list.
- [ ] 6.3 Step 10: the `Additive` rows, `SCHEMA_VERSION = 10`; strict input checks
  (`crates/fin-core/src/strict.rs`, `check_tx_fields`) accept the two members only from the server path (a client tx naming
  either is refused as an unknown field, as `via` from a client is stripped). The schema-9
  plan's gate test (its Task 1) must pass with a first additive row; its Task 3 tests gain one
  real case: a reader pinned at 9 goes partial at a record with `stack`.
- [ ] 6.4 Property tests: `undo_redo_props.rs` and `undo_to_props.rs` draw authors from two
  person authors and one agent author; the invariant "undo then redo restores the model"
  holds per key.
- [ ] 6.5 Regenerate types (`rtk pnpm gates` says how); re-bless fixtures the version bump
  touches, listing each in the commit body.
- [ ] 6.6 Commit `feat(fin-core): undo stacks keyed per person, with subject and stack on the record (schema 10, additive) (#309)`.

**Verify.** `rtk cargo test -p fin-core`; `rtk cargo clippy -p fin-core --all-targets`;
`rtk pnpm gates`.

## Task 7 (#309, D44): the store and the server undo per person

**Problem.** `HistoryReq.author` is both whose stacks and the record's author
(`crates/fin-store/src/history_ops/undo.rs:21-47`); `Store::undo_stacks(branch, author)`
(`:89-96`) and `NOTHING_TO_UNDO {branch, author}` name an author. The chain stamps an author
and nothing else (`apps/finisherd/src/chain/chain.ts:87-96, 299-303`). `fin` tells the user
"undo and redo act on edits by author …; set FIN_AUTHOR to act as another author"
(`crates/fin/src/commands/history.rs:220`, `crates/fin/src/registry.rs:297`).

**Files.** `crates/fin-store/src/history_ops/undo.rs`, `history_ops/mod.rs` (`SqlLog`
`stack_records`: selects `subject` and `stack`), `history_ops/checkpoint.rs`,
`crates/fin-store/src/commit.rs` (server-set `subject` on a commit); `crates/fin-node` (the
request passes through); `apps/finisherd/src/chain/chain.ts` (`stampAuthor` gains the subject),
`chain/client-via.ts` (`withoutClientVia`, `chain.ts:245`: also strips a client's `subject` and
`stack`), `chain/policy.ts` (`stampedSubject`);
`packages/contracts/src/history.ts` (no payload member: both are server-set);
`crates/fin/src/commands/history.rs`, `registry.rs`; tests `crates/fin-store/tests/undo.rs`,
`crates/fin-store/tests/idem_principal.rs`, `apps/finisherd/test/history.test.ts`,
`apps/finisherd/test/stamped-author.test.ts`, `crates/fin/tests/cli_history.rs`.

**Open design points.**
1. **Request.** `HistoryReq` gains `subject: Option<String>` and `stack: Option<String>`
   (`deny_unknown_fields` stays). The stack acted on is `stack`, else `stack_key(subject,
   author)`. `same_author` (`commit.rs:331`) is unchanged: a txId retry is the writer's.
2. **`stampedSubject(p)`.** `undefined` for the owner and for every principal without a
   subject; the id otherwise. So the open core writes no `subject` at all.
3. **Errors.** `NOTHING_TO_UNDO` / `NOTHING_TO_REDO` details gain `stack` beside `author`.
4. **`fin` text.** The fix and the summary say "your edits on this branch (every device)";
   the `FIN_AUTHOR` hint goes. An output-contract change of `fin` (D54): list it in the
   errors plan's ledger when that exists.

**Steps.**
- [ ] 7.1 Failing tests. `crates/fin-store/tests/undo.rs`: "a second device undoes the first
  device's edit" (authors `fin` and `device:d1`); "an agent's undo never takes a person's
  unit and a person's never an agent's"; "a retry of a cross-author undo answers its record";
  "a follower that imports a cross-stack undo derives the same stacks"; "`NOTHING_TO_UNDO`
  names the stack". `history.test.ts`: case "a device's `history.undo` takes the local `fin`'s
  edit"; "a client `subject` or `stack` in the payload is not stored". `cli_history.rs`: the
  new messages. Run `rtk cargo test -p fin-store --test undo` and the vitest files: fail on the
  separate stacks.
- [ ] 7.2 Implement store, node, chain.
- [ ] 7.3 Existing tests that model two people by two plain authors: move each to an agent
  author on one side or to two subjects through `HistoryReq.subject`, keeping what the test
  was about; list the changed cases in the commit body. Find them with
  `rtk proxy grep -rln "FIN_AUTHOR" crates apps packages` (19 files on 2026-11-23).
- [ ] 7.4 Commit `feat(store): a person's undo spans their devices; agents keep their own stacks (#309)`.

**Verify.** `rtk cargo test -p fin-store -p fin-node -p fin`;
`rtk pnpm vitest run apps/finisherd/test/history.test.ts apps/finisherd/test/stamped-author.test.ts apps/finisherd/test/chain.test.ts`.

## Task 8 (#309, D44): a rollback is recorded as the person acting

**Problem.** A rollback writes its undo and redo records under the session's author
(`apps/finisherd/src/agent/rollback.ts:219-222`); the person appears only in the outcome's
`details.rollback.by` (`agent/outcomes.ts:170`). The record does not say a person acted.

**Files.** `apps/finisherd/src/agent/rollback.ts`; tests
`apps/finisherd/test/agent-rollback.test.ts`, `apps/finisherd/test/agent-rollback-plan.test.ts`.
`rollback.ts` is 359 lines; no split needed.

**Steps.**
- [ ] 8.1 Failing tests (`agent-rollback.test.ts`): "the rollback's undo record carries the
  caller's author and `stack` of the session" (a device caller: author `device:<id>`, `stack:
  agent:<role>:<session>`); "a parent's rollback carries the parent session's author";
  "a second rollback to a later run redoes the first one's undo" and "the reversal after a
  failure on one branch" still pass with the new authors; "the person's own `history.undo`
  afterwards does not take the session's units". Run: the first two fail on the author.
- [ ] 8.2 `#write` passes `author: stampedAuthor(by, hooks) ?? authorOf(by)`, the caller's
  subject and `stack: sessionAuthor(s)`; the guard stays the session's reach.
- [ ] 8.3 Commit `feat(agent): a rollback is written as the caller acting on the session's stack (#309)`.

**Verify.** `rtk pnpm vitest run apps/finisherd/test/agent-rollback.test.ts apps/finisherd/test/agent-rollback-plan.test.ts apps/finisherd/test/agent-reach.test.ts`.

## Task 9: specs

- [ ] 9.1 (with Tasks 1–4) "Design (2026-11-23, #309): …" in control-plane §3.2 (the subject:
  which kinds carry it, `OWNER_SUBJECT`, the id format, the predicate set, `RpcRule.only`,
  `mayCall`), agent spec §3.5 and §7.5 (`kinds` → `only`), arch §16 and the "Identity" row of arch §5's
  seam table (built: subject; not built: a seam that mints others). Mark D53 built in the decision tables.
- [ ] 9.2 (with Task 5) "Design (2026-11-23, #242): …" in control-plane §4.4 and plugins spec
  §7.1: `personPresent`.
- [ ] 9.3 (with Tasks 6–8) "Design (2026-11-23, #309): …" in sub-project 4 §4.5 (Decisions 22
  and 25 amended: the stack key, `Tx.subject`, `Tx.stack`, the reserved author kinds,
  `$FIN_AUTHOR` is a label), §4.9.6 (step 10, additive), arch §6.4, control-plane §4.4, agent
  spec §5.3 (rollback's record). Mark D44 built.
- [ ] 9.4 Close #309 and #242 citing the merge commits; open issues for: the identity seam
  minting non-owner subjects and a `subject` on device rows; the plugin person process class
  split by subject (plugins plan Task 1 decision 6); whether a live session may redo a
  person's rollback.

## File ownership

| Task | Owns (creates or edits) |
|---|---|
| 1 | `packages/contracts/src/{auth,principal-is (new),scopes,scopes-agent,scope-checks,jobs,index}.ts`, `principal-is.test.ts` (new), `scopes.test.ts`; `apps/finisherd/src/chain/{authorize,fixes}.ts` (the `only` read) |
| 2 | `apps/finisherd/src/principal.ts`, `auth/devices.ts`, `plugins/host/plugin-data.ts` |
| 3 | the 32 files of its table (after Task 2 for `principal.ts`, after Task 1 for `chain/authorize.ts`) |
| 4 | `apps/finisherd/src/handlers.ts`, `agent/reach.ts`, `plugins/host/{reach,hooks,rights}.ts`; `scripts/check-principal-kind.{mjs,test.mjs}` (new), `scripts/gates.mjs` |
| 5 | `apps/finisherd/src/plugins/{plans,rpc,lifecycle}.ts`; one line each in `principal.ts`, `chain/authorize.ts`, `handlers.ts` (after Tasks 2, 3, 4 respectively, or rebased) |
| 6 | `crates/fin-core/src/history/{stack_key (new),undo,checkpoint,mod}.rs`, `tx.rs`, `upgrade/` step rows, `model/mod.rs`; generated types |
| 7 | `crates/fin-store/src/history_ops/{undo,mod,checkpoint}.rs`, `commit.rs`; `crates/fin-node` request types; `apps/finisherd/src/chain/{chain,policy,client-via}.ts`; `crates/fin/src/commands/history.rs`, `registry.rs` |
| 8 | `apps/finisherd/src/agent/rollback.ts` |
| 9 | the spec sections named, on each task's branch |

No two tasks of one batch edit the same file except where the table says "after".

## Dependencies

- **Can start now:** Tasks 1, 2, 3, 5 (`sp7d-t20` and AM-Q6's `agentOriginOf` have landed).
- **Task 4** waits for `sp7g-f21-plan-reach` (it edits all five files).
- **Tasks 6–8** wait for schema 9 on `sp4c-edit-breadth`: at least the schema-9 plan's Tasks
  1–3 (step classes, `minSchemaVersion`, tolerant replay) and its Task 8 (so 10 follows 9).
  They need nothing from 7G or 6F.
- Task 7 needs Task 2 (a device has the owner's subject) only for its server tests; the store
  work does not.

## Collisions

- **7G `sp7g-f21-plan-reach`:** `handlers.ts`, `agent/reach.ts`, `plugins/host/{reach,hooks,rights}.ts`
  (and `command-rpc.ts`, `command-run.ts`, `processes.ts`, which this plan does not edit).
  Task 4 and Task 5's `handlers.ts` line go after it.
- **A1 `arch-d40-schema9`:** `crates/fin-core/src/upgrade/`, `model/mod.rs`, `tx.rs`-adjacent
  record code, fixtures. Batch C starts after it merges; never in parallel.
- **P4 plugins (`plug-451-artifact-schema`, `arch-186-plugin-command-identity`,
  `arch-313-artifact-kinds`), P3b (`p3-*`), 7H, 7E-2 (`sp7e2-t10`), 6B-2, `svg-fonts`,
  `win-followups`, `mac-hook-ready`:** no file in common on 2026-11-23
  (`git diff --name-only home/sp4c-edit-breadth...home/<branch>` against this plan's files).
  `arch-186` changes how a plugin command's tx is authored: Task 7's `stampAuthor` edit
  rebases over it if it touches `chain/chain.ts` before merging.
- **AG1 agent safety** (branch unknown): likely `agent/approvals.ts`, `agent/rules.ts`,
  `chain/authorize.ts`. Task 3's commits are per directory so the `agent` one can wait.
- **S1 store and sync** (branch unknown): likely `crates/fin-store/src/history_ops/`,
  `commit.rs`, `import/`. Task 7 must sequence with it; the store owner decides the order.
- **Plans drafted in parallel:**
  - `2026-11-23-arch-registries.md` (#230): moves scopes, RPC lists and gates into
    per-feature modules; collides on `packages/contracts/src/scopes-agent.ts`, `scopes.ts`,
    `scope-checks.ts`, `scripts/gates.mjs`. Task 1 lands first (it renames one rule member in
    18 rows); if registries lands first, Task 1 applies the rename in the new modules.
  - `2026-11-23-arch-job-inputs.md` and `2026-11-23-arch-store-seam.md` (D38 #327): its identity seam returns a subject and
    scopes. It must use `SubjectIdSchema`, `OWNER_SUBJECT` and "the server's owner is
    `owner`" from Task 1, and owns everything this plan lists as out of scope.
  - `2026-11-23-arch-seen-rev.md` (D41): `chain/chain.ts`, `crates/fin-store/src/commit.rs`
    and `packages/contracts/src/history.ts` are likely shared with Task 7; D41 first, since it
    changes payloads and this does not.
  - `2026-11-23-arch-errors.md` and `2026-11-23-arch-fin-commands.md` (D51, D54): `crates/fin/src/commands/history.rs`,
    `registry.rs` and error details (`NOTHING_TO_UNDO`); Task 7 point 4 reports its changes
    there.
  - `2026-11-23-arch-client-gates.md` and `2026-11-23-arch-client-additions.md` (D49, D50): a client gate should call `mayCall` (Task 1).
  - `2026-11-23-arch-vocabularies.md` (D47/D48): if it takes a persisted step, it and Task 6
    must agree who is 10 and who is 11; both are additive, the order does not matter.

## Spec corrections

- **Control-plane §3.2, D53 note:** "the person it acts for" → "the person the principal is;
  `agent`, `mcp` and `plugin` principals carry none". The same phrase in arch §16.
- **Control-plane §3.2 and agent spec §7.5** list `SESSION_PEOPLE_READS` and
  `SESSION_REFUSED_RPCS` (`agent/reach.ts:284, 299`) as kind checks: they are RPC lists applied
  to an agent session, already behind `deps.reach.covers`; after Task 4 only their `kind`
  reads change. Wording: "…apply to a principal `isAgentSession` names".
- **Agent spec §5.3 (D44 note):** "writes its undo records under the session's author with
  the caller as actor" stays true until Task 8; the note's "Design:" line is answered by
  design point 8.
- **Sub-project 4 Decision 25** ("Stacks are keyed by `Tx.author`; `fin` sends `$FIN_AUTHOR`"):
  after Task 7, "`$FIN_AUTHOR` is the record's author label; the stack is the person's".
- **Arch D53** says plugin data is keyed by "subject or session"; the built layout
  (`plugins/pdata/<plugin>/<project>/<holder>/`) also has `cred-<kind>-<id>` and `mcp-<id>`
  holders (plugins plan Task 1 decision 2). Proposed wording: "by subject, session or
  credential".
- **Issue #309's comment** says the undo-key part waits for U2 stage 1: it has landed; the
  wait is now schema 9's step machinery (Dependencies).

## Owner questions

1. **Which model step carries `Tx.subject` and `Tx.stack`?**
   1. Their own additive step 10, after schema 9 lands.
   2. Ride schema 9 (free there, since 9 is breaking): Task 6 lands on `arch-d40-schema9`
      before that plan's Task 8.
   3. No step: land the stack rule as part of "schema 9's reader contract" with no marker.
   Recommendation: 1. It keeps a running stream's scope fixed and gives D39's additive path
   its first real step; the cost is one more fixture re-bless. (3 is unsafe once any schema-9
   build exists without the rule.)
2. **`$FIN_AUTHOR` stops separating undo stacks for a person** (D44's "per person" applied to
   `fin`): `FIN_AUTHOR=alice fin undo` then undoes the owner's last edit, whoever's label it
   carries. Confirm, or keep a way out.
   1. Confirm; a script that wants its own stack names itself `agent:<name>`.
   2. Any explicit `$FIN_AUTHOR` keeps its own stack (only `fin`'s default and devices merge).
   Recommendation: 1. One rule for legacy and new records, and D44 says "the owner's" for
   every record without a subject; 2 would leave one person with several stacks again.
