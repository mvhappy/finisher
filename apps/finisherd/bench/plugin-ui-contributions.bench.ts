// The fc §6.4 budget of `plugin.ui.contributions` (plan 8K Task 7): opening a project with 50
// enabled plugins adds at most 50 ms. Run on the reference machines (`npx vitest bench
// apps/finisherd/bench/plugin-ui-contributions.bench.ts`); the unit suite asserts only a generous
// bound (`test/plugin-ui-contributions.test.ts`, `fifty_plugins_start_no_process`). `first ask`
// builds the answer from manifests already read (a new client or a changed set of plugins);
// `kept answer` is a repeated ask, answered behind its digest.
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import { pluginHostFeatures } from "@finisher/fin-node";
import { Effect } from "effect";
import { bench, describe } from "vitest";
import { consoleUi, makeUiContributions, servedUiKinds } from "../src/plugins/ui/contributions.ts";
import { countingReader, richUi, row } from "../test/support/ui-contributions.ts";

const SERVED = servedUiKinds(pluginHostFeatures());
const CONSOLE = consoleUi(SERVED, UI_TABLES.gestures);
const NAMES = Array.from({ length: 50 }, (_, i) => `@pub/plugin-${String(i).padStart(2, "0")}`);
const ROWS = NAMES.map((n) => row(n));
const { read } = countingReader(new Map(NAMES.map((n) => [n, richUi(n)])));

describe("plugin.ui.contributions, 50 enabled plugins (budget 50 ms)", () => {
  const kept = makeUiContributions({ rows: () => ROWS, looped: () => false, readUi: read, served: SERVED });
  let n = 0;
  // A new client each time: the answer is built again from the versions already read.
  const fresh = makeUiContributions({ rows: () => ROWS, looped: () => false, readUi: read, served: SERVED, keep: 1 });
  bench("first ask", async () => {
    await Effect.runPromise(fresh.forProject("p", () => true, { surfaces: CONSOLE.surfaces, gestures: [...CONSOLE.gestures, `x${n++}`] }));
  });
  bench("kept answer", async () => {
    await Effect.runPromise(kept.forProject("p", () => true, CONSOLE));
  });
});
