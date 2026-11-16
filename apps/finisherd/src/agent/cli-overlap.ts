// A CLI home whose inventory-walked folders reach into what the session may write (review 7D
// codexo-12 C; spec §7.4): refused when the session's sandbox opens. The guard fails closed on any
// source it cannot judge (`cli-inventory.ts`), so an agent able to write inside a walked folder (a
// home folder linked into its workspace) could plant a per-process link there and lock every reader
// of the shared home out. Refusing the layout at the start, with the folder named, is preferred to
// leaving that folder out of the walk: a folder the agent can write is no credential store the guard
// can protect, and the user should know rather than have it quietly unguarded. fin-node-free.
import type { Harness } from "@finisher/contracts";
import { finError } from "../errors.ts";
import { type CliHomeRule, ruleFor } from "./cli-home-rule.ts";
import { inventory } from "./cli-inventory.ts";
import { hostEnv, type PathEnv, within } from "./cli-paths.ts";

/**
 * Throws `PROVIDER_UNAVAILABLE {reason: "inventoryWritable", folder}` when a folder the inventory
 * walks (in either scope) lies in one of `writable` (resolved), or, walked whole, holds one.
 */
export function refuseWritableInventory(rule: CliHomeRule, writable: readonly string[], harness: Harness, env: PathEnv = hostEnv()): void {
  const real = (p: string) => {
    try {
      return env.realpath(p);
    } catch {
      return p;
    }
  };
  const roots = [...new Set(writable.flatMap((w) => [w, real(w)]))];
  for (const r of [ruleFor(rule, true), ruleFor(rule, false)]) {
    for (const f of inventory(r, env).walked) {
      const hit = roots.find((w) => within(f.real, w, env) || (f.whole && within(w, f.real, env)));
      if (hit === undefined) continue;
      throw finError(
        "PROVIDER_UNAVAILABLE",
        `the CLI home's folder ${f.dir} (at ${f.real}) lies where this session can write (${hit}), so the agent could lock the CLI-home guard; the session is not started`,
        { harness, reason: "inventoryWritable", folder: f.dir, real: f.real, writable: hit },
        `Move or unlink ${f.dir} so that it no longer points into a session's workspace, shared workspace or memory folder, then start the session again.`,
      );
    }
  }
}
