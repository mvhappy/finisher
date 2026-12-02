// Remote ingest's wiring (plan 2026-11-28-remote-ingest; Task 5): one call from `main.ts`. Makes
// the staging root `<server-data>/ingest/` (owner-only, never through a link), the session store
// over control.db, the sessions' tokens (dropped with a revoked device's tickets,
// `Tickets.onDrop`) and the `ingest.*` sessions, served to the handlers as `IngestTag`; and the
// chunk route (Task 6, `http.ts`) for each listener, its requests in flight shared by both
// (`server.hello` still hides `ingest.*` until Task 7). Tasks 7–8 add the finish and the sweeper
// here.
import { stat } from "node:fs/promises";
import { libraryCanonicalRoot, ingestDiscard, ingestOpen, ingestPlacedName, ingestResume, ingestWrite, probeBeneath } from "@finisher/fin-node";
import { Context, Effect } from "effect";
import type { Audit } from "../control/audit.ts";
import type { ControlStore } from "../control/db.ts";
import type { Tickets } from "../auth/tickets.ts";
import { type ServerStartError, startFailure } from "../config.ts";
import { mkdirSafe } from "../jobs/fsafe.ts";
import type { ListenerPolicy } from "../http/policy.ts";
import { readServerSettings } from "../net/server-settings.ts";
import { IngestApi, type IngestApiDeps } from "./api.ts";
import { IngestFlights, type IngestRequestHandler, makeIngestHttp } from "./http.ts";
import { limitsOf, volumeOf } from "./quota.ts";
import { IngestStore } from "./store.ts";
import { IngestTokens } from "./tokens.ts";

export class IngestTag extends Context.Service<IngestTag, IngestApi>()("finisherd/Ingest") {}

export interface WireIngestDeps {
  /** The canonical server data folder. */
  readonly serverData: string;
  readonly control: ControlStore;
  readonly audit: Pick<Audit, "append">;
  readonly tickets: Pick<Tickets, "onDrop">;
  /** The paired devices: a live one by id. */
  readonly devices: { readonly get: (id: string) => object | undefined };
  readonly clock?: (() => number) | undefined;
  /** Whether a project is open here: a closed one pauses its sessions' chunks (owner question 8). */
  readonly projectOpen?: (projectId: string) => boolean;
}

/** The sessions (the handlers' `IngestTag`) and the chunk route of a listener. */
export interface IngestWiring {
  readonly api: IngestApi;
  readonly http: (policy: ListenerPolicy) => IngestRequestHandler;
}

/** The file-system probes the sessions use, as built (a test passes fakes). */
type Probes = Pick<IngestApiDeps, "volume" | "storageOf" | "rootIdentity" | "fingerprintAt">;

const probesOf = (serverData: string): Probes => ({
  volume: volumeOf,
  // The storage kind the library roots are classified by (`local`, `network`, `sync:<provider>`).
  storageOf: async (dir) => (JSON.parse(await libraryCanonicalRoot(dir, serverData)) as { storage: string }).storage,
  rootIdentity: async (dir) => {
    const s = await stat(dir, { bigint: true });
    return { dev: s.dev, ino: s.ino };
  },
  fingerprintAt: async (root, path) => (JSON.parse(await probeBeneath(root, path)) as { fingerprint: string }).fingerprint,
});

/** The `ingest.*` sessions over this server's data and control store, and their chunk route. */
export function wireIngest(d: WireIngestDeps, probes: Partial<Probes> = {}): Effect.Effect<IngestWiring, ServerStartError> {
  return Effect.gen(function* () {
    const stagingDir = yield* Effect.tryPromise({ try: () => mkdirSafe(d.serverData, "ingest"), catch: startFailure });
    const now = d.clock ?? Date.now;
    const api = new IngestApi({
      control: d.control,
      store: new IngestStore(d.control.db, now),
      tokens: new IngestTokens(),
      stagingDir,
      settings: () => limitsOf(readServerSettings(d.serverData).ingest),
      now,
      ...probesOf(d.serverData),
      ...probes,
      placedName: ingestPlacedName,
      staging: { open: ingestOpen, discard: ingestDiscard, resume: ingestResume },
      deviceLive: (id) => d.devices.get(id) !== undefined,
      audit: d.audit,
      log: (m) => void process.stderr.write(`finisherd: ${m}\n`),
    });
    d.tickets.onDrop((pred) => api.dropWhere(pred));
    const flights = new IngestFlights();
    const log = (m: string) => void process.stderr.write(`finisherd: ${m}\n`);
    const projectOpen = d.projectOpen ?? (() => true);
    return { api, http: (policy) => makeIngestHttp({ sessions: api, write: ingestWrite, projectOpen, flights, log }, policy) };
  });
}
