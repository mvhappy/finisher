# Arch D53 and D44: a subject on the principal, named predicates, undo per person — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking.

*Written 2026-11-23 (CET) for the owner's architecture decisions of 2026-11-19 (arch D53, D44);
revised the same day after the Codex review. Issues: #309 (D53 and D44), #242 (person checks
outside the chain). Read for it: arch spec `docs/specs/2026-11-01-finisher-architecture-design.md`
rows D38, D39, D44, D53 and §6.4, §16, §17; control-plane spec §3.2, §4.4; sub-project 4 spec
§4.5 (Decisions 22, 25); agent spec §3.5, §5.3, §7.5; plugins spec §6.1; plan
`2026-11-19-arch-plugins.md` Task 1 decision 6; the schema-9 plan (`2026-11-19-arch-schema9.md`
on branch `arch-d40-schema9`) Tasks 1–3 and 8.*

**State on 2026-11-23.** `sp7d-t20` has landed (`38af44ffd`), so #309's wait is over. U2 stage 1
has landed (`9415e2ac0`); `SCHEMA_VERSION` is 8 and the schema-9 branch holds only its plan.
`2026-11-19-arch-identity-gateway.md` names "Task D53 (#309)" but has no body for it: this plan
is that task. `auth.whoami`'s optional `author` (#339) is built (`packages/contracts/src/auth.ts`
`AuthWhoamiSuccess`, `chain/policy.ts` `whoamiAuthor`) and is unchanged here.

**Decided, not reopened here.** The principal gains an optional `subject`; UI and handlers gate
on scopes; kind checks sit behind named predicates; no roles or membership tables (D53). Undo is
per person across devices; records without a subject are the owner's; agent sessions keep their
own stacks; a person undoes an agent's work through rollback, recorded as the person acting
(D44).

**Out of scope, deferred to the identity seam.** No plan of this effort defines the identity
seam (who mints a subject that is not the owner; D38). Everything that only such a subject can
reach waits for it and is one follow-up issue (Task 8.4): a persisted `subject` on records and
its propagation through commit, merge, cherry-pick, revert and undo; a `subject` in audit rows;
a `subject` column on devices and credentials; plugin data per subject at run time (the family
computes `holderOfClass(principalClass(job.owner))`, `plugins/host/family.ts:149`, and a command
job's owner is `{kind, id}`, `command-run.ts:139`, so a subject does not reach it today);
splitting the plugin person process class. Also out: roles, membership, per-subject project
lists.

## Scope

| Task | Issue | Arch row | Branch | Kind |
|---|---|---|---|---|
| 1 Contracts: `subject`, predicates, rule predicates | #309 | D53 | `arch-309-subject-contracts` | contracts (additive) |
| 2 Server binds the owner's subject | #309 | D53 | `arch-309-subject-bind` | server |
| 3 Call sites outside parked files | #309 | D53 | `arch-309-predicates` | refactor, no behaviour change |
| 4 Call sites in parked files; the gate | #309 | D53 | `arch-309-predicates-parked` | refactor + gate |
| 5a Person checks in the plugin planner | #242 | D53 | `arch-242-person-present` | fix |
| 5b Person check in `diagnostics.export` | #242 | D53 | on Task 4's branch | fix |
| 6 Undo per person, core to server | #309 | D44, D39 | `arch-309-undo-person`, stacked on `arch-d40-schema9` | model (rides the breaking 8 → 9 step) + store + server + `fin` |
| 7 Rollback recorded as the person acting | #309 | D44 | `arch-309-rollback-person`, stacked on Task 6 | server |
| 8 Specs, issues | #309, #242 | D44, D53 | on each task's branch | docs |

Branches are cut from `sp4c-edit-breadth` unless the table says stacked.

## Review batches

- **Batch A (start now): Tasks 1, 2, 3, 5a.** Ends with a Codex review of the four branches
  together (one diff against `sp4c-edit-breadth`), fixes, then merge in order 1, 2, 3, 5a.
- **Batch B (after `sp7g-f21-plan-reach` lands): Tasks 4 and 5b.** Codex review, merge; #242
  closes here.
- **Batch C (inside the schema-9 stack, see Dependencies): Tasks 6, 7.** One Codex review of
  the two branches, fixes; they merge with the schema-9 stack, not before it.

Task 8's spec edits ride each task's branch and are reviewed with its batch.

## Global constraints

- `rtk` prefixes every shell command. Conventional Commits; no `wip`.
- Non-test source files ≤ 600 lines. At the cap today: `apps/finisherd/src/handlers.ts` (596).
  Near it: `packages/contracts/src/scopes.ts` (445), `agent/reach.ts` (417). No task may grow
  `handlers.ts`; a predicate call must not be longer than the comparison it replaces there.
- Principal types stay hand-written Effect schemas in `packages/contracts`; record types
  (`Tx`) are generated from `fin-core` (`pnpm gates` runs `scripts/check-generated-types.mjs`).
- No new dependency.
- A wire change is additive (D39): an optional member, no protocol bump.
- Every merge leaves the workspace compiling: `rtk cargo check --workspace --all-targets` and
  `rtk pnpm gates` before each merge, not only at the end of a batch.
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
   - Decided (design review, 2026-11-23): (a). No record names the owner (point 4), so a
     per-server id would identify nothing and would need a store, a backup rule and a "which
     server's owner" answer for a folder opened elsewhere.
3. **What a local single-user server sets.** `LOCAL`, `CONSOLE` and every device principal
   (`Devices.principalOf`) carry `subject: "owner"`. `ANONYMOUS`, agent, MCP and plugin
   principals carry none. `auth.prove` and `auth.whoami` answer it inside `principal`.
4. **Author stamp.** Unchanged: the author stays the writer's label (`fin` or `$FIN_AUTHOR` for
   a person's `fin`, `device:<id>`, `agent:<role>:<session>`), stamped as today
   (`chain/policy.ts` `stampedAuthor`). `own` branch limits, 5E's agent-branch rules, the
   idempotency check `same_author` and `auth.whoami`'s `author` keep reading the exact author.
   The person is **not** derived into the author. Options: (a) *recommended:* this, with the
   person as a separate optional record member when a non-owner subject exists; (b) stamp a
   person's author as `subject:<id>` and key stacks by author as today.
   - Decided (design review, 2026-11-23): (a). (b) loses which device wrote a record, changes
     every `own` limit, and still needs a non-equality rule for legacy authors. With (a) the
     legacy rule is the encoding: a record that names no subject is the owner's, before and
     after. This plan writes no subject member at all, since the open core has only the owner
     (Out of scope); adding the optional member later is an additive step, because a record
     without it keeps its meaning.
5. **Undo-stack key of a record.** A pure function in `fin-core`, `stack_key(author)`:
   - an author `<kind>:<rest>` with `kind` in `agent`, `mcp`, `plugin`, `policy`, `system` →
     `Own(author)` (written as the author);
   - else → `Owner` (written `owner`): `fin`, any `$FIN_AUTHOR`, `device:<id>`, every legacy
     person author.
   Stacks stay per branch (sub-project 4 Decision 22 is unchanged in that).
6. **The stack a caller acts on comes from the authenticated principal, not from the label.**
   The chain refuses a principal whose author is not stamped (`local`, `console`) when the
   author it sends has a reserved kind prefix (`INVALID_REQUEST {field: "author", reason:
   "reservedAuthor"}`), on every write. So no person-written record can land in an `Own` stack,
   `stack_key` of a record always agrees with who wrote it, and `FIN_AUTHOR=agent:<role>:<id>
   fin undo` cannot reach a session's stack. A person reaches a session's stack only through
   rollback (point 8).
7. **Persisted format and the step.** Two changes: one optional member, `Tx.stack` (point 8),
   and a change of how *existing* records are read: a device's edit now clears the redo stack
   that `fin`'s undo filled, and a device may undo `fin`'s unit. Records that carry no new
   member change meaning, so this is **not additive** under the schema-9 plan's Task 1 point 2,
   and Task 3 point 4 would let a reader from before it keep writing (it could commit a `fin
   redo` the newer reader has cleared).
   - Decided (design review, 2026-11-23): it lands inside the one breaking 8 → 9 publication:
     Task 6 is stacked on `arch-d40-schema9` after that plan's Task 8 and merges with it, so
     every reader at 9 has the rule and `Tx.stack`. The alternative is a breaking step of its
     own (10). Owner question 1.
8. **Rollback as the person acting.** The rollback's `undo` and `redo` records carry the
   *caller's* author (`stampedAuthor(by) ?? authorOf(by)`) and `stack:
   "agent:<role>:<session>"`, the stack they act on. Stack derivation reads an undo or redo
   record's stack from `stack`, else from `stack_key` of its author. They pop and push the
   session's stacks exactly as today's records under the session's author do, so
   `rollback-plan.ts` and a later rollback are unchanged. `stack` is written only when it
   differs from the record's own key (a rollback), so every other record keeps its bytes.
   Only the server sets it: the internal `registry.history` call, as `afterSeq` today.
   The outcome row keeps `details.rollback {toRun, by}`.
   - Decided (design review, 2026-11-23): as above. Residual, unchanged from today: the
     session's own `fin redo` can still redo a rollback's undo while the session is live.
9. **Predicates.** One module in contracts, pure functions over `{kind, id, human, subject?}`.
   An RPC rule's `kinds` list becomes a named rule predicate with the same kind set, and a
   client asks `mayCall(principal, tag, payload)` instead of reading `kind`.

---

## Task 1 (#309, D53): `subject`, the predicate module and rule predicates in contracts

**Problem.** `PrincipalSchema` is `{kind, id, scopes, projects, branches, human}`
(`packages/contracts/src/auth.ts:12-19`). Eighteen RPC rules gate on one of five kind lists
(`packages/contracts/src/scopes-agent.ts`): `CHILD_DRIVERS` (`:38-51`, eight rows) and the
equal inline list at `:60`; `SESSION_DRIVERS` (`:54`, `:86`); `SESSION_OWN` (`:65-66`);
`PEOPLE` (`:79-82`); `["console"]` (`:99`). They are enforced at
`apps/finisherd/src/chain/authorize.ts:87-88`. Contracts compare kinds inline at
`scope-checks.ts:53` and `jobs.ts:64`. A client has no call that answers "may this principal
call this RPC" without reading `kind`.

**Files.** `packages/contracts/src/auth.ts`; `packages/contracts/src/principal-is.ts` (new);
`packages/contracts/src/scopes.ts` (`RpcRule`), `scopes-agent.ts`, `scope-checks.ts`, `jobs.ts`,
`index.ts`; tests `packages/contracts/src/principal-is.test.ts` (new),
`packages/contracts/src/scopes.test.ts`, `packages/contracts/src/agent.test.ts` (the parity
table at `:217-260`); `apps/finisherd/src/chain/authorize.ts` and `chain/fixes.ts`
(`wrongKind`) only for the renamed rule member.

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
   `RpcRule.only?: RuleWho`, one name per kind set that exists today:

   | `RuleWho` | Kinds, in the order the refusal lists them | Rows |
   |---|---|---|
   | `sessionDrivers` | `local`, `console`, `device` | `:54`, `:86` |
   | `childDrivers` | `local`, `console`, `device`, `agent` | `:38-51`, `:60` |
   | `sessionOwn` | `agent` | `:65-66` |
   | `people` | `console`, `device` | `:79-82` |
   | `consoleOnly` | `console` | `:99` |

   `RULE_WHO: Record<RuleWho, {kinds, test(principal)}>` lives in `principal-is.ts`; `kinds`
   is the list `wrongKind` puts into the refusal's details, unchanged in content and order.
   (b) Replace them by scopes only: an agent session holds `agent.run` for its children, so a
   scope cannot tell a person from a parent without a new scope per row.
   - Decided (design review, 2026-11-23): (a). `SESSION_DRIVERS`, `CHILD_DRIVERS`,
     `SESSION_OWN` and `PEOPLE` stay exported as `RULE_WHO[…].kinds`. The refusal stays
     `SCOPE_DENIED {reason: "principalKind"}` with the same details.
3. **Client gate.** `mayCall(principal, tag, payload?, facts?)` in `scope-checks.ts` mirrors
   the chain's stage-2 checks in their order: `only`; the payload-dependent `deviceOnly` rule
   (`chain/authorize.ts:89-91`: a non-device is refused when `ruleOf(tag).deviceOnly?.(payload)`);
   the rule's scopes held; human-only scopes need `human`. Documented as a UI hint: it cannot
   see stage-4 checks (a parent's own children, reach, rules), and the chain stays the
   authority.
4. **Schema.** `subject: Schema.optionalKey(SubjectIdSchema)` on `PrincipalSchema`;
   `SubjectIdSchema` a pattern-checked string; `OWNER_SUBJECT` exported.

**Steps.**
- [ ] 1.1 Failing tests. `principal-is.test.ts` (new): a table of all seven kinds against every
  predicate; for each `RuleWho`, `test` over all seven kinds equals membership in its `kinds`;
  `SubjectIdSchema` accepts `owner`, `u_1`, refuses ``, `A`, `a/b`, 65 characters.
  `agent.test.ts`: the parity table (`:217-260`) is migrated to name a `RuleWho` per row and
  still asserts, per rule and for all seven kinds, exactly the kinds it lists today.
  `scopes.test.ts`: case "no rule names a kind list"; case "`mayCall` agrees with the chain's
  stage-2 answer" over every tag and all seven kinds, including a `deviceOnly` payload from a
  device and from the console; a principal with and without `subject` both decode, and one
  encoded without it has no `subject` key. Run
  `rtk pnpm vitest run packages/contracts/src/principal-is.test.ts packages/contracts/src/scopes.test.ts packages/contracts/src/agent.test.ts`:
  fails because the module, `only` and `mayCall` do not exist.
- [ ] 1.2 Implement the module, the schema member, `RpcRule.only`, the 18 rows, `mayCall`;
  `scope-checks.ts:53` → `isDevice`, `jobs.ts:64` → `isAgentSession`.
- [ ] 1.3 `chain/authorize.ts:87-88` reads `only` through `RULE_WHO`; `fixes.ts` `wrongKind`
  takes the `RuleWho` (a test in `apps/finisherd/test/chain.test.ts` pins the unchanged error
  body for one rule of each of the five).
- [ ] 1.4 Verify (below). Commit `feat(contracts): optional subject on the principal and named principal predicates (#309)`.

**Verify.** `rtk pnpm vitest run packages/contracts apps/finisherd/test/chain.test.ts apps/finisherd/test/agent-reach.test.ts`;
`rtk pnpm gates`.

**Review fixes (Codex, 2026-11-23).**
- Five rule predicates, one per existing kind set, instead of two (finding 1; verified at
  `scopes-agent.ts:14, 21, 65-66, 79-82, 99`): `people`/`peopleOrParent` would have admitted
  `local` to rule writes and people to `agent.self`.
- The refusal's kind list and order are preserved, the real parity fixture is migrated, and
  `mayCall` covers `deviceOnly`.

## Task 2 (#309, D53): the server binds the owner's subject

**Problem.** `LOCAL` and `CONSOLE` (`apps/finisherd/src/principal.ts:18-35`) and a device's
principal (`apps/finisherd/src/auth/devices.ts:355-357`) name no person, so nothing can say that
a phone and the desktop `fin` are one person. A paired device's subject can only be the owner
today: pairing has no account to choose from (`auth/pairing.ts`).

**Files.** `apps/finisherd/src/principal.ts`, `apps/finisherd/src/auth/devices.ts`; tests
`apps/finisherd/test/pairing.test.ts`, `apps/finisherd/test/handshake-vectors.test.ts`;
`crates/fin/src/commands/whoami.rs` only if step 2.2's check fails.

**Open design points.**
1. **Devices store.** *Recommended:* no column; `principalOf` sets the constant. A column
   arrives with the identity seam, when a device can be someone else's.
   - Decided (design review, 2026-11-23): as recommended.
2. **Plugin data.** Unchanged: `holderOfClass` (`plugins/host/plugin-data.ts:44`) already maps
   local, console and device to `owner`, which is the owner's subject. `subject-<id>` holders
   stay reserved by name (the start sweep keeps them) and unbuilt.
3. **Audit and diagnostics.** Unchanged: rows keep `{kind, id}` (`control/audit.ts:158-166`).

**Steps.**
- [ ] 2.1 Failing tests. `pairing.test.ts`: case "a paired device proves as the owner's
  subject" (`auth.prove` and `auth.whoami` answer `principal.subject === "owner"`); a new case
  in `handshake-vectors.test.ts`: local and console principals carry it, an agent and an MCP
  credential's principal has no `subject` key. Run them: fail because no principal has a
  subject.
- [ ] 2.2 Check `fin` tolerates the new member: `rtk cargo test -p fin --test cli_history` and
  one new case in `crates/fin/src/commands/whoami.rs`'s tests against an answer with
  `subject`; fix the reader only if it is strict.
- [ ] 2.3 Implement. Commit `feat(finisherd): local, console and device principals carry the owner's subject (#309)`.

**Verify.** `rtk pnpm vitest run apps/finisherd/test/pairing.test.ts apps/finisherd/test/handshake-vectors.test.ts apps/finisherd/test/stamped-author.test.ts apps/finisherd/test/plugins-data.test.ts`;
`rtk cargo test -p fin whoami`.

**Review fixes (Codex, 2026-11-23).**
- The `dataHolder` branch for `subject-<id>` is dropped (finding 6; verified: there is no
  `dataHolder`, the function is `holderOfClass` over a class string, and neither the job owner
  nor the warm person process carries a subject). Run-time plugin data per subject is deferred
  with the identity seam.
- The non-owner audit member is dropped (finding 5): it had no storage or readback.

## Task 3 (#309, D53): call sites outside parked files

**Problem.** `apps/finisherd/src` reads a principal's kind inline in four forms. The console
(`apps/finisherd/src/console/`) has none: the six `kind ===` lines in
`console/commands/agent.ts` compare a credential-kind argument, not a principal.

Re-run before starting, since counts drift (all four forms):
- literal equality, 69 lines in 37 files on 2026-11-23:
  `rtk proxy grep -rnE 'kind\s*(===|!==)\s*"(anonymous|local|console|device|agent|mcp|plugin)"' apps/finisherd/src packages/contracts/src --include='*.ts' | grep -v '\.test\.'`
- switch dispatch: `rtk proxy grep -rnE 'switch \((\w+\??\.)+kind\)' apps/finisherd/src --include='*.ts' | grep -v '\.test\.'`
- set or list membership: `rtk proxy grep -rnE '\.(has|includes)\((\w+\??\.)+kind\)' apps/finisherd/src packages/contracts/src --include='*.ts' | grep -v '\.test\.'`
- identity pairs: `rtk proxy grep -rnE 'kind\s*(===|!==)\s*(\w+\??\.)+kind' apps/finisherd/src --include='*.ts' | grep -v '\.test\.'`

**Literal-equality sites of this task, with the predicate each takes** (53 lines in 32 files,
plus `chain/policy.ts`'s kind set and the identity comparisons in `jobs/`).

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

**Other forms (this task).**

| File | Lines | Form | What it becomes |
|---|---|---|---|
| `diagnostics.ts` | 25-39 (`sourceOf`) | switch | stays: a named classifier (kind → event source), marked for the gate |
| `diagnostics.ts` | 100-111 (`actorFor`) | switch | stays: a named classifier (kind → journal actor), marked |
| `media/vetted.ts` | 65-76 (`vettedBy`) | switch | stays: a named classifier (kind → who vetted), marked |
| `upgrade.ts` | 201, 219 (`RESERVED_KINDS.has`) | set | `hasReservedSocketRoom(p)` = `isDevice || isConsole`, local to the file |
| `plugins/lifecycle.ts` | 415 (`row.byKind !== by.kind \|\| row.byId !== by.id`) | identity | `samePrincipal({kind: row.byKind, id: row.byId}, by)` |

The distinction the gate enforces: a **permission or identity check** goes through a predicate
of `principal-is.ts`; a **classifier** (a total mapping from kind to another vocabulary) is a
named function of its own and carries `// kind-classifier: <what it maps to>` on its `switch`.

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
- [ ] 3.0 Audit: run the four greps; every hit is in a table above, in Task 4's list or in
  "Not sites". Add what is missing to the right table before changing code.
- [ ] 3.1 Characterisation first: run the suites that cover these files and record them green:
  `rtk pnpm vitest run apps/finisherd/test/chain.test.ts apps/finisherd/test/tickets.test.ts apps/finisherd/test/upgrade-limits.test.ts apps/finisherd/test/diagnostics-principals.test.ts apps/finisherd/test/pairing.test.ts apps/finisherd/test/device-revoke.test.ts apps/finisherd/test/challenges-device.test.ts apps/finisherd/test/agent-rollback.test.ts apps/finisherd/test/hooks-chain.test.ts apps/finisherd/test/reviews-authors.test.ts apps/finisherd/test/plugins-lifecycle.test.ts`.
- [ ] 3.2 Replace the tables' sites, one commit per directory (`chain`, `auth`, `agent`,
  `hooks`, `media`+`reviews`+`jobs`, the rest). No behaviour change: 3.1's suites stay green
  after each commit. Subject `refactor(finisherd): principal kind checks in <dir> go through named predicates (#309)`.
- [ ] 3.3 The four greps list only Task 4's files, the marked classifiers and the "not sites".

**Verify.** 3.1's command; `rtk pnpm vitest run apps/finisherd`; `rtk pnpm gates`.

**Review fixes (Codex, 2026-11-23).**
- The inventory covers switch dispatch, set membership and identity pairs as well as literal
  equality (finding 4; verified at `diagnostics.ts:25-39, 100-111`, `media/vetted.ts:65-76`,
  `upgrade.ts:219`, `plugins/lifecycle.ts:415`), with classifiers told apart from checks, and
  an audit step before any edit.

## Task 4 (#309, D53): call sites in parked files, and the gate

**Problem.** Sites in files `sp7g-f21-plan-reach` changes: `handlers.ts:226, 235, 287, 590`
(`agentSessionIdOf` ×2, `isDevice` ×2), `agent/reach.ts:152, 259, 270` (`agentSessionIdOf`)
and `:319-321` (`isAgentSession`), `plugins/host/reach.ts:30` (`agentSessionIdOf`), `:61, 96`
(`isAgentSession`), `plugins/host/hooks.ts:186` (`actsForAgent`), `:253` (`isAgentSession`),
`plugins/host/rights.ts:139` (`isAgentSession`) and `:162` (identity: `samePrincipal(live,
rights.principal)`). Nothing stops a new inline read.

**Files.** Those five; `scripts/check-principal-kind.mjs` and its `.test.mjs` (new);
`scripts/gates.mjs`.

**Steps.**
- [ ] 4.1 Failing gate test (`scripts/check-principal-kind.test.mjs`), one fixture per form
  the gate claims to catch, each failing with file and line: `p.kind === "device"`;
  `switch (p.kind)` with a principal-kind `case`; `SET.has(principal.kind)` and
  `LIST.includes(p.kind)`; `a.kind !== b.kind`. Passing fixtures: the same inside
  `packages/contracts/src/principal-is.ts`; a `switch` carrying `// kind-classifier: …`; a
  line ending `// kind-check: <reason>` (the escape for the "not sites" unions that share a
  member name). Run `rtk pnpm test:gates`: fails, no script.
- [ ] 4.2 Replace the sites (line numbers will have moved: use Task 3's greps).
  `handlers.ts` must not grow.
- [ ] 4.3 Write the gate, mark the classifiers and the "not sites" it would match, add it to
  `gates.mjs`.
- [ ] 4.4 Commit `refactor(finisherd): the last principal kind checks go through predicates, with a gate (#309)`.

**Verify.** `rtk pnpm test:gates`; `rtk pnpm gates`;
`rtk pnpm vitest run apps/finisherd/test/agent-reach.test.ts apps/finisherd/test/plugins-rights.test.ts apps/finisherd/test/plugins-hooks.test.ts apps/finisherd/test/plugins-commands-server.test.ts`.

**Review fixes (Codex, 2026-11-23).** `plugins/host/rights.ts:162` added; the gate has a
fixture for each of the four forms (finding 4).

## Task 5 (#242, D53): person checks outside the chain ask whether a person is present

**Problem.** The chain refuses human-only scopes to a human principal whose connection comes
from an agent's process, or from a peer it cannot clear (`chain/authorize.ts:41-51`,
`Connections.agentOriginOf`, `connections.ts:76, 221`). Checks outside it read
`principal.human` alone: `plugins/plans.ts:111` (`allowDowngrade`), `plugins/plans.ts:170`
(the plan row's `human`, which `plugins/lifecycle.ts:122` then trusts), `handlers.ts:526`
(`diagnostics.export` with `content: true`).

**Files.** 5a: `apps/finisherd/src/principal.ts` (`personPresent`), `chain/authorize.ts` (uses
it), `plugins/plans.ts`, `plugins/rpc.ts` (`Asker`), `plugins/lifecycle.ts`; test
`apps/finisherd/test/plugins-lifecycle.test.ts`. 5b: `handlers.ts` (one line, in Batch B on
Task 4's branch); test `apps/finisherd/test/diagnostics.test.ts`.

**Open design points.**
1. (a) *Recommended:* one server predicate `personPresent(p, origin)` = `p.human` and
   `origin()` is `undefined`, used by `authorize.ts:51` and the three sites; `Asker` gains
   `present: boolean`, computed where the RPC is received, and the plan row stores that.
   (b) Make each a human-only scope: `plugin.plan` and `diagnostics.export` are also called by
   agents without these options, so the scope would have to escalate on payload, which is the
   same check in another place.
   - Decided (design review, 2026-11-23): (a). It fails closed: an origin that cannot be
     cleared counts as not present, as in the chain.

**Steps.**
- [ ] 5a.1 Failing tests (`plugins-lifecycle.test.ts`), each for both origins, a known
  session's process and a peer that cannot be cleared: "a console principal cannot plan a
  downgrade", "a plan it makes is not a person's plan and apply refuses it (`reason:
  planMaker`)". Run: they pass the check today, so fail.
- [ ] 5a.2 Implement; `authorize.ts` uses the same predicate (no behaviour change there).
  Commit `fix(plugins): the planner's person checks refuse a console principal from an agent's process (#242)`.
- [ ] 5b.1 (Batch B) Failing test (`diagnostics.test.ts`), both origins: "`content: true`
  exports without content". Then the one-line change in `handlers.ts`. Commit
  `fix(finisherd): diagnostics.export honours content only for a person present (#242)`.
- [ ] 5b.2 #242 closes after 5b merges, not after 5a.

**Verify.** `rtk pnpm vitest run apps/finisherd/test/plugins-lifecycle.test.ts apps/finisherd/test/diagnostics.test.ts apps/finisherd/test/chain.test.ts`.

**Review fixes (Codex, 2026-11-23).** Split into 5a (Batch A) and 5b (Batch B, after the
parked `handlers.ts`), so batch, collision note and ownership agree; #242 closes after 5b; the
unknown origin is tested as well as the known one (finding 7).

## Task 6 (#309, D44, D39): undo per person, from `fin-core` to the server

One task and one branch through core, store, native and server: the planner signatures and
`StackRec` change together with their only callers, so no merge leaves a half-migrated write
path.

**Problem.** Stacks are derived per exact author: `derive_stacks(own, author, …)` skips every
record with `r.author != author` (`crates/fin-core/src/history/undo.rs:117-131`), and
`StackRec.author` is `intent.author` (`:107`). A phone (`device:<id>`) and the desktop (`fin`)
have two stacks. `HistoryReq.author` is both whose stacks and the record's author
(`crates/fin-store/src/history_ops/undo.rs:21-47`); `Store::undo_stacks(branch, author)`
(`:89-96`) and `SqlLog::stack_records` (`history_ops/mod.rs:125-189`) build `StackRec` from
SQL. `Tx` (`crates/fin-core/src/tx.rs:14-60`) has no member for the stack an undo acts on. A
person's `fin` may send any author, a session's included (`chain/policy.ts:71-78`: its author
is kept as sent). `fin` tells the user "undo and redo act on edits by author …; set FIN_AUTHOR
to act as another author" (`crates/fin/src/commands/history.rs:220`,
`crates/fin/src/registry.rs:297`).

**Files.** `crates/fin-core/src/history/stack_key.rs` (new: `StackKey`, `stack_key`, parse and
display), `history/undo.rs`, `history/checkpoint.rs`, `history/mod.rs`,
`crates/fin-core/src/tx.rs` (`stack`, beside `via`); generated types in `packages/core-types`;
`crates/fin-store/src/history_ops/undo.rs`, `history_ops/mod.rs`; `crates/fin-node/src/tasks.rs`
(`parse_tx`); `apps/finisherd/src/chain/chain.ts`, `chain/client-via.ts`, `chain/fixes.ts`;
`crates/fin/src/commands/history.rs`, `registry.rs`; the schema-9 plan's Task 8 notes and
fixtures (one point, below). Tests `crates/fin-core/tests/undo.rs`, `undo_redo_props.rs`,
`undo_to_props.rs`; `crates/fin-store/tests/undo.rs`, `crates/fin-store/tests/idem_principal.rs`;
`apps/finisherd/test/history.test.ts`, `stamped-author.test.ts`; `crates/fin/tests/cli_history.rs`.

**Open design points.**
1. **Core signature.** `derive_stacks(own, key: &StackKey, merged_away)`; `StackRec` gains
   `key: StackKey` (an undo/redo record's `intent.stack`, else `stack_key(intent.author)`) and
   keeps `author` for messages. `plan_undo`, `plan_redo`, `plan_undo_to` take the key for the
   stack and the author for the record, and write `stack` only when the key differs from
   `stack_key(author)`. Merge, cherry-pick and revert planners (`history/merge.rs:407`,
   `history/pick.rs:159, 219`) are unchanged: their records' key is `stack_key` of their
   author, which point 3 keeps truthful.
2. **Store request.** `HistoryReq` gains `stack: Option<String>` (`deny_unknown_fields` stays);
   the stack acted on is `stack`, else `stack_key(author)`. `same_author` (`commit.rs:331`) is
   unchanged: a txId retry is the writer's. `undo_stacks(branch, key)`. `NOTHING_TO_UNDO` /
   `NOTHING_TO_REDO` details gain `stack` beside `author`.
3. **Trust boundary, two paths tested apart.**
   - *Wire:* the chain strips `stack` from every client payload where it strips `via`
     (`chain/chain.ts:245`, `withoutClientVia`), and refuses a reserved author from a principal
     whose author is not stamped (design point 6).
   - *Native:* `parse_tx` (`crates/fin-node/src/tasks.rs:173-191`) refuses a client tx that
     names `stack` (`INVALID_OP`, path `stack`): `check_tx_fields` accepts any declared field
     and has no trust input, so the refusal is explicit there. `stack` enters the store only
     as `HistoryReq.stack`, which only server code builds.
   - Decided (design review, 2026-11-23): strip at the chain, refuse at the native boundary;
     the earlier "strip or refuse" wording is replaced by this.
4. **Reserved author kinds** for `Own`: `agent`, `mcp`, `plugin`, `policy`, `system`. Step
   6.3 checks the list against every author the server chooses (`chain/policy.ts` `authorOf`,
   `agent/reach.ts:72` `sessionAuthor`, `reviews/auto-merge.ts:164` `policy:autoMerge`,
   `media/reprobe.ts`, `media/idem-author.ts`, `media/matte.ts`).
5. **`fin` text.** The fix and the summary say "your edits on this branch (every device)";
   the `FIN_AUTHOR` hint goes. An output change of `fin` (D54): reported to
   `2026-11-23-arch-fin-commands.md`'s ledger.
6. **Step.** Rides 8 → 9 (design point 7). The schema-9 plan's Task 8 gains one point, "9's
   reader contract: undo stacks per person (`stack_key`), member `Tx.stack`", and one
   compatibility fixture: a schema-8 folder with edits by `fin` and by a device, upgraded,
   derives one owner stack. No step table changes: no value at 8 holds `stack`.

**Steps.**
- [ ] 6.1 Failing core tests (`crates/fin-core/tests/undo.rs`): `stack_key` table (`fin`,
  `alice`, `device:d1` → owner; `agent:editor:s1`, `mcp:m1`, `policy:autoMerge` → own); "two
  person authors share one stack" (edit by `fin`, edit by `device:d1`, undo as `device:d1`
  takes the device's, the next takes `fin`'s; neither record carries `stack`); "an edit by the
  other device clears the redo stack" (the review's example: `fin` edits and undoes, the device
  edits, `fin` has nothing to redo); "an agent's units are not on the owner's stack and the
  owner's are not on the agent's"; "an undo with `stack` of a session, written under a
  person's author, pops the session's stack and lands on the session's redo stack"; "a merge,
  a cherry-pick and a revert by a device are units of the owner's stack"; "a record without
  `stack` serialises as before". Run `rtk cargo test -p fin-core --test undo`: fails to compile
  (`StackKey` missing).
- [ ] 6.2 Failing store and server tests. `crates/fin-store/tests/undo.rs`: "a second device
  undoes the first device's edit"; "an agent's undo never takes a person's unit and a person's
  never an agent's"; "a retry of a cross-author undo answers its record"; "a follower that
  imports the records derives the same stacks"; "`NOTHING_TO_UNDO` names the stack"; "the SQL
  stack projection equals the full decode" (for every record of a log with legacy records, a
  cross-author undo and a `stack` record, `SqlLog::stack_records` equals `StackRec::of` of the
  decoded record). `history.test.ts`: "a device's `history.undo` takes the local `fin`'s
  edit"; "a client `stack` in the payload is not stored"; "a local caller sending a live
  session's exact author is refused `reservedAuthor`, on `tx.commit` and on `history.undo`,
  and the session's stack is unchanged"; "a local caller's own retry under its plain author
  still answers its record" (attribution and idempotency are untouched). A `fin-node` test:
  `parse_tx` refuses a tx naming `stack`. `cli_history.rs`: the new messages.
- [ ] 6.3 Implement core, then store, node, chain and `fin` on the one branch; check point 4's
  list. `rtk cargo check --workspace --all-targets` passes at every commit.
- [ ] 6.4 Property tests: `undo_redo_props.rs` and `undo_to_props.rs` draw authors from two
  person authors and one agent author; "undo then redo restores the model" holds per key.
- [ ] 6.5 Existing tests that model two people by two plain authors: move each to an agent
  author on one side, keeping what the test was about; tests that send a reserved author as a
  local caller move to a credential. List the changed cases in the commit body. Find them with
  `rtk proxy grep -rln "FIN_AUTHOR" crates apps packages` (19 files on 2026-11-23).
- [ ] 6.6 Regenerate types; add the schema-9 fixture and the Task 8 point.
- [ ] 6.7 Commits `feat(fin-core): undo stacks keyed per person, agents apart (#309)`,
  `feat(store): a person's undo spans their devices (#309)`,
  `feat(finisherd): reserved authors are refused from a person's principal (#309)`.

**Verify.** `rtk cargo test -p fin-core -p fin-store -p fin-node -p fin`;
`rtk cargo clippy --workspace --all-targets`;
`rtk pnpm vitest run apps/finisherd/test/history.test.ts apps/finisherd/test/stamped-author.test.ts apps/finisherd/test/chain.test.ts`;
`rtk pnpm gates`.

**Review fixes (Codex, 2026-11-23).**
- The step is no longer called additive (finding 2; verified against
  `history/undo.rs:117-170` and the schema-9 plan's Task 1 point 2 and Task 3 point 4): a
  record with no new member changes what a later redo may do. It rides the breaking 8 → 9
  step; the cross-author marker that was meant to fence older readers is gone, and `stack` is
  written only by a rollback.
- Former Tasks 6 and 7 are one task on one branch (finding 3), with a workspace check at
  every commit and a test of the SQL projection against the full decode.
- The persisted `subject` and its propagation through merge, pick and revert are deferred
  with the identity seam, stated under "Out of scope" (finding 5); the wire and native trust
  paths are specified and tested apart.
- The acting stack comes from the authenticated principal: a person's principal cannot send a
  reserved author, so a label cannot select a session's stack (finding 8). The script way out
  through `FIN_AUTHOR=agent:<name>` is withdrawn; Owner question 2.

## Task 7 (#309, D44): a rollback is recorded as the person acting

**Problem.** A rollback writes its undo and redo records under the session's author
(`apps/finisherd/src/agent/rollback.ts:219-222`); the person appears only in the outcome's
`details.rollback.by` (`agent/outcomes.ts:170`). The record does not say a person acted.

**Files.** `apps/finisherd/src/agent/rollback.ts`; tests
`apps/finisherd/test/agent-rollback.test.ts`, `apps/finisherd/test/agent-rollback-plan.test.ts`.
`rollback.ts` is 359 lines; no split needed.

**Steps.**
- [ ] 7.1 Failing tests (`agent-rollback.test.ts`): "the rollback's undo record carries the
  caller's author and `stack` of the session" (a device caller: author `device:<id>`, `stack:
  agent:<role>:<session>`); "a parent's rollback carries the parent session's author";
  "a second rollback to a later run redoes the first one's undo" and "the reversal after a
  failure on one branch" still pass with the new authors; "the person's own `history.undo`
  afterwards does not take the session's units". Run: the first two fail on the author.
- [ ] 7.2 `#write` passes `author: stampedAuthor(by, hooks) ?? authorOf(by)` and `stack:
  sessionAuthor(s)`; the guard stays the session's reach.
- [ ] 7.3 Commit `feat(agent): a rollback is written as the caller acting on the session's stack (#309)`.

**Verify.** `rtk pnpm vitest run apps/finisherd/test/agent-rollback.test.ts apps/finisherd/test/agent-rollback-plan.test.ts apps/finisherd/test/agent-reach.test.ts`.

## Task 8: specs and issues

- [ ] 8.1 (with Tasks 1–4) "Design (2026-11-23, #309): …" in control-plane §3.2 (the subject:
  which kinds carry it, `OWNER_SUBJECT`, the id format, the predicate set, `RpcRule.only` with
  its five names, `mayCall`, classifiers), agent spec §3.5 and §7.5 (`kinds` → `only`), arch
  §16 and the "Identity" row of arch §5's seam table (built: the owner's subject; not built: a
  seam that mints others). Mark D53 built in the decision tables.
- [ ] 8.2 (with Task 5) "Design (2026-11-23, #242): …" in control-plane §4.4 and plugins spec
  §7.1: `personPresent`.
- [ ] 8.3 (with Tasks 6–7) "Design (2026-11-23, #309): …" in sub-project 4 §4.5 (Decisions 22
  and 25 amended: the stack key, `Tx.stack`, the reserved author kinds, `$FIN_AUTHOR` is a
  label), §4.9.6 (part of schema 9), arch §6.4, control-plane §4.4 (`reservedAuthor`), agent
  spec §5.3 (rollback's record). Mark D44 built.
- [ ] 8.4 Close #309 and #242 citing the merge commits; open issues for: the identity seam
  with everything under "Out of scope, deferred"; whether a live session may redo a person's
  rollback.

## File ownership

| Task | Owns (creates or edits) |
|---|---|
| 1 | `packages/contracts/src/{auth,principal-is (new),scopes,scopes-agent,scope-checks,jobs,index}.ts`, `principal-is.test.ts` (new), `scopes.test.ts`, `agent.test.ts`; `apps/finisherd/src/chain/{authorize,fixes}.ts` (the `only` read) |
| 2 | `apps/finisherd/src/principal.ts`, `auth/devices.ts` |
| 3 | the files of its two tables (after Task 2 for `principal.ts`, after Task 1 for `chain/authorize.ts`) |
| 4 | `apps/finisherd/src/handlers.ts`, `agent/reach.ts`, `plugins/host/{reach,hooks,rights}.ts`; `scripts/check-principal-kind.{mjs,test.mjs}` (new), `scripts/gates.mjs` |
| 5a | `apps/finisherd/src/plugins/{plans,rpc,lifecycle}.ts`; one line each in `principal.ts` (after Task 2) and `chain/authorize.ts` (after Task 3) |
| 5b | one line in `handlers.ts`, on Task 4's branch |
| 6 | `crates/fin-core/src/history/{stack_key (new),undo,checkpoint,mod}.rs`, `tx.rs`; generated types; `crates/fin-store/src/history_ops/{undo,mod}.rs`; `crates/fin-node/src/tasks.rs`; `apps/finisherd/src/chain/{chain,client-via,fixes}.ts`; `crates/fin/src/commands/history.rs`, `registry.rs` |
| 7 | `apps/finisherd/src/agent/rollback.ts` |
| 8 | the spec sections named, on each task's branch |

No two tasks of one batch edit the same file except where the table says "after".

## Dependencies

- **Can start now:** Tasks 1, 2, 3, 5a (`sp7d-t20` and AM-Q6's `agentOriginOf` have landed).
- **Tasks 4 and 5b** wait for `sp7g-f21-plan-reach` (it edits all five files).
- **Tasks 6–7** are stacked on `arch-d40-schema9` after that plan's Task 8 and merge with that
  stack, before any build at 9 is integrated or handed out. If that boundary cannot be held,
  Task 6 becomes a breaking step 10 of its own (Owner question 1, option 2): a `Breaking` row
  in the step tables, `MIN_READER_SCHEMA = 10`. They need nothing from 7G or 6F.
- Task 6's server tests need Task 2 only for a device principal; the store work does not.

## Collisions

- **7G `sp7g-f21-plan-reach`:** `handlers.ts`, `agent/reach.ts`, `plugins/host/{reach,hooks,rights}.ts`
  (and `command-rpc.ts`, `command-run.ts`, `processes.ts`, which this plan does not edit).
  Tasks 4 and 5b go after it.
- **A1 `arch-d40-schema9`:** Task 6 is part of its stack (one point and one fixture in its
  Task 8, its Task 16 spec step). It rides with two siblings, which must agree a stacking
  order with the schema-9 owner: `2026-11-23-arch-vocabularies.md` Task 3 (the generator item
  kind, `arch-314-generator-member`) and `2026-11-23-arch-seen-rev.md` (its record field).
  By file they are disjoint from Task 6 except `crates/fin-core/src/tx.rs` (seen-rev's field
  beside `stack`) and the schema-9 fixtures.
- **P4 plugins (`plug-451-artifact-schema`, `arch-186-plugin-command-identity`,
  `arch-313-artifact-kinds`), P3b (`p3-*`), 7H, 7E-2 (`sp7e2-t10`), 6B-2, `svg-fonts`,
  `win-followups`, `mac-hook-ready`:** no file in common on 2026-11-23
  (`git diff --name-only home/sp4c-edit-breadth...home/<branch>` against this plan's files).
  `arch-186` changes how a plugin command's tx is authored; Task 6's `chain/chain.ts` edit
  rebases over it.
- **AG1 agent safety** (branch unknown): likely `agent/approvals.ts`, `agent/rules.ts`,
  `chain/authorize.ts`. Task 3's commits are per directory so the `agent` one can wait.
- **S1 store and sync** (branch unknown) and `2026-11-23-arch-store-seam.md`: the store-seam
  plan lists this plan against `history_ops/undo.rs` and `guard.rs` with no file in common;
  Task 6 edits `history_ops/{undo,mod}.rs` only. Sequence with whichever of the two lands in
  `history_ops/` first.
- **Other plans drafted in parallel:**
  - `2026-11-23-arch-registries.md` (#230): moves scopes, RPC lists and gates into
    per-feature modules; collides on `packages/contracts/src/scopes-agent.ts`, `scopes.ts`,
    `scope-checks.ts`, `scripts/gates.mjs`. Task 1 lands first (it renames one rule member in
    18 rows); if registries lands first, Task 1 applies the rename in the new modules.
  - `2026-11-23-arch-seen-rev.md` (D41): also `chain/chain.ts`, `crates/fin-store/src/commit.rs`
    and `crates/fin-node/src/tasks.rs`; D41 first where both touch a file, since it changes
    payloads and this does not.
  - `2026-11-23-arch-errors.md` (D51) and `2026-11-23-arch-fin-commands.md` (D54): the new
    refusal reason `reservedAuthor`, `NOTHING_TO_UNDO`'s `stack` detail, and `fin`'s history
    text in `crates/fin/src/commands/history.rs` and `registry.rs`; Task 6 point 5 reports its
    changes to both.
  - `2026-11-23-arch-client-gates.md` and `2026-11-23-arch-client-additions.md` (D49, D50): a
    client gate should call `mayCall` (Task 1); client-additions reads the principal for its
    connection view and gets `subject` with it.
  - `2026-11-23-arch-job-inputs.md` and `2026-11-23-arch-store-seam.md` (D38): neither defines
    an identity seam, so nothing here depends on them.

## Spec corrections

- **Control-plane §3.2, D53 note:** "the person it acts for" → "the person the principal is;
  `agent`, `mcp` and `plugin` principals carry none". The same phrase in arch §16.
- **Control-plane §3.2 and agent spec §7.5** list `SESSION_PEOPLE_READS` and
  `SESSION_REFUSED_RPCS` (`agent/reach.ts:284, 299`) as kind checks: they are RPC lists applied
  to an agent session, already behind `deps.reach.covers`; after Task 4 only their `kind`
  reads change. Wording: "…apply to a principal `isAgentSession` names".
- **Agent spec §7.5** names two kind lists (`SESSION_DRIVERS`, `CHILD_DRIVERS`); the code has
  five (`SESSION_OWN`, `PEOPLE` and `["console"]` as well). The note should list all five.
- **Agent spec §5.3 (D44 note):** "writes its undo records under the session's author with
  the caller as actor" stays true until Task 7; the note's "Design:" line is answered by
  design point 8.
- **Sub-project 4 Decision 25** ("Stacks are keyed by `Tx.author`; `fin` sends `$FIN_AUTHOR`"):
  after Task 6, "`$FIN_AUTHOR` is the record's author label; the stack is the person's".
- **Schema-9 plan, Task 1 point 2:** its additive rule speaks of values and members; a change
  to how history is *derived* from unchanged records is also a meaning change and makes a
  step breaking. Proposed fifth bullet: "No rule that derives state from existing records
  (undo stacks, candidates, drops) changes its answer for a log without new members."
- **Arch D53** says plugin data is keyed by "subject or session"; the built layout
  (`plugins/pdata/<plugin>/<project>/<holder>/`) also has `cred-<kind>-<id>` and `mcp-<id>`
  holders (plugins plan Task 1 decision 2). Proposed wording: "by subject, session or
  credential".
- **Issue #309's comment** says the undo-key part waits for U2 stage 1: it has landed; the
  wait is now the schema-9 stack (Dependencies).

## Owner questions

**Decided (owner, 2026-11-23; D1 questions 1 and 9):** 1. Option 1: `Tx.subject` and `Tx.stack` (Task 6) ride the breaking 8 → 9 step, on one rider branch with the seen-rev plan's Task 1. 2. Option 1, confirmed: `$FIN_AUTHOR` no longer separates a person's undo stacks, and a person's `fin` may not send a reserved author prefix.

1. **Per-person undo changes what existing records mean to a reader, so it needs a breaking
   boundary. Which one?**
   1. Ride the breaking 8 → 9 step: Task 6 lands inside the `arch-d40-schema9` stack and no
      build at 9 exists without it.
   2. A breaking step 10 of its own after schema 9: older binaries at 9 are locked out of a
      folder written at 10.
   Recommendation: 1. One lock-out instead of two; the generator member and `seenRev` ride 9
   the same way. Cost: the schema-9 stack grows by one more branch that must merge with it.
2. **`$FIN_AUTHOR` stops separating undo stacks for a person, and a person's `fin` may no
   longer name itself `agent:…`, `mcp:…`, `plugin:…`, `policy:…` or `system:…`.**
   `FIN_AUTHOR=alice fin undo` undoes the owner's last edit, whoever's label it carries; a
   script that wants a stack of its own runs under an agent or MCP credential.
   1. Confirm.
   2. Also add an explicit opt-in key for scripts (a `fin` flag naming a script stack, carried
      as server-checked metadata, not as the author).
   3. Any explicit `$FIN_AUTHOR` keeps its own stack (only `fin`'s default and devices merge).
   Recommendation: 1. D44 makes every record without a subject the owner's; 3 leaves one
   person with several stacks again, and 2 is a feature nobody has asked for.
