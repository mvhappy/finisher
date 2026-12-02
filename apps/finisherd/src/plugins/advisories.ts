// The signed `disable` advisories of the registries' trusted metadata, applied to the installed
// rows (8A Task 7; review, codex): a registry's revocations, all of them at once (at start and
// before every lifecycle step), and a refresh with its revocations as one uninterruptible step.
// The lifecycle calls these under its lock.
import type { FinError, RefreshApplied } from "@finisher/contracts";
import type { Registry } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { attemptJson, finError } from "../errors.ts";
import type { PluginHostHooks } from "./host/processes.ts";
import type { PluginTables } from "./tables.ts";

type Revoked = RefreshApplied["revocations"][number];

export interface AdvisoryDeps {
  readonly native: Registry;
  readonly tables: PluginTables;
  readonly clock: () => number;
  /** A code plugin's processes stop. */
  readonly stopCode: (id: string, opts?: Parameters<PluginHostHooks["stop"]>[1]) => Effect.Effect<void>;
}

export function makeAdvisories({ native, tables, clock, stopCode }: AdvisoryDeps) {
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
   * reflect yet, of every registry a row came from (review, codex): a refresh commits the metadata
   * natively before the host applies it, and a disconnect, a failure after the commit or a dying
   * process could leave it unapplied. Idempotent (a revoked row is skipped), so it runs with every
   * refresh, at start and before every approval and enable; a registry whose metadata cannot be
   * read is left to the next run. The caller holds the lock.
   */
  const applyAdvisories = (): Effect.Effect<Revoked[]> =>
    Effect.gen(function* () {
      const ids = [...new Set(tables.installed().flatMap((p) => (p.registryId === undefined || p.state === "revoked" ? [] : [p.registryId])))].sort();
      const out: Revoked[] = [];
      for (const id of ids) out.push(...(yield* Effect.orElseSucceed(revoke(id), () => [] as Revoked[])));
      return out;
    });
  /**
   * Refreshes `registry` (`refresh`, the registry's own step, which commits its trusted metadata)
   * and applies its advisories as one uninterruptible step under the lock (review, codex): from
   * the moment the native refresh starts, neither a disconnect nor an approval comes between the
   * metadata and its revocations, and a refresh that fails after its commit still applies them.
   * Nothing in it takes the lock again.
   */
  const refreshAndRevoke = <R>(registry: string, refresh: Effect.Effect<R, FinError>): Effect.Effect<{ refreshed: Exit.Exit<R, FinError>; revoked: Revoked[] }> =>
    Effect.uninterruptible(
      Effect.gen(function* () {
        const refreshed = yield* Effect.exit(refresh);
        const revoked = yield* Effect.orElseSucceed(revoke(registry), () => [] as Revoked[]);
        return { refreshed, revoked };
      }),
    );

  return { revoke, applyAdvisories, refreshAndRevoke };
}
