// `ingest.*` (remote ingest, arch §20; plan 2026-11-28-remote-ingest Task 5): a paired device
// opens, resumes, inspects, lists and cancels its upload sessions (`api.ts`). The chain admits
// only a paired device (`only: "pairedDevices"`, Decision 5); `ingest.begin` checks the caller
// is a live device, then the project's folder against the device's roots (`projectFolder`). A
// server without the sessions wired (no server data) answers `SERVER_UNAVAILABLE`. Task 6's
// chunk route takes the bytes and Task 7's finish places them, but `server.hello` does not
// advertise them (`UNBUILT_RPCS`) until Task 8's sweeper lands: without it nothing expires, so
// an abandoned session would hold its reservation and its slot for good.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import { type HandlerCtx, handlersOf } from "../handler-ctx.ts";
import { type IngestApi, projectFolder } from "./api.ts";

/** The RPCs `server.hello` does not advertise: hidden until Task 8's sweeper lands (Task 8 deletes this set). */
export const UNBUILT_RPCS: ReadonlySet<string> = new Set(["ingest.begin", "ingest.resume", "ingest.status", "ingest.list", "ingest.cancel"]);

const unavailable = (): FinError => finError("SERVER_UNAVAILABLE", "uploads are not served here", { feature: "ingest" });

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { guard, principalOf } = ctx;
  const projects = { ...ctx.projects, ensure: ctx.registry.ensure };
  const withApi = <A>(tag: string, f: (api: IngestApi) => Effect.Effect<A, FinError>) => guard(tag, ctx.ingest === undefined ? Effect.fail(unavailable()) : f(ctx.ingest));
  return handlersOf({
    "ingest.begin": (req, options) =>
      withApi("ingest.begin", (api) => {
        const p = principalOf(options);
        return api.device("ingest.begin", p).pipe(
          Effect.flatMap(() => projectFolder(p, req.projectId, projects)),
          Effect.flatMap((dir) => api.begin(p, req, { id: req.projectId, dir })),
        );
      }),
    "ingest.resume": ({ session }, options) => withApi("ingest.resume", (api) => api.resume(principalOf(options), session)),
    "ingest.status": ({ session }, options) => withApi("ingest.status", (api) => api.status(principalOf(options), session)),
    "ingest.list": ({ projectId }, options) => withApi("ingest.list", (api) => api.list(principalOf(options), projectId)),
    "ingest.cancel": ({ session }, options) => withApi("ingest.cancel", (api) => api.cancel(principalOf(options), session)),
  });
};
