// The RPC handlers of file commands (8L Task 7): `plugin.file.list` and `plugin.file.run`, served
// where the plugin host runs (`PluginFilesTag`; without it both answer `PLUGIN_RUNTIME_UNAVAILABLE`).
// A run, in order (the work after step 2 is `run.ts`'s, Tasks 5 and 6):
// 1. the name resolves to an enabled plugin's file command the caller may run (`PLUGIN_NOT_FOUND`):
//    an import is hidden from a phone or web client (a paired device of platform `ios`, `android`
//    or `web`, Decision 4) as a name nobody listed, until remote ingest lands;
// 2. `args` pass the command's schema (`PLUGIN_COMMAND_ARGS {problems}`), and the request names
//    what its direction needs (an import's `from`, an export's optional `out`; `INVALID_REQUEST
//    {field}` for the other's or a missing one) before any job;
// 3. an import's `from` is resolved for the caller as `asset.probe` resolves a path (an agent's
//    only under its workspace; `input.ts`), then `runImport` holds the branch's snapshot, runs
//    the plugin and commits its transaction as the invoker's own (`tx.commit` through the chain,
//    as a command's commit); an export runs `runExport` (the files placed under the exports
//    folder, or the person's `out`);
// 4. a publish (Task 10) is `PLUGIN_RUNTIME_UNAVAILABLE {reason: publishNotServed}`.
// The answer is tagged by direction (`PluginFileRunResult`).
import { actsForAgent, type FinError, isAgentSession, isDevice, type Principal } from "@finisher/contracts";
import type { Permission, PluginCommandRunResult, PluginFileList, PluginFileRunRequest, PluginFileRunResult } from "@finisher/core-types";
import { Effect } from "effect";
import { authorizationIn } from "../../agent/egress-authorization.ts";
import { chainOf, spendGrant } from "../../chain/chain.ts";
import { authorOf, stampedAuthor } from "../../chain/policy.ts";
import { type ChainProjects, rootsOf } from "../../chain/resolve.ts";
import { finError } from "../../errors.ts";
import type { HandlerCtx } from "../../handler-ctx.ts";
import { type CommitAsInvoker } from "../host/commit-tx.ts";
import { withHostCommit } from "../host/commit-channel.ts";
import { callerOf } from "../host/command-data.ts";
import { sessionReach } from "../host/rights.ts";
import { resolveFileSource } from "./input.ts";
import { type FileRunEventLike } from "./journal.ts";
import { type FileEntry, type FileView } from "./registry.ts";
import { type PluginFilesService } from "./service.ts";

type Handler = (payload: unknown, options: object) => Effect.Effect<unknown, FinError>;

/** The platforms whose clients cannot import yet (Decision 4). */
export const NO_IMPORT_PLATFORMS: ReadonlyArray<string> = ["ios", "android", "web"];

export interface FileHandlerDeps {
  readonly service: PluginFilesService | undefined;
  /** What `resolveFileSource` reads (the chain's projects, the server's allowed roots). */
  readonly projects: ChainProjects;
  /** The chained handlers (`withChain`'s result), read when a run commits. */
  readonly chained: () => Record<string, Handler>;
  /** The platform of the paired device a principal is, if it is one. */
  readonly platformOf: (p: Principal) => string | undefined;
  readonly guard: <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;
}

/** The store's `CONFLICT` of an import that could not be rebased: its details, the revision the plugin saw and what it proposed. */
const conflict = (name: string, r: PluginCommandRunResult): FinError =>
  finError("CONFLICT", `${name}'s change conflicts with a commit made since: nothing was committed`, { ...(r.details !== null && typeof r.details === "object" && !Array.isArray(r.details) ? r.details : {}), name, rev: r.rev ?? null, ops: r.ops ?? [] }, "run the command again: it starts from the branch's head");

const unavailable = (): FinError => finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run file commands", {});

const wrongField = (name: string, field: string, direction: string): FinError =>
  finError("INVALID_REQUEST", `${field} is not for ${direction} ${name}`, { field, name }, field === "from" ? "an import names the file it reads with from" : `${field} is for ${field === "out" ? "an export" : "an import"}`);

const needsFrom = (name: string): FinError => finError("INVALID_REQUEST", `${name} is an import: it needs from, the file it reads`, { field: "from", name }, "pass from, a path on the server");

export function fileHandlers(d: FileHandlerDeps) {
  const principalOf = (options: object): Principal | undefined => chainOf(options)?.principal;
  /** What the caller sees of the file commands (Decision 4). */
  const viewOf = (p: Principal): FileView => ({ imports: !NO_IMPORT_PLATFORMS.includes(d.platformOf(p) ?? "") });

  const list = (_: object, options: object): Effect.Effect<PluginFileList, FinError> =>
    Effect.suspend(() => {
      const p = principalOf(options);
      if (d.service === undefined || p === undefined) return Effect.fail(unavailable());
      return d.service.registry.list(p, viewOf(p));
    });

  const run = (s: PluginFilesService, p: Principal, req: PluginFileRunRequest, options: object): Effect.Effect<PluginFileRunResult, FinError> => {
    const started = Date.now();
    const caller = callerOf(options);
    let resolved: FileEntry | undefined;
    let bytesIn: number | undefined;
    const report = (extra: Omit<FileRunEventLike, "plugin" | "command" | "direction" | "ms">) =>
      Effect.sync(() => {
        if (s.onRun === undefined || resolved === undefined) return;
        s.onRun({
          plugin: resolved.info.plugin,
          command: resolved.command.name,
          direction: resolved.command.direction,
          ...(bytesIn === undefined ? {} : { bytesIn }),
          ...(req.dryRun === true ? { dryRun: true } : {}),
          ms: Date.now() - started,
          ...extra,
        });
      });
    const body = Effect.gen(function* () {
      const entry = yield* s.registry.resolve(p, req.name, viewOf(p));
      resolved = entry;
      const checked = entry.args.validate(req.args ?? {});
      if (!checked.ok) return yield* Effect.fail(finError("PLUGIN_COMMAND_ARGS", `the arguments of ${entry.info.name} do not match its schema`, { name: entry.info.name, problems: checked.problems }, "Check the command's arguments with `fin plugin files`."));
      const [id, version] = [entry.row.id, entry.row.version];
      const plugin = { id, version, grants: entry.grants as Permission[] };
      const base = { projectId: req.projectId, ...(req.branch === undefined || req.branch === null ? {} : { branch: req.branch }), plugin, command: entry.command, args: req.args ?? {} };
      const direction = entry.command.direction;
      // What the command rules decided for this call (`plugin.command.run`'s way): the plugin is
      // checked again before any job (`drift`), the call's one-time grant spent at the submit.
      const authorization = authorizationIn(options);
      const decided = { ...(authorization === undefined ? {} : { authorization }), spend: () => spendGrant(options) };
      if (direction === "import") {
        if (req.out != null) return yield* Effect.fail(wrongField(req.name, "out", "import"));
        if (req.from == null) return yield* Effect.fail(needsFrom(req.name));
        const projectDir = d.projects.dirOf(req.projectId);
        if (projectDir === undefined) return yield* Effect.fail(finError("PROJECT_NOT_FOUND", `project ${req.projectId} is not open`, { projectId: req.projectId }));
        // The invoker's own `tx.commit`, on its own connection, through every stage of the chain.
        const commit: CommitAsInvoker = (projectId, tx, generation, opts) =>
          Effect.suspend(() => {
            const h = d.chained()["tx.commit"];
            if (h === undefined) return Effect.fail(finError("INTERNAL", "tx.commit is not served", {}));
            return h({ projectId, tx, ...(generation === undefined ? {} : { generation }) }, withHostCommit(options, opts)) as Effect.Effect<never, FinError>;
          });
        const source = yield* resolveFileSource({ principal: p, projects: d.projects, projectId: req.projectId, projectDir, path: req.from });
        const done = yield* s.runner.runImport(p, { ...base, source, ...(req.dryRun === true ? { dryRun: true } : {}), commit, decided, caller, onMeasured: (b) => void (bytesIn = b) });
        // A conflict is the error `CONFLICT`, as `fin` says it for a command's: nothing was committed.
        if (done.outcome === "conflict") return yield* Effect.fail(conflict(entry.info.name, done));
        return { direction: "import" as const, result: { outcome: done.outcome, ...(done.txId == null ? {} : { txId: done.txId }), ...(done.rev == null ? {} : { rev: done.rev }), ...(done.ops == null ? {} : { ops: done.ops }), ...(done.dryRun == null ? {} : { dryRun: done.dryRun }) } };
      }
      if (req.from != null) return yield* Effect.fail(wrongField(req.name, "from", "export"));
      if (req.dryRun === true) return yield* Effect.fail(wrongField(req.name, "dryRun", "export"));
      if (direction === "export") {
        // The destination the job will use (the default folder too) is checked against the caller's
        // roots, a paired device's allowed ones: `outFile` checked the `out` as sent. An agent has
        // its workspace's own confinement (`exportTarget`), a person on the server no roots.
        const roots = actsForAgent(p) ? undefined : yield* rootsOf(p, d.projects, req.projectId);
        const done = yield* s.runner.runExport(p, { ...base, ...(req.out == null ? {} : { out: req.out }), ...(roots === undefined ? {} : { roots }), decided, caller });
        return { direction: "export" as const, files: done.files };
      }
      return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not publish through file commands yet", { kind: "plugin.file", reason: "publishNotServed" }));
    });
    return body.pipe(
      Effect.tap((r) => {
        if (r.direction === "import") {
          const outcome = r.result.outcome === "accepted" || r.result.outcome === "rebased" ? r.result.outcome : req.dryRun === true ? "accepted" : "ok";
          return report({ outcome, ...(r.result.txId == null ? {} : { txId: r.result.txId }) });
        }
        const bytesOut = r.files.reduce((sum, f) => sum + f.bytes, 0);
        return report({ outcome: "ok", bytesOut, filesOut: r.files.length });
      }),
      Effect.tapError((e) => report({ outcome: "error", code: e.code })),
    );
  };

  return {
    "plugin.file.list": (payload: object, options: object) => d.guard("plugin.file.list", list(payload, options)),
    "plugin.file.run": (req: PluginFileRunRequest, options: object) =>
      d.guard(
        "plugin.file.run",
        Effect.suspend(() => {
          const p = principalOf(options);
          if (d.service === undefined || p === undefined) return Effect.fail(unavailable());
          return run(d.service, p, req, options);
        }),
      ),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const sessionOf = (p: Principal) => ctx.agents.store.get(p.id);
  const author = (p: Principal) => ctx.hooks.authorOf?.(p);
  // The runner is the server's one: the first transport's caller side stands for them all.
  ctx.pluginFiles?.bindCaller({
    authorOf: (p) => stampedAuthor(p, { authorOf: author }) ?? authorOf(p),
    sessionRootOf: (p) => (isAgentSession(p) ? sessionReach(sessionOf(p)) : undefined),
    seenOf: (p, projectId, branch) => {
      const a = actsForAgent(p) ? stampedAuthor(p, { authorOf: author }) : undefined;
      return a === undefined ? undefined : { branch, cursor: ctx.agents.store.cursors.get(a, projectId, branch) };
    },
  });
  const files = fileHandlers({
    service: ctx.pluginFiles,
    projects: ctx.projects,
    chained: () => ctx.chained.current,
    platformOf: (p) => (isDevice(p) ? ctx.deviceAccess.devices.get(p.id)?.platform : undefined),
    guard: ctx.guard,
  });
  return {
    "plugin.file.list": (payload: object, options: object) => files["plugin.file.list"](payload, options),
    "plugin.file.run": (payload: unknown, options: object) => files["plugin.file.run"](payload as PluginFileRunRequest, options),
  };
};
