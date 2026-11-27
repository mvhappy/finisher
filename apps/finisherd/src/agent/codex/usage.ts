// Codex's usage as the runtime's `usage` events (plan 7E Task 13; Decisions 11, 15; Review
// Focus 4: budgets hold with token-only usage), replacing Task 10's placeholder.
//
// - **Deltas of `total`:** Codex sends `thread/tokenUsage/updated` after each model response,
//   with `total` cumulative per thread and `last` the response's. Each update is charged as the
//   delta of `total` over the last `total` this instance saw (never `last`: a missed or repeated
//   update would then be lost or charged twice), so a token budget sees a turn's spend while it
//   runs and stops it mid-turn (the runtime's budget stop). In the ledger's units: input less its
//   cached part, cached input as `cacheRead` (weighted as 7A does), `reasoningOutputTokens` as
//   `reasoning` (part of `output`, so never above the output delta). A total below the last one
//   (a revert's reload, a restored rollout) is counted on from, its update charged at least its own
//   `last` (review finding 1: never under).
// - **Across instances:** `total` is the thread's, so a resumed instance's first one holds every
//   earlier run's tokens. It counts from `codexOffset`: the last process's own baseline in
//   `provider.pid` (the last `total` a server saw, noted at each changed total: Codex keeps its
//   totals across a kill, so only a per-update baseline is exact after one), never more than the
//   offset that process counted from plus what the ledger charged since it started (7D's
//   `restoredOffset` rule, here with `reasoning`). None recorded: zero, so the restored total is
//   charged in full. An instance's first update is charged at least its own `last` (the model
//   response it made: new work), so a restored total short of what was seen (a total a kill kept
//   from the rollout) never hides it. In doubt, over, never under.
// - **Money** (Decision 11): the adapter's cost function (`models.ts` `codexUsageCost`) per event:
//   a ChatGPT plan is `subscription` (money shown from OpenRouter's `openai/<model>` price where it
//   lists one, never charged unless `agents.codex.chargePlanMoney`); an API key carries no basis
//   (the runtime prices the tokens from the same listing). An API-key instance on a non-default
//   service tier is refused at its check (`serviceTierRefusal`): no tier is priced.
// - **Guardian tokens** (auto mode, R4): Finisher charges what the parent thread's updates report.
//   TODO(7E Task 0): whether the guardian's sub-thread turns (`codex-auto-review`) are counted in
//   them is unverified signed in, so guardian tokens may be outside Finisher's budget.
// - A turn's tail (an update after its run closed: an interrupt, a budget stop) is the runtime's:
//   charged to the run the instance served (`runtime-usage.ts`).
import type { FinError, ProviderEvent } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import type { Usage } from "../catalogue/catalogue.ts";
import type { CliBaseline, Totals } from "../provider-pid.ts";
import type { UsageSource } from "./map.ts";
import type { InstanceFacts } from "./probe-check.ts";
import { effectiveServiceTier } from "./probe-check.ts";

type UsageEvent = Extract<ProviderEvent, { type: "usage" }>;
type Updated = Parameters<UsageSource["usage"]>[0];
type Breakdown = Updated["tokenUsage"]["total"];

/** Codex's totals in the ledger's units (`provider.pid`'s `Totals`, with `reasoning`). */
export interface CodexTotals {
  readonly input: number;
  readonly output: number;
  readonly cacheRead: number;
  readonly cacheWrite: number;
  readonly reasoning: number;
  /** Always 0: Codex reports no money (kept for `provider.pid`'s shape). */
  readonly costMicros: number;
}

export const ZERO_CODEX: CodexTotals = { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, costMicros: 0 };
const KEYS = ["input", "output", "cacheRead", "cacheWrite", "reasoning"] as const;

const count = (n: number | undefined): number => (typeof n === "number" && Number.isSafeInteger(n) && n > 0 ? n : 0);
/** A `TokenUsageBreakdown` in the ledger's units. */
export function totalsOf(b: Breakdown): CodexTotals {
  const cacheRead = count(b.cachedInputTokens);
  return { input: Math.max(0, count(b.inputTokens) - cacheRead), output: count(b.outputTokens), cacheRead, cacheWrite: count(b.cacheWriteInputTokens), reasoning: count(b.reasoningOutputTokens), costMicros: 0 };
}

const ofTotals = (t: Partial<Totals> | undefined): CodexTotals => ({ input: count(t?.input), output: count(t?.output), cacheRead: count(t?.cacheRead), cacheWrite: count(t?.cacheWrite), reasoning: count(t?.reasoning), costMicros: 0 });

/**
 * What a resumed thread's totals count from (module docs): per field the last process's last
 * total, but never more than the offset it counted from plus what the ledger charged since it
 * started. None recorded: zero (fail closed).
 */
export function codexOffset(b: CliBaseline | undefined, chargedNow: Partial<Totals>): CodexTotals {
  if (b === undefined) return ZERO_CODEX;
  const [cli, offset, charged, now] = [ofTotals(b.cli), ofTotals(b.offset), ofTotals(b.charged), ofTotals(chargedNow)];
  const f = (k: (typeof KEYS)[number]) => Math.max(0, Math.min(cli[k], offset[k] + Math.max(0, now[k] - charged[k])));
  return { input: f("input"), output: f("output"), cacheRead: f("cacheRead"), cacheWrite: f("cacheWrite"), reasoning: f("reasoning"), costMicros: 0 };
}

/** The session's charged usage (`Session.usage`) as totals. */
export function chargedOf(u: { input: number; output: number; cacheRead: number; cacheWrite: number; reasoning?: number } | undefined): CodexTotals {
  return u === undefined ? ZERO_CODEX : { ...ofTotals(u), costMicros: 0 };
}

export interface CodexUsageOptions {
  /** What this instance's first `total` counts from (`codexOffset`; zero for a new thread). */
  readonly offset?: CodexTotals;
  /** An event's money and basis from its tokens (`codexUsageCost` for the session's model and account). */
  readonly cost: (tokens: Usage) => { readonly costMicros?: number; readonly costBasis?: "subscription" | "reported" };
  /** Each changed `total` (`provider.pid`'s baseline, `noteResult`). */
  readonly onTotal?: (t: CodexTotals) => void;
}

/** One instance's usage memory: the offset its totals count from and the last `total` seen. */
export class CodexUsage implements UsageSource {
  readonly #o: CodexUsageOptions;
  readonly #offset: CodexTotals;
  #last: CodexTotals;
  /** No update seen yet on this instance (its first is charged at least its `last`). */
  #first = true;

  constructor(o: CodexUsageOptions) {
    this.#o = o;
    this.#offset = o.offset ?? ZERO_CODEX;
    this.#last = this.#offset;
  }

  /** What this instance counts the thread's totals from. */
  get offset(): CodexTotals {
    return this.#offset;
  }

  /** The last `total` seen (the offset before any): `provider.pid`'s baseline. */
  totals(): CodexTotals {
    return this.#last;
  }

  usage(u: Updated): ProviderEvent[] {
    const now = totalsOf(u.tokenUsage.total);
    const last = this.#last;
    // The response's own `last` is the floor of an instance's first update and of one whose total fell.
    const fell = KEYS.some((k) => now[k] < last[k]);
    const floor = this.#first || fell ? totalsOf(u.tokenUsage.last) : ZERO_CODEX;
    if (!this.#first && KEYS.every((k) => now[k] === last[k])) return [];
    this.#first = false;
    if (KEYS.some((k) => now[k] !== last[k])) this.#o.onTotal?.(now);
    this.#last = now;
    const d = (k: (typeof KEYS)[number]) => Math.max(0, now[k] - last[k], floor[k]);
    const output = d("output");
    const tokens: Usage = { input: d("input"), output, cacheRead: d("cacheRead"), cacheWrite: d("cacheWrite"), reasoning: Math.min(output, d("reasoning")) };
    if (tokens.input + tokens.output + tokens.cacheRead + tokens.cacheWrite === 0) return [];
    const c = this.#o.cost(tokens);
    const e: UsageEvent = { type: "usage", ...tokens, ...(c.costMicros === undefined ? {} : { costMicros: c.costMicros }), ...(c.costBasis === undefined ? {} : { costBasis: c.costBasis }) };
    return [e];
  }
}

/** Service tiers an API key is priced at (the listing's): none named, or the default. */
const PRICED_TIERS: ReadonlySet<string> = new Set(["", "default"]);

/**
 * Decision 11 as amended (Q5(a)): an API-key instance whose effective service tier is not the
 * default is refused `PRICING_UNKNOWN {reason: serviceTier}`, since Finisher prices no other tier
 * (`agents.models` has no per-tier price); a plan account is charged tokens only, whatever the
 * tier. Finisher does not override the user's tier.
 */
export function serviceTierRefusal(authMethod: string | undefined, facts: Pick<InstanceFacts, "thread" | "config">, model: string): FinError | null {
  if (authMethod !== "apiKey") return null;
  const tier = effectiveServiceTier(facts);
  if (tier === null || PRICED_TIERS.has(tier)) return null;
  return finError(
    "PRICING_UNKNOWN",
    `Codex runs this API-key session on the ${tier.slice(0, 64)} service tier, which Finisher has no price for, so its money budget cannot be kept`,
    { provider: "openai", model, harness: "codex", reason: "serviceTier", tier: tier.slice(0, 64) },
    "remove service_tier from your Codex config.toml, or sign Codex in with a ChatGPT plan",
  );
}
