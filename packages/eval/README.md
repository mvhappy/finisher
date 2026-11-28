# @finisher/eval

The eval runner (sub-project 7H; spec 7 §14). Private; run it from the repository root as
`pnpm eval <command>`. It drives one agent session per task per CLI on an isolated eval server,
scores each session's final branch with `fin-eval` (`crates/fin-eval`), and writes a per-task
pass/fail report. Tasks, fixtures and how to write a task: `evals/README.md`.

The harness is lean on purpose (owner decision of 2026-11-17): the CLIs run on the owner's own
subscriptions, never on API money, a small set of tasks runs once per CLI, and the real validation
is the owner's manual testing (`docs/manual-testing/agent-editing-protocol.md`). There is no
statistical comparison and no verdict.

## Prerequisites

- `fin` and `fin-eval` built (`cargo build --release -p fin -p fin-eval`); the runner finds them
  under `target/` (or `CARGO_TARGET_DIR`).
- fin-node's test-hooks build for tasks that generate media in setup
  (`pnpm --filter @finisher/fin-node build:test`); without it a run is refused with
  `EVAL_NO_TEST_BUILD`.
- For a real CLI: Claude Code signed in on a plan, or the bundled Codex signed in with a ChatGPT
  plan (see "The guard").

## Commands

`pnpm eval help` prints the list. Every command takes `--root <checkout>` (default: this
repository), which is where `evals/tasks/` and `archive/evals/` are.

| command | what it does |
|---|---|
| `plan --cli <v> …` | prints the preflight (tasks × CLIs, skipped tasks with reasons, each sign-in check, the environment variables removed, the sessions this run may use against today's ledger); starts no session, takes no lock; exits 1 when a run would be refused |
| `run --cli <v> …` | prints the same, asks `Proceed? [y/N]` (with no terminal: `--yes`), then runs |
| `resume <runId> [--abandon-running]` | continues a run without re-running scored work, under the caps it started with; asks nothing |
| `report <runId> [--against <runId>]` | writes `summary.md` beside the run's `runs.jsonl` |
| `check [--task <id> …]` | proves tasks well-formed, solvable and discriminating (oracle and null solution on the fake harness); see `evals/README.md` |
| `fixtures fetch\|derive\|path <id>`, `fixtures font <entry>` | the fixture cache (`scripts/fixture-cache.mjs`); `font` downloads a font catalog entry's pinned files to `<cache>/fonts/<sha256>`, which the runner copies into the eval server's font cache before it starts (`fonts.ts`) |
| `clean <runId>` | stops a server the run left running and removes the server data kept outside `archive/` |

**Variants** (`--cli`, repeatable, each named once):

- `fake` (the oracle script) and `fake:null` (no edits): the server's scripted fake harness, zero cost.
- `local:<model>`: the built-in agent on the `local` preset, a model server on this machine
  (`--local-endpoint <url>`); zero cost.
- `claude` or `claude:<model>` (or `--cli claude --model <model>`): Claude Code on the owner's
  sign-in. `--claude-path <path>` names the binary (default `claude` on `PATH`; give it again to
  `resume`).
- `codex` or `codex:<model>` (or `--cli codex --model <model>`): the Codex Finisher bundles, on the
  owner's ChatGPT sign-in (`~/.codex`, or `CODEX_HOME`). The model is Codex's own default (its
  `model/list`'s `isDefault`; the variant `codex:default`) unless one is named (an id of that
  list); `codex:default` names no model, so name one to keep runs comparable across Codex
  updates. Its sessions are bounded by the token
  budget (Codex's turns are budget-checked once each). `--codex-bin <path>` runs a `fake-codex`
  install instead (tests and CI; nothing else is taken; give it again to `resume`).
- `openrouter`: refused (`EVAL_PAID_PROVIDER`).

**Options of `plan` and `run`:** `--only <task>` (repeatable), `--tasks <dir>` (default
`evals/tasks`), `--fin <path>` (a candidate `fin` build; see "Checking a `fin` change"),
`--max-sessions <n>`, `--max-day-sessions <n>`, `--allow-more-sessions`; `run` also `--run-id <id>`
(default a generated id; one that the ledger or any run folder already has is refused) and `--yes`.

**Not built:** `run --repeat <runId>` and `run --against <runId>` are refused ("not built yet").
`--against` belongs to `report`. Until `--repeat` exists, a repeat is a new run of the same
tasks: the report's "Ambiguous" section prints that command (`pnpm eval run --cli <cli> … --only
<task> …`, without the run's models or `--fin`: add them as the run had them), and
`pnpm eval report <new> --against <runId>` compares the two.

## The guard

The guard (`src/guard.ts`, `src/ledger.ts`) is the only spend control, since no money is spent.
It runs on `plan`, `run` and `resume` for every variant.

- **No paid variants.** OpenRouter, and the built-in agent on anything but the `local` preset,
  are refused (`EVAL_PAID_PROVIDER`). A CLI runs only on a plan sign-in as `agent.providers`
  reports it (`authMethod`: Claude Code `claude.ai`, Codex `chatgpt`). An API-key sign-in, a
  Console sign-in, signed out, or one the harness cannot classify is refused
  (`EVAL_NOT_SUBSCRIPTION`): it fails closed.
- **API-key variables are removed** from the runner and so from the eval server and every child
  (`ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `OPENAI_API_KEY`, `CODEX_API_KEY`,
  `OPENROUTER_API_KEY`, every `*_API_KEY`, `FIN_*_KEY`, the Bedrock and Vertex switches and
  similar; the list is `API_KEY_VARS` and `isApiKeyVar` in `src/server.ts`). The preflight lists
  the names, never the values.
- **Sign-in checked again right before each session** (`agent.providers {fresh: true}`), so a switch
  to an API key after the preflight is caught before the first turn. After each session a cost
  basis other than `subscription` stops the whole run, unless the session cost nothing (the fake
  or local harness at zero money, or no model call at all; `guard.ts` `costStop`).
- **Session caps.** `--max-sessions` per CLI per run: default and ceiling 20.
  `--max-day-sessions` per CLI per Europe/Berlin day across runs: default and ceiling 40.
  Anything above a ceiling needs `--allow-more-sessions` (recorded in `guard.json`). A session is
  counted in `archive/evals/ledger.json` **before** it starts, so a crash never under-counts;
  retries and abandoned sessions count. The ledger is keyed by run id and key, so resuming a key
  counts it once a day.
- **One run at a time.** A run holds `archive/evals/ledger.lock` (`EVAL_LEDGER_LOCKED` for a
  second run; a dead holder's lock is taken over once its server is gone). One session at a time.
- **Per-session limits.** Each task's budget is clamped to at most 600,000 tokens, 20 minutes and
  60 model calls, enforced by the server.
- **Stop rules** (per CLI): its first session ending infra stops it (the smoke test), as do two infra
  results in a row; a plan-limit message stops it (`planLimit`), as does a start the server
  refused for an account change waiting for a person (`accountChanged`; the runner never
  confirms an account); the caps stop it (`sessionCap`,
  `dayCap`). The reasons are in `guard.json`. Infra codes (provider auth, unavailable, protocol,
  exited, overloaded, an account change waiting for a person, a model the CLI does not offer,
  internal, a setup failure, a server crash) are not task failures: the result
  is `infra`, retried once as attempt 2 on a fresh project, then reported as infra.
- **No child sessions.** The eval server's managed rules deny `rpc:agent.session.start` for agent
  principals, so `fin agent spawn` is refused whatever the role; a child session the server still
  reports stops the run (`EVAL_CHILD_SESSION`).
- **Training and diagnostics are off** on the eval server (`FIN_TRAINING=off`,
  `FIN_DIAGNOSTICS=off`), every session carries the tag `trigger: eval`, and none writes to the
  agent-trace store.
- **Approval cards** that still open are answered per the task's `approvals` (`deny` by default)
  and counted; budget cards are always denied.

Residuals are in spec 7 §14.4.

## Where results go

Only under `archive/evals/` (git-ignored); nothing from a run is tracked.

```text
archive/evals/ledger.json, ledger.lock       the session ledger and the run lock (all runs)
archive/evals/<date>/<runId>/                 one run (<date> is Europe/Berlin)
  run.json            the plan: variants, tasks, the candidate fin and its BLAKE3
  attempts.jsonl      progress per key, synced before each step (resume reads it)
  runs.jsonl          one result per line: {key, cli, variant, task, attempt, score, record, reason?}
  guard.json          the caps the run ran under, the variables removed, any CLI the guard stopped
  summary.md          the report, once `report` has run
  keys/<cli>-<task>-<attempt>/    task.json, setup.json, project.json, snapshot.json, history.json,
                      layouts.json, record.json, score.json (and replays.json when
                      the task has a matchesReplay check)
  server/             the eval server's data (a link, when the path is too deep for a socket)
```

`runs.jsonl` is append-only and a key (`<cli>:<task>:<attempt>`) is written once. Reports and
results hold metrics, codes and hashes, never prompts or model output. The eval server's own data
(which holds session content) is removed once every key is scored, or by `pnpm eval clean <runId>`.

## Reading the report

`pnpm eval report <runId>` writes `summary.md`:

- **Totals:** per CLI, passed / failed / infra of the tasks, sessions used, model calls, tool calls,
  tokens, wall time.
- **Results:** one row per task × CLI. `Result` is `pass`, `FAIL` or `infra` (with `(try 2)` when
  a retry decided it), then word keep F1 (`—` unless the task has a reference), model and tool
  calls, `fin` errors by code, retries (the same `fin` command right after a failed one), undos,
  tokens, wall time and the stop reason.
- **Failures:** per failed task, the task's `catches` line and each failed check with its reason.
- **Ambiguous:** results to repeat before believing them: infra after its retry, a stop by
  a per-session cap (budget), or (with `--against`) a result that differs from the earlier run's. It prints the
  `pnpm eval run … --only …` command that runs them again (see the note on `--repeat` above).
- **Skipped:** tasks that did not run, with why (`needs <need>`, `fixture <id>`).

A skipped task is never a failure. A budget stop is scored as it stands.

### Comparing with an earlier run

`pnpm eval report <runId> --against <earlierRunId>` adds an "Earlier" column and marks a pass that
became a fail `broke` and the reverse `fixed`. It compares the same task on the same CLI; nothing
statistical is computed, so a single flip on a model-driven task can be noise: repeat before
believing it.

### Checking a `fin` change

`--fin <path>` runs a candidate `fin` build; its BLAKE3 is recorded in `run.json` and the variant
gains `+fin=<hash>`. Because `report --against` matches results by task and CLI, a run with the
candidate can be compared with the run before it:

```sh
pnpm eval run --cli claude --fin <path> --yes     # note the new run id
pnpm eval report <newRunId> --against <runId>
```

## Layout

`src/cli.ts` (commands), `run.ts` (plan, run, resume, clean), `drive.ts` (the lifecycle of a key),
`setup.ts` (project, fixtures and setup lines), `server.ts` (the eval server), `guard.ts` and
`ledger.ts` (the guard), `record.ts` (the read-only `control.db` read), `results.ts` and
`report.ts`, `check.ts`, `fixtures.ts`, `fonts.ts` (task fonts), `harness/{fake,local,claude-code}.ts`. The generated model
types are `src/generated/eval-types.ts` (`pnpm --filter @finisher/eval generate`), checked for
drift by the gates.
