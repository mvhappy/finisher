// The server's file commands (8L Task 7): the registry, the one runner and the `plugin.file` kind
// wired together. The runner (`makeFileRun`) keeps the runs it waits for, which the kind's import
// handler finds by the hold its job names, so the RPC handlers of every transport and the kind
// share this one (`PluginFilesTag` for the handlers; `directions` for the kind, which a restart
// may call before any handler runs). Its caller-side parts (the author a record carries, an agent
// session's reach, a read cursor) are the handlers' own and are bound once they are built
// (`bindCaller`, the first wins: every transport's are the server's one agent store).
import type { Principal } from "@finisher/contracts";
import type { Permission } from "@finisher/core-types";
import { Context, Effect } from "effect";
import { authorOf as chainAuthorOf } from "../../chain/policy.ts";
import { finError } from "../../errors.ts";
import type { JobEngine } from "../../jobs/api.ts";
import { fileKind, type FileDirectionHandler } from "../../jobs/kinds/plugin.file.ts";
import type { KindSpec } from "../../jobs/kinds.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import type { CommandRegistry } from "../host/commands.ts";
import type { HostCommit } from "../host/commit-channel.ts";
import type { PluginHost } from "../host/processes.ts";
import type { SessionReach } from "../host/rights.ts";
import type { PluginTables } from "../tables.ts";
import { type FileJournal, type FileRunEventLike, fileRunOf, journalPluginFile } from "./journal.ts";
import { type FileRegistry, makeFileRegistry } from "./registry.ts";
import { type FileRunner, makeFileRun } from "./run.ts";

/** The handlers' side of a run: what the runner asks of the caller's environment. */
export interface FileCaller {
  /** The author the invoker's records carry. */
  readonly authorOf?: (p: Principal) => string;
  /** An agent session's branch reach. */
  readonly sessionRootOf?: (p: Principal) => SessionReach | undefined;
  /** An `agent` or `mcp` invoker's read cursor on a branch id, read at invoke. */
  readonly seenOf?: (p: Principal, projectId: string, branch: string) => HostCommit["seen"];
}

export interface PluginFilesService {
  readonly registry: FileRegistry;
  readonly runner: FileRunner;
  /** Records one finished `plugin.file.run` to the diagnostics journal (8L Task 8, Decision 8). */
  readonly onRun?: (e: FileRunEventLike) => void;
  /** Binds the handlers' side (module docs); the first call wins. */
  bindCaller(c: FileCaller): void;
}

export class PluginFilesTag extends Context.Service<PluginFilesTag, PluginFilesService>()("finisherd/PluginFiles") {}

export interface ServerFilesDeps {
  /** Links resolved. */
  readonly serverData: string;
  readonly tables: PluginTables;
  /** The command registry that reads each installed manifest once (`serverPluginCommands`). */
  readonly commands: Pick<CommandRegistry, "rows" | "fileCommandsOf">;
  readonly host: PluginHost;
  readonly projects: Pick<ProjectRegistryShape, "resolveBranch" | "snapshot" | "txGet" | "dirOf">;
  /** The start-up sweep of export commit temporaries (the media wiring's), awaited before an export's record changes. */
  readonly swept?: PromiseLike<unknown> | undefined;
  /** Diagnostics journal for `plugin.file` v1 entries (Decision 8). */
  readonly journal?: FileJournal | undefined;
  readonly log?: ((level: "debug" | "warning", message: string) => void) | undefined;
  /** How long a direction waits for the engine's bind (`BIND_WAIT_MS`). */
  readonly bindWaitMs?: number;
}

/**
 * How long a direction handler waits for `bind` (#942 review round 3): the engine's start recovers
 * a job stopped in its `onSucceeded` hook while the engine layer is still being built, before
 * `main.ts` binds it, and that job's export or import must not fail for it.
 */
export const BIND_WAIT_MS = 60_000;

const unbound = () => finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run file commands yet", { kind: "plugin.file", reason: "engineNotBound" });

/** The server's file commands: the `plugin.file` kind (registered before the engine), and the service once the engine runs. */
export function serverPluginFiles(d: ServerFilesDeps) {
  const registry = makeFileRegistry({ commands: d.commands, grantsOf: (id): Permission[] => d.tables.grants(id).map((g) => JSON.parse(g) as Permission) });
  let runner: FileRunner | undefined;
  let caller: FileCaller = {};
  let engine: JobEngine | undefined;
  /** The waits for `bind` (#942 review round 4): each leaves the set when it ends, bound, timed out or interrupted. */
  const waiters = new Set<() => void>();
  /** `bind`, or the wait's end, whichever comes first; never what keeps the process alive. */
  const bindOrGiveUp = Effect.callback<void>((resume) => {
    const done = () => {
      clearTimeout(t);
      waiters.delete(done);
      resume(Effect.void);
    };
    const t = setTimeout(done, d.bindWaitMs ?? BIND_WAIT_MS);
    t.unref?.();
    waiters.add(done);
    return Effect.sync(() => {
      clearTimeout(t);
      waiters.delete(done);
    });
  });
  /** The runner, made with the engine (`bind`): its direction handlers run in the kind's hooks, which only an engine runs. */
  const made = (): FileRunner | undefined => {
    if (runner === undefined && engine !== undefined) {
      const e = engine;
      runner = makeFileRun({
        host: d.host,
        engine: e,
        projects: d.projects,
        // A later-bound caller is read at each use, never copied.
        authorOf: (p) => (caller.authorOf ?? chainAuthorOf)(p),
        sessionRootOf: (p) => caller.sessionRootOf?.(p),
        seenOf: (p, projectId, branch) => caller.seenOf?.(p, projectId, branch),
        serverData: d.serverData,
        ...(d.swept === undefined ? {} : { swept: d.swept }),
        log: (m) => d.log?.("warning", m),
      });
    }
    return runner;
  };
  const lazy =
    (direction: "import" | "export"): FileDirectionHandler =>
    (ctx) =>
      Effect.gen(function* () {
        if (made() === undefined) yield* bindOrGiveUp;
        const r = made();
        return r === undefined ? yield* Effect.fail(unbound()) : yield* r.directions[direction](ctx);
      });
  const directions = { import: lazy("import"), export: lazy("export") };
  return {
    registry,
    /** The kind's direction handlers (what a restart's recovered hook calls). */
    directions,
    /** How many handlers wait for the bind now (tests: an ended wait leaves none behind). */
    waiting: (): number => waiters.size,
    /** The `plugin.file` kind, its import and export directions served by the runner. */
    kind: fileKind({ serverData: d.serverData, host: d.host, tables: d.tables, directions }) as unknown as KindSpec,
    /** The started engine (`PluginWiring.bind`). */
    bind(e: JobEngine): void {
      engine = e;
      made();
      for (const w of [...waiters]) w();
    },
    /** The service for the handlers' layer, once the engine runs. */
    service(): PluginFilesService {
      const r = made();
      if (r === undefined) throw unbound();
      return {
        registry,
        runner: r,
        ...(d.journal === undefined
          ? {}
          : {
              onRun(e: FileRunEventLike): void {
                if (d.journal?.enabled !== true) return;
                journalPluginFile(d.journal, fileRunOf(e), (m) => d.log?.("warning", m));
              },
            }),
        bindCaller(c) {
          if (caller.authorOf === undefined && caller.sessionRootOf === undefined && caller.seenOf === undefined) caller = c;
        },
      };
    },
  };
}
