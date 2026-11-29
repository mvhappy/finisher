// `ingest.*` (remote ingest, arch §20; plan 2026-11-28-remote-ingest). Task 1 declares the
// contract; the generated handler index wants one handler per RPC, so these answer `INTERNAL`
// ("not built") until Task 5 replaces this module with the session store's. The server lists an
// RPC in its capabilities by tag, so the feature must not reach a release before Task 5 does.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { HandlerCtx } from "../handler-ctx.ts";

const notBuilt = (tag: string): Effect.Effect<never, FinError> => Effect.fail(finError("INTERNAL", `${tag} is not built yet (remote ingest, Task 5)`));

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (_ctx: HandlerCtx) => ({
  "ingest.begin": () => notBuilt("ingest.begin"),
  "ingest.resume": () => notBuilt("ingest.resume"),
  "ingest.status": () => notBuilt("ingest.status"),
  "ingest.list": () => notBuilt("ingest.list"),
  "ingest.cancel": () => notBuilt("ingest.cancel"),
});
