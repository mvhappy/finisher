// The signed `disable` advisories of the registries' trusted metadata, applied to the installed
// rows (8A Task 7; review, codex): a registry's revocations, all of them at once (at start and
// before every lifecycle step), and a refresh with its revocations as one uninterruptible step.
// The lifecycle calls these under its lock.
import type { FinError, RefreshApplied } from "@finisher/contracts";
import type { Registry } from "@finisher/fin-node";
import { type Cause, Effect, Exit, Option } from "effect";
import { attemptJson, finError, toFinError } from "../errors.ts";
import type { Audit } from "../control/audit.ts";
import type { PluginHostHooks } from "./host/processes.ts";
import type { PluginTables } from "./tables.ts";

type Revoked = RefreshApplied["revocations"][number];

/** Revocations read and not recorded: their transaction (state and audit rows) failed. */
class Unwritten {
  readonly error: FinError;
  constructor(error: FinError) {
    this.error = error;
  }
}

/** Who a revocation is audited as: the principal whose request applied it. */
export interface AuditedBy {
  readonly kind: string;
  readonly id: string;
}
/** The audit's principal of revocations no request applied (at start, before an enable). */
export const SYSTEM_ADVISORIES: AuditedBy = { kind: "system", id: "advisories" };

export interface AdvisoryDeps {
  readonly native: Registry;
  readonly tables: PluginTables;
  readonly clock: () => number;
  /** A code plugin's processes stop. */
  readonly stopCode: (id: string, opts?: Parameters<PluginHostHooks["stop"]>[1]) => Effect.Effect<void>;
  /** The audit log (`plugin.revoke` rows, written with `appendStrict` in the revocation's transaction). */
  readonly audit: Pick<Audit, "appendStrict">;
}

export function makeAdvisories({ native, tables, clock, stopCode, audit: log }: AdvisoryDeps) {
  /** A revocation's audit row, written with its state change: if it cannot be, neither is (it throws). */
  const audit = (r: Revoked, registryId: string, by: AuditedBy): void =>
    log.appendStrict({ kind: "plugin.revoke", principal: { kind: by.kind, id: by.id }, outcome: "ok", code: "PLUGIN_REVOKED", details: { pluginId: r.id, version: r.version, registryId, code: "PLUGIN_REVOKED" } });

  /**
   * Revokes the versions of registry `id` a signed `disable` advisory names (any principal's
   * refresh). Only rows verified under the root `id` has now: another root's advisories say
   * nothing about a package that root never signed (review M1). Each revocation's state change
   * and its audit row (as `by`'s) are one transaction, written before any process is waited for
   * (review, codex).
   */
  const revoke = (id: string, by: AuditedBy): Effect.Effect<Revoked[], FinError | Unwritten> =>
    Effect.gen(function* () {
      // The rows verified under the root `id` has now, whichever registry id they were installed
      // through (registries on one root share its metadata; an id reused on another root leaves
      // its old rows to the old root's registries). Read even with none: a sweep that ends a
      // root's hold must have read that root (review, codex).
      const root = tables.rootOf(id);
      const rows = root === undefined ? [] : tables.installed().filter((p) => p.state !== "revoked" && tables.installedFull(p.id)?.rootSha256 === root);
      const hits = yield* attemptJson<Revoked[]>(() => native.revocations(id, JSON.stringify(rows.map((p) => ({ id: p.id, version: p.version })))));
      // Read: a failure from here on is one of writing what was read (`Unwritten`).
      yield* Effect.mapError(Effect.try({
        try: () =>
          tables.store.tx(() => {
            for (const h of hits) {
              // A host-made disable (8I Decision 7): an enabled row's guards hold until a person acts; a
              // row already off keeps who switched it off, so a revocation never brings guards back.
              const on = rows.find((p) => p.id === h.id)?.enabled === true;
              tables.setState(h.id, false, "revoked", clock(), on ? "advisory" : undefined);
              audit(h, id, by);
            }
          }),
        catch: toFinError,
      }), (error) => new Unwritten(error));
      for (const h of hits) yield* stopCode(h.id, { fail: finError("PLUGIN_REVOKED", `${h.id} is revoked`, { plugin: h.id }) });
      return hits;
    });

  /**
   * Applies every signed `disable` advisory in the trusted metadata the installed rows do not
   * reflect yet, of every added registry (review, codex): a refresh commits the metadata natively
   * before the host applies it, and a disconnect, a failure after the commit or a dying process
   * could leave it unapplied; and registries that share one root share its metadata, so every
   * registry is read, whichever was refreshed. Idempotent (a revoked row is skipped), so it runs
   * after every refresh, at start before the job engine, and first in every approval and enable.
   * Uninterruptible: each registry's revocations and their audit rows (as `by`'s, the system's
   * without one) are one step. A registry whose metadata cannot be read is left to the next run,
   * except `required`, the registry of the plugin a step is for: its failure is the step's. One
   * that cannot be read `atStart` holds its plugins' jobs (`advisoriesHold`) until a sweep reads
   * it. The caller holds the lifecycle's lock.
   */
  const applyAdvisories = (by: AuditedBy = SYSTEM_ADVISORIES, required?: string, atStart = false): Effect.Effect<Revoked[], FinError> =>
    Effect.uninterruptible(
      Effect.gen(function* () {
        const out: Revoked[] = [];
        // The first revocation write that failed: every root is swept first (review, codex).
        let unwritten: FinError | undefined;
        for (const r of tables.registries()) {
          const read = yield* Effect.exit(revoke(r.id, by));
          if (Exit.isFailure(read)) {
            const error = Exit.findErrorOption(read);
            // Revocations read and not recorded (the transaction rolled back, an audit row could not
            // be written): the root's jobs are held until a sweep records them, the other roots are
            // still swept, and the step fails with the first write's error at the end, whatever it
            // was for (review, codex).
            if (Option.isSome(error) && error.value instanceof Unwritten) {
              unread(tables, r.rootSha256, true);
              unwritten ??= error.value.error;
              continue;
            }
            if (atStart) unread(tables, r.rootSha256, true);
            if (r.id === required) return yield* Effect.failCause(read.cause as Cause.Cause<FinError>);
            continue;
          }
          // This root's metadata was read: its hold (whichever registry id it was recorded through) ends.
          unread(tables, r.rootSha256, false);
          out.push(...read.value);
        }
        if (unwritten !== undefined) return yield* Effect.fail(unwritten);
        return out;
      }),
    );

  /**
   * Refreshes a registry (`refresh`, the registry's own step, which commits its trusted metadata)
   * and applies the advisories as one uninterruptible step under the lock (review, codex): from
   * the moment the native refresh starts, neither a disconnect nor an approval comes between the
   * metadata and its revocations, and a refresh that fails after its commit still applies them.
   * Nothing in it takes the lock again.
   */
  const refreshAndRevoke = <R>(by: AuditedBy, refresh: Effect.Effect<R, FinError>): Effect.Effect<{ refreshed: Exit.Exit<R, FinError>; revoked: Revoked[] }, FinError> =>
    Effect.uninterruptible(
      Effect.gen(function* () {
        const refreshed = yield* Effect.exit(refresh);
        // Another registry's unreadable metadata is left to the next run (`applyAdvisories`); a
        // revocation read and not recorded fails the refresh (its root held) rather than reporting
        // success while the plugin stays runnable (review, codex).
        const revoked = yield* applyAdvisories(by);
        return { refreshed, revoked };
      }),
    );

  return { applyAdvisories, refreshAndRevoke };
}

const UNREAD = "plugins.advisoriesUnread.";

/**
 * Records (or clears) that the advisories of trust root `root` could not be read at start: a
 * `meta` row, no migration. Keyed by the root, not the registry id (review, codex): only a read
 * of that root's metadata ends it, never one of another root under a reused id.
 */
function unread(tables: PluginTables, root: string, on: boolean): void {
  // In memory first, for this process, whatever the database does (Fable ruling on #877): a
  // database refusing the row still holds the root here, and the start sweep derives it again.
  if (on) heldHere.add(root);
  else heldHere.delete(root);
  try {
    const db = tables.store.db;
    if (on) db.prepare("INSERT INTO meta (key, value) VALUES (?, '1') ON CONFLICT (key) DO NOTHING").run(UNREAD + root);
    else db.prepare("DELETE FROM meta WHERE key = ?").run(UNREAD + root);
  } catch {
    // Not persisted: the in-memory hold stands, and the caller's own error is the one returned.
  }
}

/** The roots held in this process (`unread`): checked alongside the persisted rows. */
const heldHere = new Set<string>();

/**
 * Registry `id` (root `root`) was removed: the hold of its root ends with it unless another
 * registry still trusts that root (review, codex). The plugins installed from it then follow the
 * removal rules: they stay installed and run, no registry's advisories apply to them (none trusts
 * their root), and an update needs a person's plan naming a registry. Called in the removal's step.
 */
export function holdRemoved(tables: PluginTables, root: string): void {
  if (!tables.registries().some((r) => r.rootSha256 === root)) unread(tables, root, false);
}

/**
 * Drops every hold whose root no registry trusts any more: at start, in the reconciliation that
 * drops the rows of registries whose folders are gone, so a crash between a native removal and
 * `holdRemoved` holds nothing for ever (review, codex).
 */
export function dropOrphanHolds(tables: PluginTables): void {
  const roots = new Set(tables.registries().map((r) => r.rootSha256));
  const keys = tables.store.db.prepare("SELECT key FROM meta WHERE key LIKE ?").all(`${UNREAD}%`) as Array<{ key: string }>;
  for (const root of [...keys.map((k) => k.key.slice(UNREAD.length)), ...heldHere]) {
    if (!roots.has(root)) unread(tables, root, false);
  }
}

/**
 * The dispatch guard of a trust root whose advisories could not be read at start (review, codex):
 * a disable nobody applied may stand there, so the jobs of plugins verified under that root (the
 * installed row's `rootSha256`, its provenance) are refused (retryable) until a sweep reads the
 * root: a refresh, an approval or an enable, or the next start; or until no registry trusts the
 * root any more (`holdRemoved`). Other roots' jobs run.
 */
export function advisoriesHold(tables: PluginTables): (row: { readonly id: string; readonly rootSha256?: string | null | undefined }) => FinError | undefined {
  return (row) => {
    const keys = tables.store.db.prepare("SELECT key FROM meta WHERE key LIKE ?").all(`${UNREAD}%`) as Array<{ key: string }>;
    const held = new Set([...keys.map((k) => k.key.slice(UNREAD.length)), ...heldHere]);
    if (!held.has(row.rootSha256 as string)) return undefined;
    return finError(
      "PLUGIN_RUNTIME_UNAVAILABLE",
      `${row.id}'s registry's advisories are not all applied (its metadata could not be read at start, or a revocation could not be recorded), so its jobs wait`,
      { plugin: row.id, reason: "advisoriesUnread" },
      "Refresh its registry (finisherd registry refresh) or restart the server; its jobs run again once the check succeeds.",
    );
  };
}

/**
 * At start, before the job engine recovers and dispatches queued jobs (`pluginWiring`, which
 * `server.ts` builds first; review, codex): the advisories a previous process committed and did not
 * apply. No plugin process runs yet, so none is stopped.
 */
export const applyAdvisoriesAtStart = (d: Omit<AdvisoryDeps, "stopCode">): Effect.Effect<Revoked[], FinError> =>
  makeAdvisories({ ...d, stopCode: () => Effect.void }).applyAdvisories(SYSTEM_ADVISORIES, undefined, true);
