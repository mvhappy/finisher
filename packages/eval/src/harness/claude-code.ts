// The `claude` variant (plan 7H Task 9; owner decision 1): Claude Code on the owner's own plan
// sign-in, in the CLI's own home (plan 7D Task 19: `CLAUDE_CONFIG_DIR` from the runner's
// environment, else `~/.claude`). It spends no money and only sessions of the owner's plan, so
// every piece of it sits behind the subscription guard (`guard.ts`, Decision 17):
//
// - **Turned on for the eval server only** (Decision 13): `agents.claudeCode.enabled` in that
//   server's own `settings.json` (`server.ts` `evalSettings`), never in the owner's. Nothing else
//   of the CLI's settings is set: its auto mode stays on (unattended, the classifier decides what
//   the eval role's rules leave open) and `chargePlanMoney` off, so a plan sign-in's sessions
//   record `costBasis: subscription` (7D Decision 15).
// - **The model** is `default` (the CLI's own pick for the plan) unless the run names one
//   (`--cli claude:<model>`, or `--model <model>`); the variant is `claudeCode:<model>`.
// - **The sign-in check** reads `agent.providers`' Claude Code line (7D's `ProviderInfo`): only
//   `authMethod: "claude.ai"` (a Pro or Max plan) runs; `console` (an API key's organisation),
//   `other`, signed out or not installed are refused `EVAL_NOT_SUBSCRIPTION` before anything is
//   counted (`guard.ts` `checkSignIn`, `PLAN_SIGN_INS`).
// - **Plan limits** come from the CLI two ways, both mapped by 7D's adapter
//   (`apps/finisherd/src/agent/claude/map.ts`) and read by `fin-eval` (`process.rs`
//   `PLAN_LIMIT_CODES`, `PLAN_LIMIT_NOTICE`): a turn the API refused with 429 fails
//   `PROVIDER_RATE_LIMITED`, and a `rate_limit_event` whose status is not `allowed*` is a
//   `notice {rateLimit}` that `record.ts` keeps by name. Either marks the session `planLimit`,
//   scored infra, and the guard stops the CLI (`stopped: planLimit`).
// - **A real CLI binary** runs only on a server the run started with this CLI in its permit
//   (`server.ts` `checkCliSwitches`): `run.ts` gives it only for the CLIs `--cli` named, and only
//   after the guard's checks (the environment scrubbed, the variant's cost known). Tests point
//   `path` at a `fake-claude` install (its `fake-claude.json` beside it), which needs no permit.
import { isAbsolute } from "node:path";
import type { Harness } from "../drive.ts";

/** The harness name 7D's adapter answers to (`Harness` in contracts `agent-events.ts`). */
export const CLAUDE_CODE = "claudeCode";

/** The model a run uses unless it names one: the CLI's own default for the signed-in plan. */
export const DEFAULT_MODEL = "default";

/** What `--model` may name: a CLI alias (`default`, `sonnet`, …) or a model id; the server checks it is offered. */
const MODEL = /^[A-Za-z0-9][A-Za-z0-9._\-[\]]{0,79}$/;

export interface ClaudeCodeOptions {
  /** The model (`default` when absent). */
  readonly model?: string;
  /** The CLI binary (`agents.claudeCode.path`, an absolute path); absent: `claude` on the server's `PATH`. */
  readonly path?: string;
}

/** `claude[:<model>]` → cli `claude`, variant `claudeCode:<model>`. */
export function claudeCodeHarness(o: ClaudeCodeOptions = {}): Harness {
  const model = o.model ?? DEFAULT_MODEL;
  if (!MODEL.test(model)) throw new Error(`--cli claude: ${JSON.stringify(model)} is not a model name`);
  if (o.path !== undefined && !isAbsolute(o.path)) throw new Error(`--claude-path must be absolute, not ${o.path}`);
  return {
    cli: "claude",
    variant: `${CLAUDE_CODE}:${model}`,
    harness: CLAUDE_CODE,
    agents: () => ({ claudeCode: { enabled: true, ...(o.path === undefined ? {} : { path: o.path }) } }),
    startFields: () => ({ harness: CLAUDE_CODE, model }),
  };
}
