// `settings.write {path, value}` (5B Decision 27; `settings.admin`, human-only, confirmed on the
// console): the value is checked against its section's schema (`SETTINGS_INVALID`,
// `LISTEN_NEEDS_TLS`; a files-mode pair is checked before anything is written,
// `TLS_FILES_INVALID`), written into `settings.json`'s `server` section keeping every other key
// (`patchSection`: a file that does not parse is never overwritten), audited `settings.write
// {path}` (never the value), then applied live: the remote listener starts, restarts or stops
// only on a `listen` or `tls` change, and takes new `origins`, `hosts` or `publicUrl` in place;
// `server.origins` is read as the file changes; `server.projectRoots` is read by each path
// check; `server.loopback` takes effect at the next start. With `FIN_LISTEN` set, the remote
// listener follows the environment, not the file.
//
// A failed apply puts the file and the listener back and answers the error, except when the
// change stops or restarts the very listener the request came in on (a device over `wss`,
// CTRL-3): its connection would close before any reply. Then the answer comes first, and the
// apply runs once it is written, in a fiber of its own that nothing interrupts; a failure
// there still puts the file and the listener back, warns in `server.status` and is audited
// `settings.write {path}` with outcome `failed`. The apply waits for that request's own reply
// (`Link.afterReply(f, requestId)`), not the next reply of any request on the connection.
//
// Every write of one server data is serialised (one permit, shared by every transport), and a
// deferred apply keeps it until it has applied or rolled back: a later write never interleaves
// with it, so neither the deferred apply's config nor its rollback snapshot can be stale.
import { type FinError, isDevice, type SettingsPath } from "@finisher/contracts";
import type { Transport } from "../connections.ts";
import { resolve } from "node:path";
import { Effect, Semaphore } from "effect";
import { chainOf } from "../chain/chain.ts";
import { readFileSync } from "node:fs";
import { ServerStartError, settingsPath } from "../config.ts";
import type { Audit } from "../control/audit.ts";
import { finError, finErrorRaw, toFinError } from "../errors.ts";
import { patchSection } from "../settings-write.ts";
import { filesPair, RemoteListener } from "./remote.ts";
import { checkSetting, readServerSettings, type RemoteSettings, remoteConfigOf } from "./server-settings.ts";
import type { HandlerCtx } from "../handler-ctx.ts";

type Guard = <A, R>(tag: string, self: Effect.Effect<A, FinError, R>) => Effect.Effect<A, FinError, R>;

const KEYS: Record<SettingsPath, string> = {
  "server.remote": "remote",
  "server.projectRoots": "projectRoots",
  "server.origins": "origins",
  "server.loopback": "loopback",
  "server.ingest": "ingest",
};

/** The `server` section's `key` now, as stored. */
function readSection(serverData: string, key: string): unknown {
  try {
    return (JSON.parse(readFileSync(settingsPath(serverData), "utf8")) as { server?: Record<string, unknown> })?.server?.[key];
  } catch {
    return undefined;
  }
}

const asFinError = (e: unknown): FinError =>
  e instanceof ServerStartError ? finErrorRaw(e.code, e.message, e.details, e.fix) : toFinError(e);

/** Writes `path` (checked) into `settings.json` and audits it; the stored value. */
export function patchSettings(serverData: string, path: SettingsPath, value: unknown): unknown {
  const checked = checkSetting(path, value);
  if (path === "server.remote") {
    const r = checked as RemoteSettings;
    if (r.enabled && r.tls?.mode === "files") filesPair(r.tls.certFile, r.tls.keyFile);
  }
  patchSection(serverData, "server", { [KEYS[path]]: checked });
  return checked;
}

export interface SettingsDeps {
  readonly guard: Guard;
  readonly serverData: string;
  readonly remote: RemoteListener;
  readonly audit: Audit;
  readonly env?: NodeJS.ProcessEnv;
  /** The transport these handlers serve (`wss`: the remote listener's). */
  readonly transport?: Transport;
  /** Runs `f` once the reply to this client's request `requestId` was written. */
  readonly afterReply?: (clientId: number, requestId: string) => ((f: () => void) => void) | undefined;
}

/** One permit per server data: every `settings.write`, its apply and its rollback hold it. */
const writeLocks = new Map<string, Semaphore.Semaphore>();
const lockOf = (serverData: string): Semaphore.Semaphore => {
  const key = resolve(serverData);
  let lock = writeLocks.get(key);
  if (lock === undefined) writeLocks.set(key, (lock = Semaphore.makeUnsafe(1)));
  return lock;
};
/** A deferred apply whose reply was never written (the connection went first) still runs then. */
const DEFERRED_FALLBACK_MS = 5_000;

export function settingsHandlers(d: SettingsDeps) {
  return {
    "settings.write": ({ path, value }: { path: SettingsPath; value: unknown }, options: object) => {
      const lock = lockOf(d.serverData);
      /** Set when a deferred apply took over the permit (it releases it when done). */
      let handedOff = false;
      const write = Effect.gen(function* () {
        // A device cannot widen its own reach (review of Task 11): its roots, or TLS files it
        // would have the server read; nor lift the disk headroom or the expiry of its own uploads
        // (remote ingest, owner decision 3). The owner sets those from the console.
        const by = chainOf(options)?.principal;
        if (by !== undefined && isDevice(by)) {
          const files = path === "server.remote" && (value as { tls?: { mode?: unknown } } | null)?.tls?.mode === "files";
          if (path === "server.projectRoots" || path === "server.ingest" || files) {
            return yield* Effect.fail(
              finError("PATH_NOT_ALLOWED", "a device cannot change the server's roots, ingest limits or certificate files", { reason: "deviceSettings", path }, "Ask the owner to change it at the server's own console."),
            );
          }
        }
        const before = readSection(d.serverData, KEYS[path]);
        yield* Effect.try({ try: () => patchSettings(d.serverData, path, value), catch: asFinError });
        const env = d.env ?? process.env;
        const principal = { kind: by?.kind ?? "anonymous", id: by?.id ?? "" };
        if (path === "server.remote" && (env.FIN_LISTEN ?? "") === "") {
          const previous = d.remote.config();
          const config = remoteConfigOf(readServerSettings(d.serverData), env);
          // Not applied: the file and the listener go back to what they were.
          const rollback = Effect.suspend(() => {
            patchSection(d.serverData, "server", { [KEYS[path]]: before ?? null });
            return previous === undefined ? Effect.void : Effect.ignore(d.remote.apply(previous));
          });
          if (d.transport === "wss" && RemoteListener.restarts(previous, config)) {
            const later = Effect.uninterruptible(
              Effect.catch(d.remote.apply(config), (e) =>
                Effect.andThen(rollback, () =>
                  Effect.sync(() => {
                    d.remote.noteStartFailure(e);
                    d.audit.append({ kind: "settings.write", principal, outcome: "failed", code: e.code, details: { path } });
                  }),
                ),
              ),
            );
            let started = false;
            const run = () => {
              if (started) return;
              started = true;
              clearTimeout(fallback);
              Effect.runFork(Effect.ensuring(later, lock.release(1)));
            };
            const fallback = setTimeout(run, DEFERRED_FALLBACK_MS);
            fallback.unref();
            const { client, requestId } = options as { client?: { id?: unknown }; requestId?: unknown };
            const after = typeof client?.id === "number" && requestId !== undefined ? d.afterReply?.(client.id, String(requestId)) : undefined;
            d.audit.append({ kind: "settings.write", principal, outcome: "ok", details: { path } });
            handedOff = true;
            if (after === undefined) run();
            else after(run);
            return { path };
          }
          const failed = yield* Effect.flip(Effect.mapError(d.remote.apply(config), asFinError)).pipe(Effect.option);
          if (failed._tag === "Some") {
            yield* rollback;
            return yield* Effect.fail(failed.value);
          }
        }
        d.audit.append({ kind: "settings.write", principal, outcome: "ok", details: { path } });
        return { path };
      });
      // The permit is released here unless a deferred apply took it over.
      const held = Effect.acquireUseRelease(lock.take(1), () => write, () => (handedOff ? Effect.void : lock.release(1)));
      return d.guard("settings.write", held);
    },
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) =>
  settingsHandlers({
    guard: ctx.guard,
    serverData: ctx.admin.control.serverData ?? "",
    remote: ctx.remoteListener,
    audit: ctx.audit,
    transport: ctx.connections.transport,
    afterReply: (clientId, requestId) => {
      const link = ctx.connections.link(clientId);
      return link?.afterReply === undefined ? undefined : (f) => link.afterReply!(f, requestId);
    },
  });
