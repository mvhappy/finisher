// The signed `disable` advisories of the registries' trusted metadata, applied to the installed
// rows (8A Task 7; review, codex): a registry's revocations, all of them at once (at start and
// before every lifecycle step), and a refresh with its revocations as one uninterruptible step.
// The lifecycle calls these under its lock.
import type { FinError, RefreshApplied } from "@finisher/contracts";
import type { Registry } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { attemptJson, finError } from "../errors.ts";
import type { Audit } from "../control/audit.ts";
import type { PluginHostHooks } from "./host/processes.ts";
import type { PluginTables } from "./tables.ts";

type Revoked = RefreshApplied["revocations"][number];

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
  /** The audit log (`plugin.revoke` rows). */
  readonly audit: Pick<Audit, "append">;
}

export function makeAdvisories({ native, tables, clock, stopCode, audit: log }: AdvisoryDeps) {
  /** Each revocation's audit row, written in the step that applied it. */
  const audit = (revoked: ReadonlyArray<Revoked>, by: AuditedBy = SYSTEM_ADVISORIES): void => {
    for (const r of revoked) {
      const registryId = tables.installedOne(r.id)?.registryId;
      log.append({ kind: "plugin.revoke", principal: { kind: by.kind, id: by.id }, outcome: "ok", code: "PLUGIN_REVOKED", details: { pluginId: r.id, version: r.version, ...(registryId === undefined ? {} : { registryId }), code: "PLUGIN_REVOKED" } });
    }
  };

  /**
   * Revokes the versions of registry `id` a signed `disable` advisory names (any principal's
   * refresh). Only rows verified under the root `id` has now: another root's advisories say
   * nothing about a package that root never signed (review M1).
   */
  const revoke = (id: string): Effect.Effect<Revoked[], FinError> =>
    Effect.gen(function* () {
      const rows = tables.installed().filter((p) => p.registryId === id && p.state !== "revoked" && tables.installedRootMatches(p.id));
      if (rows.length === 0) return [];
      const hits = yield* attemptJson<Revoked[]>(() => native.revocations(id, JSON.stringify(rows.map((p) => ({ id: p.id, version: p.version })))));
      for (const h of hits) {
        // A host-made disable (8I Decision 7): an enabled row's guards hold until a person acts; a
        // row already off keeps who switched it off, so a revocation never brings guards back.
        const on = rows.find((p) => p.id === h.id)?.enabled === true;
        tables.setState(h.id, false, "revoked", clock(), on ? "advisory" : undefined);
        yield* stopCode(h.id, { fail: finError("PLUGIN_REVOKED", `${h.id} is revoked`, { plugin: h.id }) });
      }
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
   * except `required`, the registry of the plugin a step is for: its failure is the step's.
   * The caller holds the lifecycle's lock.
   */
  const applyAdvisories = (by?: AuditedBy, required?: string): Effect.Effect<Revoked[], FinError> =>
    Effect.uninterruptible(
      Effect.gen(function* () {
        const out: Revoked[] = [];
        for (const r of tables.registries()) {
          const read = yield* Effect.exit(revoke(r.id));
          if (Exit.isFailure(read)) {
            if (r.id === required) return yield* Effect.failCause(read.cause);
            continue;
          }
          audit(read.value, by);
          out.push(...read.value);
        }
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
  const refreshAndRevoke = <R>(by: AuditedBy, refresh: Effect.Effect<R, FinError>): Effect.Effect<{ refreshed: Exit.Exit<R, FinError>; revoked: Revoked[] }> =>
    Effect.uninterruptible(
      Effect.gen(function* () {
        const refreshed = yield* Effect.exit(refresh);
        const revoked = yield* Effect.orElseSucceed(applyAdvisories(by), () => [] as Revoked[]);
        return { refreshed, revoked };
      }),
    );

  return { revoke, applyAdvisories, refreshAndRevoke };
}

/**
 * At start, before the job engine recovers and dispatches queued jobs (`pluginWiring`, which
 * `main.ts` builds first; review, codex): the advisories a previous process committed and did not
 * apply. No plugin process runs yet, so none is stopped.
 */
export const applyAdvisoriesAtStart = (d: Omit<AdvisoryDeps, "stopCode">): Effect.Effect<Revoked[], FinError> =>
  makeAdvisories({ ...d, stopCode: () => Effect.void }).applyAdvisories();
