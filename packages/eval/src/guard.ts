// The subscription guard (plan 7H Decision 17; Task 8): the runner's only spend control, since a
// run spends no money. It refuses what could bill an API, caps the sessions a run and a day use of
// the owner's plans, and stops a CLI that is failing or limited.
//
// - **Variants.** OpenRouter, or the built-in agent on anything but the local preset, is refused
//   (`EVAL_PAID_PROVIDER`). A CLI (Claude Code, Codex) runs only on a plan sign-in, read from
//   `agent.providers`' `authMethod` (agreed with the agent runtime, 2026-11-18): Claude Code's
//   `claude.ai`, Codex's `chatgpt`. Anything else (`console`, `apiKey`, `amazonBedrock`, no value,
//   a value not known here, signed out) is refused (`EVAL_NOT_SUBSCRIPTION`): fail closed.
// - **The environment.** API-key variables are removed from the runner (so from the eval server,
//   `fin`, `fin-eval` and every other child) and from the server's own environment
//   (`server.ts`): a CLI that sees one may bill the API instead of the plan. Names are listed,
//   never values.
// - **Caps** (`ledger.ts`): `--max-sessions` per CLI per run (default and ceiling 20; more needs
//   `--allow-more-sessions`, recorded in `guard.json`), `--max-day-sessions` per CLI per
//   Europe/Berlin day across runs (default and ceiling 40; more needs `--allow-more-sessions`
//   too). Each task's budget is clamped to `SESSION_LIMITS`, which the server enforces.
// - **Before each session**: a CLI's sign-in, read on the run's own server right before the start
//   (`drive.ts`), must still be a plan's (a sign-in can change after preflight); otherwise that
//   CLI stops before anything starts or is counted.
// - **After each session**: a cost basis other than a plan's (`subscription`) or free (the fake,
//   the local preset, no model use) stops the run; a plan limit stops that CLI (`planLimit`), as
//   does a start the server refused for an account change waiting for a person (`accountChanged`);
//   its first session ending infra, or two infra results in a row, stop that CLI. A resume applies
//   the cost check and the infra rules to the run's results so far before it starts anything.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import type { GuardVerdict, RunGuard, SessionContext } from "./drive.ts";
import type { RunRecord, TaskBudget } from "./generated/eval-types.ts";
import { acquireLock, countSession, counted, dayCount, deadRunServer, type HeldLock, readLedger, readLockHolder, runCount } from "./ledger.ts";
import type { ResultEntry } from "./results.ts";
import { attachServer, berlinDate, stopServer } from "./server.ts";

export type GuardCode = "EVAL_PAID_PROVIDER" | "EVAL_NOT_SUBSCRIPTION" | "EVAL_SESSION_CAP" | "EVAL_NEEDS_YES" | "EVAL_CHILD_SESSION";

export class GuardError extends Error {
  readonly code: GuardCode;
  constructor(code: GuardCode, message: string) {
    super(message);
    this.name = "GuardError";
    this.code = code;
  }
}

// ---- the environment (`server.ts` holds the list, so the server's own start scrubs it too) ----

export { API_KEY_VARS, isApiKeyVar, scrubEnv, withoutApiKeys } from "./server.ts";

// ---- variants and sign-ins -------------------------------------------------------------------

/** What the guard reads of a harness (`drive.ts` `Harness`). */
export interface GuardedHarness {
  readonly cli: string;
  readonly variant: string;
  readonly harness: string;
  startFields(task: never): { readonly harness: string; readonly provider?: string; readonly model?: string };
}

/**
 * What the guard reads of one entry of `agent.providers`' `providers` (contracts `ProviderInfo`,
 * `packages/contracts/src/agent.ts`; this private package takes no dependency on it).
 */
export interface ProviderInfo {
  readonly harness: string;
  readonly detected: boolean;
  readonly signedIn?: boolean | null;
  readonly authMethod?: string;
  readonly planType?: string;
  readonly accountHash?: string;
}

/** The harnesses that run on the owner's plans: each needs a plan sign-in. */
export const PLAN_SIGN_INS: Readonly<Record<string, readonly string[]>> = { claudeCode: ["claude.ai"], codex: ["chatgpt"] };

export const needsSignIn = (harness: string): boolean => Object.hasOwn(PLAN_SIGN_INS, harness);

/** Throws `EVAL_PAID_PROVIDER` for a variant that would bill an API: OpenRouter, or the built-in agent off the local preset. */
export function checkVariant(h: GuardedHarness, fields: { readonly harness: string; readonly provider?: string }): void {
  if (fields.provider === "openrouter") throw new GuardError("EVAL_PAID_PROVIDER", `--cli ${h.cli}: OpenRouter bills per token; eval runs only on the CLIs' plans, the fake harness and the local preset`);
  if (fields.harness === "builtin" && fields.provider !== "local") throw new GuardError("EVAL_PAID_PROVIDER", `--cli ${h.cli}: the built-in agent runs only on the local preset here, not ${fields.provider ?? "the default provider"}`);
  if (fields.harness !== "builtin" && fields.harness !== "fake" && !needsSignIn(fields.harness)) throw new GuardError("EVAL_PAID_PROVIDER", `--cli ${h.cli}: harness ${fields.harness} is not one the guard knows the cost of`);
}

/** The sign-in check of one harness: what preflight prints, and whether it may run. */
export interface SignInCheck {
  readonly harness: string;
  readonly ok: boolean;
  readonly authMethod?: string;
  readonly planType?: string;
  readonly accountHash?: string;
  /** Why it is refused (`EVAL_NOT_SUBSCRIPTION`). */
  readonly reason?: string;
  /** Why the CLI was not asked (another refusal stops the run first): not ok, and no refusal of its own. */
  readonly notChecked?: string;
}

const WORD = /^[A-Za-z0-9][A-Za-z0-9_.-]{0,31}$/;
/** A value from the report as preflight may print it: a short word, else `other`. Never an account label. */
const word = (s: string | undefined): string | undefined => (s === undefined ? undefined : WORD.test(s) ? s : "other");

/** Whether `harness` is signed in with a plan sign-in, by `agent.providers`' report. */
export function checkSignIn(harness: string, providers: readonly ProviderInfo[]): SignInCheck {
  const p = providers.find((x) => x.harness === harness);
  const facts = {
    ...(word(p?.authMethod) === undefined ? {} : { authMethod: word(p?.authMethod)! }),
    ...(word(p?.planType) === undefined ? {} : { planType: word(p?.planType)! }),
    ...(p?.accountHash !== undefined && /^[0-9a-f]{8}$/.test(p.accountHash) ? { accountHash: p.accountHash } : {}),
  };
  const refuse = (reason: string): SignInCheck => ({ harness, ok: false, ...facts, reason });
  if (!needsSignIn(harness)) return refuse(`${harness} has no plan sign-in the guard knows`);
  if (p === undefined) return refuse(`agent.providers does not report ${harness}`);
  if (!p.detected) return refuse(`${harness} is not installed`);
  if (p.signedIn !== true) return refuse(`${harness} is not signed in`);
  if (p.authMethod === undefined) return refuse(`${harness} does not say how it is signed in`);
  if (!PLAN_SIGN_INS[harness]!.includes(p.authMethod)) return refuse(`${harness} is signed in with ${facts.authMethod}, not a plan (${PLAN_SIGN_INS[harness]!.join(", ")})`);
  return { harness, ok: true, ...facts };
}

// ---- per-session limits ----------------------------------------------------------------------

/** The most one eval session may use (Decision 17), whatever its task asks. */
export const SESSION_LIMITS = { tokens: 600_000, wallMs: 20 * 60_000, modelCallsPerRun: 60 } as const;

/** `budget` with each of `SESSION_LIMITS` at most its limit (and set to it when the task names none). */
export function clampBudget(budget: TaskBudget): TaskBudget {
  const out: TaskBudget = { ...budget };
  for (const k of Object.keys(SESSION_LIMITS) as Array<keyof typeof SESSION_LIMITS>) {
    const v = budget[k];
    out[k] = v === undefined || v === null ? SESSION_LIMITS[k] : Math.min(v, SESSION_LIMITS[k]);
  }
  return out;
}

// ---- session caps ----------------------------------------------------------------------------

export const MAX_SESSIONS = 20;
export const MAX_DAY_SESSIONS = 40;

export interface Caps {
  readonly maxSessions: number;
  readonly maxDaySessions: number;
  readonly allowMoreSessions: boolean;
}

/** The caps a run asks for: `--max-sessions` above 20, or `--max-day-sessions` above 40, needs `--allow-more-sessions` (`EVAL_SESSION_CAP`). */
export function capsOf(o: { maxSessions?: number | undefined; maxDaySessions?: number | undefined; allowMoreSessions?: boolean | undefined }): Caps {
  const maxSessions = o.maxSessions ?? MAX_SESSIONS;
  const maxDaySessions = o.maxDaySessions ?? MAX_DAY_SESSIONS;
  for (const [n, v] of [["--max-sessions", maxSessions], ["--max-day-sessions", maxDaySessions]] as const) {
    if (!Number.isInteger(v) || v < 1) throw new GuardError("EVAL_SESSION_CAP", `${n} must be a whole number of sessions, at least 1`);
  }
  if (maxSessions > MAX_SESSIONS && o.allowMoreSessions !== true) throw new GuardError("EVAL_SESSION_CAP", `--max-sessions ${maxSessions} is over the ceiling of ${MAX_SESSIONS} per CLI per run: add --allow-more-sessions (it is recorded)`);
  if (maxDaySessions > MAX_DAY_SESSIONS && o.allowMoreSessions !== true) throw new GuardError("EVAL_SESSION_CAP", `--max-day-sessions ${maxDaySessions} is over the ceiling of ${MAX_DAY_SESSIONS} per CLI per day: add --allow-more-sessions (it is recorded)`);
  return { maxSessions, maxDaySessions, allowMoreSessions: o.allowMoreSessions === true };
}

// ---- after a session -------------------------------------------------------------------------

/** Why a record's cost stops the run, or undefined: a plan (`subscription`) and free sessions go on. */
export function costStop(record: RunRecord | null): string | undefined {
  if (record === null) return undefined;
  const { harness, provider, usage: u } = record.session;
  if (u.costBasis === "subscription") return undefined;
  // Free: the fake and the local preset, costing nothing; or no model call at all (an infra end).
  if ((harness === "fake" || provider === "local") && u.moneyMicros === 0) return undefined;
  if (u.costBasis === undefined && u.moneyMicros === 0 && u.input + u.output + u.cacheRead + u.cacheWrite === 0) return undefined;
  return `session ${record.session.id} (${harness}) cost basis ${u.costBasis ?? "missing"}, not a plan's: an API may have been billed`;
}

/** The server's refusal while an account change waits for a person (`agent/cli/account.ts`). */
export const ACCOUNT_CHANGED = "PROVIDER_ACCOUNT_CHANGED";

/** Why the CLI with these session results (in order) stops: its first ended infra, or its last two. */
export function infraStop(results: readonly ResultEntry[]): string | undefined {
  const infra = results.map((r) => r.score.status === "infra");
  if (infra.length === 1 && infra[0]) return "firstSessionInfra";
  if (infra.length >= 2 && infra.at(-1) && infra.at(-2)) return "twoInfra";
  return undefined;
}

/**
 * A result that ran a session, or whose start the server refused or died during
 * (`REFUSED_SESSION`: counted before the start). The driver's infra lines from before a start
 * (`"none"`) never reach the guard.
 */
const ranSession = (r: ResultEntry): boolean => r.record !== null && r.record.session.id !== "none";

// ---- the guard -------------------------------------------------------------------------------

export interface GuardOptions {
  /** `archive/evals`: the ledger's folder. */
  readonly ledgerDir: string;
  readonly runId: string;
  /** The run folder: `guard.json` goes there. */
  readonly runDir: string;
  readonly caps: Caps;
  /** The run's results so far (a resume): the infra rules count them. */
  readonly history?: readonly ResultEntry[];
  /** The scrubbed variable names, recorded in `guard.json`. */
  readonly removed?: readonly string[];
  readonly now?: () => Date;
  readonly log?: (line: string) => void;
}

/** `guard.json`: the caps the run ran under and the CLIs the guard stopped, with why. */
export interface GuardRecord {
  readonly v: 1;
  readonly runId: string;
  readonly caps: Caps;
  readonly removedVars: readonly string[];
  readonly stopped: Readonly<Record<string, string>>;
  /** Why the guard stopped the whole run (the cost check), when it did. */
  readonly runStopped?: string;
}

/** The `RunGuard` of a run: holds the ledger's lock from `open` until `close`. */
export class SubscriptionGuard implements RunGuard {
  readonly o: GuardOptions;
  readonly stopped = new Map<string, string>();
  readonly sessions = new Map<string, ResultEntry[]>();
  runStopped: string | undefined;
  #lock: HeldLock | undefined;

  constructor(o: GuardOptions) {
    this.o = o;
    for (const r of (o.history ?? []).filter(ranSession)) this.sessions.set(r.cli, [...(this.sessions.get(r.cli) ?? []), r]);
  }

  /** Takes the ledger's lock (`EVAL_LEDGER_LOCKED` while another run holds it) and writes `guard.json`. */
  open(): this {
    this.#lock = acquireLock(this.o.ledgerDir, this.o.runId);
    const t = this.#lock.tookOver;
    if (t !== undefined) this.log(`eval: took over the ledger lock of ${t === "unreadable" ? "a run that died writing it" : `run ${t.runId} (pid ${t.pid}, not running)`}`);
    // A resume starts with the cost check and the infra rules over the results so far (a plan
    // limit is not carried over: resuming is the owner's call that the plan's window has reset;
    // nor is an account change: resuming is the owner's call that it was confirmed on the run's
    // server, and if it was not, the key's retry is refused again and stops the CLI).
    // A runner killed after a costly session's result, before its stop, stops here.
    for (const r of this.o.history ?? []) {
      const cost = costStop(r.record);
      if (cost !== undefined) {
        this.log(`eval: the run stays stopped: ${cost}`);
        this.runStopped = cost;
        break;
      }
    }
    for (const [cli, results] of this.sessions) {
      const why = infraStop(results);
      if (why !== undefined) this.stop(cli, why);
    }
    this.write();
    return this;
  }

  close(): void {
    this.#lock?.release();
    this.#lock = undefined;
  }

  log(line: string): void {
    this.o.log?.(line);
  }

  now(): Date {
    return this.o.now?.() ?? new Date();
  }

  write(): void {
    const rec: GuardRecord = { v: 1, runId: this.o.runId, caps: this.o.caps, removedVars: this.o.removed ?? [], stopped: Object.fromEntries(this.stopped), ...(this.runStopped === undefined ? {} : { runStopped: this.runStopped }) };
    writeFileSync(join(this.o.runDir, "guard.json"), `${JSON.stringify(rec, null, 2)}\n`);
  }

  stop(cli: string, why: string): GuardVerdict {
    if (!this.stopped.has(cli)) {
      this.stopped.set(cli, why);
      this.log(`eval: ${cli} stopped: ${why}`);
      this.write();
    }
    return { stop: "cli", reason: why };
  }

  /**
   * Counts the session before it starts, or stops the CLI: at a cap, or when a CLI's sign-in,
   * read on the run's server right before this start (`s.signIn`), is not a plan's. Fail closed:
   * no sign-in read, or one not classified a plan's, is refused and not counted.
   */
  beforeSession(s: SessionContext): GuardVerdict {
    if (this.#lock === undefined) throw new Error("the guard is not open: it must hold the ledger lock");
    if (this.runStopped !== undefined) return { stop: "run", reason: this.runStopped };
    const stopped = this.stopped.get(s.cli);
    if (stopped !== undefined) return { stop: "cli", reason: stopped };
    if (needsSignIn(s.harness) && (s.signIn?.ok !== true || s.signIn.harness !== s.harness)) {
      return this.stop(s.cli, `notSubscription (${s.signIn?.reason ?? `${s.harness}'s sign-in was not read before the start`})`);
    }
    const l = readLedger(this.o.ledgerDir);
    const day = berlinDate(this.now());
    if (counted(l, this.o.runId, s.key, day)) return { go: true }; // counted today before a crash: once a day only
    if (runCount(l, s.cli, this.o.runId) >= this.o.caps.maxSessions) return this.stop(s.cli, `sessionCap (${this.o.caps.maxSessions} this run)`);
    if (dayCount(l, s.cli, day) >= this.o.caps.maxDaySessions) return this.stop(s.cli, `dayCap (${this.o.caps.maxDaySessions} on ${day}, Europe/Berlin)`);
    countSession(this.o.ledgerDir, { cli: s.cli, runId: this.o.runId, key: s.key }, this.now());
    return { go: true };
  }

  /** The cost check (stops the run), then a plan limit and the infra rules (stop the CLI). */
  afterSession(s: SessionContext & { readonly result: ResultEntry }): GuardVerdict {
    const cost = costStop(s.result.record);
    if (cost !== undefined) {
      this.log(`eval: stopping the run: ${cost}`);
      this.runStopped = cost;
      this.write();
      return { stop: "run", reason: cost };
    }
    if (!ranSession(s.result)) return { go: true };
    const results = [...(this.sessions.get(s.cli) ?? []), s.result];
    this.sessions.set(s.cli, results);
    if (s.result.score.process.planLimit === true) return this.stop(s.cli, "planLimit");
    // Another account than the one the run started on (still a plan's): the server refuses new
    // sessions until a person confirms it, which the runner never does (Task 10), so no retry.
    if (s.result.score.process.stopReason === ACCOUNT_CHANGED) return this.stop(s.cli, "accountChanged");
    const why = infraStop(results);
    return why === undefined ? { go: true } : this.stop(s.cli, why);
  }
}

/**
 * Before a run takes the ledger's lock: when its holder is dead (another run's runner was
 * killed) but that run's eval server still runs, attaches to it (proving it by the console's
 * key), stops it and logs that. A server it cannot prove stays, and the lock refuses the run
 * (`ledger.ts`): two runs' sessions never overlap. A resume of the holder's own run keeps it.
 */
export async function stopDeadRunServer(ledgerDir: string, runId: string, log: (line: string) => void): Promise<void> {
  const holder = readLockHolder(ledgerDir);
  if (holder === undefined || holder.alive || holder.runId === runId) return;
  const server = deadRunServer(ledgerDir, holder.runId);
  if (server === undefined) return;
  const live = await attachServer(server.dataDir);
  if (live === undefined) return;
  log(`eval: run ${holder.runId}'s runner is gone but its eval server (pid ${live.pid}) still runs: stopping it before this run starts`);
  await stopServer(live);
}

// ---- preflight -------------------------------------------------------------------------------

export interface PreflightInput {
  readonly harnesses: readonly GuardedHarness[];
  /** The task ids that would run, and those skipped with why (`needs 8C`, `fixture <id>`). */
  readonly tasks: readonly string[];
  readonly skipped: ReadonlyArray<{ readonly task: string; readonly reason: string }>;
  /** The sign-in check of each harness that needs one. */
  readonly signIns: readonly SignInCheck[];
  readonly removed: readonly string[];
  readonly caps: Caps;
  readonly ledgerDir: string;
  readonly now?: Date;
}

export interface Preflight {
  readonly lines: string[];
  /** The refusals (a sign-in): a run may not start. */
  readonly refused: string[];
}

/** What `pnpm eval plan` prints, and what `run` shows before it asks. */
export function preflight(p: PreflightInput): Preflight {
  const now = p.now ?? new Date();
  const day = berlinDate(now);
  const ledger = readLedger(p.ledgerDir);
  const lines = [`eval plan: ${p.tasks.length} tasks x ${p.harnesses.length} CLIs (${p.harnesses.map((h) => `${h.cli}=${h.variant}`).join(", ")})`];
  lines.push(`  tasks: ${p.tasks.join(", ") || "none"}`);
  lines.push(`  skipped: ${p.skipped.map((s) => `${s.task} (${s.reason})`).join(", ") || "none"}`);
  const refused: string[] = [];
  for (const h of p.harnesses) {
    const c = p.signIns.find((x) => x.harness === h.harness);
    if (c === undefined) {
      lines.push(`  sign-in ${h.cli}: none needed (${h.harness}, free)`);
      continue;
    }
    if (c.notChecked !== undefined) {
      lines.push(`  sign-in ${h.cli}: not checked (${c.notChecked})`);
      continue;
    }
    const facts = [`authMethod ${c.authMethod ?? "missing"}`, ...(c.planType ? [`planType ${c.planType}`] : []), ...(c.accountHash ? [`accountHash ${c.accountHash}`] : [])].join(", ");
    lines.push(`  sign-in ${h.cli}: ${facts}: ${c.ok ? "plan sign-in" : `refused, ${c.reason}`}`);
    if (!c.ok) refused.push(`EVAL_NOT_SUBSCRIPTION: ${c.reason}`);
  }
  lines.push(`  removed from the environment: ${p.removed.join(", ") || "none"}`);
  for (const h of p.harnesses) {
    const today = dayCount(ledger, h.cli, day);
    const left = Math.max(0, p.caps.maxDaySessions - today);
    const may = Math.min(p.tasks.length * 2, p.caps.maxSessions, left);
    lines.push(
      `  sessions ${h.cli}: ${p.tasks.length} planned (up to ${p.tasks.length * 2} with infra retries); this run may use ${may}` +
        ` (cap ${p.caps.maxSessions} per run${p.caps.allowMoreSessions ? ", raised by --allow-more-sessions" : ""}; ${today} of ${p.caps.maxDaySessions} used on ${day}, Europe/Berlin)`,
    );
  }
  lines.push(`  per session: at most ${SESSION_LIMITS.tokens} tokens, ${SESSION_LIMITS.wallMs / 60_000} min, ${SESSION_LIMITS.modelCallsPerRun} model calls`);
  return { lines, refused };
}
