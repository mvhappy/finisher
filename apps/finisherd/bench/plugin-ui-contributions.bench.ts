// The fc §6.4 budget of `plugin.ui.contributions` (plan 8K Task 7): opening a project with 50
// enabled plugins adds at most 50 ms. Run on the reference machines, after a build of fin-node:
// `node apps/finisherd/bench/plugin-ui-contributions.bench.ts`. It prints the median and p95 of
// each case and exits 1 when a median is over the budget. The unit suite asserts only a generous
// bound (`test/plugin-ui-contributions.test.ts`, `fifty_plugins_start_no_process`).
//
// `first ask` builds the answer from manifests already read (a new client, or a changed set of
// plugins); `kept answer` is a repeated ask, answered behind its digest.
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import { pluginHostFeatures } from "@finisher/fin-node";
import { Effect } from "effect";
import { consoleUi, makeUiContributions, servedUiKinds, type UiContributionsService } from "../src/plugins/ui/contributions.ts";
import { countingReader, richUi, row } from "../test/support/ui-contributions.ts";

const BUDGET_MS = 50;
const RUNS = 200;
const SERVED = servedUiKinds(pluginHostFeatures());
const CONSOLE = consoleUi(SERVED, UI_TABLES.gestures);
const NAMES = Array.from({ length: 50 }, (_, i) => `@pub/plugin-${String(i).padStart(2, "0")}`);
const ROWS = NAMES.map((n) => row(n));
const { read } = countingReader(new Map(NAMES.map((n) => [n, richUi(n)])));
const service = (keep: number): UiContributionsService => makeUiContributions({ rows: () => ROWS, looped: () => false, readUi: read, served: SERVED, keep });

async function measure(name: string, ask: (i: number) => Promise<unknown>): Promise<boolean> {
  await ask(-1); // the versions' first read is the install's, not the open's
  const ms: number[] = [];
  for (let i = 0; i < RUNS; i++) {
    const t = performance.now();
    await ask(i);
    ms.push(performance.now() - t);
  }
  ms.sort((a, b) => a - b);
  const median = ms[Math.floor(RUNS / 2)]!;
  const p95 = ms[Math.floor(RUNS * 0.95)]!;
  process.stdout.write(`${name}: median ${median.toFixed(2)} ms, p95 ${p95.toFixed(2)} ms (budget ${BUDGET_MS} ms)\n`);
  return median <= BUDGET_MS;
}

const fresh = service(1);
const kept = service(64);
const ok = [
  // A new client each time: nothing kept to answer from.
  await measure("first ask", (i) => Effect.runPromise(fresh.forProject("p", () => true, { surfaces: CONSOLE.surfaces, gestures: [...CONSOLE.gestures, `x${i}`] }))),
  await measure("kept answer", () => Effect.runPromise(kept.forProject("p", () => true, CONSOLE))),
].every(Boolean);
process.exit(ok ? 0 : 1);
