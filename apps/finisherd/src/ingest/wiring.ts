// Remote ingest's wiring (plan 2026-11-28-remote-ingest; Task 5): one call from `server.ts`. Makes
// the staging root `<server-data>/ingest/` (owner-only, never through a link), the session store
// over control.db, the sessions' tokens (dropped with a revoked device's tickets,
// `Tickets.onDrop`) and the `ingest.*` sessions, served to the handlers as `IngestTag`; and the
// chunk route (Task 6, `http.ts`) for each listener, its requests in flight shared by both; and
// the finish (Task 7, `finish.ts`): started by the last chunk, run again at start for the
// `placing` rows a restart cut off, and for a project's waiting rows when it opens (`opened`);
// and the sweeper (Task 8, `sweep.ts`): at start after the finisher's restart, then every
// `SWEEP_EVERY_MS` for the server's lifetime, and a revoked device's end (`revoke`, which
// `server.ts` hands to the revoke path).
import { stat } from "node:fs/promises";
import { realpath } from "node:fs/promises";
import { libraryCanonicalRoot, ingestDiscard, ingestSweepTemps, ingestFinish, ingestFinishFromTemp, ingestOpen, ingestPlacedName, ingestRemovePlaced, ingestResume, ingestWrite, probeBeneath } from "@finisher/fin-node";
import { Context, Effect, type Scope } from "effect";
import type { Audit } from "../control/audit.ts";
import type { ControlStore } from "../control/db.ts";
import type { Tickets } from "../auth/tickets.ts";
import { type ServerStartError, startFailure } from "../config.ts";
import { mkdirSafe } from "../jobs/fsafe.ts";
import type { ListenerPolicy } from "../http/policy.ts";
import { readServerSettings } from "../net/server-settings.ts";
import type { ChainProjects } from "../chain/resolve.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { IngestApi, type IngestApiDeps } from "./api.ts";
import { IngestFinisher, reachOf } from "./finish.ts";
import { IngestSweeper, SWEEP_EVERY_MS } from "./sweep.ts";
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
  /** The projects, for the finish's reach (Task 7); none: an upload waits in `placing`. */
  readonly registry?: Pick<ProjectRegistryShape, "isOpen" | "dirOf" | "indexedDirOf" | "openDirs" | "resolveBranch" | "branches">;
  /** The library roots (a device's allowed roots hold them). */
  readonly libraryRoots?: () => ReadonlyArray<string>;
}

/** The sessions (the handlers' `IngestTag`) and the chunk route of a listener. */
export interface IngestWiring {
  readonly api: IngestApi;
  readonly http: (policy: ListenerPolicy) => IngestRequestHandler;
  /** A project opened here (the registry's `onOpened`): its sessions' waiting finishes go on. */
  readonly opened: (projectId: string) => void;
  /** A device was revoked (inside `revokeDevice`, synchronously): its sessions end. */
  readonly revoke: (deviceId: string) => void;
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
export function wireIngest(d: WireIngestDeps, probes: Partial<Probes> = {}): Effect.Effect<IngestWiring, ServerStartError, Scope.Scope> {
  return Effect.gen(function* () {
    const stagingDir = yield* Effect.tryPromise({ try: () => mkdirSafe(d.serverData, "ingest"), catch: startFailure });
    const now = d.clock ?? Date.now;
    const store = new IngestStore(d.control.db, now);
    const api = new IngestApi({
      control: d.control,
      store,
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
    const finisher = d.registry === undefined ? undefined : finisherOf(d, api, store, stagingDir, projectOpen, log);
    const sweeper = sweeperOf(d, api, store, stagingDir, flights, now, log);
    // The placing rows first (a restart's), then the start sweep: a temporary is a placing row's or stale.
    void (finisher?.restart() ?? Promise.resolve()).then(() => sweeper.start());
    yield* Effect.acquireRelease(
      Effect.sync(() => {
        const timer = setInterval(() => void sweeper.sweep(), SWEEP_EVERY_MS);
        timer.unref();
        return timer;
      }),
      (timer) => Effect.sync(() => clearInterval(timer)),
    );
    const onPlacing = finisher === undefined ? undefined : (session: string) => void finisher.placing(session);
    return {
      api,
      http: (policy) => makeIngestHttp({ sessions: api, write: ingestWrite, projectOpen, flights, log, ...(onPlacing === undefined ? {} : { onPlacing }) }, policy),
      opened: (projectId) => finisher?.opened(projectId),
      revoke: (deviceId) => void sweeper.revoke(deviceId),
    };
  });
}

/**
 * The finish over the registry: a device's allowed roots as the handlers read them
 * (`handler-ctx.ts`'s `allowedRoots`: `server.projectRoots`, the library roots, the folders of
 * projects open here), read live.
 */
function finisherOf(d: WireIngestDeps, api: IngestApi, store: IngestStore, stagingDir: string, projectOpen: (projectId: string) => boolean, log: (m: string) => void): IngestFinisher {
  const registry = d.registry!;
  const projects: ChainProjects = {
    isOpen: registry.isOpen,
    dirOf: registry.dirOf,
    indexedDirOf: registry.indexedDirOf,
    resolveBranch: registry.resolveBranch,
    branches: (projectId) => Effect.map(registry.branches(projectId, true), (r) => r.branches),
    allowedRoots: () => Effect.sync(() => [...readServerSettings(d.serverData).projectRoots, ...(d.libraryRoots?.() ?? []), ...registry.openDirs()]),
  };
  return new IngestFinisher({
    api,
    store,
    stagingDir,
    settings: () => limitsOf(readServerSettings(d.serverData).ingest),
    volume: volumeOf,
    reach: reachOf(projects),
    projectOpen,
    deviceLive: (id) => d.devices.get(id) !== undefined,
    native: { finish: ingestFinish, fromTemp: ingestFinishFromTemp, resume: ingestResume, discard: ingestDiscard, removePlaced: ingestRemovePlaced },
    log,
  });
}

/**
 * The sweeper over the registry: a project is known while open or in its index; without a
 * registry (a test) every project is known and no temporary is swept.
 */
function sweeperOf(d: WireIngestDeps, api: IngestApi, store: IngestStore, stagingDir: string, flights: IngestFlights, now: () => number, log: (m: string) => void): IngestSweeper {
  const registry = d.registry;
  const dirOf = (id: string) => registry?.dirOf(id) ?? registry?.indexedDirOf(id);
  return new IngestSweeper({
    api,
    store,
    stagingDir,
    settings: () => limitsOf(readServerSettings(d.serverData).ingest),
    now,
    flights,
    projectKnown: (id) => registry === undefined || dirOf(id) !== undefined,
    projectFolder: async (id) => {
      const dir = dirOf(id);
      return dir === undefined ? undefined : realpath(dir);
    },
    native: { discard: ingestDiscard, sweepTemps: ingestSweepTemps },
    log,
  });
}
