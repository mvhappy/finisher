// What a person's refresh of a registry does with the newer versions it lists of the plugins
// installed from it (8A Decision 23, spec §5.3; owner decision 2026-11-30, Gitea #877):
//   - a content pack with automatic updates on takes the newer version when `autoUpdatable`
//     admits its plan: nothing added or widened, no warning that needs a person;
//   - an update that asks for more (`asksMore`: an added or widened permission, `net` and
//     `secrets` above all, or more risk) is never installed, by this or any other path: the
//     installed version keeps running and the update is recorded as pending (`pending-updates.ts`)
//     with its diff, for the person to accept with `plugin update`;
//   - anything else is left to the person's own plan, as before.
// A plugin whose newer version signs the same permissions digest as the installed one is not
// fetched (it cannot ask for more); a pending record that still holds is not fetched again.
// An agent's refresh does none of this (`Asker.present`, #242): it neither installs nor stages.
import type { FinError, PendingFound } from "@finisher/contracts";
import type { InstallPlan, Listing, PluginInfo } from "@finisher/core-types";
import { Effect } from "effect";
import { attempt, attemptJson } from "../errors.ts";
import { asksMore, type PendingUpdates, versionsIn } from "./pending-updates.ts";
import { autoUpdatable, type PlanDeps } from "./plans.ts";
import { installedBy } from "./provenance.ts";
import type { Asker } from "./registries.ts";

export interface RefreshUpdateDeps<I> {
  readonly native: PlanDeps["native"];
  readonly tables: PlanDeps["tables"];
  readonly clock: () => number;
  readonly pending: PendingUpdates;
  /** A person's update plan of `id` from `registry` (an automatic update's own: not counted). */
  readonly stage: (id: string, registry: string, by: Asker) => Effect.Effect<InstallPlan, FinError>;
  /** Installs `plan` as `by` (the approval's checks and placement). */
  readonly commit: (plan: InstallPlan, by: Asker) => Effect.Effect<I, FinError>;
}

/**
 * Whether `registry` signs the same permissions for the installed version and version `to`. The
 * index's entry for the installed version speaks for the installed package only while it still
 * lists the target that was installed (`targetSha256`): a re-signed installed version may carry
 * other permissions than the ones granted (review, codex).
 */
function samePermissions(infos: ReadonlyArray<PluginInfo>, registry: string, installed: { readonly version: string; readonly targetSha256?: string | undefined }, to: string): boolean {
  const versions = versionsIn(infos, registry);
  const have = versions.find((v) => v.version === installed.version);
  if (have === undefined || installed.targetSha256 === undefined || have.sha256 !== installed.targetSha256) return false;
  return have.permissionsDigest === versions.find((v) => v.version === to)?.permissionsDigest;
}

/** A person's refresh of `registry`: the automatic updates it installed and the updates that wait (see the file comment). */
export function refreshUpdates<I>(deps: RefreshUpdateDeps<I>, registry: string, by: Asker): Effect.Effect<{ updated: I[]; pending: PendingFound[] }, never> {
  return Effect.gen(function* () {
    const updated: I[] = [];
    const found: PendingFound[] = [];
    if (!by.present) return { updated, pending: found };
    const { native, tables, pending } = deps;
    // Only what was verified under the root `registry` has now (review M1).
    const rows = tables
      .installed()
      .filter((p) => p.registryId === registry && installedBy.byRegistry(p) && p.state !== "revoked")
      .filter((p) => tables.installedRootMatches(p.id));
    if (rows.length === 0) return { updated, pending: found };
    const listed = yield* Effect.orElseSucceed(attemptJson<Listing[]>(() => native.search(JSON.stringify({ registry }))), () => [] as Listing[]);
    const latest = new Map(listed.map((l) => [l.id, l.latest] as const));
    for (const p of rows) {
      const to = latest.get(p.id);
      if (to === undefined || to === p.version) {
        pending.clear(p.id);
        continue;
      }
      const auto = p.kind === "content" && p.autoUpdate;
      if (!auto) {
        const infos = yield* Effect.orElseSucceed(attemptJson<PluginInfo[]>(() => native.info(p.id)), () => [] as PluginInfo[]);
        const held = pending.current(p.id, infos);
        if (held?.version === to) {
          found.push(held);
          continue;
        }
        if (samePermissions(infos, registry, { version: p.version, targetSha256: tables.installedFull(p.id)?.targetSha256 }, to)) {
          pending.clear(p.id);
          continue;
        }
      }
      const staged = yield* Effect.option(deps.stage(p.id, registry, by));
      if (staged._tag === "None") continue;
      const plan = staged.value;
      if (auto && autoUpdatable(plan)) {
        const done = yield* Effect.option(deps.commit(plan, by));
        if (done._tag === "Some") updated.push(done.value);
        continue;
      }
      tables.deletePlan(plan.planId);
      yield* Effect.ignore(attempt(() => native.discardPlan(plan.planId)));
      if (plan.action === "update" && asksMore(plan)) found.push(pending.record(plan, deps.clock()));
      else pending.clear(p.id);
    }
    return { updated, pending: found };
  });
}
