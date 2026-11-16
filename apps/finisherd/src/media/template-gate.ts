// The template commit gate (6D Decision 27, owner 2026-11-14, Owner question 9 (b)): the server's
// commit path (`ProjectRegistry.commit`: `tx.commit`, and every RPC that commits ops through it)
// refuses to commit an `asset.add` of kind `lottieTemplate` whose fingerprint has no passing
// `media.templateCheck` verdict. A kept verdict answers at once (`asset.probe` checked the file
// before `fin asset add` commits it); on a miss the gate probes the op's file into a staging copy
// (the probe's own bytes: the fingerprint it reads is the one checked), runs the check and waits.
// It runs before the commit lock is taken, so a check never holds up other commits.
// - A failed check: `TEMPLATE_INVALID {asset, fingerprint, reason}` (exit 3); a check that cannot
//   run: `TEMPLATE_UNCHECKED {asset, fingerprint, reason}` (exit 5, retryable); a file that is not
//   the template the op names (another fingerprint or kind): `ASSET_CHANGED`; one that cannot be
//   read: the probe's error. None of them commits anything.
// - Records that arrive by sync or import (committed on another machine; the store's import
//   pass, never `commit`) are not gated: their template is checked when it is first rendered here,
//   and a crash fails only that render job. Replay of the local log is never gated.
// - The op's `path` is the project folder's to resolve: absolute, or relative to the folder, as
//   the store and the agent rules resolve it (`agent/rules.ts` `addedPaths`). The copy goes only
//   into the check's sandboxed worker, whose answer is a verdict.
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { probe as fileProbe } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { type TemplateChecks, templateUnchecked } from "./template-check.ts";

/** What `ProjectRegistry.commit` asks before it commits a client's `tx` to the project in `dir`. */
export type CommitGate = (projectId: string, dir: string, tx: unknown) => Effect.Effect<void, FinError>;

/** One `asset.add` of kind `lottieTemplate` a transaction carries. */
export interface TemplateAdd {
  readonly id: string;
  readonly path: string;
  readonly fingerprint: string;
}

/** The `asset.add` ops of kind `lottieTemplate` of `tx` (malformed ones are left to the store to refuse). */
export function templateAdds(tx: unknown): TemplateAdd[] {
  const ops = (tx as { ops?: unknown } | null | undefined)?.ops;
  if (!Array.isArray(ops)) return [];
  return ops.flatMap((o) => {
    const op = o as { op?: unknown; kind?: unknown; id?: unknown; path?: unknown; fingerprint?: unknown } | null;
    if (op?.op !== "asset.add" || op.kind !== "lottieTemplate") return [];
    if (typeof op.path !== "string" || op.path === "" || typeof op.fingerprint !== "string") return [];
    return [{ id: typeof op.id === "string" ? op.id : "", path: op.path, fingerprint: op.fingerprint }];
  });
}

export interface TemplateGateDeps {
  readonly checks: Pick<TemplateChecks, "known" | "stagePath" | "discard" | "check">;
  /** fin-node's `probe(path, stage)` (tests watch it). */
  readonly probe?: (path: string, stage: string) => Promise<string>;
}

/** The gate (module docs). */
export function templateGate(deps: TemplateGateDeps): CommitGate {
  const probe = deps.probe ?? fileProbe;
  const one = (dir: string, add: TemplateAdd): Effect.Effect<void, FinError> =>
    Effect.gen(function* () {
      const kept = yield* Effect.promise(() => deps.checks.known(add.fingerprint));
      if (kept?.ok === true) return;
      if (kept !== undefined && !kept.ok) {
        const e = kept.error;
        return yield* Effect.fail(finError(e.code, e.message, { ...((e.details as object | undefined) ?? {}), asset: add.id, fingerprint: add.fingerprint }, e.fix));
      }
      const stage = deps.checks.stagePath();
      if (stage === undefined) return yield* Effect.fail(templateUnchecked(add.fingerprint, "workerUnavailable", undefined, add.id));
      const path = isAbsolute(add.path) ? add.path : join(dir, add.path);
      yield* Effect.gen(function* () {
        const probed = JSON.parse(yield* Effect.tryPromise({ try: () => probe(path, stage), catch: toFinError })) as { kind?: string; fingerprint?: string };
        if (probed.kind !== "lottieTemplate" || probed.fingerprint !== add.fingerprint) {
          return yield* Effect.fail(
            finError(
              "ASSET_CHANGED",
              "the file is not the template the transaction adds",
              { asset: add.id, path, expected: add.fingerprint, found: probed.fingerprint ?? null, kind: probed.kind ?? null },
              "probe the file again (fin asset probe) and add it with its current fingerprint",
            ),
          );
        }
        yield* deps.checks.check(add.fingerprint, stage, add.id);
      }).pipe(Effect.ensuring(Effect.promise(() => deps.checks.discard(stage))));
    });
  return (_projectId, dir, tx) => Effect.forEach(templateAdds(tx), (add) => one(dir, add), { discard: true });
}
