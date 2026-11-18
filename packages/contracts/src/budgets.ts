// The timeout budget table (owner decision D4, readiness audit CLI-2/CLI-3/CLI-4): one JSON
// (`../budgets.json`) that `fin` reads too (`crates/fin/src/budget.rs`), so the agent tool
// timeout, `fin`'s waits and read timeouts and the server's waits cannot drift apart. Decoded
// through a schema when the module loads; never hand-copied into a constant elsewhere.
import { Schema } from "effect";
import budgetsJson from "../budgets.json" with { type: "json" };

const Ms = Schema.Number;

export const BudgetsSchema = Schema.Struct({
  version: Schema.Number,
  /** The built-in `fin` tool's timeout (`agents.toolTimeoutS` default); the agent CLIs' tools run at least as long. */
  agentToolTimeoutMs: Ms,
  /** `fin`'s ordinary read timeout for one call. */
  finCallTimeoutMs: Ms,
  /** What a held answer gets beyond the server's wait to reach `fin`. */
  finWaitSlackMs: Ms,
  /** `fin wait`'s default, and the most `fin listen`, `fin media proxy|thumbs|pcm|wave` and `fin render` wait before `WAIT_TIMEOUT`. */
  finWaitDefaultMs: Ms,
  /** The longest `fin wait --timeout`. */
  finWaitMaxMs: Ms,
  /** The server's waits an agent's call meets, each at most `finWaitDefaultMs`: `fin` reads them with that wait plus the slack. */
  serverWaitMs: Schema.Struct({ look: Ms, probeDeep: Ms, svgCheck: Ms, capabilities: Ms, approval: Ms, agentWait: Ms }),
  /** Server waits longer than an agent's call (other clients): `fin` bounds its own wait for them at `finWaitDefaultMs`. */
  serverLongWaitMs: Schema.Struct({ listen: Ms, proxy: Ms, pcm: Ms }),
  /** fin-node's libuv thread pool (`UV_THREADPOOL_SIZE`; NODE-3, set by Batch T). */
  finNodeThreadpoolSize: Schema.Number,
});
export type Budgets = typeof BudgetsSchema.Type;

export const BUDGETS: Budgets = Schema.decodeUnknownSync(BudgetsSchema)(budgetsJson);
