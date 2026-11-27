// The `codex` variant (plan 7H Task 10; owner decision 1): the Codex Finisher bundles (7E
// Decision 1: there is no `agents.codex.path`), on the owner's own ChatGPT plan sign-in in the
// CLI's own home (`~/.codex`, or `CODEX_HOME` in the runner's environment). It spends no money and
// only sessions of the owner's plan, so every piece of it sits behind the subscription guard
// (`guard.ts`, Decision 17):
//
// - **Turned on for the eval server only** (Decision 13): `agents.codex.enabled` in that server's
//   own `settings.json` (`server.ts` `evalSettings`), never in the owner's. Nothing else is set:
//   auto mode (the guardian) stays on and `chargePlanMoney` off, so a ChatGPT plan's sessions
//   record `costBasis: subscription` (7E Decision 11).
// - **The model is named** (`--cli codex:<model>`, or `--model <model>`): an id (or entry id) of
//   the bundled app-server's `model/list`, sent as is; the server checks the account is offered it
//   once it has the list (`MODEL_UNKNOWN`, an infra refusal at start). The variant is
//   `codex:<model>`. *Deviation from the plan's "default unless named" (judge ruling, Task 10):*
//   every eval run is the first on fresh server data, where the planner knows no `model/list` yet
//   (the probe and the instance that record it run only once a session opens), so an unnamed
//   model is refused `MODEL_UNKNOWN {reason: noDefault}`; a bare `--cli codex` and `codex:default`
//   are refused at usage time instead, before anything starts or is counted. A pinned name also
//   keeps runs comparable.
// - **The sign-in check** reads `agent.providers`' Codex line (7E's `ProviderInfo`): only
//   `authMethod: "chatgpt"` runs; `apiKey`, `amazonBedrock`, `gcp`, `other`, signed out or not
//   bundled are refused `EVAL_NOT_SUBSCRIPTION` before anything is counted (`guard.ts`
//   `checkSignIn`, `PLAN_SIGN_INS`), at preflight and again right before every start.
// - **An account change** (another ChatGPT account, still a plan) waits for a person: the server
//   refuses the next start `PROVIDER_ACCOUNT_CHANGED` (`drive.ts` `START_INFRA_CODES`), the result
//   is infra and the guard stops the CLI (`accountChanged`), with no retry. The runner never
//   confirms an account (`agent.account.confirm` is a person's).
// - **Plan limits**: a turn Codex fails with `usageLimitExceeded` or `rateLimitExceeded` (or a
//   429) is `PROVIDER_RATE_LIMITED` (7E's `codex/map.ts`), which `fin-eval` reads as a plan limit
//   (`process.rs` `PLAN_LIMIT_CODES`): scored infra, and the guard stops the CLI (`planLimit`).
// - **The per-session limit is the token budget**: the runtime asks its budget gate once per
//   Codex turn (7E Decision 15), so `modelCallsPerRun` bounds turns, not model calls; the task's
//   tokens, clamped to `SESSION_LIMITS.tokens` (`guard.ts` `clampBudget`, which sets them when a
//   task names none), stop a session mid-turn, and the wall clock still applies. A budget stop is
//   the task's result, scored as it stands (Decision 9).
// - **A real Codex** runs only on a server the run started with Codex in its permit (`server.ts`
//   `checkCliSwitches`): `run.ts` gives it only when `--cli` named codex, after the guard's checks.
//   Tests give `fakeBin`, a `fake-codex` install (its `fake-codex.json` beside it), which the
//   server runs as `FIN_CODEX_BIN` on fin-node's test-hooks build (the only build that reads it)
//   and which needs no permit.
import { fileURLToPath } from "node:url";
import type { Harness } from "../drive.ts";
import { isFakeCodex } from "../server.ts";

/** The harness name 7E's adapter answers to (`Harness` in contracts `agent-events.ts`). */
export const CODEX = "codex";

/** Why a run must name the model (see the header). */
export const NEEDS_MODEL = "--cli codex needs a model (codex:<model> or --model <model>): a fresh eval server learns Codex's model/list only once a session has opened, so it has no default to pick";

/** What `--model` may name: a model id or entry id of `model/list`; the server checks it is offered. */
const MODEL = /^[A-Za-z0-9][A-Za-z0-9._\-[\]]{0,79}$/;

const TEST_BINARY = fileURLToPath(new URL("../../../fin-node/test/native/", import.meta.url));

export interface CodexOptions {
  /** The model: an id of `model/list` (required; `default` is not one). */
  readonly model: string | undefined;
  /** A `fake-codex` install to run in place of the bundled Codex (tests, CI); nothing else is taken. */
  readonly fakeBin?: string;
}

/** `codex:<model>` → cli `codex`, variant `codex:<model>`. */
export function codexHarness(o: CodexOptions): Harness {
  const model = o.model;
  if (model === undefined || model === "default") throw new Error(NEEDS_MODEL);
  if (!MODEL.test(model)) throw new Error(`--cli codex: ${JSON.stringify(model)} is not a model name`);
  const fake = o.fakeBin;
  if (fake !== undefined && !isFakeCodex(fake)) throw new Error(`--codex-bin must be a fake-codex install (an absolute path, its fake-codex.json beside it), not ${fake}: Finisher runs only the Codex it bundles`);
  return {
    cli: "codex",
    variant: `${CODEX}:${model}`,
    harness: CODEX,
    agents: () => ({ codex: { enabled: true } }),
    ...(fake === undefined ? {} : { serverEnv: () => ({ FIN_CODEX_BIN: fake, FIN_TEST_HOOKS: "1", FIN_NODE_BINARY_DIR: process.env.FIN_NODE_BINARY_DIR ?? TEST_BINARY }) }),
    startFields: () => ({ harness: CODEX, model }),
  };
}
