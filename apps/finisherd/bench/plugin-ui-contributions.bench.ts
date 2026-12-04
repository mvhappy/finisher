// The fc §6.4 budget of `plugin.ui.contributions` (plan 8K Task 7): opening a project with 50
// enabled plugins adds at most 50 ms. Run on the reference machines, after a build of fin-node:
// `node apps/finisherd/bench/plugin-ui-contributions.bench.ts` (set `FIN_NODE_BINARY_DIR` for a
// test build). It prints the median and p95 of each case and exits 1 when a median is over the
// budget. The unit suite asserts only a generous bound (`test/plugin-ui-contributions.test.ts`,
// `fifty_plugins_start_no_process`).
//
// `cold` is the first ask after the server starts: nothing kept, each of 50 packs' manifests read
// and validated from a real store (`storedUi`). `first ask` builds the answer from manifests
// already read (a new client, or a changed set of plugins); `kept answer` is a repeated ask,
// answered behind its digest.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import { pluginHostFeatures } from "@finisher/fin-node";
import { Effect } from "effect";
import { consoleUi, makeUiContributions, servedUiKinds, storedUi, type UiContributionsService } from "../src/plugins/ui/contributions.ts";
import { countingReader, placePack, richUi, row } from "../test/support/ui-contributions.ts";

const BUDGET_MS = 50;
const SERVED = servedUiKinds(pluginHostFeatures());
const CONSOLE = consoleUi(SERVED, UI_TABLES.gestures);
const NAMES = Array.from({ length: 50 }, (_, i) => `@pub/plugin-${String(i).padStart(2, "0")}`);
const ROWS = NAMES.map((n) => row(n));
const { read } = countingReader(new Map(NAMES.map((n) => [n, richUi(n)])));
const service = (keep: number): UiContributionsService => makeUiContributions({ rows: () => ROWS, looped: () => false, readUi: read, served: SERVED, keep });

async function measure(name: string, runs: number, ask: () => Promise<unknown>, warm: boolean): Promise<boolean> {
  if (warm) await ask(); // the versions' first read is the cold case's, not this one's
  const ms: number[] = [];
  for (let i = 0; i < runs; i++) {
    const t = performance.now();
    await ask();
    ms.push(performance.now() - t);
  }
  ms.sort((a, b) => a - b);
  const median = ms[Math.floor(runs / 2)]!;
  const p95 = ms[Math.ceil(runs * 0.95) - 1]!; // nearest rank
  process.stdout.write(`${name}: median ${median.toFixed(2)} ms, p95 ${p95.toFixed(2)} ms (budget ${BUDGET_MS} ms)\n`);
  return median <= BUDGET_MS;
}

// 50 packs in a real store, each with a theme and a layout, read through the production reader.
const tmp = mkdtempSync(join(tmpdir(), "fin-ui-bench-"));
let ok = false;
try {
  const serverData = join(tmp, "server-data");
  const ui = { themes: [{ name: "midnight", base: "dark", tokens: {} }], layouts: [{ name: "edit", docks: [{ zone: "left", surfaces: ["inspector"] }] }] };
  const stored = NAMES.map((n) => placePack(serverData, n, ui, ["ui.themes", "ui.layouts"]));
  const readStored = storedUi(serverData);
  const cold = () => {
    // A new service each run: a server just started, nothing kept.
    const s = makeUiContributions({ rows: () => stored, looped: () => false, readUi: readStored, served: SERVED });
    return Effect.runPromise(s.forProject("p", () => true, CONSOLE)).then((a) => {
      if (a.plugins.length !== 50) throw new Error(`cold: ${a.plugins.length} plugins served, not 50`);
    });
  };
  const fresh = service(0);
  const kept = service(64);
  ok = [
    await measure("cold", 20, cold, false),
    // Nothing kept to answer from (keep 0): the answer is built each time from manifests already read.
    await measure("first ask", 200, () => Effect.runPromise(fresh.forProject("p", () => true, CONSOLE)), true),
    await measure("kept answer", 200, () => Effect.runPromise(kept.forProject("p", () => true, CONSOLE)), true),
  ].every(Boolean);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
process.exit(ok ? 0 : 1);
