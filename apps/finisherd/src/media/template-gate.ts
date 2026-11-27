// The template commit gate (6D Decision 27, owner 2026-11-14, Owner question 9 (b)): the server's
// commit path (`ProjectRegistry.commit`: `tx.commit`, and every RPC that commits ops through it)
// refuses to commit an `asset.add` of kind `lottieTemplate` whose file has no passing
// `media.templateCheck` verdict. The gate always probes the op's file into a staging copy and
// asks the verdict of those bytes (their BLAKE3, `template-check.ts`; 6D Decision 29, owner
// 2026-11-17): a kept one answers at once (`asset.probe` checked the file before `fin asset add`
// commits it), else the check runs and the gate waits. There is no lookup by fingerprint: two
// files that share one (it samples a file of 192 KiB or more) are each checked. It runs before
// the commit lock is taken, so a check never holds up other commits. Every template a commit
// adds is checked within one deadline (`TEMPLATE_CHECK_WAIT_MS`, the budget table's
// `serverWaitMs.svgCheck`), and `fin` reads a `tx.commit` that adds one with that wait plus its
// slack (`crates/fin/src/budget.rs`, `held`), so a slow check is never a false `SERVER_TIMEOUT`.
// - The probe is `asset.probe`'s, for the committing principal (`probeFor`): a catalogued library
//   file through the library opener with its row (5D Decisions 20 and 47), a principal with roots
//   beneath its root without following any symlink, anything else `PATH_NOT_ALLOWED` before the
//   file is opened. The server never reads a file for a client that the client could not probe,
//   so a refusal says nothing of what is at the path. A commit with no principal (the server's
//   own) fails closed the same way.
// - A failed check: `TEMPLATE_INVALID {asset, fingerprint, reason}` (exit 3); a check that cannot
//   run: `TEMPLATE_UNCHECKED {asset, fingerprint, reason}` (exit 5, retryable); a file that is not
//   the template the op names (another fingerprint or kind): `ASSET_CHANGED`; one that cannot be
//   read: the probe's error; an op with no location or fingerprint to check: `INVALID_OP` (fail
//   closed, as `agent/command-rules.ts` `addedPaths`), and so is a path the grammar refuses (`INVALID_OP
//   {asset, field: "location.path", reason}`); a location whose root has no folder here:
//   `ASSET_ROOT_UNMAPPED {asset, root}`. None of them commits anything.
// - Records that arrive by sync or import (committed on another machine; the store's import
//   pass, never `commit`) are not gated: their template is checked when it is first rendered here,
//   and a crash fails only that render job. Replay of the local log is never gated.
// - Nor are the history RPCs (undo, redo, cherry-pick, revert, merge: `ProjectRegistry.history`,
//   never `commit`): they replay records this project already committed (each through this gate,
//   or imported, as above) and add no file of their own.
// - The op's `location` (schema 9, arch D40) is resolved under the project's roots as fin-node
//   resolves it (`media/roots.ts` `locationPath`): the project folder, a library or a linked
//   folder, a new one a probe chose included. The copy goes only into the check's sandboxed
//   worker, whose answer is a verdict.
import type { FinError, Principal, Probe } from "@finisher/contracts";
import { Effect } from "effect";
import type { ChainProjects } from "../chain/resolve.ts";
import { finError } from "../errors.ts";
import { probeFor as chainProbe } from "../probe.ts";
import { type Deadline, deadlineIn } from "./deadline.ts";
import { asLocation, locationGrammarError, locationPath, type Roots } from "./roots.ts";
import { TEMPLATE_CHECK_WAIT_MS, type TemplateChecks, templateUnchecked } from "./template-check.ts";

/** Who commits: the chain's principal and its view of projects (`probeFor`'s). */
export interface CommitReach {
  readonly principal: Principal | undefined;
  readonly projects: ChainProjects;
}

/** One check of a client's `tx` for the project whose locations lead under `roots`. */
export type CommitCheck = (projectId: string, roots: Roots, tx: unknown, reach: CommitReach | undefined) => Effect.Effect<void, FinError>;

/**
 * What `ProjectRegistry.commit` asks before it commits a client's `tx`; `dry`, what it asks
 * before a dry run (`tx.commit {dryRun}`: read-only, nothing registered or submitted), none when
 * the gate has nothing a dry run should hear.
 */
export type CommitGate = CommitCheck & { readonly dry?: CommitCheck };

/** One `asset.add` of kind `lottieTemplate` a transaction carries (`""`: the op has no fingerprint). */
export interface TemplateAdd {
  readonly id: string;
  readonly location: unknown;
  readonly fingerprint: string;
}

/** The `asset.add` ops of kind `lottieTemplate` of `tx` (a missing fingerprint as `""`). */
export function templateAdds(tx: unknown): TemplateAdd[] {
  const ops = (tx as { ops?: unknown } | null | undefined)?.ops;
  if (!Array.isArray(ops)) return [];
  const text = (v: unknown) => (typeof v === "string" ? v : "");
  return ops.flatMap((o) => {
    const op = o as { op?: unknown; kind?: unknown; id?: unknown; location?: unknown; fingerprint?: unknown } | null;
    if (op?.op !== "asset.add" || op.kind !== "lottieTemplate") return [];
    return [{ id: text(op.id), location: op.location, fingerprint: text(op.fingerprint) }];
  });
}

export interface TemplateGateDeps {
  readonly checks: Pick<TemplateChecks, "stagePath" | "discard" | "check">;
  /** `probeFor` (tests watch it). */
  readonly probeFor?: typeof chainProbe;
  /** Tests shorten the commit's one deadline (`TEMPLATE_CHECK_WAIT_MS`). */
  readonly waitMs?: number;
}

/** No principal: `probeFor` refuses before it asks anything of these. */
const NO_PROJECTS: ChainProjects = {
  isOpen: () => false,
  dirOf: () => undefined,
  resolveBranch: () => Effect.fail(finError("INTERNAL", "no projects", {})),
  branches: () => Effect.succeed([]),
};

/** The gate (module docs). */
export function templateGate(deps: TemplateGateDeps): CommitGate {
  const probeFor = deps.probeFor ?? chainProbe;
  const one = (projectId: string, roots: Roots, add: TemplateAdd, reach: CommitReach | undefined, deadline: Deadline): Effect.Effect<void, FinError> =>
    Effect.gen(function* () {
      const location = asLocation(add.location);
      if (location === undefined || add.fingerprint === "") {
        const field = location === undefined ? "location" : "fingerprint";
        return yield* Effect.fail(finError("INVALID_OP", `an asset.add of a template names no ${field}`, { asset: add.id, field }, "add the template with fin asset add, which names its file and fingerprint"));
      }
      const bad = locationGrammarError(location, add.id);
      if (bad !== undefined) return yield* Effect.fail(bad);
      // The commit's one deadline spent by the templates before: no probe or check of this one.
      if (deadline.leftMs() === 0) return yield* Effect.fail(templateUnchecked(add.fingerprint, "timeout", undefined, add.id));
      const stage = deps.checks.stagePath();
      if (stage === undefined) return yield* Effect.fail(templateUnchecked(add.fingerprint, "workerUnavailable", undefined, add.id));
      const path = locationPath(roots, location);
      if (path === undefined) {
        return yield* Effect.fail(finError("ASSET_ROOT_UNMAPPED", "the template's folder is not mapped on this server", { asset: add.id, root: location.root }, "map the library or linked folder on this server, or add the file again with fin asset add"));
      }
      yield* Effect.gen(function* () {
        const probed: Probe = yield* probeFor(reach?.principal, reach?.projects ?? NO_PROJECTS, projectId, path, undefined, stage);
        if (probed.kind !== "lottieTemplate" || probed.fingerprint !== add.fingerprint) {
          return yield* Effect.fail(
            finError(
              "ASSET_CHANGED",
              "the file is not the template the transaction adds",
              { asset: add.id, path, expected: add.fingerprint, actual: probed.fingerprint ?? null, kind: probed.kind ?? null },
              "add the file again with fin asset add, which probes its current fingerprint",
            ),
          );
        }
        yield* deps.checks.check(add.fingerprint, stage, add.id, deadline);
      }).pipe(Effect.ensuring(Effect.promise(() => deps.checks.discard(stage))));
    });
  // One deadline for the commit's checks, the wait `fin` holds such a `tx.commit` for (`held`).
  return (projectId, roots, tx, reach) =>
    Effect.suspend(() => {
      const deadline = deadlineIn(deps.waitMs ?? TEMPLATE_CHECK_WAIT_MS);
      return Effect.forEach(templateAdds(tx), (add) => one(projectId, roots, add, reach, deadline), { discard: true });
    });
}
