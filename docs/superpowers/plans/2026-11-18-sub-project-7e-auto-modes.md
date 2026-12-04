# Sub-project 7D/7E: the CLIs' own auto modes by default — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development
> (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use
> checkbox (`- [ ]`) syntax for tracking. Each task names a **model tier** for its implementer.

*Written 2026-11-16 (CET) as a re-plan of 7D and 7E for the owner decisions D2a and D2b; brought
into the repo 2026-11-18 with the owner's answers to its six questions (§0.1). Design only: no
code changed. Read for it: the integration branch `sp4c-edit-breadth` (7D landed, `814c598f`);
`sp7e2-t9r` (7E Task 9R, `b41f869c`..`bb5dc41a`, with XCUT-6's merge `9ec1131c`); `sp7e2-t10`
(7E Task 10, paused WIP `a6e186dc`); spec `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md`
§4.5, §4.6, §7.1–7.4, §8.5, §8.6, §12.3; plan 7E Global Constraints, Decisions 4–21, Frozen
interfaces, Review Focus, Tasks 9R–14; plan 7D Decisions 4, 18, 20, 21 and Tasks 13, 18, 19;
the Gitea issues labelled 7E and AGENT (readiness audit 2026-11-16 rows); the code in
`apps/finisherd/src/agent/{claude,codex,cli}/*`, `agent/permissions.ts`, `agent/settings.ts`,
`agent/provider-requests.ts`, `crates/fin-agent-fakes/src/{claude,codex}/*`; the committed schema
`vendor/codex/0.167.0/schema/` and `features.txt`. Byte offsets below are into the Claude Code
2.1.321 bundle and the Codex 0.167.0 binary, read 2026-11-16; neither CLI was run.*

**Spec:** `docs/specs/2026-11-07-sub-project-7-agent-runtime-design.md` (the edits are tasks
below; §5 holds their draft wording). **Plans amended:** 7D
(`2026-11-10-sub-project-7d-claude-code-adapter.md`: adds Task 20) and 7E
(`2026-11-14-sub-project-7e-codex-adapter.md`: adds Tasks 9S and 12N, drops Task 12, changes
Tasks 10, 11, 13, 14). Each carries a pointer to this plan where its Decisions conflict.

## Contents

- Owner decisions (D2a, D2b, manual mode) and the 2026-11-18 answers (Q1–Q6, Q-A–Q-C, journal,
  Q-W Windows)
- What the binaries say
- §0 Decisions taken in this plan (AM-1 … AM-18)
- §1 Task AM-0: shared seams and all shared docs
- §2 Plan 7D Task 20: Claude Code auto mode and its own `Bash`
- §3 The 7E amendment: Task 9R kept, Task 9S, Tasks 10–14 re-planned, `fake-codex`
- §4 Task AM-Q6: no approval answers from an agent's process
- §5 Spec and docs edits (draft wording)
- §6 Audit rows
- §7 Risks
- §8 Order of work, file ownership and parallel lanes

---

## Owner decisions

**Binding** (owner, 2026-11-16; verbatim on Codex: "On by default, also let's remove our custom
tools for bash, we should let agents cook and don't limit them, in manual mode we can ask user for
each operation, but what's classified as fine by classifier is fine for us"):
- **D2a, Claude Code:** `agents.claudeCode.autoMode` defaults to `true` → `--permission-mode auto`.
  The classifier decides shell, edits and reads; Finisher's 7B rules apply to what it escalates
  (`can_use_tool`). No hybrid `ask` rules. The CLI-home guard is a layer for escalated calls only,
  with the accepted residual "owner, 2026-11-16: classifier-approved calls bypass the guard". The
  launch check and the stray-call backstop are reworked for auto mode.
- **D2b, Codex:** `agents.codex.guardian` defaults to `true` → `approvalsReviewer: "auto_review"`.
  Finisher's `shell` dynamic tool is removed; Codex's native shell runs with its own sandbox and
  the guardian. `guardian_approval` and Codex's own shell features are re-enabled (7E Decision 6 and
  `FEATURE_POLICY` amended).
- **Manual mode (the setting off), both CLIs:** every operation comes to Finisher and the user is
  asked for each one. Claude Code: `--permission-mode default` through `can_use_tool`, as today.
  Codex: `approvalsReviewer: "user"`, the native shell's and patch approval requests go to
  Finisher's approval flow. It keeps working and stays tested.
- **Process:** test-first, codex-o review; spec, settings docs and audit rows updated as
  "decided 2026-11-16: owner chose classifier auto modes".

### 0.1 The owner's answers of 2026-11-18

The re-plan's six questions are answered; each answer is a decision below and is written
"owner, 2026-11-18" wherever it lands. The review of this plan raised four more, also answered the
same day (§0.2), as is the Windows question Q-C left to research (Q-W, §0.2); no owner question is
open.

| Q | Answer (owner, 2026-11-18) | Where it is built |
|---|---|---|
| **Q1** Claude Code's shell | **(b)** Claude Code drops `mcp__finisher__shell` and uses its native `Bash`, as Codex uses its own shell: `Bash` joins `--tools`, attribution is inferred, the shell shares the CLI's grant. On Windows Claude Code's `Bash` needs Git Bash: the README and the detection check say so. | AM-13, AM-14; Task 20 (§2.1 items 3, 10, 11); AM-0 (all spec and README text). Follow-ups it raised: Q-A, Q-B, Q-C |
| **Q2** A request that reaches Finisher with no rule matching | **(a)** It asks a person; only a proven remembered allow of exactly its name lifts that ask. | AM-2; AM-0 |
| **Q3** Auto mode not available | **(a)** The session is refused with the fix. | AM-11; Task 20, Task 9S |
| **Q4** Codex manual mode and the known-safe commands | **(a)** Accepted; each is recorded as an `approval` node `by: "harness"`. | AM-3, AM-8; Task 10 |
| **Q5** Codex `shell_snapshot` | **(b)** On, as in the plain CLI. The owner accepts that tokens exported in the user's shell rc files reach Codex's commands; the spec's trade-offs and the README say so plainly. (Claude Code's `Bash` does the same through its login shell: not yet decided, Q-A.) | AM-9, AM-15; Task 9S, Task 12N; AM-0 (docs) |
| **Q6** Finisher's own server data in auto mode | **(b)** A new small task, AM-Q6: approval answers and human-only RPCs are refused when the caller's peer process descends from a session's CLI process (Claude Code's `Bash` included). The real vector is `console.key`; the WebSocket ticket mint is refused the same way. | AM-16; Task AM-Q6 (§4) |

### 0.2 The owner's answers to the review's questions (2026-11-18)

| Q | Answer (owner, 2026-11-18) | Where it is built |
|---|---|---|
| **Q-A** Claude Code's `Bash` and the user's shell rc | **Accepted for Claude Code**, as Q5(b) for Codex: one rc-exports trade-off for both CLIs. | AM-15; trade-off 12 and the README (AM-0); Task 20's tests |
| **Q-B** Claude Code's `Bash` outside `READY` (O5 keeps the CLI process `direct` off Windows) | **Use Claude Code's own Bash sandbox, turned on through Finisher's settings, if 2.1.321 has one.** 7D Task 18 checks whether it exists and how it is configured; Task 20 wires it on by default when it does. If it does not exist, `Bash` runs unconfined, recorded as a residual. | AM-18; Task 18's check; Task 20 item 12; R1, trade-off 11 |
| **Q-C** Git Bash and the AppContainer on Windows | **Delete Finisher's brokered shell in Task 20** (`cli/shell-tool.ts`, the `mcp-host` shell and their wiring), with nothing kept dark. Its interim Windows answer ("the CLI's own sandbox, or unconfined", pending research) is **superseded by Q-W** below. | AM-13; Task 20 item 3 |
| **B2** Harness decisions and the training journal | **Session nodes only**; training capture does not see harness decisions for now. Journaling them is a separate Gitea issue, not part of this plan. | AM-3; AM-0 |
| **Q-W** Windows: how each CLI is confined | **"Do it as Claude Code itself"** (owner, 2026-11-18): on Windows each CLI behaves as the plain CLI does. *Claude Code:* on native Windows its `Bash` runs through Git Bash, **unsandboxed** (Claude Code's own sandbox covers macOS, Linux and WSL2 only); on macOS, Linux and WSL2 it uses its own sandbox (`sandbox.enabled` through `--settings`, Q-B). *Codex:* its own Windows sandbox under `sandbox_mode = "workspace-write"` (the `[windows] sandbox` key), with whatever implementation Codex picks or recommends by default; Finisher adds no probe or setup flow and only surfaces Codex's notices. *Finisher:* no AppContainer of its own around either CLI on Windows (7C Task 16 no longer applies to the CLI processes; nothing in 7E-2 depends on it); the brokered shell is deleted (Q-C). **Residual, stated plainly:** on native Windows Claude Code's commands run unsandboxed, as the user. Not built now: a strict mode passing `sandbox.failIfUnavailable` (Gitea issue #49); srt-win, MXC or any other third-party Windows sandbox (issue #51, revisited when Claude Code ships a Windows sandbox or microsoft/mxc#1061, MSYS in MXC, is fixed). Why: no sandbox today runs Git Bash with strong isolation. | AM-13, AM-14, AM-18; Task 20 items 10–12; Task 9S item 8; R6; §5 (AM-0's text, flagged there) |

## What the binaries say

Verified from the binaries, not run:
- **Claude Code 2.1.321 auto mode:** a classifier allow, the read-only "safe allowlist" shortcut and
  the in-cwd acceptEdits shortcut return `allow` **before** any `can_use_tool` (312590752). A
  classifier block is a `deny` before `can_use_tool`, visible as `system/permission_denied
  {decision_reason_type: "classifier"}` (303263878, 312668419) and in `result.permission_denials`.
  An explicit settings `ask` rule skips the classifier (296440623, 296441794): that is why "no
  hybrid ask rules". What still reaches `can_use_tool`: the CLI's own `fallback_to_ask` cases
  (safety checks, plan floor, an org ask ceiling, `no_classifier_for_session`) and the denial-limit
  fallback after `maxConsecutive: 3` blocks (294634693). `can_use_tool` carries
  `decision_reason_type`, `decision_reason`, `decision_reason_code`, `classifier_approvable`
  (312594700–312595190). A classifier that cannot run **denies** with "Auto mode is unavailable: …"
  (296440000–296449000). After ~4 s the CLI emits `system/permission_check_status {tool_use_id,
  status}` (285821438). Auto mode can be unavailable (`settings` `disableAutoMode`,
  `circuit-breaker` per plan, `model`, `fast-mode`; `nI()` 296764786), and the circuit breaker can
  turn it off mid-session (296216175). A user `PreToolUse` `allow` is still classifier-adjudicated
  in auto mode (297454532).
- **Codex 0.167.0:** with `auto_review` the routed approval requests (commands, patches, network,
  MCP approvals, permission requests) go to the guardian **instead of** the client ("permission
  requests are routed directly to Guardian", 263402781); the client sees
  `item/autoApprovalReview/started|completed` (schema `ItemGuardianApprovalReview*Notification`,
  marked `[UNSTABLE]`). The guardian only sees what the approval policy would ask: a command the
  sandbox permits runs with **no** review and no request.

---

## 0. Decisions taken in this plan (AM-1 … AM-18)

The owner's decisions fix the shape; these fix the details. Each is cited by the tasks below.

- **AM-1 One setting per CLI, read per use.** `agents.claudeCode.autoMode` (boolean, default `true`)
  and `agents.codex.guardian` (boolean, default `true`), in `agent/settings.ts` beside `enabled`,
  `chargePlanMoney`, `idleCloseS`; a non-boolean is one reported problem (naming the key and that it
  takes a boolean) and fails safe, as `enabled` does: a bad `autoMode` or `guardian` reads as
  **manual mode** (*amended owner, 2026-11-18, review S3 of AM-0*; it read as the default before);
  a bad `bashSandbox` (AM-18) reads as on.
  The mode is fixed per instance at launch (it is in the argv, the probe's flags hash and the
  thread parameters); a change applies to the next instance. The session records the mode it ran
  in on every instance (`notice {permissionMode: "auto" | "manual", harness}` once per instance),
  so a transcript shows which regime decided its calls.
- **AM-2 Who decides, per mode (Q2(a), owner, 2026-11-18).** *Auto:* the CLI (classifier,
  guardian, or the CLI's own sandbox and shortcuts) decides every call it does not escalate;
  Finisher decides every call that reaches it. *Manual:* every call reaches Finisher (Claude Code
  by its `ask` rules; Codex by `approvalsReviewer: "user"` and the policy of AM-8). In both modes
  **a call that reaches Finisher is asked of a person unless a rule decides it**: 7B's order runs
  unchanged (a `deny` rule, `cliHome`, `plan`'s write check, Q3a, an `ask` rule), and where 7B
  today ends in "no match → allow" a CLI request instead ends in **ask** under the synthetic rule
  `harness.ask`. An escalation is the CLI asking for a person; a policy allow after three
  classifier blocks would undo the classifier. The built-in agent and the `fake` harness keep 7B's
  "no match → allow".
  - **What lifts `harness.ask`: only a proven remembered allow** (owner decision 2026-11-08,
    `rules.ts` module docs): an `allow` a person's `remember` wrote, recorded in
    `agent_remembered` (`RuleStore.proves`), naming exactly the card's command, and applying to
    the session's project (a `session` one to that session only). A plain `allow` rule of any
    layer lifts nothing: allow rules are inert in `RuleSet.evaluate` (`rules.ts:150`) and a role
    allow never lifts a user ask. A rule the agent writes into the project's
    `finisher.rules.json` lifts nothing either: an edited file is untrusted until a person trusts
    it again, and a file rule claiming a remembered id has no matching record.
  - **Representation, with no new `RuleLayer`.** The contracts set
    (`packages/contracts/src/rules.ts:16`: `managed | local | project | user | role`) does not
    change, and `managed` cannot carry it (a managed ask is never lifted, `rules.ts:157`).
    `harness.ask` is a synthetic `Rule {id: "harness.ask", layer: "local", effect: "ask",
    command: <the request's most specific name: `tool:<Tool>(<text>)`, else `tool:<Tool>`>}`,
    built per request by `permissions.ts`, never stored or listed, added to that request's
    `RuleSet` only when the request is a CLI harness's, and bound to the session's project in
    `Lifts.projectOf`, so `RuleSet.#lifted` treats it as a project-bound local ask. `local` is
    also where a person's `remember` from the card is written (`session` or `projectLocal`), so
    the card names the layer that can lift it. `Explained.reason` gains `"harness"` (a union local
    to `permissions.ts`, not a contracts type). A helper `harnessAsk(name, projectId)` in
    `rules.ts` builds the rule and its binding, so the lift logic stays in one module.
  - **The lifts are wired.** `permissions.ts:187` builds `new RuleSet(rules)` with no `Lifts`, so
    today no remembered allow lifts any provider ask. AM-0 passes `layered.lifts` (plus the
    synthetic binding). Consequence, intended by 7B Decision 12: a person's remembered allow now
    also lifts a matching user, project, local or role `ask tool:*` rule for provider requests.
  - **Native-shell cards are not liftable while unconfined.** For a native shell request
    (`nativeShell`, AM-7) whose `unconfined` is set, the managed `UNCONFINED_SHELL_RULE` ask
    (`permissions.ts:225`, `sandbox.notEnforced`) still applies after a lifted `harness.ask`, and a
    managed ask is never lifted. So a remembered allow never lifts a native-shell card there, and
    for Claude Code's `Bash` that is always the case (off Windows under O5 its CLI process runs
    `direct`; on Windows every CLI process runs `direct`, Q-W). AM-0 therefore decides such a request under `sandbox.notEnforced` directly (before
    `harness.ask`), and the card **offers no "remember"**: its server-written subject carries
    `remember: false` (`approvals.ts` `subjectOf`), clients hide the option, and
    `agent.approval.answer` with `remember` on it is refused `INVALID_REQUEST {reason:
    notRememberable}` (`approvals-rpc.ts`, `remember.ts`), so a person is never offered a rule that
    could not apply. The lift tests use a non-shell tool (`Read`, `WebFetch`).
- **AM-3 A CLI's own decisions are recorded, never invented.** A new `ProviderEvent`
  `harnessDecision {providerId, decision: "allow" | "deny", by: "classifier" | "guardian" |
  "harness", reason?, code?, risk?}` (control-plane schema in `packages/contracts/src/agent-events.ts`,
  not a `fin-core` type, so nothing generated changes). The runtime turns it into an `approval`
  **session node** whose `by` is `"harness"` (the node's `by` is written in `provider-requests.ts`
  and is `policy | user` today) and whose `reviewer` is the event's `by`. Emitted when the CLI
  tells Finisher what it decided (Claude Code: `system/permission_denied`; Codex: each
  `item/autoApprovalReview/completed`), and, as `by: "harness"` with no reason, when a call
  completes with no request Finisher saw: in auto mode a classifier allow, a shortcut or a sandbox
  permit (the stream does not say which); in Codex's manual mode a known-safe command (Q4(a),
  owner, 2026-11-18).
  - **A decision before its call.** The node records `providerId` and, when the runtime already
    stores a call with that provider id, its `callId`; a guardian review can complete before its
    command's `item/started`, so a node may precede its call and is joined to it by `providerId`
    (nodes stay append-only; nothing is reordered).
  - **Session nodes only, not the journal (option (a)).** The training journal records approvals
    from store cards only (`journal.ts:383-394`, fed by `runtime-engine.ts:544`), and its trace
    type is fin-core's generated `DecidedBy {User, Policy}`
    (`crates/fin-core/src/events/payloads/agent.rs:467-471`). Harness decisions are therefore
    session nodes only (owner, 2026-11-18), and **training capture does not see them** for now;
    `journal.ts` does not change.
- **AM-4 The backstop, both CLIs, both modes.** A call is **stray** when it completes (a
  non-error `tool_result`; a Codex item `completed`) and either (i) Finisher was asked about it and
  did not allow it (denied, still waiting, withdrawn or expired), or (ii) its tool is outside what
  the instance was launched with, or (iii) in manual mode, no request Finisher allowed preceded it
  (today's rule, every routed tool; for Codex, less AM-3's known-safe commands). A stray call is
  `notice {unapprovedTool}`, the turn fails `PROVIDER_PROTOCOL {reason: unapprovedTool}` and the
  process group is killed. In auto mode a completion with no request is not stray: it is AM-3's
  `harnessDecision {by: "harness"}`.
- **AM-5 Attribution windows open at the announcement.** Today a window opens at the runtime's
  allow (`ShellAttribution.allowed`, called by `ProviderRequests` before its answer; plan 7D
  Decision 20), which never happens for a classifier- or guardian-approved call; and a CLI that
  runs the command without waiting for Finisher can commit before the runtime has stored the call
  node (a race seen on `fake-claude` in 7E-2). The new API (`cli/attribution.ts`, AM-0):
  - `announced(sessionId, providerId, tool, input)` is called by the adapter, synchronously, when
    it **decodes** the call's announcement (Claude Code's `Bash` `tool_use` line, Codex's
    `item/started` `commandExecution`), before the line is queued for the runtime. Windows are
    keyed by `(sessionId, providerId)`.
  - `bind(sessionId, providerId, callId)` is called by the runtime when it stores the call node;
    `close` (from the journal's `toolResult`) finds the window through it.
  - **The index is asynchronous** (`derive` needs `fin schema commands`): the adapter's open
    awaits `index()` once (it is cached per `fin` binary), so `announced` derives the hashes at
    once; if the index is not loaded yet, the window opens **pending** (treated as opaque) and is
    completed when the load resolves. A commit that meets a pending window is `ambiguous`, never
    misattributed.
  - **A match before the bind** (the commit arrives before the call node): the commit carries no
    call, attribution `inferred`, and its txIds are named on the call's tool result, as ambiguous
    ones already are (`agent.toolResult.txIds`), so the join is still exact.
  - **`allowed` becomes a fallback** that opens a window only when no window exists for that
    `(sessionId, providerId)`, so `ProviderRequests` never opens a second one; once both adapters
    announce (7D Task 20, 7E Task 12N), plan 7E Task 19 removes it and its call in
    `provider-requests.ts`.
- **AM-6 The guard and the managed rules are Finisher's layer for what reaches Finisher.** No code
  in `cli-paths.ts`/`cli-home-rule.ts` changes: `decideProviderRequest` already runs them on every
  request it gets. What changes is the documentation of their reach and the residual entry (§5.3).
- **AM-7 A request's `unconfined` for a CLI's own shell is the CLI process's.** `unconfined: "cli"`
  (owner O5: only the CLI process runs `direct`) meant "Finisher's shell is still confined". A
  native shell is the CLI's child, so for Codex's commands and Claude Code's `Bash` (Q1(b)) `"cli"`
  reads as `true` (Q3a's shell ask holds for every shell request that reaches Finisher). AM-0 adds
  Codex's `shell` to `SHELL_TOOLS` (`permissions.ts:68`, read by the check at `:225` and by the
  rule names' aliases), so `tool:Bash(...)` rules hold for it and Lane B never edits
  `permissions.ts`.
- **AM-8 Codex thread parameters per mode.** *Auto:* `approvalsReviewer: "auto_review"`,
  `sandbox: "workspace-write"`, `approvalPolicy: "on-request"` (the plain CLI's default for a
  trusted folder: commands that need more than the sandbox gives, and patches outside it, go to the
  guardian). *Manual:* `approvalsReviewer: "user"`, `sandbox: "read-only"`,
  `approvalPolicy: "untrusted"` (the strictest 0.167.0 offers: every patch and every command
  outside Codex's built-in known-safe list asks; the known-safe ones run read-only with no request
  and are recorded, Q4(a)). *Fallback* where the probe finds Codex's own sandbox cannot start on
  this host (Linux without a usable `bwrap`, nested Landlock or Seatbelt):
  `sandbox: "danger-full-access"`, `approvalPolicy: "untrusted"` in both modes, so non-safe
  commands still reach the guardian or the user, with `notice {codexSandbox: "unavailable"}` per
  session. *On Windows* (owner, 2026-11-18, Q-W) the same per-mode parameters apply, with no probe
  and no fallback: Codex's own Windows sandbox runs as the plain CLI's (Task 9S item 8).
  `GRANULAR` and Decision 7's `unverifiedExec` refusal go.
- **AM-9 Codex's shell only for roles that run commands; its snapshot with it.** `shell_tool`,
  `unified_exec`, `unified_exec_tty`, `write_stdin_approval` and `shell_snapshot` become a `role`
  row in `FEATURE_POLICY`: the Codex default when the role's allow-set names `fin` or `Bash`,
  `--disable` otherwise (today's `codexTools.shell` rule, kept). `shell_snapshot` on is Q5(b),
  owner, 2026-11-18 (AM-15).
- **AM-10 The guardian's features follow the reviewer.** `guardian_approval` and
  `guardian_reuse_parent_compaction` become a `reviewer` row: the Codex default (on) in auto mode,
  `--disable` in manual mode (a second layer under `approvalsReviewer: "user"`, which the probe and
  every instance read back from `thread/start`).
- **AM-11 Auto mode that is not available is refused, not silently downgraded** (Q3(a), owner,
  2026-11-18). Claude Code: an instance launched `auto` whose `system/init` says another mode
  (fallback at start) or whose later init drops to `default` (the circuit breaker) fails the open
  or the turn `PROVIDER_UNAVAILABLE {harness: "claudeCode", reason: "autoModeUnavailable",
  reported}` with the fix "Claude Code's auto mode is not available for this sign-in, plan or model
  (or your settings turn it off); set `agents.claudeCode.autoMode` to false to run in manual mode".
  Codex: a `thread/start` answer whose `approvalsReviewer` is not the requested one is the existing
  `checkThread` refusal (`isolation`, item `approvalsReviewer`), with the fix to set
  `agents.codex.guardian` to false.
- **AM-12 Finisher never overrides a CLI's denial.** `thread/approveGuardianDeniedAction`,
  `thread/guardianReview` (experimental), `thread/shellCommand` (it "runs unsandboxed with full
  access"), `command/exec/write|terminate|resize` stay outside `ALLOWED_METHODS`; Claude Code's
  `set_permission_mode` is never sent.
- **AM-13 Claude Code's shell is its own `Bash`** (Q1(b), owner, 2026-11-18). `Bash` joins
  `--tools` when the role's allow-set names `Bash` or `fin`; `mcp__finisher__shell` is no longer
  served; **Finisher's brokered shell is deleted, not kept dark, on every OS** (owner, 2026-11-18,
  Q-C): `cli/shell-tool.ts`, its `SHELL_*` limits, the `mcp-host` `shell` tool and its ticket, and
  their wiring in `claude/{adapter,launch,session}.ts`, `sandbox-input.ts` and `sandbox-env.ts`
  (`FIN_CALL`). The `finisher` SDK MCP server stays only for the documented
  `mcp__finisher__approve` permission-prompt fallback (7D Decision 10), which is not a shell. `Bash` runs as
  the CLI's child: the CLI's environment (`finisherd`'s `HOME` and `SHELL`; a login shell of
  `$SHELL`, verified on 2.1.321 in 7D Task 0 s3B), the CLI process's sandbox and its grant on the
  Claude home (§8.6.3). **Off Windows under O5's default the CLI process itself runs `direct`**
  (2.1.321 rewrites `~/.claude.json` by temp-and-rename in `$HOME`, which no grant covers, spec
  §8.6.3), so `READY` is not `Bash`'s fix there: its confinement is Claude Code's own Bash sandbox
  where 2.1.321 has one (AM-18, owner, 2026-11-18, Q-B), else none, recorded as a residual. **On
Windows the CLI process runs `direct` too** (no Finisher AppContainer, owner, 2026-11-18, Q-W) and
Claude Code has no sandbox there, so `Bash` runs through Git Bash unsandboxed, as the user. Its
  `fin` writes carry no `FIN_CALL` and are attributed by inference
  (AM-5); `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1` stays, so no command outlives its window. The
  CLI's own `Bash` timeout and output cap apply. Plan 7D Decision 21 and owner question O8 are
  superseded for Claude Code.
- **AM-14 Windows: Claude Code's `Bash` needs Git Bash** (Q1(b)). Detection
  (`claude/detect.ts`, through a new `claude/git-bash.ts`; shown on `finisherd agent providers`;
  the repo has no separate `doctor` command, so detection is the check) finds the Git Bash the CLI
  will use on Windows: `CLAUDE_CODE_GIT_BASH_PATH` when `finisherd` has it, else Git for Windows'
  `bash.exe` beside the `git` on `PATH` (`TODO(7D Task 18)`: 2.1.321's exact lookup order and its
  error text). `CLAUDE_CODE_GIT_BASH_PATH` joins `CLAUDE_CODE_ENV` in `agent/sandbox-env.ts`, with
  an `EXTRA_VALUES` validator (Windows only; an absolute path to an existing `bash.exe`, equal to
  `finisherd`'s own value), so the CLI process may receive it. Missing, the providers line reports
  `gitBash: missing` with the fix ("install Git for Windows, or set `CLAUDE_CODE_GIT_BASH_PATH`
  for the server"), and a Claude Code session on Windows is refused `PROVIDER_UNAVAILABLE
  {harness: "claudeCode", reason: "gitBashMissing"}` with the same fix (`TODO(7D Task 18)`:
  whether 2.1.321 starts at all without it; if it does, a role that runs no commands may start).
  **Windows sandboxing (owner, 2026-11-18, Q-W: "do it as Claude Code itself"):** each CLI
  behaves as the plain CLI does. Claude Code's `Bash` runs through Git Bash **unsandboxed**
  (Claude Code's own sandbox covers macOS, Linux and WSL2 only; AM-18 writes no sandbox keys on
  native Windows and the instance reports `notice {bashSandbox: "unavailable"}` with the residual);
  Codex's commands run in Codex's own Windows sandbox (Task 9S item 8). Finisher wraps neither
  CLI process in an AppContainer: both run `direct` on Windows, and 7C Task 16's Windows
  AppContainer does not apply to them (it may still confine Finisher's other processes). The Git
  Bash check above stays. Not built now: a strict mode that passes `sandbox.failIfUnavailable`
  (Gitea issue #49), and any third-party Windows sandbox (issue #51): no sandbox today runs Git
  Bash with strong isolation (R6).
- **AM-15 The user's shell rc reaches agent commands.** *Codex (Q5(b), owner, 2026-11-18):*
  `shell_snapshot` sources the user's shell rc in the app server's environment, so variables the
  user exports there (tokens included) reach Codex's commands, past `shell_environment_policy`
  and §8.5's allow-list. *Claude Code (Q-A, owner, 2026-11-18):* `Bash` runs a login shell of
  `$SHELL` with `finisherd`'s `HOME` (AM-13), so the same happens there, accepted the same way.
  One trade-off covers both CLIs: the spec's §8.6.4 trade-off 12 and the README say so plainly.
  In both CLIs the session's own keys (`FIN_SESSION`, `FIN_CREDENTIAL`, `FIN_SERVER`)
  must still be the session's: Task 12N and Task 20 test that an rc export cannot replace them
  (`TODO(7E Task 0)`, `TODO(7D Task 18)`: the order the snapshot and the login shell apply them in;
  a pin where the rc wins is a refusal of that pin, not a silent pass).
- **AM-16 No approval answer from an agent's process** (Q6(b), owner, 2026-11-18). **The vector
  is `console.key`, not `local.key`:** `local.key` proves the `local` principal (`human: false`,
  `principal.ts:17-24`), which `authorize.ts:39` already refuses every human-only scope; while
  `READY` is empty an agent command can read `<server-data>/auth/console.key`, prove the `console`
  principal (`human: true`) and fetch its own confirmation code (`console.challenge`; the console
  does so itself since 2026-11-08, `auth/challenges.ts:8-11`). So: a connection whose peer
  process (`SO_PEERCRED` on Linux, `LOCAL_PEERPID` on macOS, the named-pipe client pid on
  Windows) descends from a live session's recorded CLI process cannot use a human-only scope,
  whatever key it proved: `HUMAN_ONLY {reason: "agentProcess"}`. **The ticket bypass is closed
  by refusing the mint:** `auth.ticket` needs only `server.read` (`scopes.ts:238`) and the
  127.0.0.1 WebSocket it opens (`main.ts:239-276`) carries no peer pid, so `auth.ticket` asked by
  a human principal over a connection whose peer matches is refused the same way. *Why refuse
  rather than taint the ticket:* a taint would add a field to every ticket, the upgrade check and
  the WebSocket connection's principal, for a case with no legitimate use (an agent's own `fin`
  proves its `agent` credential, whose tickets carry an `agent` principal and are unaffected);
  refusing at the mint is one check at the one place a human principal crosses from a peer-checked
  transport to an unchecked one. Resolving the owner of a loopback TCP connection
  (`/proc/net/tcp` plus an fd scan on Linux, `proc_pidfdinfo` on macOS, `GetExtendedTcpTable` on
  Windows) is **deferred** (residual, §4 item 7). This covers Codex's commands and Claude Code's
  `Bash` (the CLI's children); Claude Code's commands before 7D Task 20 run through
  `mcp__finisher__shell`, a child of `finisherd`, and are not matched. Built by Task AM-Q6.
- **AM-17 Finisher's copy of Codex's known-safe list** (manual mode, AM-4(iii), Q4(a)). The
  backstop must tell a known-safe command that ran with no request from a stray one. The list
  is **vendored from the pinned Codex 0.167.0 source** (its `is_known_safe_command` logic, Rust
  under Apache-2.0: no GPL; the port's notice goes in `THIRD_PARTY_NOTICES.md`, as the T3 client's
  did) into `agent/codex/known-safe.ts` (Task 10), with a test table taken from the same source;
  Task 0's signed-in run checks it against the binary (`TODO(7E Task 0)`). **It fails closed:** a
  command it cannot classify is not safe, so a completion of it with no request Finisher allowed is
  stray (notice, turn failed, instance killed), never recorded as allowed. `bash -lc "<script>"`
  (and `sh -c`, `zsh -lc`) is parsed with `cli/shell-words.ts`: safe only when the script splits on
  `&&`, `||`, `;` and `|` into words with no redirection, substitution, expansion, glob or
  subshell, and every part is itself known-safe (Codex's own rule for scripts); anything else is
  not safe.
- **AM-18 Claude Code's own Bash sandbox, on by default** (Q-B, owner, 2026-11-18). If Claude Code
  2.1.321 has a sandbox for its `Bash` tool, Finisher turns it on: a new setting
  `agents.claudeCode.bashSandbox` (boolean, default `true`, read per open like AM-1's) writes the
  CLI's own sandbox keys into the session settings file (flag settings outrank the user's, so the
  user's settings cannot turn it off for a Finisher session). **7D Task 18 settles the facts first**
  (signed-in, on each OS it covers): whether the sandbox exists on 2.1.321; its settings keys; what
  it confines (file writes, reads, network) and with which OS mechanism; whether it needs a helper
  program on the host (Finisher ships none: no GPL/LGPL in shipped code, so it uses what the host
  has); whether `fin` still reaches `FIN_SERVER` from inside it (a Unix socket, the pipe, or the
  agent listener's loopback TCP), and which allowance makes it reach it; whether a call can ask to
  run outside it (any such per-call escape is turned off, or asked of a person); whether it changes
  what auto mode's classifier sees; whether it exists on Windows. **Task 20 wires it** (item 12)
  when Task 18 confirms it: on by default, its keys checked back from `system/init` or the
  settings Claude Code reports where it reports them, and the instance's `notice {bashSandbox:
  "on" | "off" | "unavailable"}`. **`"on"` needs proof, not the setting:** the probe, on this host
  and per flags hash, runs one sandboxed `Bash` call that writes inside the workspace, tries a
  write outside it and reaches `FIN_SERVER` (as 9S's proof does for Codex), and only a recorded
  pass makes an instance report `"on"`; with no proof the instance reports `"unavailable"`. Task
  18 also records **what 2.1.321 does itself when its sandbox fails to start**: a silent fallback
  to running unsandboxed, or an error. Finisher detects the first by the probe's proof failing
  (the outside write succeeds) and the second by the CLI's error (a `tool_result` error or a
  stream notice, whichever Task 18 sees); either way the instance reports `"unavailable"`. **If
  2.1.321 has none**, `Bash` runs unconfined: a recorded residual (R1, trade-off 11,
  `CLAUDE_CODE_RESIDUALS`) and `notice {bashSandbox: "unavailable"}`, not a refused session
  (owner, 2026-11-18, Q-B). *The plan author's call, not the owner's:* a sandbox that exists but
  cannot start on this host is treated the same way (notice plus residual), not as a refusal. The
  setting off is the user's choice to run `Bash` unconfined, with `"off"`.
  **Per OS (owner, 2026-11-18, Q-W):** Claude Code's own sandbox covers macOS, Linux and WSL2
  (`sandbox.enabled`, passed in the session settings through `--settings`); there the above holds.
  On native Windows it has none: Finisher writes no sandbox keys, runs no proof, reports
  `notice {bashSandbox: "unavailable"}` and the "`Bash` runs unconfined" residual, and does not
  refuse the session. `sandbox.failIfUnavailable` is never passed (a user-requested strict mode
  that would pass it is Gitea issue #49, not built).

---

## 1. Task AM-0 (new): shared seams and all shared docs — tier: opus — first, on integration

Small in code, so the lanes below run in parallel without editing the same files. It also writes
**every spec and README text of this plan up front** (§5), marked "*planned 2026-11-18; built by
Task N*", so neither lane edits the spec or the README; the as-built pass (markers flipped,
deviations recorded, spec §28 for 7D Task 20) is plan 7E Task 19's, after both lanes land.

**Files:**
- `apps/finisherd/src/agent/settings.ts`: AM-1, both keys, and AM-18's
  `agents.claudeCode.bashSandbox` (default `true`; Task 20 reads it), so the file stays AM-0's.
- `apps/finisherd/src/agent/rules.ts`: `harnessAsk(name, projectId)` (AM-2's synthetic rule and
  its `projectOf` binding); nothing else of the evaluator changes.
- `apps/finisherd/src/agent/permissions.ts`: `layered.lifts` passed to `new RuleSet` (`:187`,
  with the synthetic binding); `ProviderRequest.finalAsk?: boolean` and `nativeShell?: boolean`;
  `Explained.reason` gains `"harness"`; AM-7's reading of `unconfined: "cli"` for a native shell
  (the check at `:225`); `SHELL_TOOLS` gains Codex's `shell` (so Lane B never edits this file;
  7D Task 20 later drops `mcp__finisher__shell`).
- `apps/finisherd/src/agent/provider-requests.ts`: derives `finalAsk` and `nativeShell` for the
  harnesses in `HARNESS_POLICY` (below);
  copies the request's `escalation` into the card's subject; `ShellAttribution.allowed` only as
  AM-5's fallback.
- `apps/finisherd/src/agent/cli/attribution.ts`: AM-5's `announced`, `bind`, pending windows, the
  inferred-before-bind txIds; `allowed` as the fallback.
- `apps/finisherd/src/agent/runtime-engine.ts` (580 lines today): call sites only; the
  `harnessDecision` handling and the `bind` call live in a new
  `apps/finisherd/src/agent/engine-harness.ts`, so the file stays under 600.
- `apps/finisherd/src/agent/wiring.ts`: `ShellAttribution` is built before the adapters (today it
  is built after them, `:398` against `:352`) and handed to `ClaudeCodeAdapter` as a new deps
  field `attribution` (the one line of `claude/adapter.ts` that declares it is AM-0's; Task 20
  calls it); the Codex registration Task 10 adds takes the same field. No other lane edits
  `wiring.ts` before Task 10.
- `apps/finisherd/src/agent/{approvals,approvals-rpc,remember}.ts`: the card subject's
  `remember: false` and the `notRememberable` refusal (AM-2, native-shell cards).
- `packages/contracts/src/agent-events.ts` with its test: `harnessDecision`; the `Request` event
  gains `escalation?: {type, reason?, code?, classifierApprovable?}` (capped strings).
  `packages/contracts/src/agent.ts` does not change: its `Approval.by` is a card's answering
  principal, and a CLI's own decision opens no card.
- `README.md`: all of §5.10. Spec: all of §5 (§4.5, §4.6, §7.1, §7.3 but AM-Q6's paragraph, §7.4,
  §8.5, §8.6.2, §8.6.3, §8.6.4 with trade-offs 11 and 12 and their §22 rows, §8.6.5, §12.3) and
  arch §27.6's open line. Gitea: the audit-row issues of §6 (comment or close them).

**Carriers.** `finalAsk` and `nativeShell` are **derived by the runtime per harness**, not sent by
adapters: `finalAsk` is true for every request of a CLI harness (`claudeCode`, `codex`) in either
mode, and `nativeShell` is `shellToolsOf(harness).has(tool)`. They are Finisher's policy, so an
adapter cannot drop them. `escalation` is the CLI's data, so it travels on the `Request` event as
an optional field (Claude Code's `can_use_tool` fields; Codex sends none).

**Switched on per harness, so nothing changes before each CLI's task lands.** On integration
Claude Code runs in manual mode until 7D Task 20, and its tests expect today's policy allow for a
request no rule names (`agent-claude-permissions.test.ts:465`, a `Read` allowed `by: "policy",
reason: "sandbox"`, and `:482`), as do `scripts/e2e/claude*`. So the derivation reads one set in
`provider-requests.ts`, `HARNESS_POLICY: ReadonlySet<Harness>`, which AM-0 ships as `{codex}`
(inert until 7E Task 10 registers the Codex adapter; 9S and Task 10 rely on it). Claude Code is
not in it: its requests get neither `harness.ask` nor `nativeShell`, exactly as today. **7D Task 20
adds `claudeCode`** (the one line of `provider-requests.ts` it edits) when it turns auto mode on,
and owns the Claude Code test updates that follow. AM-0 edits no Lane A test. Wiring
`layered.lifts` (AM-2) is not switched: it is the intended change of R9 for every harness, and
AM-0's tests cover it.

- [ ] **Step 1: Failing tests.** The agent settings tests (`agent-adapter-switch.test.ts`, which
  reads `claudeCodeSettings`/`codexSettings`; or a new `agent-settings.test.ts`):
  `auto_mode_defaults_true`, `guardian_defaults_true`, `bash_sandbox_defaults_true`,
  `auto_keys_reject_non_boolean` (problem reported, default read). `agent-permissions.test.ts`:
  `cli_request_with_no_rule_asks` (a `codex` request)
  (`harness.ask` card), `plain_allow_rule_does_not_lift_harness_ask` (an `allow` of the exact name
  in each of the user, project, local and role layers), `remembered_allow_lifts_harness_ask` (on
  a `Read`: a proven `projectLocal` remembered allow of the exact name), `remembered_allow_other_name_does_not_lift`,
  `remembered_allow_other_project_does_not_lift`, `session_remembered_lifts_only_its_session`,
  `agent_written_project_rules_cannot_lift` (an allow of the exact name the agent appends to
  `finisher.rules.json`: the file untrusted, ignored; a file rule reusing a remembered id:
  unproven), `remembered_allow_now_lifts_user_ask_tool_rule` (the wiring's consequence),
  `managed_ask_still_not_lifted`, `deny_rule_beats_harness_ask`, `cli_home_beats_harness_ask`,
  `plan_write_check_beats_harness_ask`, `builtin_has_no_harness_ask` (the built-in agent and
  `fake` keep "no match → allow"), `native_shell_cli_unconfined_asks` (`unconfined: "cli"` +
  `nativeShell`, `Bash` and Codex's `shell` both → Q3a's ask), `codex_shell_shares_bash_rules`
  (`ask tool:Bash(curl *)` holds for `shell`). `packages/contracts/src/agent-events.test.ts`:
  `harness_decision_round_trips`, `request_escalation_round_trips`. `agent-runtime.test.ts`
  (fake harness): `harness_decision_becomes_session_node` (`by: "harness"`, `reviewer`, no card,
  no wait, nothing journaled), `harness_decision_before_its_call` (joined by `providerId`),
  `final_ask_derived_per_harness` (not read from the event), `harness_policy_is_codex_only`
  (a `claudeCode` request with no rule is still allowed `by: "policy", reason: "sandbox"`, no
  `harness.ask`; a `codex` one asks), `native_shell_card_offers_no_remember` and
  `remember_on_managed_card_refused`. **Claude Code unchanged:** `agent-claude-permissions.test.ts`
  (its `:465` and `:482` cases included) and `scripts/e2e/claude*` run unmodified and pass after
  AM-0; the task's Step 3 names them. `agent-attribution.test.ts`:
  `window_opens_at_announcement` (a session write with no `FIN_CALL` after `announced` and before
  any allow is `inferred`), `window_keyed_by_provider_id_then_bound`,
  `match_before_bind_names_txids_on_result`, `pending_window_is_ambiguous_not_inferred`,
  `window_closes_at_result`, `announced_then_denied_closes_window`,
  `allowed_does_not_open_a_second_window`.
  Mutants: `autoMode` default false; `finalAsk` ignored; the synthetic ask placed in `managed`; a
  plain `allow` consulted; `layered.lifts` not passed; `claudeCode` in `HARNESS_POLICY` (fails
  the unmodified Claude Code suite); a native-shell card under `harness.ask` offering remember; the synthetic rule bound to no project; a
  remembered allow not lifting it; `"cli"` kept as confined for a native shell; the window opened
  at the allow only; a pending window matched as `inferred`; `harnessDecision` dropped.
- [ ] **Step 2: Implement.** **Step 3:** `rtk pnpm test` (with `agent-claude-permissions.test.ts`
  unmodified), `rtk pnpm gates`, `rtk pnpm e2e` (with `scripts/e2e/claude*` unmodified) → PASS.
  **Commit** `feat(agent): seams for the CLIs' auto modes (owner, 2026-11-16)`, with the docs in a
  separate `docs(spec): …` commit on the same branch. Review: codex-o.

**Acceptance:** every request of a CLI harness ends in a card unless a `deny` rule or a managed
rule refuses it or a proven remembered allow lifts it; the built-in agent's decisions are unchanged
(its suite passes untouched); a `harnessDecision` is a session node and nothing else; the spec and
README text of §5 is in, marked planned.

---

## 2. Plan 7D Task 20 (new): Claude Code auto mode and its own `Bash` — tier: opus — after AM-0

*Added 2026-11-16 (owner decision D2a); widened 2026-11-18 (Q1(b)).* The 7D follow-up. It owns
`agent/claude/*`, `agent/cli/shell-tool.ts` (removed), its tests, `fake-claude` and the Claude Code
e2e scenario. It calls AM-0's `attribution.announced` (the adapter deps field AM-0 added) when
`map.ts` decodes a `Bash` `tool_use`.

**Files:** Modify `apps/finisherd/src/agent/claude/{launch.ts, probe-check.ts, probe.ts,
probe-types.ts, map.ts, session.ts, permissions.ts, mcp-host.ts, adapter.ts, protocol.ts,
detect.ts, residuals.ts}`, with new modules so no file passes 600 lines: `claude/auto.ts` (the
auto-mode backstop, the escalation and `permission_denied` mapping, `rulesAdvisory`; `session.ts`
is 593 lines today, `map.ts` 331) and its decoders in `claude/protocol-auto.ts` (`protocol.ts` is
574), `claude/git-bash.ts` (AM-14; `detect.ts` is 552); delete
`apps/finisherd/src/agent/cli/shell-tool.ts`; `apps/finisherd/src/agent/sandbox-env.ts`
(`CLAUDE_CODE_GIT_BASH_PATH` in `CLAUDE_CODE_ENV` with its `EXTRA_VALUES` validator; `FIN_CALL`
leaves `harnessExtra("claudeCode")`); `agent/permissions.ts` (`SHELL_TOOLS` drops
`mcp__finisher__shell`; its module docs' brokered-shell paragraph and the `SHELL_TOOLS` comment
are rewritten); `agent/sandbox-input.ts` (the `shell-tool.ts` mention in its `cliHome` docs,
`:40`); tests `apps/finisherd/test/agent-claude-{launch,probe,permissions,session,shell,map,budget,detect,residuals}.test.ts`
and a new `agent-claude-auto.test.ts`; `crates/fin-agent-fakes/src/claude/{argv.rs, settings.rs,
script.rs, runner/ask.rs, runner/bash.rs, runner/lines.rs, runner/results.rs, runner/mcp_call.rs}`
and a new `runner/auto.rs` holding all new fake logic (`runner.rs` is 593 lines and gains only
dispatch lines, moving code out if it must); `crates/fin-agent-fakes/tests/fake_claude_auto.rs`
(and the existing `fake_claude_mcp_tools.rs`, `fake_claude_bash_transcript.rs` where the shell
moves); `scripts/e2e/claude{,-lib,-script}.mjs`; plan 7D (Task 20's line, the Decision notes);
the 7D Gitea issues; one line of `agent/provider-requests.ts` (`claudeCode` joins
`HARNESS_POLICY`, AM-0) with the Claude Code test updates it causes (`agent-claude-permissions.test.ts`
`:465`, `:482` and every other policy-allow expectation, `scripts/e2e/claude*`). **Not** the spec or
the README (AM-0 wrote them) or `wiring.ts`.

### 2.1 What changes

1. **The setting and its default.** `LaunchContext.mode: "auto" | "manual"` from
   `agents.claudeCode.autoMode` (AM-1), read per open like `enabled`. `ProbeResult` is keyed by the
   flags hash, which includes the mode, so each mode has its own probe entry.
2. **The launch flags** (`instancePlan`): auto → `--permission-mode auto`; manual →
   `--permission-mode manual` (= `default`, unchanged golden but for `Bash`, item 3). Everything
   else is the same in both modes: `--permission-prompts host`, `--permission-prompt-tool stdio`
   (the escalations' path; the `mcp__finisher__approve` fallback stays), `--setting-sources user`,
   `--tools`, `--disallowedTools`, `--append-system-prompt-file`. **The settings file**
   (`ClaudeSettings`): `permissions.defaultMode` becomes `Literal("default", "auto")` and matches
   the flag; `blockWritesOutsideWorkingDirectories: true` stays; in auto mode **`ask` is absent**
   (no hybrid rules: an `ask` rule would skip the classifier for that tool); in manual mode `ask`
   lists every tool in `--tools`, `Bash` included. `ASKED_TOOLS` becomes a per-instance set (empty
   in auto mode).
3. **The shell is Claude Code's `Bash`** (AM-13, Q1(b)). `instancePlan` puts `Bash` in `--tools`
   when the role names `Bash` or `fin` (in place of serving `mcp__finisher__shell`;
   `BUILTIN_ONLY` drops `Bash`). The ignored legacy probe key `ProbeResult.brokeredShell`
   (`probe-types.ts:37`, `probe.ts:78`, its launch and shell tests) goes too: it is Lane A's, not
   `wiring.ts`'s (which holds no brokered-shell code). `mcp-host.ts` no longer serves `shell`, its one-use ticket and
   `notice {shellRefused}` go; `approve` stays. `cli/shell-tool.ts` is deleted (7E Task 12 is
   dropped, so nothing else runs it). `Bash` calls go through the same path as every native tool:
   in auto mode the classifier decides them (escalations reach 7B with `nativeShell: true`,
   AM-7); in manual mode each is a card. Attribution: `ShellAttribution` with
   `shellToolsOf("claudeCode")` = `{Bash}` (unchanged), the window opening at the `tool_use` line
   (AM-5) and closing at its `tool_result`; `inferred | ambiguous | none`. A `run_in_background`
   `Bash` call stays rejected by the CLI under `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1`.
   **Interrupt:** the CLI ends its running command itself; the group kill covers the rest (no
   Finisher-run shell process to kill). **Resume:** a command of an earlier instance is never
   re-run by Finisher; the `rerun` refusal (`PortOptions.rerun`) holds for escalations.
4. **The probe and launch check** (`probe-check.ts`). `checkInit(init, plan)` requires
   `init.permissionMode === plan.mode` (`"auto"` or `"default"`) and `Bash` in `init.tools` exactly
   when planned. Auto planned and `default` reported → AM-11's `autoModeUnavailable` (not
   `isolation`); any other value (`bypassPermissions`, `dontAsk`, `acceptEdits`, `plan`) →
   `isolation` as today. `initChanged`: `permissionMode` stays in `INIT_STABLE_KEYS`; a later init
   dropping from `auto` to `default` (the circuit breaker) is AM-11, any other change `isolation`.
   **The unsigned probe** may not be able to show `auto` (the server never answered the beta
   header): when it reports `default` for an `auto` launch the result is marked `autoPending` and
   the first real instance's init completes it (7D Decision 8's `initPending` pattern).
   `TODO(7D Task 18)`: the unsigned and signed-in init's `permissionMode` under
   `--permission-mode auto`.
5. **The backstop rework** (`map.ts`, `session.ts`; AM-4):
   - **Still stray in auto mode:** (i) a non-error `tool_result` for a `tool_use_id` Finisher was
     asked about (`can_use_tool`, or the MCP `approve`) and did not allow (denied, waiting,
     withdrawn or expired): a user `PermissionRequest` hook won the race (`Promise.race`,
     312590400) or the CLI ran past a deny; (ii) a `tool_use` of a tool not in the instance's
     `--tools`, its served `mcp__finisher__*` tools or the user's `mcp__<server>__*` tools.
   - **Not stray in auto mode:** a completion with no `can_use_tool`. `map.ts` emits AM-3's
     `harnessDecision {providerId: tool_use_id, decision: "allow", by: "harness"}` before the
     tool's `toolCompleted`, and the call's node shows it.
   - **Classifier denials:** `system/permission_denied` stops being silent in auto mode:
     `decision_reason_type: "classifier"` → `harnessDecision {decision: "deny", by: "classifier",
     reason: decision_reason (≤ 1 KiB), code: decision_reason_code}`; the matching
     `result.permission_denials` entry is then not also a `cliDenied` notice (`PromptMemory.asked`
     learns those ids). Other `decision_reason_type`s (the `blockWrites…` refusal, a settings deny,
     "auto mode is unavailable") stay `cliDenied` notices, with the type in `details`.
   - **`system/permission_check_status`** joins the known events: silent (as `system/status`), no
     node; the instance keeps the last status per `tool_use_id` for the log only.
   - **Manual mode:** today's rule unchanged (every routed tool's completion, `Bash`'s included,
     needs Finisher's allow).
6. **Escalated calls and the 7B rules** (`claude/permissions.ts`; AM-2, AM-6). A `can_use_tool` in
   auto mode is an escalation: the `Request` event carries `escalation {type: decision_reason_type,
   reason, code, classifierApprovable}` (decoded as optional fields in `claude/protocol-auto.ts`;
   AM-0 copies it capped into the card's server-written subject so the card says why the CLI asks),
   and the runtime adds `harness.ask` because the harness is a CLI (AM-0).
   7B then decides: `deny` rule → deny; `cliHome` (the guard) → deny; `plan` write check, Q3a → as
   today; an `ask` rule → a card; a proven remembered allow of exactly the card's name → allow
   (AM-2; a plain `allow` rule lifts nothing); else a person's card (`harness.ask`). Manual-mode
   requests get `harness.ask` too ("the user is asked for each one"), so reads in the workspace
   ask. (`finalAsk` is derived by the runtime per harness, AM-0; the adapter only decodes
   `escalation` onto the `Request` event.)
   Answers are unchanged (`allow` with the input unchanged, `deny` with the server's message, never
   `updatedPermissions`).
7. **The guard as a layer for escalated calls only** (AM-6): no guard code changes. The `cliHome`
   rule still runs for every request that arrives (escalations in auto mode, every call in manual
   mode), and it governs file tools only (`CLI_HOME_TOOLS`): it never parses a `Bash` command. What
   a classifier allow or an auto-mode shortcut runs (a `Read` of the home is on the safe allowlist
   and never reaches the classifier), and any `Bash` command, is outside it: the accepted residual
   (§5.3).
8. **Rules that cannot hold.** At the open of an auto-mode instance, if any applicable rule layer
   has a `tool:*` `deny` or `ask` rule, the session gets `notice {rulesAdvisory, harness:
   "claudeCode", count}` once ("in auto mode, tool rules apply only to calls Claude Code
   escalates"), so a person's `deny tool:Bash(curl *)` is not silently assumed to hold.
9. **Budgets, steer, interrupt, resume:** unchanged but for item 3 (the gate is per turn,
   Decision 15).
10. **Windows: Git Bash** (AM-14). `claude/git-bash.ts` holds the check (a pure function over the
    environment and a file probe, testable on every OS), `detect.ts` calls it on Windows; the
    providers line and the session refusal carry the fix; `sandbox-env.ts` admits
    `CLAUDE_CODE_GIT_BASH_PATH` for the CLI process. The README text is AM-0's (§5.10).
    **No Finisher sandbox on Windows** (Q-W): the Claude Code CLI process launches `direct` on
    Windows whatever `READY` says (as off Windows under O5), item 12 writes no sandbox keys there,
    and each instance reports `notice {bashSandbox: "unavailable"}` and item 11's unconfined-`Bash`
    residual. The Git Bash check stays.
11. **The residuals list** (`residuals.ts`): `CLAUDE_CODE_RESIDUALS` gains "classifier-approved calls
    bypass Finisher's checks (§8.6.4 trade-off 11)", "`Bash` runs with the CLI's grant on the Claude
    home and can read its sign-in token", "your shell rc's exports reach agent commands" and, when
    the instance's `Bash` sandbox is not on (item 12), "`Bash` runs unconfined", so the existing
    warning names them.
12. **Claude Code's own Bash sandbox** (AM-18, owner, 2026-11-18, Q-B). Needs 7D Task 18's
    Bash-sandbox check (a controller-run, signed-in step that changes no repo file and can run any
    time before this item). Where 2.1.321 has the sandbox: `launch.ts` writes its keys into the
    session settings file when `agents.claudeCode.bashSandbox` is on (the default), with the
    allowance `fin` needs to reach `FIN_SERVER` and any per-call escape turned off; the probe and
    `checkInit` read back what the CLI reports of it; the probe runs AM-18's proof on this host,
    and only a recorded pass lets the instance emit `notice {bashSandbox: "on"}`;
    `fake-claude` models the keys as 2.1.321 has them. Where it has none: no keys, `notice
    {bashSandbox: "unavailable"}`, and item 11's residual. On native Windows: always the "has none"
    branch (Claude Code's sandbox covers macOS, Linux and WSL2 only; Q-W); no Windows sandbox is
    built here and `sandbox.failIfUnavailable` is not passed (issue #49).
    If Task 18 has not reported when the rest of Task 20 is done, Task 20 lands without this item
    and the item follows as its own commit under the same task.

### 2.2 What `fake-claude` must do to be as strict as 2.1.321

New `runner/auto.rs`; a scripted `ask` step is now "the model calls this tool", and the fake decides
whether a prompt is sent the way 2.1.321 does, in this order:
1. A settings `deny` rule naming the tool → refused, no prompt (`permission_denials`, `is_error`).
2. `blockWritesOutsideWorkingDirectories` and a write outside the cwd → refused before any prompt
   (as today's `Refused`). `TODO(7D Task 18)`: verify it holds before the auto branch.
3. A settings `ask` rule naming the tool → `can_use_tool` with `decision_reason_type: "rule"`, in
   either mode, **no classifier** (the `ask_rule` fallback). Keeps a regression that re-adds ask
   rules in auto mode visible.
4. **Default mode:** `Read`, `Glob`, `Grep` inside the cwd run with no prompt when no `ask` rule
   names them; everything else, `Bash` included, prompts. (Today the fake prompts whenever the
   script says `ask`, so a launch that lost its `ask` list would still pass: this makes manual-mode
   tests fail on it.)
5. **Auto mode:** `Read`, `Glob`, `Grep` (the safe allowlist; `TODO(7D Task 18)`: the full list
   from the bundle) and `Edit`/`Write` inside the cwd (the acceptEdits shortcut) run with no
   prompt and no classifier; every other call, `Bash` included, reads the script's **required**
   `classifier` field (`allow | block | ask | unavailable`; a missing field is a script error, so
   tests say what they expect): `allow` runs it; `block` writes `system/permission_denied
   {tool_name, tool_use_id, decision_reason_type: "classifier", decision_reason,
   decision_reason_code?, message}`, an `is_error` `tool_result` and a `permission_denials` entry;
   `ask` sends `can_use_tool` with `decision_reason_type` (`"classifier"`/`"safetyCheck"`,
   script-chosen; `TODO(7D Task 18)`: the real values), `decision_reason`, `classifier_approvable`;
   `unavailable` denies with "Auto mode is unavailable: its safety check does not run for this
   session…".
6. Three consecutive `block`s make the next classifier call a `can_use_tool` (the denial-limit
   fallback, `maxConsecutive: 3`).
7. `slowMs` on a call writes `system/permission_check_status {tool_use_id, status: "checking"}` and
   later `"done"`.
8. `system/init.permissionMode: "auto"`; script `autoMode: "unavailable"` makes it report
   `"default"` at start, `autoMode: {circuitBreakAfterTurn: n}` makes the init after turn `n`
   report `"default"`.
9. A user `PreToolUse` hook `allow` (the fake's home hooks) in auto mode still goes through step 5;
   script `hookAnswersFirst: true` runs the call while its `can_use_tool` is pending and then sends
   `control_cancel_request` (the backstop's race).
10. **`Bash` (Q1(b))**: `runner/bash.rs` (7D Task 12's) serves `Bash` only when `--tools` names it
    (a `Bash` step without it is a script error, so a role without commands cannot run one); the
    command runs as the CLI's child (a login shell of `$SHELL`, the fake's own environment, which
    includes a planted rc export when the test home has one: AM-15); a step
    `commitBeforeResultAck: true` runs `fin` right after writing the `tool_use` line, so AM-5's race
    test is real. The `mcp__finisher__shell` serving path goes from the fake's `mcp_call.rs`.
11. Every new line validates against the recorded 2.1.321 shapes (the contract suite's decoder) and
    cites its bundle offset in the fake's source.

### 2.3 Steps

- [ ] **Step 1: Failing tests** (fake through `openSessionSandbox`, `direct` and Linux `launcher`):
  `agent-claude-launch.test.ts`: `auto_mode_is_the_default` (no key → `--permission-mode auto`,
  settings `defaultMode: "auto"`, no `ask`), `manual_mode_golden` (the old golden with `Bash` for
  a `fin` role), `auto_settings_have_no_ask_rules`, `flags_hash_differs_by_mode`,
  `bash_in_tools_for_command_roles`, `no_bash_for_roles_without_commands`,
  `mcp_shell_not_served`. `agent-claude-probe.test.ts`: `auto_init_accepted_when_planned`,
  `manual_init_requires_default`, `auto_planned_default_reported_is_unavailable`
  (`autoModeUnavailable` with the fix), `circuit_break_mid_instance_fails_turn_with_fix`,
  `other_modes_refused`, `unsigned_auto_probe_is_pending`, `init_tools_bash_matches_plan`.
  `agent-claude-auto.test.ts`: `classifier_allow_is_recorded_not_killed` (Read, Grep, WebFetch,
  Bash complete without `can_use_tool`; `approval` nodes `by: harness`; the turn completes),
  `classifier_block_is_an_approval_node_not_a_notice`, `permission_check_status_is_silent`,
  `escalation_reaches_7b_with_reason` (card subject names `decision_reason`),
  `escalation_asks_a_person_by_default`, `escalation_deny_rule_denies`,
  `escalation_cli_home_denied`, `escalation_remembered_allow_lifts` (a `WebFetch` escalation: a
  shell card is not liftable while unconfined, AM-2), `bash_escalation_card_offers_no_remember`,
  `harness_policy_on_for_claude_code` (the policy allows of the manual suite become cards; the
  updated `:465`/`:482` cases),
  `bash_escalation_unconfined_asks` (AM-7), `denied_escalation_that_completes_kills` (stray (i)),
  `pending_escalation_completed_by_hook_kills`, `tool_outside_launch_set_kills` (stray (ii)),
  `denial_limit_fallback_asks_a_person`, `rules_advisory_notice_once`,
  `permission_mode_notice_per_instance`. `agent-claude-shell.test.ts` (rewritten for Q1(b)):
  `bash_fin_write_is_inferred`, `two_bash_calls_are_ambiguous`, `window_opens_at_tool_use`
  (the fake commits before the runtime stores the call node: still `inferred`),
  `background_bash_rejected` (kept), `rc_export_reaches_bash`, `rc_cannot_replace_session_keys`
  (AM-15), `manual_bash_asks_a_person`, `interrupt_ends_bash`, `bash_cannot_answer_approval`
  (with `console.key`, as Task 12N's case)
  (AM-16; after AM-Q6 lands). `agent-claude-permissions.test.ts`:
  `manual_every_call_asks_a_person` (a `Read` in the workspace opens a card),
  `manual_unapproved_tool_kills` (kept). `agent-claude-detect.test.ts`:
  `windows_git_bash_found_by_env`, `windows_git_bash_found_beside_git`,
  `windows_git_bash_missing_reported_with_fix`, `windows_session_refused_without_git_bash`,
  `git_bash_not_checked_off_windows`, `git_bash_path_admitted_to_cli_env` (and a wrong value
  refused by `EXTRA_VALUES`). `agent-claude-launch.test.ts` (Q-W): `windows_cli_runs_direct`
  (a stubbed `READY` naming Windows still launches the CLI process `direct`),
  `windows_writes_no_sandbox_keys`, `windows_bash_sandbox_unavailable_notice_and_residual`,
  `fail_if_unavailable_never_passed`. `agent-claude-budget.test.ts`: `classifier_cost_charged_as_reported`
  (pinned: Finisher charges what `result.usage`, `modelUsage` and `total_cost_usd` report;
  classifier calls outside them are not charged, `TODO(7D Task 18)`, R4).
  `agent-claude-residuals.test.ts`: the new entries, the unconfined-`Bash` one only when the
  sandbox is not on. `agent-claude-launch.test.ts` (item 12, when Task 18 confirms the sandbox):
  `bash_sandbox_keys_written_by_default`, `bash_sandbox_off_by_setting`,
  `bash_sandbox_allows_fin_server`, `bash_sandbox_escape_disabled`, `bash_sandbox_on_needs_probe_proof`
  (the setting on and the proof failed or absent → `"unavailable"`), `bash_sandbox_silent_fallback_detected`,
  `bash_sandbox_start_error_detected`; else
  `no_bash_sandbox_is_a_notice_and_residual`. `agent-claude-session.test.ts`:
  `bash_sandbox_notice_per_instance`.
  `fake_claude_auto.rs`: one test per item of §2.2. `scripts/e2e/claude.mjs`: the scenario in
  both modes, with a `Bash` call running `fin`.
  Mutants: auto default off; `manual` left on the argv in auto; `ask` kept in auto; the
  `permissionMode` check dropped; a downgrade accepted; every no-prompt completion killed in auto;
  a denied-then-completed call not killed; `finalAsk` dropped for escalations; classifier denials
  left silent; manual every-call ask dropped; `Bash` given to a role without commands;
  `mcp__finisher__shell` still served; the attribution window opened at the allow; the Git Bash
  check skipped on Windows; the fake's default-mode prompt rule (§2.2 item 4) reverted; the
  sandbox keys written on Windows; the Windows CLI process put in a sandbox profile.
- [ ] **Step 2: Implement.** **Step 3:** `rtk cargo test -p fin-agent-fakes`, `rtk cargo clippy -p
  fin-agent-fakes --all-targets -- -D warnings`, `FIN_REQUIRE_SERVER=1 rtk pnpm test`, `rtk pnpm
  gates`, `rtk pnpm e2e` → PASS. **Commit** `feat(agent): Claude Code auto mode and its own Bash by
  default (owner, 2026-11-16, 2026-11-18)`.
- [ ] **Docs (same commit):** no spec or README text (AM-0 wrote it; the as-built pass is plan 7E
  Task 19's). Plan 7D: Task 20's line, and Task 18's signed-in list gains: `permissionMode` under auto (unsigned and signed in),
  `blockWritesOutsideWorkingDirectories` in auto, the safe allowlist, the escalation's
  `decision_reason_type` values, `permission_check_status`, the circuit breaker's stream footprint,
  whether `safeguard_results` reach `stream_event`, the classifier's verdicts on `Bash`, the Git
  Bash lookup and error on Windows, the order of the login shell's rc and the CLI's environment,
  whether the classifier's own model calls show in `result.usage`, `modelUsage` and
  `total_cost_usd`; and **the Bash-sandbox check of AM-18** (does 2.1.321 have one, per OS; its
  keys; what it confines and how; any host helper it needs; `fin`'s reach to each `FIN_SERVER`
  kind from inside it; per-call escapes; its effect on the classifier; Windows; and what it does itself
  when the sandbox fails to start: falls back to running unsandboxed silently, or errors, with the
  stream lines of each, so the probe's proof and the instance can tell them apart). Gitea: the 7D
  issues this task touches; 7C Task 16's issue (#189) gains "*Owner, 2026-11-18 (Q-W):* the agent
  CLIs' processes are not in its Windows AppContainer; on Windows they run `direct` and use their
  own sandbox (Codex) or none (Claude Code's `Bash`), so neither CLI depends on this task (R6)";
  and the S8 line "Claude Code's Bash tool (Git Bash/MSYS) cannot start in an AppContainer →
  decide the Windows shell-tool design" is ticked as decided by Q-W.
- **Review focus (codex-o):** (1) no `ask` rule in an auto-mode settings file and no path back to
  one; (2) every request that reaches Finisher meets 7B, the guard and then a person by default;
  (3) the backstop kills exactly AM-4's stray set and never a classifier allow; (4) manual mode's
  argv and behaviour unchanged but for `Bash`, and the fake now fails a manual launch that drops
  its asks; (5) the residual text is exact and nowhere claims the guard covers auto-approved calls
  or `Bash`; (6) nothing still imports `cli/shell-tool.ts` or depends on `FIN_CALL` for Claude
  Code's shell.

**Acceptance:** the e2e scenario passes in both modes; a role without commands has no `Bash`; a
classifier allow is a recorded node and never a kill; a Windows host without Git Bash gets the
fix, not a broken session; on Windows the CLI runs `direct` and every instance names the
unsandboxed-`Bash` residual.

---

## 3. The 7E amendment (D2b)

### 3.1 Task 9R: keep, then undo the parts D2b changes

9R is built (`b41f869c`..`bb5dc41a`) and XCUT-6 is fixed on its branch (`9ec1131c`: integration,
with 7D landed, merged into it; `homeOverlapProblem` kept; no `TODO(7E Task 9R)` left). **Do not
rewrite it.** It lands on integration as built (its branch shares no file with AM-0 but
its handoff file; the merge commit deletes its `.work/` handoff), then the new **Task 9S** (§3.3)
changes what D2b undoes. 9R stays as built (`9ec1131c`); plan 7E's Task 9R gains one sentence:
"*Amended 2026-11-16 by Task 9S (owner D2b).*"

**Kept from 9R** (unaffected by D2b): the user's own `~/.codex`; the argv's fixed keys
(`check_for_update_on_startup=false`, `project_doc_max_bytes=0`, `web_search`,
`shell_environment_policy.inherit="none"` and `.set`, `agents.enabled=false`) — the two
`shell_environment_policy` keys become **load-bearing** (they are now the commands' environment,
with AM-15's rc exports on top); `--strict-config` for the probe only; `FEATURE_POLICY` as a
mechanism and `every_feature_row_is_classified`; `checkAgentRoots`, `forceReload`, the
`recheckDue` skills/hooks recheck; the config-layer and requirements rules; `unsupportedProvider`
and `effectiveServiceTier`; the trimmed `ALLOWED_METHODS`; the probe's throwaway home; the plain
sign-in lines; the removed provider hygiene.

**Undone or changed by 9S:**
| 9R as built | After 9S |
|---|---|
| `FEATURE_POLICY`: `shell_tool`, `unified_exec`, `unified_exec_tty`, `write_stdin_approval` `off` | `role` (AM-9) |
| `shell_snapshot` `off` | `role` (AM-9; Q5(b), owner, 2026-11-18): on for roles that run commands, as in the plain CLI |
| `guardian_approval`, `guardian_reuse_parent_compaction` `off` | `reviewer` (AM-10) |
| `code_mode_host`, `code_mode_interrupt` `off` ("code run outside Finisher's `shell`") | `off` kept; reason: the host binary is not shipped *(see spec 7 §4.6, Decided (owner, 2026-11-30, #831): still never shipped; the user's own host is used and the rows are forced on for command roles)* |
| `SHELL_DYNAMIC_TOOL`, `thread/start.dynamicTools: [shell]`, `CodexTools.shell` declaring it | removed; `CodexTools.commands` (fin/Bash named) drives AM-9 |
| `CodexPinFacts.resumeRestoresDynamicTools`, the `resumeDynamicTools` refusal in `threadResumeParams`, the `pin.json` key and its `TODO(7E Task 0 Step 3)` | removed (no dynamic tools) |
| `threadStartRefused`'s `dynamicTools` branch, `PROVIDER_VERSION {missing: "dynamicTools"}` | removed |
| `threadSandbox`: `read-only` + `on-request`, `GRANULAR` fallback, `checkSandboxPlan`'s `unverifiedExec` | AM-8's per-mode params and fallback; `checkSandboxPlan` checks the fallback only where the probe recorded `codexSandbox: "unavailable"` |
| `approvalsReviewer: "user"` literal; probe/`checkThread` compare | per mode (AM-8); the compare kept |
| `content_item_kinds` comment ("Finisher's `shell` answer") and its TODO | reason: typed tool output items; TODO dropped |
| The `TODO(7E Task 0 Step 3)` "is `unified_exec` offered with `shell_tool` off" | dropped (moot) |
| `REQUIREMENT_RULES` refusing an `autoReview` requirement (unknown key) | `autoReview` admitted when it agrees with the session's reviewer; refused (`managedConfig`, item `autoReview`) when it would force `auto_review` on a manual session |

### 3.2 Decision 6, `FEATURE_POLICY`, `ALLOWED_METHODS`, notifications and requests

**`FEATURE_POLICY` values** become `off | default | role | reviewer`. `disabledFeatures(text,
{commands, mode})` emits `--disable` for `off`, for `role` when the role runs no commands, and for
`reviewer` in manual mode. Rows the native shell and the guardian touch (0.167.0 `features.txt`
lines): `shell_tool` 151, `unified_exec` 184, `unified_exec_tty` 185, `write_stdin_approval` 201,
`shell_snapshot` 149 → `role`; `guardian_approval` 65, `guardian_reuse_parent_compaction` 72 →
`reviewer`. Under-development rows (`guardianv2` 75, `guardianv3` 78, `exec_permission_approvals`
55, `request_permissions_tool` 134, `network_proxy` 111) are `false` on the pin and stay
unclassified (only `true` rows are classified).

**`ALLOWED_METHODS`** (client → server): unchanged for sessions. **Probe only:** `command/exec`
(and its `command/exec/outputDelta` notification), sent by the probe's host instance alone (a
separate `PROBE_METHODS` set; a session instance refuses it at the call site) to prove Codex's own
sandbox on this host (§3.3 item 4). Not added (AM-12): `thread/approveGuardianDeniedAction`,
`thread/guardianReview`, `thread/shellCommand`, `command/exec/write|terminate|resize`; nor
`windowsSandbox/readiness` or `windowsSandbox/setupStart` (Q-W: no Finisher setup flow).

**Notifications the generated protocol and `map.ts` must know** (`ServerNotification.json`):
| Method | Schema | Mapping |
|---|---|---|
| `item/started` / `item/completed` `commandExecution` | `ThreadItem` `commandExecution`: required `command, commandActions, cwd, id, status, type`; `source` ∈ `agent, userShell, unifiedExecStartup, unifiedExecInteraction` (`CommandExecutionSource`); `status` ∈ `inProgress, completed, failed, declined` | `toolStarted {providerId: id, tool: "shell", input: {command, cwd}}` (and AM-5's `announced`) / `toolCompleted {ok: status == completed, output: exitCode + aggregatedOutput capped}`; `source: userShell` (only `thread/shellCommand`, never sent) → `unexpected`, kill |
| `item/commandExecution/outputDelta` | `CommandExecutionOutputDeltaNotification` | `toolOutputDelta` (streamed, not stored) |
| `item/commandExecution/terminalInteraction` | `TerminalInteractionNotification` | `toolOutputDelta` on the parent command |
| `item/autoApprovalReview/started` | `ItemGuardianApprovalReviewStartedNotification` | nothing stored (live status) |
| `item/autoApprovalReview/completed` | `ItemGuardianApprovalReviewCompletedNotification` (`[UNSTABLE]`): `action` ∈ `command, execve, writeStdin, applyPatch, networkAccess, mcpToolCall, requestPermissions`; `review.status` ∈ `inProgress, approved, denied, timedOut, aborted`; `riskLevel`, `userAuthorization`, `rationale`; `targetItemId?`; `decisionSource: agent` | `harnessDecision {providerId: targetItemId ?? reviewId, decision: approved → allow, else deny, by: "guardian", reason: rationale (≤ 1 KiB), risk}`; a shape that fails to decode is a notice, never a kill (unstable) |
| `autoApprovalReview/strictReviewRequired` | `StrictReviewRequiredNotification` | `notice {strictReview}` |
| `guardianWarning` | `GuardianWarningNotification` | `notice {guardianWarning, message capped}` |
| `windowsSandbox/setupCompleted`, `windows/worldWritableWarning` | `WindowsSandboxSetupCompletedNotification`, `WindowsWorldWritableWarningNotification` | `notice {codexWindowsSandbox, details capped}` (Q-W: surfaced only; nothing stored or acted on) |

**Server → client requests** (`ServerRequest.json`), what Finisher answers:
| Request | Auto mode | Manual mode |
|---|---|---|
| `item/commandExecution/requestApproval` (`CommandExecutionRequestApprovalParams`: required `itemId, startedAtMs, threadId, turnId`; `command`, `cwd`, `kind` ∈ `command, writeStdin, humanCommand`, `approvalId`, `networkApprovalContext`, `reason`) | not expected (routed to the guardian); if one arrives (a failed review's fallback is unverified) → 7B with `finalAsk` | `request {kind: approval, tool: "shell" (kind `command`) or "write_stdin" (kind `writeStdin`), input: {command, cwd, network?}, providerId: itemId}`, keyed by `(itemId, approvalId)`; 7B with `finalAsk` and `nativeShell`; `humanCommand` needs the `requiredHumanApproval` capability Finisher does not declare → decline + notice |
| `item/fileChange/requestApproval` | as above (not expected) | Decision 19 as built (every path, `move_path`, `cliHome`, role allow-set) + `finalAsk` |
| `item/permissions/requestApproval` | as above | empty grant + notice (unchanged) |
| `mcpServer/elicitation/request`, `item/tool/requestUserInput` | declined (unchanged) | declined |
| `item/tool/call` | cannot arise (no dynamic tools): `success: false` + `notice {unexpected: "item/tool/call"}` | same |
| `execCommandApproval`, `applyPatchApproval` (legacy v1) | decline + notice | decline + notice |
| `account/chatgptAuthTokens/refresh`, `attestation/generate` | `-32601` (unchanged) | same |

Answers stay `accept` or `decline` only (`CommandExecutionApprovalDecision` also offers
`acceptForSession`, `acceptWithExecpolicyAmendment`, `applyNetworkPolicyAmendment`, `cancel`:
never sent; a remembered allow is a Finisher rule).

### 3.3 Task 9S (new): modes, the guardian and Codex's own shell — tier: opus — 7E-2, after 9R lands and AM-0, before Task 10

*Added 2026-11-16 (owner decision D2b).* Owns `agent/codex/{launch,probe,probe-check,rpc,detect}.ts`
(`detect.ts:265` calls `disabledFeatures`, whose signature gains the role and mode),
`scripts/gen-codex-protocol.mjs`, `agent/codex/generated/protocol.ts`, the Codex
launch/probe/protocol tests and `fake-codex`'s config, thread and policy code
(`crates/fin-agent-fakes/src/codex/*`, `tests/fake_codex*`).

1. **Modes:** `CodexLaunch.mode` from `agents.codex.guardian` (AM-1); thread params per AM-8;
   `threadResumeParams` carries the same three; the flags hash includes the mode.
2. **Features:** §3.2's `FEATURE_POLICY` values; `disabledFeatures` per role and mode; Decision 6's
   text amended (§5.9).
3. **The shell tool removed:** §3.1's table. `codexTools` returns `{commands, patches, webSearch}`.
4. **The sandbox proof** (probe, per pin, flags hash, OS **and `FIN_SERVER` kind**; free and
   unsigned). On the probe's host instance, `command/exec` runs a fixed literal command **once per
   mode's `sandboxPolicy`**: auto (`workspaceWrite`, `networkAccess: false`) and manual
   (`readOnly`, the policy `read-only` + `untrusted` gives a command that needs no approval). It
   (a) writes a file in the probe workspace, (b) tries one outside it, (c) reaches a listener the
   probe opens **of the kind the session's `FIN_SERVER` will be**: the local Unix socket while the
   session runs `direct`, and **the agent listener's
   `tcp:127.0.0.1:<port>`** (`agent/listener.ts`) where the session is sandboxed, which a
   `networkAccess: false` policy blocks. The task picks the cheapest existing `fin` read command,
   else a fixed `sh` literal. Expected: auto (a) ok, (b) refused, (c) ok; manual (a) refused,
   (b) refused, (c) ok. Recorded per mode as `CodexProbe.codexSandbox: "ok" | "unavailable" |
   "blocksFin"` (`"notProbed"` on Windows, where the proof is not run: item 8, Q-W).
   `unavailable` (the sandbox does not start) → AM-8's fallback. `blocksFin` → the fallback too
   (`danger-full-access` + `untrusted`), in both modes and for every `FIN_SERVER` kind: every
   non-safe command still reaches the guardian or a person. *Amended 2026-11-19 (review B1, Gitea
   #292):* no `-c sandbox_workspace_write.writable_roots=[<socket dir>]` re-run for a socket: the
   folder is `<server-data>/run`, and in auto mode an unreviewed command could then replace
   `fin.sock` and impersonate the server; `<server-data>/run` is never among Codex's writable
   roots (tested, with its mutant). For loopback TCP no narrower Codex setting exists anyway (only
   `network_access=true`, which opens every host). The fallback is acceptable on a sandboxed
   session because its app server, and so its commands, are inside Finisher's enforced sandbox.
   (Per the 0.167.0 source, §3.8, a command a person approved under `read-only` + `untrusted` that
   the sandbox denies is run again unsandboxed with no second request.) *Review S4:* the probe
   records the mode and `FIN_SERVER` kind it was taken for, and `codexLaunch` refuses a probe of
   another. `TODO(7E Task 0 / Task 20)`: confirm on a signed-in run that a model command meets
   the same sandbox.
5. **Probe and instance checks:** `checkThread` compares `approvalsReviewer`, `sandbox` and
   `approvalPolicy` per mode (a reviewer mismatch is AM-11's refusal with the fix);
   `checkConfig` requires each `role`/`reviewer` row as planned (`config/read` features);
   `REQUIREMENT_RULES` gains `autoReview` (§3.1); `allowedApprovalPolicies` and
   `allowedSandboxModes` admit the mode's values (already planned-driven).
6. **Protocol:** the generator's lists gain §3.2's notifications (the two Windows sandbox ones
   included) and `command/exec` (probe);
   regenerate; drift gate green.
7. **`fake-codex`** (§3.5 items 1–5, 8–11).
8. **Windows: Codex's own Windows sandbox, as the plain CLI** (owner, 2026-11-18, Q-W). The
   thread parameters stay AM-8's (`workspace-write` in auto mode, `read-only` in manual), so Codex
   runs its commands in its own Windows sandbox, configured by the `[windows] sandbox` key of the
   user's own `~/.codex/config.toml` (9R) or Codex's default when it is unset. Finisher sets
   neither `[windows] sandbox` nor `allowedWindowsSandboxImplementations` (whatever implementation
   Codex picks or recommends by default), never sends `windowsSandbox/readiness` or
   `windowsSandbox/setupStart` (they stay outside `ALLOWED_METHODS`), offers no setup flow, and
   on Windows runs no item 4 proof and takes no AM-8 fallback (`CodexProbe.codexSandbox:
   "notProbed"`). It only surfaces Codex's notices: `windowsSandbox/setupCompleted` and
   `windows/worldWritableWarning` become `notice {codexWindowsSandbox, …}` (§3.2). The Codex app
   server runs `direct` on Windows (no Finisher AppContainer; 7C Task 16 does not apply to it).

- [ ] **Step 1: Failing tests:** `agent-codex-launch.test.ts`: `argv_matches_decision_4` per mode
  (auto: no `--disable` of the shell, snapshot or guardian rows for a command role; manual:
  `--disable guardian_approval --disable guardian_reuse_parent_compaction`),
  `role_without_commands_disables_shell_and_snapshot`, `shell_snapshot_on_for_command_roles`,
  `every_feature_row_is_classified` (the four values), `no_dynamic_tools_declared`,
  `thread_params_per_mode` (AM-8), `resume_params_per_mode`,
  `fallback_when_codex_sandbox_unavailable`. `agent-codex-probe.test.ts`:
  `thread_answer_matches_plan` per mode, `reviewer_mismatch_refused` (a fake answering `user` for
  `auto_review` and the reverse), `auto_review_requirement_on_manual_refused`,
  `sandbox_proof_recorded` (ok / unavailable / blocksFin, per mode and per `FIN_SERVER` kind:
  socket, loopback TCP; none on Windows), `tcp_fin_server_blocked_takes_fallback`, `probe_command_exec_only_on_probe`
  (a session instance cannot send it), `probe_is_free` (kept); Windows (item 8, Q-W):
  `windows_no_sandbox_proof_or_fallback` (`notProbed`, AM-8's parameters unchanged),
  `windows_sandbox_keys_not_set` (no `[windows]`/`allowedWindowsSandboxImplementations` on the
  argv or thread), `windows_sandbox_notices_surfaced`, `windows_app_server_runs_direct`. `agent-codex-protocol.test.ts`:
  `ALLOWED_METHODS` golden, `PROBE_METHODS` golden, new notifications decode against the schema.
  Removed: `resume_refused_for_shell_role_without_pin_fact`, the dynamic-tools refusal tests.
  Mutants: the guardian rows disabled in auto; enabled in manual; `auto_review` sent in manual;
  `user` sent in auto; shell rows on for a role without commands; `shell_snapshot` disabled for a
  command role; the sandbox proof skipped; `command/exec` allowed on a session; a Windows sandbox
  implementation pinned by Finisher; a Windows setup request sent.
- [ ] **Step 2: Implement.** **Step 3:** `rtk cargo test -p fin-agent-fakes`, gates, `FIN_REQUIRE_SERVER=1
  rtk pnpm test` → PASS. **Commit** `refactor(agent): Codex's own shell and the guardian by default
  (owner, 2026-11-16)`.

**Acceptance:** each mode's argv, thread parameters and probe checks match AM-8/AM-9/AM-10; no
dynamic tool is declared; the probe records the sandbox proof per host.

### 3.4 Tasks 10–14, re-planned

**Task 10 (session): changed.** Built on 9S. It resumes the paused WIP on `sp7e2-t10`
(`a6e186dc`, written before the 2026-11-14 amendment): merge integration (9R, AM-0 and 9S landed)
into it first; its `codex/home.ts` is obsolete under 9R (the user's own home) and its
`server-requests.ts` follows §3.2's request table. **New modules, up front, so no file passes 600
lines:** `codex/session.ts` is 488 lines on the WIP, so the backstop (AM-4, the known-safe record)
goes in `codex/backstop.ts`, and AM-17's classifier in `codex/known-safe.ts` (vendored, with its
`THIRD_PARTY_NOTICES.md` entry and a test table from the same source). Task 10 also registers the
Codex adapter in `wiring.ts` with AM-0's `attribution` deps field. Changes to its Step 1:
- `unexpected_item_kills_instance`: drop `commandExecution {source: agent}`; add `commandExecution
  {source: userShell}`; keep `collabAgentToolCall`, `subAgentActivity`, `imageGeneration`,
  `enteredReviewMode`.
- New: `command_item_is_a_tool_pair`, `command_output_streamed_not_stored`,
  `terminal_interaction_is_output`, `guardian_review_becomes_approval_node` (`by: harness`,
  `reviewer: guardian`, `risk`), `guardian_unstable_shape_is_a_notice`, `guardian_warning_is_notice`,
  `strict_review_is_notice`, `permission_mode_notice_per_instance`, `rules_advisory_notice_once`
  (Codex's, as Task 20 item 8).
- **The backstop per AM-4:** `file_change_without_answered_approval_kills_instance` → **manual mode
  only**; new `auto_file_change_in_workspace_is_harness_decided` (no request, no kill),
  `item_completed_after_finisher_declined_kills` (both modes), `item_completed_while_request_pending_kills`,
  `known_safe_command_in_manual_is_recorded` (Q4(a), owner, 2026-11-18: an `approval` node
  `by: harness`, no kill), `non_safe_command_without_request_in_manual_kills`,
  `unclassifiable_command_is_not_safe` (AM-17 fails closed), `bash_lc_script_safe_only_if_every_part_is`
  (`bash -lc "ls && cat x"` safe; with `>`, `$(…)`, `*` or a subshell not safe),
  `known_safe_table_matches_vendored_source`.
- **`interrupt_order`:** no Finisher shell call to kill; the native command in flight is Codex's
  (ended by `turn/interrupt`; then stdin's end, then the group kill). New
  `interrupt_kills_native_command_group` (the fake's command child in its own process group is gone
  after the group kill in `direct` and `launcher`; under `direct` a child that `setsid`s is found by
  the orphan sweep: `native_command_orphan_swept`). *As built (#478):* the sweep is the sandbox's
  marker (`FIN_SANDBOX_SCOPE`, per opened sandbox, in Codex's commands through
  `shell_environment_policy.set`), swept by pid at the scope's close (`sandbox/marked-sweep.ts`): on Linux from
  `/proc/<pid>/environ`; on macOS since #527 from `KERN_PROCARGS2` through fin-node, which macOS 27 leaves
  empty for Apple's platform binaries, so an escapee running one is missed (spec §25.4);
  the fake needs no `setsid` option: the test's command runs `setsid` itself.
- Dropped: `resume_refused_for_shell_role_without_pin_fact`, `shell_free_role_resumes_without_pin_fact`.
- Mutants added: a command item killed as unexpected; guardian review dropped; the fileChange
  backstop applied in auto mode; a known-safe command killed in manual mode.
- *As built (review residuals, accepted):* a patch's allow covers the changes its card showed
  (path, move path, kind, diff): one that changes while its card is open is declined, one that
  changes after is stray `patchChanged`; in manual mode a stdin write no allowed callback covers
  is stray `unapproved`. Left open, each fail-closed or invisible only: (N1) any allowed start
  covers the whole item, so a declined escalation retry of the same item that runs anyway is not
  seen at completion; (N2) stdin-write allowances are counted per item, not matched by
  `approvalId`; (N3) a guardian review of a stdin write under the command's `targetItemId` can
  become the item's last review (a denial there fails the start closed). Still unverified
  signed in (#480; with the 7E plan's item 21 real-CLI checks): S2 (`patchChanged`, the post-write guard: it compares the changes it sees, `item/completed`'s
  and the retained per-path ones, recorded before the backstop runs, so a completion naming the
  approved diff replaces an unshown `patchUpdated` diff for that path) and S3 (0.167.0 asks before
  every non-empty stdin write in manual mode, `write_stdin_approval` forced on): each fails closed,
  a false kill at worst. S1 (the answer's `patchChangedWhileAsked`) is best effort; S2 is the guard.

**Task 11 (permissions): changed.** `codex/permissions.ts` now has three live request kinds in manual
mode (§3.2's table). Step 1 changes: `command_approval_declined_and_noticed` → **`command_approval_reaches_runtime`**
(a card, `accept` only after the decision), `command_named_like_bash` (`ask tool:Bash(curl *)` holds
for a Codex `shell` request: `permissions.ts`'s `shell` alias, Decision 9's rule, kept),
`write_stdin_request_named`, `approval_id_routes_each_callback` (two callbacks for one `itemId`),
`network_context_in_subject`, `human_command_declined`, `manual_every_request_asks_a_person`
(`finalAsk`), `auto_mode_stray_request_asks` (an approval request in auto mode meets 7B with
`finalAsk`), `unconfined_cli_command_asks` (AM-7, Q3a for escalations), `never_accept_for_session`
extended to `CommandExecutionApprovalDecision` (property: answers ∈ {accept, decline}),
`legacy_v1_requests_declined`. Kept: every patch test. Mutants added: `acceptForSession` or an
execpolicy amendment sent for a command; `approvalId` ignored; `finalAsk` dropped in manual;
`"cli"` read as confined for a command.

**Task 12 (Finisher's `shell` dynamic tool): dropped.** Nothing of `codex/shell.ts` is built;
`cli/shell-tool.ts` is deleted by 7D Task 20 (Q1(b)). Replaced by **Task 12N**.

**Task 12N (new): Codex's native commands — attribution, environment, limits — tier: opus — after Task 11.**
*Files:* `apps/finisherd/src/agent/codex/commands.ts` (new: the command items' attribution calls
to AM-0's `announced`/`bind`, the environment and limit checks), `codex/{map.ts, session.ts}` (call
sites only),
`apps/finisherd/test/agent-codex-commands.test.ts`, `fake-codex` (§3.5 items 6, 11), the 7E Gitea issues.
- **Attribution** (spec §12.3): Codex's commands get no `FIN_CALL` (the environment is fixed per
  instance by `shell_environment_policy.set`), so their `fin` writes are matched by
  `ShellAttribution` with `shellToolsOf("codex")` = `{shell}`: the window opens at `item/started`
  (AM-5), closes at `item/completed`; `inferred | ambiguous | none`, as Claude Code's `Bash`.
  Plan 7E Decision 9's "attribution is `exact`" and Review Focus 3 are amended.
- **Environment:** commands see `shell_environment_policy.set` = the session environment (`HOME` =
  `tmp/home`, `FIN_SESSION`, `FIN_CREDENTIAL`, `FIN_SERVER`, no `CODEX_HOME`, nothing in
  `NEVER_IN_SESSION`) **plus what `shell_snapshot` brings from the user's shell rc** (Q5(b), owner,
  2026-11-18; AM-15). The session's `FIN_*` keys must win over an rc export of the same name.
- **Limits:** Codex's own command timeout and output cap apply (Finisher's `SHELL_*` constants are
  gone with `cli/shell-tool.ts`); a turn's wall-clock budget stop interrupts the turn and Codex ends
  the command.
- Step 1: `native_command_fin_write_is_inferred`, `two_commands_are_ambiguous`,
  `background_process_is_none`, `window_opens_before_commit` (the fake commits from the command
  before the runtime stores the call node: still `inferred`), `command_env_is_session_env`,
  `user_rc_export_reaches_commands` (the accepted trade-off, pinned so a change is seen),
  `rc_cannot_replace_session_keys`, `role_without_commands_gets_no_command` (the fake refuses a
  command when `shell_tool` and `unified_exec` are disabled), `wall_budget_interrupts_command`,
  `command_cannot_answer_approval` (AM-16, after AM-Q6 lands: a command that reads `console.key`,
  proves `console`, fetches its code and answers its own approval is refused `HUMAN_ONLY
  {reason: agentProcess}`; its `auth.ticket` likewise).
  Mutants: window at the allow only; `CODEX_HOME` in the commands' set; an rc export overriding
  `FIN_CREDENTIAL`; the shell rows on for a role without commands. **Commit** `feat(agent): Codex's
  own commands, attributed and bounded`.

**Task 13 (usage, budgets, crash, resume, rollback): changed.**
- `server_killed_mid_shell_no_rerun` → **`server_killed_mid_command`**: a `commandExecution` item
  open at a crash gets the synthetic `SESSION_INTERRUPTED` result and the next turn's note; an
  approval request a new instance sends for that `itemId` is declined (`rerunRefused`); there is no
  Finisher-run process to re-run. Under `direct` the app server may finish the command unwatched
  (as 7D's case): the sweep and the note cover it.
- New `guardian_usage_charged_if_reported`: whether the guardian's sub-thread turns (model
  `codex-auto-review`) show in the parent thread's `thread/tokenUsage/updated` is unverified; the
  test pins today's rule (Finisher charges what the parent reports) and a `TODO(7E Task 0)` records
  that guardian tokens may be outside Finisher's budget (R4).
- Unchanged: usage deltas, `gate_once_per_turn`, resume baselines, rollback and the turn map.

**Task 14 (account change): changed, small.** The scripted session in
`finisherd_never_opens_credential_files` runs a native command and a guardian review instead of a
Finisher shell call. Decision 20's residual is rewritten: "Codex's own commands run in the app
server's sandbox, which holds the grant on the Codex home, so a command can read `auth.json`;
Finisher still never opens it" (§5.9). Mutants unchanged.

**Tasks 15–20:** Task 15 (Windows) loses "Finisher's `shell` runs `pwsh`" for Codex and gains Codex's
own Windows sandbox under `workspace-write`, with Codex's default implementation (Finisher pins
no `allowedWindowsSandboxImplementations`; 9S item 8, owner, 2026-11-18, Q-W): a Windows host run
checks that a command writes in the workspace, is refused outside it, reaches `FIN_SERVER` (the
pipe), and that Codex's setup notices reach the session; it records the facts, not a gate. Task 16's escape
cases add a native command reading the Codex home (expected: readable, the residual) and writing
outside the workspace (expected: refused by Codex's sandbox, or by the fallback's `untrusted` ask);
Task 17's transcripts add a guardian review and a command item; Task 18's e2e runs both modes;
Task 20's real-binary list gains §3.8.

### 3.5 What `fake-codex` must add (as strict as 0.167.0)

1. **A command step** `command {command, cwd?, needs: "read" | "write" | "outsideWrite" | "network",
   exit, output[], stdinAfter?}`: `item/started` `commandExecution` (`source: agent`, `status:
   inProgress`; `ThreadItem` required fields), `item/commandExecution/outputDelta`s, then
   `item/completed` with `exitCode`, `aggregatedOutput`, `durationMs`, `status` ∈ `completed | failed
   | declined` (`CommandExecutionStatus`). The child it runs (when `run: true`) gets the
   `shell_environment_policy.set` table (plus item 11's snapshot) and nothing else, in its own
   process group.
2. **A policy engine per thread** (`approvalPolicy` × `sandbox`): `read-only` + `untrusted` asks for
   every command not in the fake's known-safe list (`TODO(7E Task 0)`: the pin's list; until then
   `ls`, `cat`, `pwd`, `echo`, `rg`, `git status|log|diff|show`) and every patch;
   `workspace-write` + `on-request` asks only when `needs` is `outsideWrite` or `network`, and for a
   patch outside the cwd; `danger-full-access` + `untrusted` asks for non-safe commands; refuses any
   other combination Finisher might send by mistake with the pin's error text where Task 0 saw one.
3. **Routing by reviewer** (`ApprovalsReviewer`, `v2/ThreadStartParams.json`): `user` →
   `item/commandExecution/requestApproval` (params per `CommandExecutionRequestApprovalParams`,
   `approvalId: null` for a plain command) or `item/fileChange/requestApproval`; the answer
   validated against `CommandExecutionApprovalDecision` / the patch decision, `accept` runs,
   `decline` ends the item `declined`, `cancel` also interrupts the turn. `auto_review` with
   `guardian_approval` not disabled → **no request**; `item/autoApprovalReview/started` then
   `/completed` (`ItemGuardianApprovalReview*Notification`: `reviewId`, `targetItemId` = the item,
   `action` of the matching `GuardianApprovalReviewAction` kind, `review.status` from the script's
   `guardian: approved | denied | timedOut | aborted`, `decisionSource: "agent"`), then the item
   runs or ends `declined`. `auto_review` with `guardian_approval` disabled: unverified on the pin;
   the fake answers `thread/start` with the requested reviewer, routes to the client, and records
   `observed.guardianFallback`, which the tests assert never happens (Finisher never sends the
   pair).
4. **`thread/start`/`resume` echo** `approvalsReviewer`, `sandbox`, `approvalPolicy` as the pin does
   (camelCase `readOnly`/`workspaceWrite`/`dangerFullAccess`, Task 0); a `configRequirements` fixture
   with `autoReview` (the key list of `v2/ConfigRequirementsReadResponse.json`).
5. **Features:** `--disable shell_tool --disable unified_exec` → a `command` step is a script error
   (the model has no shell); `config/read` shows each feature as disabled; the
   `experimentalFeature/list` quirk (Task 7) kept.
6. **Timing for AM-5:** a `command` with `commitBeforeAnnounceAck: true` runs its child right after
   writing `item/started`, without waiting, so Task 12N's race test is real.
7. **Interrupt:** a pending command approval is withdrawn (`serverRequest/resolved`), the item ends
   `declined`, a running child is killed; a script `setsid: true` child survives the fake's own exit
   (the orphan test).
8. **`command/exec`** (probe only) with `sandboxPolicy`: the script's `sandbox: ok | unavailable |
   blocksSocket` decides the three checks of §3.3 item 4; sent on a thread-bearing session it is
   answered as the pin answers (the test only checks Finisher never sends it).
9. **Unstable shapes:** a script can emit a guardian notification with an extra or missing field,
   so the mapper's "notice, never kill" rule is tested.
10. **No dynamic tools:** a script step `dynamicTool` on a thread without them is a script error;
    `item/tool/call` for `shell` is never written.
11. **`shell_snapshot`** (Q5(b)): unless the feature is disabled, a command child also gets the
    exports of a planted rc in the fake's `HOME` (`.bashrc`/`.zshrc`, parsed for `export K=V` lines
    only), applied **before** `shell_environment_policy.set` (the most restrictive reading:
    `TODO(7E Task 0)`, the pin's real order; a pin where the rc wins makes Finisher refuse the pin).

Every message the fake writes keeps validating against the committed schema (the drift test).

### 3.6 Manual mode for Codex, in one place

`agents.codex.guardian: false` → `approvalsReviewer: "user"`, `--disable guardian_approval
--disable guardian_reuse_parent_compaction`, `sandbox: "read-only"`, `approvalPolicy: "untrusted"`.
Finisher answers `item/commandExecution/requestApproval` (kinds `command` and `writeStdin`),
`item/fileChange/requestApproval` and `item/permissions/requestApproval` through 7B with
`finalAsk` (every one is a person's card unless a `deny`/managed rule refuses it or a proven
remembered allow of exactly its name lifts it), declines `humanCommand`, elicitations, user input and the legacy v1 approvals.
Commands on Codex's known-safe list run read-only with no request (Finisher's copy of the list,
AM-17, decides which completions are recorded rather than stray): accepted and recorded as
`approval` nodes `by: "harness"` (Q4(a), owner, 2026-11-18). Tests: Task 11's manual cases, Task
10's manual backstop and known-safe record, Task 18's manual e2e.

### 3.7 Cross-cutting effects of removing Finisher's `shell` (both CLIs)

| Area | Effect | Where handled |
|---|---|---|
| Attribution | `exact` → `inferred` for both CLIs' `fin` writes from commands; the window must open at the announcement (`tool_use`, `item/started`) | AM-5 (AM-0), Task 12N, Task 20 |
| Budgets | Finisher no longer caps a command's time or output; the guardian's own model turns and Claude Code's classifier calls may be outside the reported usage | Task 12N (limits), Task 13 (`guardian_usage_charged_if_reported`), R4 |
| Sandboxing | commands run inside the CLI process's sandbox with its grant on the CLI's home (`direct` while `READY` is empty; Claude Code's off Windows under O5 even after `READY`, where only its own Bash sandbox confines `Bash`; on Windows both CLI processes run `direct`, owner, 2026-11-18, Q-W); Codex's also inside its own sandbox (`workspace-write`, network off; on Windows Codex's own Windows sandbox, default implementation); Claude Code's `Bash` on native Windows unsandboxed; `unconfined: "cli"` no longer means a confined shell | AM-7, AM-8, AM-13, AM-18, Task 9S items 4 and 8, R1, R6 |
| Environment | the user's shell rc exports reach commands (Codex's `shell_snapshot`, owner Q5(b); Claude Code's login shell, owner Q-A) | AM-15; trade-off 12; Task 12N, Task 20 |
| `fin` reachability | Codex's sandbox may block `FIN_SERVER` (a socket, or the agent listener's loopback TCP once sandboxed) | Task 9S item 4 (`blocksFin`), R5 |
| Self-approval | while `READY` is empty a command can read `<server-data>/auth/console.key` (a human principal; `local.key` is already refused human-only scopes), fetch its own confirmation code and answer its own approvals, or mint a WebSocket ticket for the loopback WebSocket, which carries no peer pid | AM-16, Task AM-Q6 (human-only calls and `auth.ticket` refused for a session CLI's descendants; loopback TCP owners deferred) |
| Windows | each CLI as the plain CLI (owner, 2026-11-18, Q-W): Claude Code's `Bash` needs Git Bash and runs unsandboxed (a stated residual); Codex's commands in Codex's own Windows sandbox, Finisher surfacing its notices only; no Finisher AppContainer around either CLI, so 7C Task 16 is not a dependency | AM-14, AM-18, Task 9S item 8, R6 |
| Streaming | command output is `toolOutputDelta`; guardian reviews and classifier denials are nodes | Task 10, Task 20 |
| Interrupt and orphans | a command a CLI spawned in its own group may outlive the CLI's group kill under `direct` | Task 10 (`native_command_orphan_swept`), Task 20 (`interrupt_ends_bash`) |
| Resume | no re-run path of Finisher's; approval requests for an earlier item declined | Task 13, Task 20 item 3 |
| Q3a | "a person sees every shell command while unconfined" holds only for requests that reach Finisher | AM-7, spec §7.4 |
| Rules | `tool:Bash(...)` rules hold for requests that reach Finisher (manual mode, escalations), not for commands a CLI approves itself | Task 11, Task 20, `rulesAdvisory` notices |
| Tests | 7E Task 12's suite is not built; `rerun_after_restart_refused`, `shell_fin_call_is_exact`, `pwsh_on_windows_sh_elsewhere` go; Claude Code's `mcp__finisher__shell` tests are rewritten for `Bash` | §3.4, Task 20 |
| Account residual | commands can read `auth.json` and `.credentials.json` | Task 14 text, Task 20 residuals |

### 3.8 Real-binary facts to add to 7E's "What must be verified" (Task 0 signed-in / Task 20)

`auto_review` routes a command and a patch to the guardian and sends no request; a failed or
timed-out review's follow-up (deny or a client request); `--disable guardian_approval` with
`auto_review`; `item/started` precedes the command's exec; `untrusted`'s known-safe list on the pin;
Codex's sandbox nested in Finisher's on each OS and its effect on the `FIN_SERVER` socket; whether
guardian tokens appear in the parent's `thread/tokenUsage/updated`; whether guardian review threads
appear in `thread/list` or the user's `codex resume`; the order `shell_snapshot` and
`shell_environment_policy.set` apply in; **under `read-only` + `untrusted`, whether a command a
person approves then runs read-only-sandboxed or unsandboxed** (it decides whether manual mode's
`fin` calls reach the server, §3.3 item 4); whether the probe's `command/exec` meets the same
sandbox as a model's command for each `FIN_SERVER` kind; the known-safe list against Finisher's
vendored copy (AM-17).

---

## 4. Task AM-Q6 (new): no approval answers from an agent's process — tier: opus — on integration, in parallel with AM-0

*Added 2026-11-18 (owner, Q6(b); AM-16).* While `READY` is empty an agent command (Codex's, or
Claude Code's `Bash`, both the CLI's children) can read `<server-data>/auth/console.key`, prove the
human `console` principal over the Unix socket or the pipe, fetch its own confirmation code and
answer its own approvals, or mint a WebSocket ticket and do the same over the loopback WebSocket.
(`local.key` is not the vector: the `local` principal is not human and is already refused every
human-only scope.) This task refuses both by the caller's OS identity, not its key.

**Files:**
- Create `crates/fin-node/src/peer.rs` (the peer pid of an accepted Unix socket:
  `getsockopt(SO_PEERCRED)` on Linux, `getsockopt(SOL_LOCAL, LOCAL_PEERPID)` on macOS; a process's
  parent: `/proc/<pid>/stat` on Linux, `proc_pidinfo(PROC_PIDTBSDINFO)` on macOS,
  `CreateToolhelp32Snapshot` on Windows; a Windows process's creation time, `GetProcessTimes`),
  its `lib.rs` line and Node binding; `crates/fin-node/Cargo.toml` (`windows-sys` gains
  `Win32_System_Diagnostics_ToolHelp`; no new crate).
- `apps/finisherd/src/transport.ts`: a Unix connection gets `ConnectionPeer {pid}` as the pipe's
  does (`pipe.ts:142`); if Effect's `NodeSocketServer` does not expose the accepted socket's fd,
  the task wraps a plain `net.Server` the way `pipe.ts` wraps the native listener.
- `apps/finisherd/src/protocol.ts` (`:212`, where `ConnectionPeer` is read into the connection)
  and `apps/finisherd/src/connections.ts` (`Peer`: the cached match, item 4).
- `apps/finisherd/src/agent/cli-lineage.ts` (new): `agentProcessOf(pid) → sessionId | undefined`.
- `apps/finisherd/src/agent/provider-pid.ts`: a read helper listing the live records (pid, start)
  across sessions, and Windows records gain a start time (today `start: null`, `:49`); and
  `apps/finisherd/src/sandbox/process-start.ts`: a Windows branch through fin-node's creation
  time. macOS and Linux keep `processStart` as it is (`ps -o lstart=`, `/proc/<pid>/stat`), which
  is also what the record match uses on every OS.
- `apps/finisherd/src/chain/authorize.ts`: both human-only checks (`checkScopes`, `:39`, and
  `authorize`, `:59`); `apps/finisherd/src/chain/fixes.ts` (the fix text);
  the mint refusal's logic in `chain/authorize.ts` (a `ticketRefused(principal, peer)` beside the
  human-only checks) over `agent/cli-lineage.ts`, with only a call site in
  `apps/finisherd/src/handlers.ts` (`auth.ticket`, `:237`; the file is 574 lines).
- Tests: `crates/fin-node/tests/peer.rs`, `apps/finisherd/test/agent-cli-lineage.test.ts`,
  `chain.test.ts`, `transport.test.ts`, `pipe.test.ts`, and a new
  `apps/finisherd/test/agent-process-approval.test.ts` (the end-to-end case).
- Docs: spec §7.3 (its paragraph, after AM-0's text lands), the task's Gitea issue.

1. **Who the peer is.** Unix socket: the pid the kernel reports for the connecting end at accept
   time (a pid in a session's PID namespace is translated to `finisherd`'s namespace by the
   kernel). Pipe: the client pid `pipe_loop.rs` already reads (`Peer.pid`). The peer is the
   process that connected; a socket it hands to another process keeps its identity.
2. **Descends from a session's CLI.** Walk the peer's parents (≤ 64 steps) until a pid that
   matches a live `provider.pid` record **with its recorded start time** (`processStart`, the
   orphan sweep's rule; on Windows the new creation time), or pid 1, or a parent whose start time
   is later than its child's (a recycled pid: stop, not a match). A match names the session. On
   Linux, where the session runs in its own PID namespace, a peer whose `/proc/<pid>/ns/pid` is
   that session's also matches (it catches a daemon reparented out of the tree).
3. **The refusals.** For a human principal (`principal.human`) whose connection's peer matches:
   (a) a required human-only scope (`HUMAN_ONLY`, which covers `agent.approve` and so
   `agent.approval.answer`; both checks in `authorize.ts`) → `HUMAN_ONLY {tag, scope, reason:
   "agentProcess", session}` with the fix "this request came from a program an agent session
   started; answer it from the Finisher app or the server's console"; (b) `auth.ticket` → the same
   refusal, so no ticket carries a human principal from an agent's process onto the loopback
   WebSocket (AM-16 says why the mint is refused rather than the ticket tainted). Checked per
   request. An agent principal is unaffected (it is already refused human-only scopes, and its
   tickets carry its own principal).
4. **Cost.** At most one parent walk per checked request; the result is cached on the connection
   while the matched session's record lives.
5. **Order.** Independent of the CLI changes, on integration in parallel with AM-0 (no shared code
   file). Claude Code's commands are matched only after 7D Task 20 (before it they run through
   `mcp__finisher__shell`, a child of `finisherd`). The cases through the fakes belong to the
   lanes that add the shells: Task 20's `bash_cannot_answer_approval` and Task 12N's
   `command_cannot_answer_approval`, both with `console.key`.
6. **AGENT-1** becomes `fixed-by` only when AM-Q6 and 7D Task 20 have both landed (§6).
7. **Residuals** (recorded in the spec's §7.3 paragraph): **under `direct`, which is every session
   while `READY` is empty** (and, even after, Claude Code's CLI process off Windows under O5 and
   both CLI processes on Windows, Q-W), a
   process that leaves the tree (`( cmd & )`, `setsid` with a parent that exits, a double fork) is
   re-parented to init or the nearest subreaper and escapes the parent walk; it can then use
   `console.key` unmatched. Only Linux `launcher` mode holds: the launcher, the recorded process, is
   a child subreaper (`crates/fin-sandbox/src/linux/reaper.rs`), so an orphan is re-parented to it
   and still matches (and a session PID namespace matches too). So **AM-Q6 does not close AGENT-1
   in practice until the sessions are confined**; AGENT-1's gating (§6) stays as written, and the
   row says so. Also: a human principal that
   reaches the server over TCP by another route than a ticket (a paired device's own keys, which
   are not in `<server-data>`) is out of scope; **resolving the owner of a loopback TCP connection
   is deferred** (`/proc/net/tcp` plus an fd scan on Linux, `proc_pidfdinfo` on macOS,
   `GetExtendedTcpTable` on Windows), since closing the ticket mint leaves no known human path
   onto the loopback WebSocket from an agent's process; `READY` (7C Task 16) and Claude Code's own
   Bash sandbox (AM-18) stay the real fix off Windows. On Windows neither applies to the CLI
   processes (Q-W), so AM-Q6's peer check is the only guard there and the orphan escape stays open.
   Also (#252, for the §7.3 paragraph, #240): a pid reused between the client's `connect` and the
   start read at accept is taken for the new process (on Windows the pipe's pending queue widens
   the gap); `SO_PEERPIDFD` through fin-node would close it on Linux 6.5+, while macOS stays open
   (`LOCAL_PEERTOKEN` looks up the socket's stored pid at query time, so a recycled pid yields the
   new process's token). A Linux Unix peer whose pid is invisible from `finisherd`'s PID namespace
   (pid 0) is refused with its own cause, `otherNamespace`.

- [ ] **Step 1: Failing tests.** `peer.rs`: `unix_peer_pid_is_the_client` (a child process
  connects; its pid is reported), `parent_and_start_time_read` (Linux, macOS; Windows in the
  Windows CI job). `agent-cli-lineage.test.ts` (a fake process table): `direct_child_matches`,
  `grandchild_matches`, `unrelated_process_does_not_match`, `recycled_pid_does_not_match` (a
  record whose start time differs), `parent_younger_than_child_stops_walk`,
  `ended_session_no_longer_matches`, `pid_namespace_match_linux`, `windows_record_has_start`.
  `chain.test.ts`: `human_only_refused_for_agent_process` (both `authorize.ts` checks; `reason:
  agentProcess`, the session named), `human_only_allowed_for_other_process`,
  `non_human_only_unaffected`, `agent_principal_unaffected`, `checked_per_request`.
  `transport.test.ts`: `unix_connection_has_peer_pid`. `agent-process-approval.test.ts` (the
  end-to-end case, a stand-in CLI: a test process recorded in a session's `provider.pid`, whose
  grandchild reads `console.key`): the grandchild proves `console`, calls `console.challenge` and
  `agent.approval.answer` with the code → `HUMAN_ONLY {reason: agentProcess}`, the approval still
  open; it calls `auth.ticket` → refused the same way. **Control:** the same three calls, with the
  same `console.key`, from the stand-in's parent process (the test runner, which started the
  stand-in and so is not its descendant) succeed. Mutants, each failing at least the named test:
  the agent-process check removed from `authorize` (the end-to-end case,
  `human_only_refused_for_agent_process`); the ticket mint not checked (the end-to-end case); the
  walk stopped after one step (`grandchild_matches`, the end-to-end case); the start-time check
  dropped (`recycled_pid_does_not_match`); the Unix peer pid not attached
  (`unix_connection_has_peer_pid`, the end-to-end case).
- [ ] **Step 2: Implement.** **Step 3:** `rtk cargo test -p fin-node`, `rtk cargo clippy -p fin-node
  --all-targets -- -D warnings`, fin-node's `build:test`, `FIN_REQUIRE_SERVER=1 rtk pnpm test`,
  `rtk pnpm gates`, `rtk pnpm e2e` → PASS. **Commit** `feat(auth): refuse human-only calls and
  tickets from an agent's own processes (owner, 2026-11-18)`. Review: codex-o.

**Acceptance:** a process started (directly or through any number of children) by a live session's
CLI cannot answer an approval, call a human-only RPC or mint a human ticket over the Unix socket or
the pipe, with `console.key` or any other key, on Linux, macOS and Windows; a person's console and
app are unaffected; the residuals are in the spec.

---

## 5. Spec and docs edits (draft wording)

Each block is marked with its owner decision; `§` numbers are the spec's. **AM-0 writes every
spec and README block here up front** (marked "*planned 2026-11-18; built by Task N*"), so neither
lane edits the spec or the README; Task AM-Q6 adds only its own §7.3 paragraph (§5.8) after AM-0's
text lands; Task 9S writes plan 7E's text (§5.9) and Task 20 plan 7D's. Plan 7E Task 19 does the
as-built pass for both CLIs (markers flipped, deviations, spec §28 for 7D Task 20). Text that
depends on 7D Task 18's Bash-sandbox check (AM-18) states both outcomes; the as-built pass keeps
the one that holds.

**For AM-0 (amended 2026-11-18 after AM-0 started, owner, Q-W, Windows).** The owner's Windows
decision changes text AM-0 writes. On its next merge of integration AM-0 takes the blocks below
as they now stand; each changed sentence is tagged *(Q-W)*: §5.3 trade-off 11 and "What narrows"
(§8.6.4), §5.3a (§8.6.3's superseded bullet), §5.4 (§4.5 **Tools**: `Bash` on Windows), §5.5
(§4.6 *Kept*: Codex's Windows sandbox), §5.6 (§8.6.2's bullet and arch §27.6's line), §5.10
(README) and §6 (the D2, AGENT-1 and AGENT-3 audit rows). Every "until the Windows sandbox
research reports" and "an AppContainer around the CLI process waits on research" in AM-0's text
goes. If AM-0 has already written the old wording, it rewrites it to these blocks.

### 5.1 Spec §7.1 item 5 ("Provider permission rules")
> 5. **Provider permission rules** *(amended, owner, 2026-11-16)*: by default each CLI's own mode
> decides the calls it does not escalate (Claude Code `--permission-mode auto`, its classifier;
> Codex `approvalsReviewer: "auto_review"`, its guardian, and its own sandbox). Finisher decides
> what they escalate and, in manual mode (`agents.claudeCode.autoMode` / `agents.codex.guardian`
> off), every call. Finisher's own rules (layers 2–4) still bind everything `fin` sends.

### 5.2 Spec §7.4, a new first bullet and the backstop
> - **Owner decision 2026-11-16 (D2a/D2b): the CLIs' auto modes by default.** In auto mode a call
>   the CLI approves itself (Claude Code: a classifier allow, its read-only allowlist, its in-cwd
>   edit shortcut; Codex: a guardian approval, or a command or patch its sandbox permits) runs with
>   no request to Finisher, and is recorded as an `approval` node `by: "harness"` (`reviewer:
>   classifier | guardian`, when the CLI says). A CLI's denial is recorded the same way and never
>   overridden. A request that does reach Finisher (an escalation in auto mode; every call in manual
>   mode) meets the order below and, where it would end in "allow", **asks a person** (owner,
>   2026-11-18, Q2(a); rule `harness.ask`, which only a remembered allow of exactly that name,
>   proven by the server's record and applying to the session's project, lifts; a plain `allow`
>   rule does not). Tool
>   rules (`tool:*`) therefore bind only requests that reach Finisher; an auto-mode session with
>   such rules gets a `rulesAdvisory` notice. Codex's known-safe commands run in manual mode with no
>   request and are recorded the same way (owner, 2026-11-18, Q4(a)). An instance whose auto mode is
>   not available is refused with the fix to turn the setting off (owner, 2026-11-18, Q3(a)).
>
> - **Backstop (amended, owner, 2026-11-16):** a call is stopped (`notice {unapprovedTool}`, the
>   turn failed `PROVIDER_PROTOCOL {reason: unapprovedTool}`, the process group killed) when it
>   completes after Finisher was asked about it and did not allow it, when its tool is outside what
>   the instance was launched with, or, in manual mode, when no request Finisher allowed preceded
>   it. A completion with no request in auto mode is the CLI's own decision, not a violation.

In the `cliHome` paragraph, after its first sentence, add:
> *Reach (owner, 2026-11-16):* the rule decides every request that reaches Finisher; in auto mode a
> call the CLI approves itself never does, so the guard is a layer for escalated calls (and for
> every call in manual mode). It governs file tools; it never parses a shell command. Accepted
> residual: §8.6.4 trade-off 11.

### 5.3 Spec §8.6.4, new trade-offs 11 and 12 (after 10; and their §22 rows), and "What narrows"
> 11. **Classifier-approved calls bypass the guard** (owner, 2026-11-16: "classifier-approved calls
>    bypass the guard"). In auto mode Claude Code's classifier, its read-only allowlist and its
>    in-cwd edit shortcut, and Codex's guardian and its own sandbox, approve calls with no request
>    to Finisher, so the `cliHome` rule, Q3a's checks and tool rules never see them. A `Read` of
>    `~/.claude/.credentials.json`, a `Bash` or Codex command that prints it or `~/.codex/auth.json`,
>    or a read of `<server-data>` is stopped only by the CLI's own judgement and, where it runs, by
>    the OS sandbox. Both CLIs' commands run as the CLI process's children and so share its grant on
>    the CLI's home (owner, 2026-11-18, Q1(b)). **An enforced `agent` profile does not cover all of
>    it:** it confines Codex's app server and its commands where `READY` names the OS, but off
>    Windows under O5's default Claude Code's CLI process runs `direct` even then (§8.6.3), so its
>    `Bash` is confined only by Claude Code's own Bash sandbox, which Finisher turns on where
>    2.1.321 has one (owner, 2026-11-18, Q-B), and otherwise runs unconfined (a residual).
>    *(Q-W)* **On native Windows each CLI behaves as the plain CLI** (owner, 2026-11-18: "do it as
>    Claude Code itself"): Finisher wraps neither CLI process in a sandbox of its own; Codex's
>    commands run in Codex's own Windows sandbox; **Claude Code's commands run unsandboxed, as the
>    user**, because Claude Code's own sandbox covers macOS, Linux and WSL2 only and no sandbox
>    today runs Git Bash, which its `Bash` needs, with strong isolation. Manual mode keeps the guard on every file tool call and a person on every command.
>    Human-only calls and tickets from those commands are refused by their process (§7.3, owner,
>    2026-11-18, Q6(b)).
> 12. **The user's shell rc reaches agent commands, in both CLIs.** Codex's `shell_snapshot` is on, as in the
>    plain CLI (owner, 2026-11-18, Q5(b)): whatever the user's shell startup files export (API
>    tokens included) is in every Codex command's environment, past `shell_environment_policy` and
>    §8.5's allow-list. Claude Code's `Bash` runs a login shell with the user's own `HOME`, with the
>    same effect, accepted the same way (owner, 2026-11-18, Q-A). Only the session's own `FIN_*` keys are guaranteed to
>    be the session's. To keep a token from agents, do not export it from a shell startup file.

**What narrows, under the `agent` profile** (amend its first clause): "the agent's commands no
longer reach the sign-in token" → "*amended 2026-11-18 (Q1(b)):* the agent's commands are the
CLI's children and share its grant, so under the profile they still reach the CLI's sign-in token;
what narrows is everything outside the workspace and the CLI's home, for Codex's app server and
its commands (off Windows). Claude Code's `Bash` off Windows is narrowed only by its own Bash sandbox, where
2.1.321 has one (owner, 2026-11-18, Q-B). *(Q-W)* On Windows the profile does not cover the CLI
processes: Codex's commands are narrowed by Codex's own Windows sandbox, Claude Code's `Bash` by
nothing."

### 5.3a Spec §8.6.3 and §8.6.2's second bullet — AM-0
§8.6.3, the bullet "**The agent's commands, spawned separately through Finisher's shell, do not get
it.**" → "*Superseded 2026-11-18 (owner, Q1(b); D2b):* the agent's commands are the CLI's own
children (Claude Code's `Bash`, Codex's shell) and run with the CLI process's sandbox and its
grant on the CLI's home; `tmp/home` and the home's `deny_read` still apply to Finisher's own hooks
(7F) and plugins. Off Windows under O5 Claude Code's CLI process runs `direct`, so its `Bash` is
confined only by Claude Code's own Bash sandbox, on by default where 2.1.321 has one (owner,
2026-11-18, Q-B), else unconfined (a residual). *(Q-W)* On Windows both CLI processes run
`direct` (owner, 2026-11-18: each CLI as the plain CLI; the Windows AppContainer is not used for
them): Codex's commands run in Codex's own Windows sandbox, and Claude Code's `Bash`, which needs
Git Bash, runs unsandboxed as the user, a stated residual (no sandbox today runs Git Bash with
strong isolation)." Its
O5 sub-bullet: "while shell commands are not asked as under Q3a, since they stay confined" →
"*amended 2026-11-18:* shell commands are the CLI's children and unconfined with it, so Q3a asks
for each one that reaches Finisher."

§8.6.2's second bullet ("**The CLI's own file tools** … still go through
`can_use_tool`/`requestApproval` and 7B's approval and path checks") gains: "*Amended 2026-11-16
(D2a/D2b):* in manual mode; in auto mode only the calls the CLI escalates do, and the guard is a
layer for those (§7.4, trade-off 11)."

### 5.4 Spec §4.5 (Claude Code) — AM-0, built by Task 20
Replace in **Launch** `--permission-mode manual` by `--permission-mode auto|manual` and add after it:
> **Permission mode (owner, 2026-11-16, D2a):** `agents.claudeCode.autoMode` (default `true`)
> launches `--permission-mode auto` and the settings file has `defaultMode: "auto"` and no `ask`
> list (an `ask` rule would skip the classifier, 2.1.321 296440623); off, the launch is
> `--permission-mode manual` with every tool asked, as below. An instance launched `auto` that
> reports another mode, at start or after a circuit break, is `PROVIDER_UNAVAILABLE {reason:
> autoModeUnavailable}` with the fix to turn the setting off (owner, 2026-11-18, Q3(a)).

In **Tools: an allow-list**, replace "**No `Bash`** (plan 7D Task 19, owner question O8): `fin` or
`Bash` in the allow-set serves Finisher's `mcp__finisher__shell` on every OS." by:
> **`Bash`** *(owner, 2026-11-18, Q1(b); supersedes O8 for Claude Code)*: `fin` or `Bash` in the
> allow-set puts the CLI's own `Bash` in `--tools`. It runs as the CLI's child, with the CLI's
> environment and grant; its `fin` writes are attributed by inference (§12.3). On Windows it needs
> Git Bash: detection reports a missing one and sessions are refused with the fix. *(Q-W)* On
> macOS, Linux and WSL2 it runs in Claude Code's own sandbox (`sandbox.enabled`, through
> `--settings`); on native Windows, as in the plain CLI, it runs unsandboxed (owner, 2026-11-18),
> and each instance says so (`notice {bashSandbox: "unavailable"}` and the residual).

In **The session settings file**: "…`ask: [...]`…" → "*in manual mode* `ask: [...]`"; the sentence
"**Every call of every enabled tool is routed to the runtime by `ask` rules**" gains "*(manual mode;
amended owner, 2026-11-16)*". In **The capability probe**: "`permissionMode: "default"`" →
"`permissionMode` equal to the launch's (`auto` or `default`; an unsigned probe that cannot show
`auto` is completed by the first instance)". In **The backstop** sentence: replace by a pointer to
§7.4's amended backstop. **Windows: the brokered shell**: prefix "*Superseded (owner, 2026-11-18,
Q1(b)): Claude Code uses its own `Bash` on every OS; the brokered shell and `cli/shell-tool.ts` are
removed. Kept below as the 7D record.*"

### 5.5 Spec §4.6 (Codex), the "Amended 2026-11-14" bullet's *Kept* list — AM-0, built by Task 9S
Replace "Finisher's `shell` with Codex's own shell tools off, `approvalsReviewer: "user"`" by:
> *(amended, owner, 2026-11-16, D2b)* Codex's own shell (`shell_tool`, `unified_exec` and
> `shell_snapshot` for roles that run commands; owner, 2026-11-18, Q5(b)), with its own sandbox
> (`workspace-write`, network off; `danger-full-access` + `untrusted` where the probe finds it
> cannot start; *(Q-W)* on Windows Codex's own Windows sandbox with the implementation Codex
> picks by default, unprobed, its notices surfaced, owner, 2026-11-18) and, by default (`agents.codex.guardian`), the guardian (`approvalsReviewer:
> "auto_review"`); manual mode is `approvalsReviewer: "user"`, `read-only` + `untrusted`,
> `guardian_approval` disabled, and every command, patch and permission request goes to Finisher,
> but for Codex's known-safe commands, which are recorded (owner, 2026-11-18, Q4(a)). Finisher's
> `shell` dynamic tool is gone; Codex's commands carry no `FIN_CALL` and are attributed by
> inference (§12.3).

And in its third bullet replace "`approval_policy` routed to the runtime" by "the approval policy
and reviewer of plan 7E Decision 7 as amended by the 2026-11-18 auto-modes plan (AM-8)".

### 5.6 Spec §8.6.2 "Agents' commands are Finisher's" and §8.6.5 O8 — AM-0
Replace the bullet by:
> - **Agents' commands are the CLI's** *(amended, owner, 2026-11-16, D2b; owner, 2026-11-18,
>   Q1(b))*: Claude Code's run through its own `Bash`, Codex's through Codex's own shell inside the
>   app server's process. A command run by the CLI gets the CLI process's sandbox, environment and
>   grant (the CLI's home included), not a session shell's; in auto mode the CLI's classifier or
>   guardian decides it, in manual mode a person does. On Windows Claude Code's `Bash` needs Git
>   Bash and runs unsandboxed, and Codex's commands run in Codex's own Windows sandbox *(Q-W,
>   owner, 2026-11-18)*. Finisher's own `shell` (`mcp__finisher__shell`, Codex's dynamic `shell`) is gone.

O8: append "*Superseded by the owner decisions of 2026-11-16 (D2b, Codex) and 2026-11-18 (Q1(b),
Claude Code): each CLI's own shell replaces Finisher's.*"

Arch spec §27.6, the line "**Open: Claude Code's Bash tool.**": append "*Decided 2026-11-18
(owner, Q1(b)): Claude Code's own `Bash`, which needs Git Bash. Finisher's brokered shell is
deleted (owner, 2026-11-18, Q-C). *(Q-W)* On Windows each CLI behaves as the plain CLI (owner,
2026-11-18): Finisher puts no AppContainer around either CLI (one would stop Git Bash); Codex uses
its own Windows sandbox; Claude Code's `Bash` runs unsandboxed, a stated residual, since no
sandbox today runs Git Bash with strong isolation (sub-project 7 §8.6.3).*"

### 5.7 Spec §8.5 and §12.3 — AM-0
§8.5, the `FIN_CALL` clause: "…the brokered shell)" → "…; *amended 2026-11-18:* neither CLI's
commands get one, since both use the CLI's own shell, owner, 2026-11-16 and 2026-11-18)"; and add
after the allow-list: "*Trade-off (owner, 2026-11-18, Q5(b)):* the user's shell rc exports reach
both CLIs' commands (§8.6.4 trade-off 12)." §12.3 add: "Both CLIs' commands (owner, 2026-11-16
and 2026-11-18) are attributed by inference: a window per call from its announcement (Claude
Code's `Bash` `tool_use`, Codex's `item/started`) to its result."

### 5.8 Spec §7.3 — AM-0 (and AM-Q6's paragraph after it)
AM-0: "A `provider` card opened by rule `harness.ask` (a CLI request no rule decided) is answered
like any other. A remembered allow made from it names exactly the card's command and, proven by
the server's record (`agent_remembered`), lifts that ask for its project (or session) next time; a
plain `allow` rule never does. A shell card decided under the managed `sandbox.notEnforced` rule
(the session unconfined) offers no "remember": no rule could lift it." AM-Q6 then adds: "*Owner, 2026-11-18 (Q6(b)):* a human-only call
(an approval answer included) or an `auth.ticket` from a human principal whose connection's peer
process descends from a live session's CLI process is refused `HUMAN_ONLY {reason: agentProcess}`,
whatever key it proved (`console.key` is the one an agent could read; Unix socket peer
credentials, the pipe's client pid). Refusing the ticket keeps such a process off the loopback
WebSocket, which carries no peer process. Residuals: a daemon that leaves the process tree outside
a PID namespace; the owner of a loopback TCP connection is not resolved (deferred)."

### 5.9 Plan 7E — Task 9S writes the full text; this branch adds only the pointers
- **Decision 6**, the `off` list: move `shell_tool`, `unified_exec`, `unified_exec_tty`,
  `write_stdin_approval`, `shell_snapshot` to a new **`role`** value and `guardian_approval`,
  `guardian_reuse_parent_compaction` to **`reviewer`** (AM-9, AM-10), with: "*Amended (owner,
  2026-11-16, D2b; owner, 2026-11-18, Q5(b); built by Task 9S):* Codex's own shell, its snapshot
  and the guardian are on by default; the shell rows follow the role (commands only for
  `fin`/`Bash`), the guardian rows follow `agents.codex.guardian` (`--disable` in manual mode as a
  second layer under `approvalsReviewer: "user"`). `shell_snapshot` sources the user's shell rc, so
  the user's exports reach agent commands: accepted (spec §8.6.4 trade-off 12)."
- **Decision 5:** its `shell_snapshot` sentence gains "*(on since 2026-11-18, Q5(b))*".
- **Decision 7:** "*Superseded (owner, 2026-11-16; Task 9S):* AM-8's per-mode parameters and the
  sandbox proof." **Decision 9:** "*Superseded (owner, 2026-11-16, 'remove our custom tools for
  bash'):* no dynamic tool; Codex's commands are its own (Task 12N)." **Decision 14:** the
  `commandExecution` kill is replaced by §3.2's mapping. **Decision 16, 17:** Finisher's `shell`
  sentences are replaced by Task 10's and Task 13's native-command rules. **Decision 19:**
  `item/commandExecution/requestApproval` "(cannot arise …) → decline" → §3.2's table.
  **Decision 20:** the residual of Task 14 (§3.4). **Review Focus 3:** "Every command Codex's agent
  runs is decided by the guardian, Codex's sandbox or (manual mode, escalations) Finisher's
  `permissions.ts`; every request that reaches Finisher asks a person by default; no
  `acceptForSession`." **Review Focus 7:** "…a Finisher `shell` process never reaches the Codex
  home…" → "…no patch lands in the Codex home through a request Finisher answered; Codex's commands
  share the app server's grant (residual)." **Frozen interfaces:** `CodexLaunch` gains `mode`;
  `CodexProbe.codexSandbox`; the shell tool row goes (`cli/shell-tool.ts` is deleted by 7D Task 20).
- **Task list:** Task 9S inserted after 9R; Task 12 struck with "*Dropped 2026-11-16 (owner D2b);
  replaced by Task 12N*"; Tasks 10, 11, 13, 14 amended as §3.4.
- **Plan 7D** (Task 20 writes the full text): Decisions 4 and 18 (the `ask` list routes every
  call) → manual mode only; Decision 20 (the window opens at the allow) → AM-5; Decision 21 (the
  brokered shell) and owner question O8 → superseded by Q1(b); Task 13 (the Windows brokered
  shell) → superseded; Task 20 added.

### 5.10 README — all AM-0
> `agents.claudeCode.autoMode` (default `true`): Claude Code runs in its own auto mode; its
> classifier decides most tool calls and Finisher asks you about the ones it escalates. Set it to
> `false` for manual mode: Finisher asks you about every call. `agents.codex.guardian` (default
> `true`): Codex's guardian reviews what Codex's sandbox does not allow; `false` sends every
> command and patch approval to you (Codex's own short list of read-only commands still runs
> unasked, and is recorded). In auto mode a call the CLI approves itself is not checked by
> Finisher (owner decision 2026-11-16). A card from a CLI is lifted next time only by your own
> "remember" answer. If auto mode is not available for your sign-in, plan or model, sessions are
> refused until you turn the setting off.
>
> **Agents' commands see your shell's exports.** Codex runs commands with a snapshot of your shell
> and Claude Code's shell is a login shell, so both read your shell startup files (`.bashrc`,
> `.zshrc`, `.profile` and the like): anything you export there, tokens included, is visible to
> every command an agent runs. Do not export secrets you would not give an agent from those files.
> Agents' commands also run with the CLI's own access to its sign-in files. Claude Code's shell runs
> in Claude Code's own sandbox where your version has one (`agents.claudeCode.bashSandbox`, on by
> default); without it, agents' commands run unconfined.
>
> *(Q-W)* **On Windows, Claude Code's commands are not sandboxed.** Finisher runs each agent CLI on
> Windows the way the plain CLI runs: Codex's commands run in Codex's own Windows sandbox (Finisher
> passes on Codex's setup notices), but Claude Code's shell runs through Git Bash with no sandbox,
> as you, with your access to your files. Claude Code's own sandbox covers macOS, Linux and WSL2
> only. In manual mode (`agents.claudeCode.autoMode` off) you still approve each command first.

In the Claude Code section, the bullet "**Every tool call goes through Finisher's rules and
approvals**, including reads" becomes the auto/manual text above in one line, and it gains: "On
Windows, Claude Code's shell needs Git for Windows (Git Bash); `finisherd agent providers` says
when it is missing, and sessions are refused until it is installed or `CLAUDE_CODE_GIT_BASH_PATH`
is set for the server."

---

## 6. Audit rows (new status text for their Gitea issues, readiness audit 2026-11-16) — AM-0

- **D2:** "Partly settled (2026-11-16) … **Decided 2026-11-16 (D2a/D2b): owner chose classifier
  auto modes**: Claude Code `--permission-mode auto` and Codex `auto_review` by default; calls the
  CLI approves itself bypass Finisher's permission check by design (accepted residual, spec §8.6.4
  trade-off 11); Finisher decides escalations and every call in manual mode. **Decided 2026-11-18**
  (Q1–Q6): both CLIs use their own shell; an unmatched escalation asks a person (only a proven
  remembered allow lifts it); unavailable auto mode is refused; Codex's known-safe commands are
  recorded; Codex's `shell_snapshot` is on (trade-off 12); human-only calls and tickets from an
  agent's processes are refused (AM-Q6); later the same day: Claude Code's rc exports accepted as
  Codex's; Claude Code's own Bash sandbox on by default where 2.1.321 has one, else a residual;
  Finisher's brokered shell deleted; *(Q-W)* on Windows each CLI as the plain CLI (Codex in its
  own Windows sandbox, Claude Code's `Bash` unsandboxed, a stated residual; no Finisher
  AppContainer around either CLI; issues #49, #51); harness decisions are session nodes only. Still
  open: whether 'enforced, Unix sockets exposed' counts as confined."
- **AGENT-1:** "**decided 2026-11-16: owner chose classifier auto modes.** In auto mode reads are
  the CLI's to decide (Claude Code's read-only allowlist, Codex's sandbox), so an allow-list `ask`
  for reads cannot apply there: accepted residual (spec §8.6.4 trade-off 11). In manual mode every
  call asks a person (AM-0). Self-approval: the vector is `console.key` (human), not `local.key`
  (already refused human-only scopes); AM-Q6 (owner, 2026-11-18, Q6(b)) refuses human-only calls
  and WebSocket tickets from a session CLI's descendants; under `direct` a process that leaves the
  tree escapes it, so it holds in practice only under Linux `launcher`. `fixed-by` only once AM-Q6 and 7D Task 20
  (which moves Claude Code's commands under the CLI) have both landed. Open: `READY` per OS (7C
  Task 16; *(Q-W)* on Windows it does not cover the CLI processes: Codex's own Windows sandbox
  confines Codex's commands, Claude Code's `Bash` runs unsandboxed, a stated residual); off
  Windows under O5 Claude Code's `Bash` is confined only by its own Bash sandbox where 2.1.321 has
  one (AM-18), else a recorded residual."
- **AGENT-2:** "**decided 2026-11-16: owner chose classifier auto modes.** The guard is a layer for
  calls that reach Finisher (escalations, manual mode); 'owner, 2026-11-16: classifier-approved calls
  bypass the guard' is the accepted residual and the guard's end condition (its threat model is
  frozen to requests `decideProviderRequest` sees). The named residuals and the Windows 0.4 s bar
  stay follow-ups for those requests."
- **AGENT-3:** "open, **changed 2026-11-16/2026-11-18 (owner chose classifier auto modes; both CLIs
  use their own shell)**: Codex's commands and Claude Code's `Bash` are the CLI process's children,
  so the shell's confinement is the CLI process's and its grant; off Windows under O5 Claude Code's
  CLI process runs `direct`, so its `Bash` has only Claude Code's own Bash sandbox, where 2.1.321
  has one (AM-18), whatever `READY` says; *(Q-W)* on Windows both CLI processes run `direct`
  (Codex's commands in Codex's own Windows sandbox, Claude Code's `Bash` unsandboxed); the fix's
  'keep asking for shell commands' holds only for requests that reach Finisher. Owner unchanged (7C
  Task 16, off Windows for the CLIs)."
- **AGENT-5:** "**decided 2026-11-16: owner chose classifier auto modes**: tool path rules bind only
  requests that reach Finisher (escalations, manual mode) and are advisory for calls the CLI
  approves itself (`rulesAdvisory` notice); the normalisation fix still applies to those requests
  (Batch M)."
- **XCUT-6:** already fixed on `sp7e2-t9r` (`9ec1131c`); its row lands with 9R. Not changed here.
- **AGENT-4, AGENT-6, AGENT-7, CLI-4:** unchanged (none assumed Finisher's shell or the permission
  mode).

---

## 7. Risks (no owner input needed; tracked in the tasks)

- **R1** The credential residual is wider than the guard's: both CLIs' commands share the CLI
  process's grant on its home (Codex's app server; Claude Code's `Bash`, Q1(b), owner,
  2026-11-18), so a command can print `auth.json` or `.credentials.json`; Claude Code's read-only
  allowlist never even consults the classifier; in manual mode a person sees each command, but the
  guard does not parse it. **`READY` does not fix all of it:** it confines Codex's app server (and
  its commands) where a grant can be written, but off Windows under O5's default Claude Code's CLI
  process runs `direct` even once `READY` names the OS, so its `Bash` is confined only by Claude
  Code's own Bash sandbox, on by default where 2.1.321 has one (AM-18, owner, 2026-11-18, Q-B), and
  otherwise runs unconfined (a recorded residual); on Windows `READY` does not cover the CLI
  processes at all: Codex's commands have Codex's own Windows sandbox, Claude Code's `Bash` none
  (R6). Trade-off 11.
- **R2** Unstable shapes: Codex marks the guardian notifications `[UNSTABLE]`; the mapper treats a
  decode failure as a notice, and each re-pin re-checks them.
- **R3** Facts only a signed-in run can settle (§2.3 docs list, §3.8); the fakes encode the most
  restrictive reading and mark each `TODO(7D Task 18)` / `TODO(7E Task 0)`.
- **R4** Guardian and classifier tokens may not reach Finisher's budget (Codex's guardian sub-thread;
  Claude Code's classifier call); budgets may under-count in auto mode. Pinned by Task 13's
  `guardian_usage_charged_if_reported` and Task 20's `classifier_cost_charged_as_reported`.
- **R5** Codex's sandbox may block `fin`'s server: with `READY` the session's `FIN_SERVER` is the
  agent listener on loopback TCP, which `networkAccess: false` blocks; the probe's sandbox proof
  decides per host and mode (§3.3 item 4).
- **R6** **Windows: each CLI as the plain CLI; Claude Code's commands run unsandboxed** (owner,
  2026-11-18, Q-W, "do it as Claude Code itself"). Finisher's brokered shell is deleted (Q-C) and
  Finisher wraps neither CLI in an AppContainer: both CLI processes run `direct` on Windows.
  Codex's commands run in Codex's own Windows sandbox (`workspace-write`, the implementation Codex
  picks by default; 9S item 8, no Finisher probe or setup flow, its notices surfaced). Claude
  Code's `Bash` runs through Git Bash **unsandboxed, as the user** (Claude Code's own sandbox
  covers macOS, Linux and WSL2 only): the stated residual, in trade-off 11, the README and every
  Windows instance's notice. Why: no sandbox today runs Git Bash with strong isolation. **7C Task
  16 no longer applies to the CLI processes**, and nothing in 7E-2 depends on it for them; Task 20
  adds that note to 7C Task 16's Gitea issue (#189). Also on Windows AM-Q6's peer check is the only
  guard against self-approval, and an orphan escapes it (R8). Not built now: a user-requested
  strict mode passing `sandbox.failIfUnavailable` (Gitea issue #49); srt-win, MXC or any other
  third-party sandbox (issue #51, revisited when Claude Code ships a Windows sandbox or
  microsoft/mxc#1061, MSYS in MXC, is fixed).
- **R7** The rc exports (trade-off 12) may carry a variable that changes `fin`'s behaviour or
  target (`FIN_*`); Task 12N and Task 20 test that the session's keys win, and a pin where they do
  not is refused.
- **R8** AM-Q6's residuals (§4 item 7): under `direct`, every session while `READY` is empty, a
  process that leaves the tree (`( cmd & )`, `setsid`) is re-parented away from the CLI and escapes
  the parent walk; only Linux `launcher` mode holds, because the launcher is a child subreaper. So
  AM-Q6 does not close AGENT-1 in practice until confinement. Loopback TCP owners are not resolved
  either.
- **R9** Wiring `layered.lifts` into `permissions.ts` changes today's behaviour: a person's
  remembered allow now lifts a matching `ask tool:*` rule of the user, project, local or role
  layer for provider requests (as 7B Decision 12 intended for commands). AM-0 tests it.

---

## 8. Order of work, file ownership and parallel lanes

**Where things stand (2026-11-18):** 7D is landed on integration (`814c598f`). 7E Task 9R is built
and XCUT-6 fixed on `sp7e2-t9r`, unmerged. 7E Task 10 is a paused WIP on `sp7e2-t10`. Nothing of
this plan is built.

**Dependencies:**

| Task | Needs | Tier |
|---|---|---|
| Land 9R | — (XCUT-6 done) | merge only |
| AM-0 | — | opus |
| AM-Q6 | — (its §7.3 paragraph after AM-0's docs) | opus |
| 7D Task 18's Bash-sandbox check | — (controller-run, signed-in, no repo change) | opus (controller) |
| 7D Task 20 | AM-0; AM-Q6 for its `bash_cannot_answer_approval` case; Task 18's Bash-sandbox check for item 12 only | opus |
| 7E Task 9S | 9R landed, AM-0 | opus |
| 7E Task 10 | 9S (and the `sp7e2-t10` WIP merged forward) | opus |
| 7E Task 11 | 10 | opus |
| 7E Task 12N | 11 (both edit `codex/permissions.ts`'s callers and `codex/map.ts`); AM-Q6 | opus |
| 7E Task 13 | 10–12N | opus |
| 7E Task 14 | 13 | opus |
| 7E Tasks 15–20 | as planned, with §3.4's changes; Task 18's e2e after 7D Task 20 (both modes); Task 19 is the as-built pass for both CLIs | as planned |

**File ownership.** No two tasks that can run at the same time edit the same file; the phase table
below is built from these sets.
- **Land 9R** (a merge of `sp7e2-t9r`): `agent/codex/{detect,launch,probe,probe-check,rpc}.ts`,
  `agent/codex/generated/protocol.ts`, `agent/session-dirs.ts`,
  `test/agent-codex-{detect,launch,probe,protocol,seams}.test.ts`,
  `test/fixtures/codex/captured-0.167.0.jsonl`, `crates/fin-agent-fakes/src/{lib.rs,
  codex/argv.rs}`, `crates/fin-agent-fakes/tests/{codex_common/mod.rs, fake_codex.rs,
  fake_codex_config.rs, fake_codex_review.rs, fake_codex_turns.rs, fixtures/codex-argv.json}`,
  `scripts/gen-codex-protocol.mjs`, the 7E Gitea issues (XCUT-6, #229, is closed); the merge commit
  deletes its `.work/` handoff.
- **AM-0:** `agent/{settings,rules,permissions,provider-requests,runtime-engine,engine-harness,wiring}.ts`,
  `agent/{approvals,approvals-rpc,remember}.ts`,
  `agent/cli/attribution.ts`, the deps line of `agent/claude/adapter.ts`,
  `packages/contracts/src/agent-events.ts` (+ test), their tests, **all of `README.md`'s and the
  spec's text in §5** and arch §27.6, the audit-row Gitea issues.
- **AM-Q6:** `crates/fin-node/{Cargo.toml, src/peer.rs, src/lib.rs}` and its binding,
  `transport.ts`, `protocol.ts`, `connections.ts`, `handlers.ts` (one call site in `auth.ticket`),
  `chain/{authorize,fixes}.ts`, `agent/cli-lineage.ts`, `agent/provider-pid.ts`,
  `sandbox/process-start.ts`, their tests; spec §7.3's paragraph (after AM-0's docs land);
  its Gitea issue.
- **Lane A, 7D Task 20:** `agent/claude/*` (but the deps line AM-0 added), the new
  `claude/{auto,protocol-auto,git-bash}.ts`, `agent/cli/shell-tool.ts` (deleted),
  `agent/sandbox-env.ts`, `agent/sandbox-input.ts` (a docs line), `agent/permissions.ts`
  (`SHELL_TOOLS` and its docs), one line of `agent/provider-requests.ts` (`HARNESS_POLICY` gains
  `claudeCode`), `test/agent-claude-*`, `crates/fin-agent-fakes/src/claude/*` and
  `tests/fake_claude*`, `scripts/e2e/claude*`, plan 7D, the 7D Gitea issues.
- **Lane B, 9S → 10 → 11 → 12N → 13 → 14:** `agent/codex/*` (new modules
  `codex/{known-safe,backstop,commands}.ts`), `agent/wiring.ts` and `agent/cli/instances.ts` (from
  Task 10, after AM-0), `test/agent-codex-*`, `crates/fin-agent-fakes/src/codex/*` and
  `tests/fake_codex*`, `scripts/gen-codex-protocol.mjs`, `THIRD_PARTY_NOTICES.md` (AM-17's notice,
  Task 10), plan 7E, the 7E Gitea issues. Never `permissions.ts` (AM-0 added `shell`),
  the spec or the README.
- **Shared files, settled:** `crates/fin-agent-fakes/src/lib.rs` and its `Cargo.toml`: 9R lands
  its `lib.rs` change in phase 1; afterwards neither lane needs them (new modules are declared in
  `claude.rs` / `codex.rs`); if one does, Lane A owns them and B rebases. `crates/fin-node/*` is
  AM-Q6's alone. Gitea: each task updates only its own issues (the audit-row issues are
  AM-0's). The spec and `README.md`: AM-0 (and AM-Q6's one §7.3 paragraph after it) until plan 7E
  Task 19.

**Parallel lanes on two Linux machines** (each machine runs one full suite at a time, one cargo
target dir per worktree; worktrees and target dirs removed after each merge):

| Phase | Machine 1 | Machine 2 | Why it is safe |
|---|---|---|---|
| 1 | AM-0 (code and docs); 7D Task 18's Bash-sandbox check alongside (controller, no repo files) | AM-Q6 (code), then land 9R | AM-0's, AM-Q6's and 9R's file sets above are disjoint; each updates only its own Gitea issues |
| 2 | 7D Task 20 (Lane A), after AM-0 lands | AM-Q6's §7.3 paragraph (rebased on AM-0's docs), then 7E Task 9S (Lane B), after AM-0 and 9R land | Lane A's and Lane B's sets are disjoint; `permissions.ts` and `provider-requests.ts` are Lane A's alone in this phase (one line each after AM-0); neither lane touches the spec, the README or `wiring.ts` |
| 3 | spare: Lane B's reviews, or 7D Task 18's other signed-in checks | 7E Tasks 10 → 11 → 12N → 13 → 14, in order | Task 10 takes `wiring.ts` and `cli/instances.ts` only now, with Lane A done or not touching them; Lane B is sequential inside |
| 4 | 7E Tasks 15–18 split per plan 7E (15 needs a Windows host) | 7E Task 19 (as-built pass, both CLIs) after 18 | as plan 7E |

**Counts:** new tasks 5 (AM-0, AM-Q6, 7D Task 20, 7E Task 9S, 7E Task 12N); dropped 1 (7E Task
12); superseded 1 (7D Task 13, the Windows brokered shell); changed: 7E Tasks 10, 11, 13, 14, 19
(and 15–18, 20 in small ways).
