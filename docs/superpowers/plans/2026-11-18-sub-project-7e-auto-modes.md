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
`TASKS.md` 7E section and "Readiness audit 2026-11-16: backlog"; the code in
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

- Owner decisions (D2a, D2b, manual mode) and the 2026-11-18 answers
- What the binaries say
- §0 Decisions taken in this plan (AM-1 … AM-16)
- §1 Task AM-0: shared seams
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
"owner, 2026-11-18" wherever it lands.

| Q | Answer (owner, 2026-11-18) | Where it is built |
|---|---|---|
| **Q1** Claude Code's shell | **(b)** Claude Code drops `mcp__finisher__shell` and uses its native `Bash`, as Codex uses its own shell: `Bash` joins `--tools`, attribution is inferred, the shell shares the CLI's grant. On Windows Claude Code's `Bash` needs Git Bash: the README and the detection check say so. | AM-13, AM-14; Task 20 (§2.1 items 3, 10, 11); AM-0 (shared spec text) |
| **Q2** A request that reaches Finisher with no rule matching | **(a)** It asks a person. | AM-2; AM-0 |
| **Q3** Auto mode not available | **(a)** The session is refused with the fix. | AM-11; Task 20, Task 9S |
| **Q4** Codex manual mode and the known-safe commands | **(a)** Accepted; each is recorded as an `approval` node `by: "harness"`. | AM-3, AM-8; Task 10 |
| **Q5** Codex `shell_snapshot` | **(b)** On, as in the plain CLI. The owner accepts that tokens exported in the user's shell rc files reach agent commands; the spec's trade-offs and the README say so plainly. | AM-9, AM-15; Task 9S, Task 12N; AM-0 (docs) |
| **Q6** Finisher's own server data in auto mode | **(b)** A new small task, AM-Q6: approval answers and human-only RPCs are refused when the caller's peer process descends from a session's CLI process (Claude Code's `Bash` included). | AM-16; Task AM-Q6 (§4) |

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

## 0. Decisions taken in this plan (AM-1 … AM-16)

The owner's decisions fix the shape; these fix the details. Each is cited by the tasks below.

- **AM-1 One setting per CLI, read per use.** `agents.claudeCode.autoMode` (boolean, default `true`)
  and `agents.codex.guardian` (boolean, default `true`), in `agent/settings.ts` beside `enabled`,
  `chargePlanMoney`, `idleCloseS`; a non-boolean is a reported problem and reads as the default.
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
  today ends in "no match → allow" a CLI request instead ends in **ask** (a `provider` card, rule
  `harness.ask`, layer `harness`), which an `allow` rule or a remembered allow (§7.3) that names the
  call lifts. Manual mode needs this ("the user is asked for each one"); auto mode needs it because
  an escalation is the CLI asking for a person (a policy allow after three classifier blocks would
  undo the classifier). The built-in agent and the `fake` harness keep 7B's "no match → allow".
- **AM-3 A CLI's own decisions are recorded, never invented.** A new `ProviderEvent`
  `harnessDecision {providerId, decision: "allow" | "deny", by: "classifier" | "guardian" |
  "harness", reason?, code?, risk?}` (control-plane schema in `packages/contracts/src/agent-events.ts`,
  not a `fin-core` type, so nothing generated changes). The runtime turns it into an `approval` node
  whose `by` is `"harness"` (the node's `by` is written in `provider-requests.ts` and is `policy |
  user` today; `journal.ts` reads it) and whose `reviewer` is the event's `by`. Emitted when the
  CLI tells Finisher what it decided (Claude Code: `system/permission_denied`; Codex: each
  `item/autoApprovalReview/completed`), and, as `by: "harness"` with no reason, when a call
  completes with no request Finisher saw: in auto mode a classifier allow, a shortcut or a sandbox
  permit (the stream does not say which); in Codex's manual mode a known-safe command (Q4(a),
  owner, 2026-11-18).
- **AM-4 The backstop, both CLIs, both modes.** A call is **stray** when it completes (a
  non-error `tool_result`; a Codex item `completed`) and either (i) Finisher was asked about it and
  did not allow it (denied, still waiting, withdrawn or expired), or (ii) its tool is outside what
  the instance was launched with, or (iii) in manual mode, no request Finisher allowed preceded it
  (today's rule, every routed tool; for Codex, less AM-3's known-safe commands). A stray call is
  `notice {unapprovedTool}`, the turn fails `PROVIDER_PROTOCOL {reason: unapprovedTool}` and the
  process group is killed. In auto mode a completion with no request is not stray: it is AM-3's
  `harnessDecision {by: "harness"}`.
- **AM-5 Attribution windows open at the announcement.** `cli/attribution.ts`'s window for a CLI
  shell call opens when the adapter **decodes** the call's announcement (Claude Code's `tool_use`
  line for `Bash`, Codex's `item/started` `commandExecution`), synchronously, before the line is
  queued for the runtime, and closes at its result. Today it opens at the runtime's allow (plan 7D
  Decision 20), which never happens for a classifier- or guardian-approved call; and a CLI that runs
  the command without waiting for Finisher can commit before the runtime has stored the call node
  (the race diagnosed on `fake-claude` in 7E-2).
- **AM-6 The guard and the managed rules are Finisher's layer for what reaches Finisher.** No code
  in `cli-paths.ts`/`cli-home-rule.ts` changes: `decideProviderRequest` already runs them on every
  request it gets. What changes is the documentation of their reach and the residual entry (§5.3).
- **AM-7 A request's `unconfined` for a CLI's own shell is the CLI process's.** `unconfined: "cli"`
  (owner O5: only the CLI process runs `direct`) meant "Finisher's shell is still confined". A
  native shell is the CLI's child, so for Codex's commands and Claude Code's `Bash` (Q1(b)) `"cli"`
  reads as `true` (Q3a's shell ask holds for every shell request that reaches Finisher).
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
  session. `GRANULAR` and Decision 7's `unverifiedExec` refusal go.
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
  served (the `finisher` SDK MCP server stays for the dark `mcp__finisher__approve` fallback);
  `cli/shell-tool.ts` and its `SHELL_*` limits go, since neither CLI uses it any more. `Bash` runs as
  the CLI's child: the CLI's environment (`finisherd`'s `HOME` and `SHELL`; a login shell of
  `$SHELL`, verified on 2.1.321 in 7D Task 0 s3B), the CLI process's sandbox and its grant on the
  Claude home (§8.6.3). Its `fin` writes carry no `FIN_CALL` and are attributed by inference
  (AM-5); `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1` stays, so no command outlives its window. The
  CLI's own `Bash` timeout and output cap apply. Plan 7D Decision 21 and owner question O8 are
  superseded for Claude Code.
- **AM-14 Windows: Claude Code's `Bash` needs Git Bash** (Q1(b)). Detection
  (`claude/detect.ts`, shown on `finisherd agent providers`; the repo has no separate `doctor`
  command, so detection is the check) finds the Git Bash the CLI will use on Windows:
  `CLAUDE_CODE_GIT_BASH_PATH` when `finisherd` has it, else Git for Windows' `bash.exe` beside the
  `git` on `PATH` (`TODO(7D Task 18)`: 2.1.321's exact lookup order and its error text). Missing,
  the providers line reports `gitBash: missing` with the fix ("install Git for Windows, or set
  `CLAUDE_CODE_GIT_BASH_PATH` for the server"), and a Claude Code session on Windows is refused
  `PROVIDER_UNAVAILABLE {harness: "claudeCode", reason: "gitBashMissing"}` with the same fix
  (`TODO(7D Task 18)`: whether 2.1.321 starts at all without it; if it does, a role that runs no
  commands may start). The README's Claude Code section names the requirement. Git Bash cannot
  start in an AppContainer (arch §27.6); today the Windows CLI process runs `direct` (O5, `READY`
  empty), so `Bash` works there; 7C Task 16's Windows `agent` profile must keep it working (R6).
- **AM-15 The user's shell rc reaches agent commands** (Q5(b), owner, 2026-11-18). Codex's
  `shell_snapshot` sources the user's shell rc in the app server's environment, and Claude Code's
  `Bash` runs a login shell of `$SHELL` with `finisherd`'s `HOME` (AM-13), so variables the user
  exports there (tokens included) reach agent commands in both CLIs, past
  `shell_environment_policy` and §8.5's allow-list. Accepted: the spec's §8.6.4 trade-off 12 and
  the README say so plainly. The session's own keys (`FIN_SESSION`, `FIN_CREDENTIAL`, `FIN_SERVER`)
  must still be the session's: Task 12N and Task 20 test that an rc export cannot replace them
  (`TODO(7E Task 0)`, `TODO(7D Task 18)`: the order the snapshot and the login shell apply them in;
  a pin where the rc wins is a refusal of that pin, not a silent pass).
- **AM-16 No approval answer from an agent's process** (Q6(b), owner, 2026-11-18). A connection
  whose peer process (`SO_PEERCRED` on Linux, `LOCAL_PEERPID` on macOS, the named-pipe client pid
  on Windows) descends from a live session's recorded CLI process cannot answer an approval or
  call a human-only RPC, whatever key it presents: `HUMAN_ONLY {reason: "agentProcess"}`. This
  covers Codex's commands and Claude Code's `Bash`, which are the CLI's children, and closes
  AGENT-1's `local.key` self-approval for the Unix socket and the pipe. Built by Task AM-Q6.

---

## 1. Task AM-0 (new): shared seams for the auto modes — tier: opus — first, on integration

Small, so the streams below run in parallel without editing the same files. It also writes the
spec text both CLIs share.

**Files:** Modify `apps/finisherd/src/agent/settings.ts` (AM-1 both keys),
`packages/contracts/src/agent-events.ts` (`harnessDecision`) with its test,
`apps/finisherd/src/agent/permissions.ts` (`ProviderRequest.finalAsk?: string`: AM-2's default
ask; the `harness` layer; AM-7's `unconfined` reading via a `nativeShell?: boolean` flag),
`apps/finisherd/src/agent/provider-requests.ts` (passes `finalAsk` and `nativeShell` through from
`RequestContext`; the approval node's `by: "harness"` and `reviewer`),
`apps/finisherd/src/agent/journal.ts` (its `by` mapping keeps `"harness"` instead of reading it as
`"user"`), `apps/finisherd/src/agent/cli/attribution.ts` (`ShellAttribution.announced(callId,
tool, command)`: AM-5), `apps/finisherd/src/agent/runtime-engine.ts` (call-site lines:
`harnessDecision` → `approval` node), `README.md` (the two settings and the trade-offs paragraph,
§5.10), spec §7.1, §7.3, §7.4, §8.5, §8.6.2, §8.6.4 (trade-offs 11 and 12, and their §22 rows),
§8.6.5 O8, §12.3 (§5 below), `TASKS.md` (the audit rows of §6 and this task's line).
`packages/contracts/src/agent.ts` does not change: its `Approval.by` is a card's answering
principal (`kind:id` or `policy`), and a CLI's own decision opens no card.

- [ ] **Step 1: Failing tests.** The agent settings tests (`agent-adapter-switch.test.ts`, which
  reads `claudeCodeSettings`/`codexSettings`; or a new `agent-settings.test.ts`):
  `auto_mode_defaults_true`, `guardian_defaults_true`, `auto_keys_reject_non_boolean` (problem
  reported, default read). `agent-permissions.test.ts`: `final_ask_replaces_allow` (a request with
  `finalAsk` and no matching rule opens a `provider` card under rule `harness.ask`),
  `final_ask_lifted_by_allow_rule`, `final_ask_lifted_by_remembered_allow`,
  `deny_rule_beats_final_ask`, `cli_home_beats_final_ask`, `plan_write_check_beats_final_ask`,
  `builtin_has_no_final_ask` (the built-in agent and `fake` keep "no match → allow"),
  `native_shell_cli_unconfined_asks` (`unconfined: "cli"` + `nativeShell` + a shell tool, `Bash`
  and Codex's `shell` both → Q3a's ask). `packages/contracts/src/agent-events.test.ts`:
  `harness_decision_round_trips`. `agent-runtime.test.ts` (fake harness):
  `harness_decision_becomes_approval_node` (`by: "harness"`, `reviewer`, no card, no wait),
  `journal_keeps_harness_by`. `agent-attribution.test.ts`: `window_opens_at_announcement` (a
  session write with no `FIN_CALL` arriving after `announced` and before any allow is
  `inferred`), `window_closes_at_result`, `announced_then_denied_closes_window`.
  Mutants: `autoMode` default false; `finalAsk` ignored; `finalAsk` placed before the `deny` rule;
  a remembered allow not lifting it; `"cli"` kept as confined for a native shell; the window opened
  at the allow only; `harnessDecision` dropped; `journal.ts` mapping `harness` to `user`.
- [ ] **Step 2: Implement.** **Step 3:** `rtk pnpm test`, `rtk pnpm gates`, `rtk pnpm e2e` → PASS.
  **Commit** `feat(agent): seams for the CLIs' auto modes (owner, 2026-11-16)`. Review: codex-o.

**Acceptance:** every request a CLI adapter marks `finalAsk` ends in a card unless a rule decides
it; the built-in agent's decisions are unchanged (its suite passes untouched); a `harnessDecision`
is an `approval` node and nothing else; the spec text of §5.1–5.3 and §5.6–5.8 is in.

---

## 2. Plan 7D Task 20 (new): Claude Code auto mode and its own `Bash` — tier: opus — after AM-0

*Added 2026-11-16 (owner decision D2a); widened 2026-11-18 (Q1(b)).* The 7D follow-up. It owns
`agent/claude/*`, `agent/cli/shell-tool.ts` (removed), its tests, `fake-claude` and the Claude Code
e2e scenario.

**Files:** Modify `apps/finisherd/src/agent/claude/{launch.ts, probe-check.ts, probe.ts,
probe-types.ts, map.ts, session.ts, permissions.ts, mcp-host.ts, adapter.ts, protocol.ts,
detect.ts, residuals.ts}`; delete `apps/finisherd/src/agent/cli/shell-tool.ts`; one line of
`agent/permissions.ts` (`SHELL_TOOLS` drops `mcp__finisher__shell`; AM-0 has landed, so no
parallel owner); tests `apps/finisherd/test/agent-claude-{launch,probe,permissions,session,shell,map,budget,detect,residuals}.test.ts`
and a new `agent-claude-auto.test.ts`; `crates/fin-agent-fakes/src/claude/{argv.rs, settings.rs,
script.rs, runner.rs, runner/ask.rs, runner/bash.rs, runner/lines.rs, runner/results.rs,
runner/mcp_call.rs}` and a new `runner/auto.rs`; `crates/fin-agent-fakes/tests/fake_claude_auto.rs`
(and the existing `fake_claude_mcp_tools.rs`, `fake_claude_bash_transcript.rs` where the shell
moves); `scripts/e2e/claude{,-lib,-script}.mjs`; `README.md`'s Claude Code section; spec §4.5,
§28 (as built), arch spec §27.6's "Open: Claude Code's Bash tool" line; plan 7D (Task 20's line,
the Decision notes); `TASKS.md` 7D section.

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
   `BUILTIN_ONLY` drops `Bash`). `mcp-host.ts` no longer serves `shell`, its one-use ticket and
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
   auto mode is an escalation: the request carries `escalation {type: decision_reason_type, reason,
   code, classifierApprovable}` (decoded as optional fields in `protocol.ts`, copied capped into the
   card's server-written subject so the card says why the CLI asks) and `finalAsk: "harness.ask"`.
   7B then decides: `deny` rule → deny; `cliHome` (the guard) → deny; `plan` write check, Q3a → as
   today; an `allow` rule or a remembered allow → allow; else a person's card. In manual mode every
   request carries `finalAsk` too ("the user is asked for each one"), so reads in the workspace ask.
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
10. **Windows: Git Bash** (AM-14). `detect.ts` gains the Git Bash check on Windows (pure function
    over the environment and a file probe, testable on every OS); the providers line and the
    session refusal carry the fix. The README's Claude Code section says: "On Windows, Claude
    Code's shell needs Git for Windows (Git Bash); `finisherd agent providers` says when it is
    missing."
11. **The residuals list** (`residuals.ts`): `CLAUDE_CODE_RESIDUALS` gains "classifier-approved calls
    bypass Finisher's checks (§8.6.4 trade-off 11)", "`Bash` runs with the CLI's grant on the Claude
    home and can read its sign-in token" and "your shell rc's exports reach agent commands
    (trade-off 12)", so the existing warning names them.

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
  `escalation_cli_home_denied`, `escalation_remembered_allow_lifts`,
  `bash_escalation_unconfined_asks` (AM-7), `denied_escalation_that_completes_kills` (stray (i)),
  `pending_escalation_completed_by_hook_kills`, `tool_outside_launch_set_kills` (stray (ii)),
  `denial_limit_fallback_asks_a_person`, `rules_advisory_notice_once`,
  `permission_mode_notice_per_instance`. `agent-claude-shell.test.ts` (rewritten for Q1(b)):
  `bash_fin_write_is_inferred`, `two_bash_calls_are_ambiguous`, `window_opens_at_tool_use`
  (the fake commits before the runtime stores the call node: still `inferred`),
  `background_bash_rejected` (kept), `rc_export_reaches_bash`, `rc_cannot_replace_session_keys`
  (AM-15), `manual_bash_asks_a_person`, `interrupt_ends_bash`, `bash_cannot_answer_approval`
  (AM-16; after AM-Q6 lands). `agent-claude-permissions.test.ts`:
  `manual_every_call_asks_a_person` (a `Read` in the workspace opens a card),
  `manual_unapproved_tool_kills` (kept). `agent-claude-detect.test.ts`:
  `windows_git_bash_found_by_env`, `windows_git_bash_found_beside_git`,
  `windows_git_bash_missing_reported_with_fix`, `windows_session_refused_without_git_bash`,
  `git_bash_not_checked_off_windows`. `agent-claude-residuals.test.ts`: the three new entries.
  `fake_claude_auto.rs`: one test per item of §2.2. `scripts/e2e/claude.mjs`: the scenario in
  both modes, with a `Bash` call running `fin`.
  Mutants: auto default off; `manual` left on the argv in auto; `ask` kept in auto; the
  `permissionMode` check dropped; a downgrade accepted; every no-prompt completion killed in auto;
  a denied-then-completed call not killed; `finalAsk` dropped for escalations; classifier denials
  left silent; manual every-call ask dropped; `Bash` given to a role without commands;
  `mcp__finisher__shell` still served; the attribution window opened at the allow; the Git Bash
  check skipped on Windows; the fake's default-mode prompt rule (§2.2 item 4) reverted.
- [ ] **Step 2: Implement.** **Step 3:** `rtk cargo test -p fin-agent-fakes`, `rtk cargo clippy -p
  fin-agent-fakes --all-targets -- -D warnings`, `FIN_REQUIRE_SERVER=1 rtk pnpm test`, `rtk pnpm
  gates`, `rtk pnpm e2e` → PASS. **Commit** `feat(agent): Claude Code auto mode and its own Bash by
  default (owner, 2026-11-16, 2026-11-18)`.
- [ ] **Docs (same commit):** spec §4.5 (§5.4), §28.5 residual, arch §27.6's open line ("decided
  2026-11-18 (owner, Q1(b)): Claude Code's own `Bash`, which needs Git Bash; the Windows `agent`
  profile must allow it, 7C Task 16"), README's Claude Code section (the "Every tool call goes
  through Finisher's rules" bullet becomes the auto/manual text; Git Bash on Windows), plan 7D Task
  18's signed-in list gains: `permissionMode` under auto (unsigned and signed in),
  `blockWritesOutsideWorkingDirectories` in auto, the safe allowlist, the escalation's
  `decision_reason_type` values, `permission_check_status`, the circuit breaker's stream footprint,
  whether `safeguard_results` reach `stream_event`, the classifier's verdicts on `Bash`, the Git
  Bash lookup and error on Windows, the order of the login shell's rc and the CLI's environment.
- **Review focus (codex-o):** (1) no `ask` rule in an auto-mode settings file and no path back to
  one; (2) every request that reaches Finisher meets 7B, the guard and then a person by default;
  (3) the backstop kills exactly AM-4's stray set and never a classifier allow; (4) manual mode's
  argv and behaviour unchanged but for `Bash`, and the fake now fails a manual launch that drops
  its asks; (5) the residual text is exact and nowhere claims the guard covers auto-approved calls
  or `Bash`; (6) nothing still imports `cli/shell-tool.ts` or depends on `FIN_CALL` for Claude
  Code's shell.

**Acceptance:** the e2e scenario passes in both modes; a role without commands has no `Bash`; a
classifier allow is a recorded node and never a kill; a Windows host without Git Bash gets the
fix, not a broken session.

---

## 3. The 7E amendment (D2b)

### 3.1 Task 9R: keep, then undo the parts D2b changes

9R is built (`b41f869c`..`bb5dc41a`) and XCUT-6 is fixed on its branch (`9ec1131c`: integration,
with 7D landed, merged into it; `homeOverlapProblem` kept; no `TODO(7E Task 9R)` left). **Do not
rewrite it.** It lands on integration as built (its branch shares no file with AM-0 but
`TASKS.md`; the merge commit deletes its `.work/` handoff), then the new **Task 9S** (§3.3)
changes what D2b undoes. 9R's own TASKS.md line stays as built, with one added sentence:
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
| `code_mode_host`, `code_mode_interrupt` `off` ("code run outside Finisher's `shell`") | `off` kept; reason: the host binary is not shipped |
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
`thread/guardianReview`, `thread/shellCommand`, `command/exec/write|terminate|resize`.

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

*Added 2026-11-16 (owner decision D2b).* Owns `agent/codex/{launch,probe,probe-check,rpc}.ts`,
`scripts/gen-codex-protocol.mjs`, `agent/codex/generated/protocol.ts`, the Codex
launch/probe/protocol tests and `fake-codex`'s config, thread and policy code
(`crates/fin-agent-fakes/src/codex/*`, `tests/fake_codex*`).

1. **Modes:** `CodexLaunch.mode` from `agents.codex.guardian` (AM-1); thread params per AM-8;
   `threadResumeParams` carries the same three; the flags hash includes the mode.
2. **Features:** §3.2's `FEATURE_POLICY` values; `disabledFeatures` per role and mode; Decision 6's
   text amended (§5.9).
3. **The shell tool removed:** §3.1's table. `codexTools` returns `{commands, patches, webSearch}`.
4. **The sandbox proof** (probe, per pin, flags hash and OS; free and unsigned): on the probe's host
   instance, `command/exec` with the auto-mode `sandboxPolicy` (`workspaceWrite`, `networkAccess:
   false`) runs a fixed literal command that (a) writes a file in the probe workspace, (b) tries one
   outside it, (c) connects to a unix socket the probe listens on in its own tmp (the path `fin`
   uses for `FIN_SERVER`; the task picks the cheapest existing `fin` read command, else a fixed
   `sh` literal where the OS shell can connect). Expected: (a) ok, (b) refused, (c) ok. Recorded as
   `CodexProbe.codexSandbox: "ok" | "unavailable" | "blocksFin"`. `unavailable` (the sandbox does not
   start) → AM-8's fallback. `blocksFin` (commands could not reach Finisher) → `-c
   sandbox_workspace_write.writable_roots=[<socket dir>]` if that fixes (c) on re-run, else the
   fallback. `TODO(7E Task 0 / Task 20)`: confirm on a signed-in run that a model command meets the
   same sandbox.
5. **Probe and instance checks:** `checkThread` compares `approvalsReviewer`, `sandbox` and
   `approvalPolicy` per mode (a reviewer mismatch is AM-11's refusal with the fix);
   `checkConfig` requires each `role`/`reviewer` row as planned (`config/read` features);
   `REQUIREMENT_RULES` gains `autoReview` (§3.1); `allowedApprovalPolicies` and
   `allowedSandboxModes` admit the mode's values (already planned-driven).
6. **Protocol:** the generator's lists gain §3.2's notifications and `command/exec` (probe);
   regenerate; drift gate green.
7. **`fake-codex`** (§3.5 items 1–5, 8–11).

- [ ] **Step 1: Failing tests:** `agent-codex-launch.test.ts`: `argv_matches_decision_4` per mode
  (auto: no `--disable` of the shell, snapshot or guardian rows for a command role; manual:
  `--disable guardian_approval --disable guardian_reuse_parent_compaction`),
  `role_without_commands_disables_shell_and_snapshot`, `shell_snapshot_on_for_command_roles`,
  `every_feature_row_is_classified` (the four values), `no_dynamic_tools_declared`,
  `thread_params_per_mode` (AM-8), `resume_params_per_mode`,
  `fallback_when_codex_sandbox_unavailable`. `agent-codex-probe.test.ts`:
  `thread_answer_matches_plan` per mode, `reviewer_mismatch_refused` (a fake answering `user` for
  `auto_review` and the reverse), `auto_review_requirement_on_manual_refused`,
  `sandbox_proof_recorded` (ok / unavailable / blocksFin), `probe_command_exec_only_on_probe`
  (a session instance cannot send it), `probe_is_free` (kept). `agent-codex-protocol.test.ts`:
  `ALLOWED_METHODS` golden, `PROBE_METHODS` golden, new notifications decode against the schema.
  Removed: `resume_refused_for_shell_role_without_pin_fact`, the dynamic-tools refusal tests.
  Mutants: the guardian rows disabled in auto; enabled in manual; `auto_review` sent in manual;
  `user` sent in auto; shell rows on for a role without commands; `shell_snapshot` disabled for a
  command role; the sandbox proof skipped; `command/exec` allowed on a session.
- [ ] **Step 2: Implement.** **Step 3:** `rtk cargo test -p fin-agent-fakes`, gates, `FIN_REQUIRE_SERVER=1
  rtk pnpm test` → PASS. **Commit** `refactor(agent): Codex's own shell and the guardian by default
  (owner, 2026-11-16)`.

**Acceptance:** each mode's argv, thread parameters and probe checks match AM-8/AM-9/AM-10; no
dynamic tool is declared; the probe records the sandbox proof per host.

### 3.4 Tasks 10–14, re-planned

**Task 10 (session): changed.** Built on 9S. It resumes the paused WIP on `sp7e2-t10`
(`a6e186dc`, written before the 2026-11-14 amendment): merge integration (9R, AM-0 and 9S landed)
into it first; its `codex/home.ts` is obsolete under 9R (the user's own home) and its
`server-requests.ts` follows §3.2's request table. Changes to its Step 1:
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
  `by: harness`, no kill), `non_safe_command_without_request_in_manual_kills`.
- **`interrupt_order`:** no Finisher shell call to kill; the native command in flight is Codex's
  (ended by `turn/interrupt`; then stdin's end, then the group kill). New
  `interrupt_kills_native_command_group` (the fake's command child in its own process group is gone
  after the group kill in `direct` and `launcher`; under `direct` a child that `setsid`s is found by
  the orphan sweep: `native_command_orphan_swept`).
- Dropped: `resume_refused_for_shell_role_without_pin_fact`, `shell_free_role_resumes_without_pin_fact`.
- Mutants added: a command item killed as unexpected; guardian review dropped; the fileChange
  backstop applied in auto mode; a known-safe command killed in manual mode.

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
*Files:* `apps/finisherd/src/agent/codex/{map.ts, session.ts}` (call sites),
`apps/finisherd/test/agent-codex-commands.test.ts`, `fake-codex` (§3.5 items 6, 11), `TASKS.md`.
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
  `command_cannot_answer_approval` (AM-16: a command that reads `local.key` and answers its own
  approval is refused).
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
Windows sandbox under `workspace-write` (`allowedWindowsSandboxImplementations`); Task 16's escape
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
`finalAsk` (every one is a person's card unless a `deny`/managed rule refuses it or an `allow` rule
lifts it), declines `humanCommand`, elicitations, user input and the legacy v1 approvals.
Commands on Codex's known-safe list run read-only with no request: accepted and recorded as
`approval` nodes `by: "harness"` (Q4(a), owner, 2026-11-18). Tests: Task 11's manual cases, Task
10's manual backstop and known-safe record, Task 18's manual e2e.

### 3.7 Cross-cutting effects of removing Finisher's `shell` (both CLIs)

| Area | Effect | Where handled |
|---|---|---|
| Attribution | `exact` → `inferred` for both CLIs' `fin` writes from commands; the window must open at the announcement (`tool_use`, `item/started`) | AM-5 (AM-0), Task 12N, Task 20 |
| Budgets | Finisher no longer caps a command's time or output; the guardian's own model turns and Claude Code's classifier calls may be outside the reported usage | Task 12N (limits), Task 13 (`guardian_usage_charged_if_reported`), R4 |
| Sandboxing | commands run inside the CLI process's sandbox with its grant on the CLI's home (`direct` while `READY` is empty); Codex's also inside its own sandbox (`workspace-write`, network off); `unconfined: "cli"` no longer means a confined shell | AM-7, AM-8, AM-13, Task 9S sandbox proof, residual (R1) |
| Environment | the user's shell rc exports reach commands (Codex's `shell_snapshot`; Claude Code's login shell) | AM-15; trade-off 12; Task 12N, Task 20 |
| `fin` reachability | Codex's sandbox may block the `FIN_SERVER` socket | Task 9S item 4 (`blocksFin`) |
| Self-approval | a command can read `<server-data>/auth/local.key` while `READY` is empty | AM-16, Task AM-Q6 |
| Windows | Claude Code's `Bash` needs Git Bash, which cannot start in an AppContainer | AM-14, R6 |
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
`shell_environment_policy.set` apply in.

---

## 4. Task AM-Q6 (new): no approval answers from an agent's process — tier: opus — on integration, in parallel with AM-0

*Added 2026-11-18 (owner, Q6(b); AM-16).* While `READY` is empty an agent command (Codex's, or
Claude Code's `Bash`, both the CLI's children) can read `<server-data>/auth/local.key` and connect
to the server as `fin` would; nothing then stops it answering its own approvals (AGENT-1). This task
refuses approval answers and human-only RPCs from such a process, by its OS identity rather than its
key.

**Files:** Create `crates/fin-node/src/peer.rs` (the peer process of a Unix socket:
`getsockopt(SO_PEERCRED)` on Linux, `getsockopt(SOL_LOCAL, LOCAL_PEERPID)` on macOS; a process's
parent and start time: `/proc/<pid>/stat` on Linux, `proc_pidinfo(PROC_PIDTBSDINFO)` on macOS,
`CreateToolhelp32Snapshot` and `GetProcessTimes` on Windows; no new crate dependency) and its
`lib.rs` line and Node binding; `apps/finisherd/src/transport.ts` (a Unix connection gets
`ConnectionPeer {pid}` as the pipe's does in `pipe.ts`; if Effect's `NodeSocketServer` does not
expose the accepted socket's fd, the task wraps a plain `net.Server` the way `pipe.ts` wraps the
native listener); a new `apps/finisherd/src/agent/cli-lineage.ts` (`agentProcessOf(pid) →
sessionId | undefined`); `apps/finisherd/src/agent/provider-pid.ts` (a read helper listing the live
records, pid and start time, across sessions; nothing else of it changes, and no other task edits
it before this lands); `apps/finisherd/src/chain/authorize.ts` and `chain/fixes.ts` (the refusal and
its fix text); tests `crates/fin-node/tests/peer.rs`, `apps/finisherd/test/agent-cli-lineage.test.ts`,
`apps/finisherd/test/chain.test.ts`, `transport.test.ts`, `pipe.test.ts`; spec §7.3 (one paragraph,
after AM-0's edits land), `TASKS.md` (AGENT-1's row and this task's line), `README.md` (one sentence
in the agents section, after AM-0's settings paragraph).

1. **Who the peer is.** Unix socket: the pid the kernel reports for the connecting end at accept
   time (a pid in a session's PID namespace is translated to `finisherd`'s namespace by the kernel).
   Pipe: the client pid `pipe_loop.rs` already reads (`Peer.pid`). A connection with no peer pid
   (TCP) is not covered (residual, item 6).
2. **Descends from a session's CLI.** Walk the peer's parents (≤ 64 steps) until a pid that matches
   a live `provider.pid` record **with its recorded start time** (the same rule as the orphan
   sweep), or pid 1, or a parent whose start time is later than its child's (a recycled pid: stop,
   not a match). A match names the session. On Linux, where the session runs in its own PID
   namespace, a peer whose `/proc/<pid>/ns/pid` is that session's also matches (it catches a
   daemon reparented out of the tree).
3. **The refusal.** In `authorize`, for a principal that is human (`principal.human`), a required
   human-only scope (`HUMAN_ONLY`, which covers `agent.approve` and so `agent.approval.answer`)
   with a peer that matches → `HUMAN_ONLY {tag, scope, reason: "agentProcess", session}` with the
   fix "this request came from a program an agent session started; answer it from the Finisher app
   or the server's console". Checked per request, not per connection (a session can start after
   the connection opened). An agent principal is unaffected (it is already refused human-only
   scopes).
4. **Cost.** At most one parent walk per human-only request; the result is cached per connection
   for the lifetime of the matched session's record.
5. **Order.** Independent of the CLI changes. Until 7D Task 20 lands, Claude Code's commands run
   through Finisher's `mcp__finisher__shell`, a child of `finisherd` rather than of the CLI, which
   this check does not match (it ends with Task 20). The fake-driven end-to-end cases belong to the
   lanes that add the shells: Task 20 (`bash_cannot_answer_approval`) and Task 12N
   (`command_cannot_answer_approval`).
6. **Residuals** (recorded in the spec's §7.3 paragraph): a daemon that double-forks out of the
   tree outside a PID namespace (`direct`, macOS, Windows) is not matched; connections over TCP carry
   no peer pid (the task lists which human principals can reach the server over TCP and whether any
   can be obtained from a file an agent can read; if so, a follow-up issue); `READY` (7C Task 16)
   stays the real fix.

- [ ] **Step 1: Failing tests.** `peer.rs`: `unix_peer_pid_is_the_client` (a child process
  connects; its pid is reported), `parent_and_start_time_read` (Linux, macOS; Windows in the
  Windows CI job). `agent-cli-lineage.test.ts` (a fake process table): `direct_child_matches`,
  `grandchild_matches`, `unrelated_process_does_not_match`, `recycled_pid_does_not_match` (a
  record whose start time differs), `parent_younger_than_child_stops_walk`,
  `ended_session_no_longer_matches`, `pid_namespace_match_linux`. `chain.test.ts`:
  `human_only_refused_for_agent_process` (`reason: agentProcess`, the session named),
  `human_only_allowed_for_other_process`, `non_human_only_unaffected`,
  `checked_per_request_not_per_connection`. `transport.test.ts`: `unix_connection_has_peer_pid`.
  An end-to-end test with a stand-in CLI (a test process recorded in a session's `provider.pid`)
  whose grandchild reads `local.key`, connects to the socket and calls `agent.approval.answer`:
  refused `HUMAN_ONLY {reason: agentProcess}`; the same call from the test process is answered.
  Mutants: the walk stopped after one step; the start-time check dropped; the check made per
  connection; the refusal applied to non-human-only tags; the Unix peer pid not attached.
- [ ] **Step 2: Implement.** **Step 3:** `rtk cargo test -p fin-node`, `rtk cargo clippy -p fin-node
  --all-targets -- -D warnings`, fin-node's `build:test`, `FIN_REQUIRE_SERVER=1 rtk pnpm test`,
  `rtk pnpm gates`, `rtk pnpm e2e` → PASS. **Commit** `feat(auth): refuse approval answers from an
  agent's own processes (owner, 2026-11-18)`. Review: codex-o.

**Acceptance:** a process started (directly or through any number of children) by a live session's
CLI cannot answer an approval or call a human-only RPC over the Unix socket or the pipe, on Linux,
macOS and Windows; a person's console and app are unaffected; the residuals are in the spec.

---

## 5. Spec and docs edits (draft wording)

Each block is marked with its owner decision; `§` numbers are the spec's. AM-0 writes §5.1–5.3 and
§5.6–5.8 and the README text of §5.10; Task 20 writes §5.4 and §5.10's Claude Code lines; Task 9S
writes §5.5 and §5.9; Task AM-Q6 writes its own §7.3 paragraph (§4 item 6).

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
>   2026-11-18, Q2(a); rule `harness.ask`; an `allow` rule or a remembered allow lifts it). Tool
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

### 5.3 Spec §8.6.4, new trade-offs 11 and 12 (after 10; and their §22 rows)
> 11. **Classifier-approved calls bypass the guard** (owner, 2026-11-16: "classifier-approved calls
>    bypass the guard"). In auto mode Claude Code's classifier, its read-only allowlist and its
>    in-cwd edit shortcut, and Codex's guardian and its own sandbox, approve calls with no request
>    to Finisher, so the `cliHome` rule, Q3a's checks and tool rules never see them. A `Read` of
>    `~/.claude/.credentials.json`, a `Bash` or Codex command that prints it or `~/.codex/auth.json`,
>    or a read of `<server-data>` is stopped only by the CLI's own judgement and by an enforced
>    `agent` profile where `READY` names the OS (none yet, AGENT-1). Both CLIs' commands run as the
>    CLI process's children and so share its grant on the CLI's home (owner, 2026-11-18, Q1(b)).
>    Manual mode keeps the guard on every file tool call and a person on every command. Approval
>    answers from those commands are refused by their process (§7.3, owner, 2026-11-18, Q6(b)).
> 12. **The user's shell rc reaches agent commands** (owner, 2026-11-18, Q5(b)). Codex's
>    `shell_snapshot` is on, as in the plain CLI, and Claude Code's `Bash` runs a login shell with
>    the user's own `HOME`: whatever the user's shell startup files export (API tokens included)
>    is in every agent command's environment, past `shell_environment_policy` and §8.5's
>    allow-list. Only the session's own `FIN_*` keys are guaranteed to be the session's. To keep a
>    token from agents, do not export it from a shell startup file.

### 5.4 Spec §4.5 (Claude Code) — Task 20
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
> Git Bash: detection reports a missing one and sessions are refused with the fix.

In **The session settings file**: "…`ask: [...]`…" → "*in manual mode* `ask: [...]`"; the sentence
"**Every call of every enabled tool is routed to the runtime by `ask` rules**" gains "*(manual mode;
amended owner, 2026-11-16)*". In **The capability probe**: "`permissionMode: "default"`" →
"`permissionMode` equal to the launch's (`auto` or `default`; an unsigned probe that cannot show
`auto` is completed by the first instance)". In **The backstop** sentence: replace by a pointer to
§7.4's amended backstop. **Windows: the brokered shell**: prefix "*Superseded (owner, 2026-11-18,
Q1(b)): Claude Code uses its own `Bash` on every OS; the brokered shell and `cli/shell-tool.ts` are
removed. Kept below as the 7D record.*"

### 5.5 Spec §4.6 (Codex), the "Amended 2026-11-14" bullet's *Kept* list — Task 9S
Replace "Finisher's `shell` with Codex's own shell tools off, `approvalsReviewer: "user"`" by:
> *(amended, owner, 2026-11-16, D2b)* Codex's own shell (`shell_tool`, `unified_exec` and
> `shell_snapshot` for roles that run commands; owner, 2026-11-18, Q5(b)), with its own sandbox
> (`workspace-write`, network off; `danger-full-access` + `untrusted` where the probe finds it
> cannot start) and, by default (`agents.codex.guardian`), the guardian (`approvalsReviewer:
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
>   Bash. Finisher's own `shell` (`mcp__finisher__shell`, Codex's dynamic `shell`) is gone.

O8: append "*Superseded by the owner decisions of 2026-11-16 (D2b, Codex) and 2026-11-18 (Q1(b),
Claude Code): each CLI's own shell replaces Finisher's.*"

### 5.7 Spec §8.5 and §12.3 — AM-0
§8.5, the `FIN_CALL` clause: "…the brokered shell)" → "…; *amended 2026-11-18:* neither CLI's
commands get one, since both use the CLI's own shell, owner, 2026-11-16 and 2026-11-18)"; and add
after the allow-list: "*Trade-off (owner, 2026-11-18, Q5(b)):* the user's shell rc exports reach
both CLIs' commands (§8.6.4 trade-off 12)." §12.3 add: "Both CLIs' commands (owner, 2026-11-16
and 2026-11-18) are attributed by inference: a window per call from its announcement (Claude
Code's `Bash` `tool_use`, Codex's `item/started`) to its result."

### 5.8 Spec §7.3 — AM-0 (and AM-Q6's paragraph after it)
AM-0: "A `provider` card opened by rule `harness.ask` (a CLI request no rule decided) is answered
like any other; a remembered allow made from it names the tool and its input as 7B's do." AM-Q6
then adds: "*Owner, 2026-11-18 (Q6(b)):* an approval answer or a human-only call whose connection's
peer process descends from a live session's CLI process is refused `HUMAN_ONLY {reason:
agentProcess}`, whatever key it presents (Unix socket peer credentials, the pipe's client pid).
Residuals: a daemon that leaves the process tree outside a PID namespace; TCP connections."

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

### 5.10 README — AM-0 (settings, trade-offs) and Task 20 (Claude Code lines)
> `agents.claudeCode.autoMode` (default `true`): Claude Code runs in its own auto mode; its
> classifier decides most tool calls and Finisher asks you about the ones it escalates. Set it to
> `false` for manual mode: Finisher asks you about every call. `agents.codex.guardian` (default
> `true`): Codex's guardian reviews what Codex's sandbox does not allow; `false` sends every
> command and patch approval to you (Codex's own short list of read-only commands still runs
> unasked, and is recorded). In auto mode a call the CLI approves itself is not checked by
> Finisher (owner decision 2026-11-16). If auto mode is not available for your sign-in, plan or
> model, sessions are refused until you turn the setting off.
>
> **Agents' commands see your shell's exports.** Both CLIs run commands with their own shell,
> which reads your shell startup files (`.bashrc`, `.zshrc`, `.profile` and the like): anything
> you export there, tokens included, is visible to every command an agent runs. Do not export
> secrets you would not give an agent from those files.

Task 20 adds to the Claude Code section: "On Windows, Claude Code's shell needs Git for Windows
(Git Bash); `finisherd agent providers` says when it is missing, and sessions are refused until it
is installed or `CLAUDE_CODE_GIT_BASH_PATH` is set for the server."

---

## 6. Audit rows (new status text, `TASKS.md` "Readiness audit 2026-11-16: backlog") — AM-0

- **D2:** "Partly settled (2026-11-16) … **Decided 2026-11-16 (D2a/D2b): owner chose classifier
  auto modes**: Claude Code `--permission-mode auto` and Codex `auto_review` by default; calls the
  CLI approves itself bypass Finisher's permission check by design (accepted residual, spec §8.6.4
  trade-off 11); Finisher decides escalations and every call in manual mode. **Decided 2026-11-18**
  (Q1–Q6): both CLIs use their own shell; an unmatched escalation asks a person; unavailable auto
  mode is refused; Codex's known-safe commands are recorded; the user's rc exports reach commands
  (trade-off 12); approval answers from an agent's processes are refused (AM-Q6). Still open:
  whether 'enforced, Unix sockets exposed' counts as confined."
- **AGENT-1:** "**decided 2026-11-16: owner chose classifier auto modes.** In auto mode reads are
  the CLI's to decide (Claude Code's read-only allowlist, Codex's sandbox), so an allow-list `ask`
  for reads cannot apply there: accepted residual (spec §8.6.4 trade-off 11). In manual mode every
  call asks a person (AM-0, `fixed-by <sha>` when it lands). `local.key` self-approval: AM-Q6
  (owner, 2026-11-18, Q6(b)), `fixed-by <sha>` when it lands. Open: `READY` per OS (7C Task 16)."
- **AGENT-2:** "**decided 2026-11-16: owner chose classifier auto modes.** The guard is a layer for
  calls that reach Finisher (escalations, manual mode); 'owner, 2026-11-16: classifier-approved calls
  bypass the guard' is the accepted residual and the guard's end condition (its threat model is
  frozen to requests `decideProviderRequest` sees). The named residuals and the Windows 0.4 s bar
  stay follow-ups for those requests."
- **AGENT-3:** "open, **changed 2026-11-16/2026-11-18 (owner chose classifier auto modes; both CLIs
  use their own shell)**: Codex's commands and Claude Code's `Bash` are the CLI process's children,
  so the shell's confinement is the CLI process's and its grant; the fix's 'keep asking for shell
  commands' holds only for requests that reach Finisher. Owner unchanged (7C Task 16)."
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
  guard does not parse it. Trade-off 11; long-term fix `READY` (7C Task 16).
- **R2** Unstable shapes: Codex marks the guardian notifications `[UNSTABLE]`; the mapper treats a
  decode failure as a notice, and each re-pin re-checks them.
- **R3** Facts only a signed-in run can settle (§2.3 docs list, §3.8); the fakes encode the most
  restrictive reading and mark each `TODO(7D Task 18)` / `TODO(7E Task 0)`.
- **R4** Guardian and classifier tokens may not reach Finisher's budget (Codex's guardian sub-thread;
  Claude Code's classifier call); budgets may under-count in auto mode.
- **R5** Codex's sandbox may block `fin`'s socket; the probe's sandbox proof decides the
  writable-roots fix or the fallback per host.
- **R6** Windows: Git Bash cannot start in an AppContainer (arch §27.6). Today the Windows CLI runs
  `direct`, so Claude Code's `Bash` works; when 7C Task 16 confines it, the Windows `agent` profile
  must let Git Bash run (or the CLI stays outside the AppContainer), or Claude Code loses its shell
  there. 7C Task 16's TASKS.md line gets this note from Task 20.
- **R7** The rc exports (trade-off 12) may carry a variable that changes `fin`'s behaviour or
  target (`FIN_*`); Task 12N and Task 20 test that the session's keys win, and a pin where they do
  not is refused.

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
| AM-Q6 | — | opus |
| 7D Task 20 | AM-0 | opus |
| 7E Task 9S | 9R landed, AM-0 | opus |
| 7E Task 10 | 9S (and the `sp7e2-t10` WIP merged forward) | opus |
| 7E Task 11 | 10 | opus |
| 7E Task 12N | 11 (both edit `codex/permissions.ts`'s callers and `codex/map.ts`) | opus |
| 7E Task 13 | 10–12N | opus |
| 7E Task 14 | 13 | opus |
| 7E Tasks 15–20 | as planned, with §3.4's changes; Task 18's e2e after 7D Task 20 (both modes) | as planned |

**File ownership** (no two tasks running at the same time edit the same file):
- **AM-0:** `agent/settings.ts`, `agent/permissions.ts`, `agent/provider-requests.ts`,
  `agent/journal.ts`, `agent/cli/attribution.ts`, `agent/runtime-engine.ts`,
  `packages/contracts/src/agent-events.ts`, `README.md` (settings and trade-offs), spec §7.1, §7.3,
  §7.4, §8.5, §8.6.2, §8.6.4, §8.6.5, §12.3, §22, the audit rows in `TASKS.md`.
- **AM-Q6:** `crates/fin-node/src/{peer.rs, lib.rs}` and its binding, `transport.ts`,
  `chain/{authorize,fixes}.ts`, `agent/cli-lineage.ts`, `agent/provider-pid.ts` (a read helper),
  their tests; its docs (spec §7.3 paragraph, README sentence, AGENT-1 row) after AM-0 lands.
- **Lane A, 7D Task 20:** `agent/claude/*`, `agent/cli/shell-tool.ts` (deleted), one line of
  `agent/permissions.ts` (after AM-0), `test/agent-claude-*`, `crates/fin-agent-fakes/src/claude/*`
  and `tests/fake_claude*`, `scripts/e2e/claude*`, `README.md`'s Claude Code section, spec §4.5,
  §28, arch §27.6, plan 7D, the 7D section of `TASKS.md`.
- **Lane B, 9S → 10 → 11 → 12N → 13 → 14:** `agent/codex/*`, `agent/wiring.ts`,
  `agent/cli/instances.ts` (Task 10's WIP edits), `test/agent-codex-*`,
  `crates/fin-agent-fakes/src/codex/*` and `tests/fake_codex*`, `scripts/gen-codex-protocol.mjs`,
  spec §4.6, plan 7E, the 7E section of `TASKS.md`.
- Shared crate files: `crates/fin-agent-fakes/src/lib.rs` and its `Cargo.toml`: neither lane needs
  them (new modules are declared in `claude.rs` / `codex.rs`); if one does, Lane A owns them and B
  rebases. `crates/fin-node/src/lib.rs` is AM-Q6's alone. `TASKS.md`: each task edits only its own
  section's lines; a conflict there is resolved by keeping both.

**Parallel lanes on two Linux machines** (each machine runs one full suite at a time, one cargo
target dir per worktree; worktrees and target dirs removed after each merge):

| Phase | Machine 1 | Machine 2 | Safe because |
|---|---|---|---|
| 1 | AM-0 (on integration) | AM-Q6 code (on integration); then land 9R (a merge) | AM-0 and AM-Q6 share no code file; 9R touches only `agent/codex/*`, `session-dirs.ts`, the Codex tests and `TASKS.md`'s 7E lines |
| 2 | 7D Task 20 (Lane A) | 7E Task 9S (Lane B), after AM-0 and 9R land; AM-Q6's docs commit rebased on AM-0 and landed first | the lanes share no file; AM-Q6's docs are text-only after AM-0's |
| 3 | after Task 20 lands: free for Lane B's reviews, or 7D Task 18's signed-in checks | 7E Tasks 10 → 11 → 12N → 13 → 14, in order | Lane B is sequential inside (each task edits the previous one's files) |
| 4 | 7E Tasks 15–18 split per plan 7E (15 needs a Windows host) | — | as plan 7E |

AM-Q6 proves its check with a stand-in process tree; the cases through the fakes live in the
lanes' own test files once AM-Q6 has landed: Task 20's `bash_cannot_answer_approval`
(`agent-claude-shell.test.ts`) and Task 12N's `command_cannot_answer_approval`
(`agent-codex-commands.test.ts`).

**Counts:** new tasks 5 (AM-0, AM-Q6, 7D Task 20, 7E Task 9S, 7E Task 12N); dropped 1 (7E Task
12); superseded 1 (7D Task 13, the Windows brokered shell); changed: 7E Tasks 10, 11, 13, 14 (and
15–18, 20 in small ways).
