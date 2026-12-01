// `ingest.*` (remote ingest, arch §20; plan 2026-11-28-remote-ingest). Task 1 declares the
// contract; the generated handler index wants one handler per RPC, so these answer `INTERNAL`
// ("not built") until Task 5 replaces this module with the session store's. `server.hello` would
// list them by tag, and a client turns import on when `ingest.begin` is listed, so they are left
// out of its capabilities (`UNBUILT_RPCS`) until then.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { HandlerCtx } from "../handler-ctx.ts";

/** The RPCs `server.hello` does not advertise: these stubs. Task 5 deletes this set with them. */
export const UNBUILT_RPCS: ReadonlySet<string> = new Set(["ingest.begin", "ingest.resume", "ingest.status", "ingest.list", "ingest.cancel"]);

const notBuilt = (tag: string): Effect.Effect<never, FinError> => Effect.fail(finError("INTERNAL", `${tag} is not built yet (remote ingest, Task 5)`));

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (_ctx: HandlerCtx) => ({
  "ingest.begin": () => notBuilt("ingest.begin"),
  "ingest.resume": () => notBuilt("ingest.resume"),
  "ingest.status": () => notBuilt("ingest.status"),
  "ingest.list": () => notBuilt("ingest.list"),
  "ingest.cancel": () => notBuilt("ingest.cancel"),
});
