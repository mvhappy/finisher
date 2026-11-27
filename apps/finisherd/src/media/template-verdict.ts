// `media.templateVerdict` (6F Task 17, Decision 19; Fable judge ruling Q3): the look's listing of a
// Lottie template asset, for a client that draws Lottie itself (the preview's Lottie worker, behind
// `lottie/client.json`). A look loads a template only with a passing `media.templateCheck` of the
// same bytes (`look-template-checks.ts`); the client follows the same rule with the same listing:
// - `pass`: the kept pass of the bytes a check last passed for the asset's fingerprint
//   (`TemplateChecks.passing`): their `blake3`, the largest size class with a kept pass (`side`) and
//   the smallest with a kept refusal (`sizeRefusal`). The client loads only bytes whose BLAKE3 is this
//   one (else the look's `TEMPLATE_UNCHECKED {reason: otherBytes}`) and only rasters of a class the
//   listing covers (else, as the look's `lottie_sizes.rs`, `TEMPLATE_INVALID {reason, side}` for a
//   refused class or `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side}`). Asked with `side` (the
//   class of the raster it needs) and not covering it, the look's sized check of that class starts
//   in the background (`ensure(fingerprint, path, side)`), as a look's size question does.
// - `fail`: no pass, and the base check's refusal of the fingerprint's bytes is kept
//   (`TemplateChecks.refused`): the template draws nowhere (`code: TEMPLATE_INVALID`).
// - `checking`: neither; the look's own background check of the asset's file starts (`ensure`), so
//   the client asks again. A template that arrived by sync or import is checked this way when first
//   drawn here (Decision 27 of 6D), as by a look.
// finisherd never reads the template's bytes here (fin-node links no thorvg and the check stages
// its own copy): the BLAKE3 comparison is the client's, against the bytes it fetched.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { assetFile } from "./roots.ts";
import { templateUnchecked, type TemplateChecks } from "./template-check.ts";
import { TEMPLATE_BASE_SIDE } from "./template-size-check.ts";

export interface TemplateVerdictDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "resolveBranch" | "snapshot" | "dirOf" | "rootsOf">;
  /** `media.templateCheck`'s verdicts; absent: no check can start (`TEMPLATE_UNCHECKED {reason: workerUnavailable}`). */
  readonly checks?: Pick<TemplateChecks, "passing" | "refused" | "ensure"> | undefined;
}

export interface TemplateVerdictRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch?: string | undefined;
  /** The size class of the raster the client needs (`template_size_class`). */
  readonly side?: number | undefined;
}

/** What `media.templateVerdict` answers (`MediaTemplateVerdictSuccess`). */
export interface TemplateVerdictAnswer {
  readonly state: "pass" | "fail" | "checking";
  readonly blake3?: string;
  readonly side?: number;
  readonly sizeRefusal?: { readonly side: number; readonly reason: string };
  readonly code?: string;
}

export interface TemplateVerdicts {
  readonly answer: (req: TemplateVerdictRequest) => Effect.Effect<TemplateVerdictAnswer, FinError>;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

export function makeTemplateVerdicts(deps: TemplateVerdictDeps): TemplateVerdicts {
  const answer = (req: TemplateVerdictRequest): Effect.Effect<TemplateVerdictAnswer, FinError> =>
    Effect.gen(function* () {
      yield* deps.registry.ensure(req.projectId);
      const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
      const snap = yield* deps.registry.snapshot(req.projectId, branch);
      const assets = isObj(snap.project) && isObj(snap.project.assets) ? snap.project.assets : {};
      const a = Object.hasOwn(assets, req.asset) ? assets[req.asset] : undefined;
      if (!isObj(a)) return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${req.asset} on ${branch}`, { asset: req.asset, branch }, "use the id of an existing asset"));
      if (a.kind !== "lottieTemplate" || typeof a.fingerprint !== "string") {
        return yield* Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", `asset ${req.asset} is not a Lottie template`, { asset: req.asset, kind: a.kind ?? null }, "ask for the verdict of a lottieTemplate asset"));
      }
      const fingerprint = a.fingerprint;
      const checks = deps.checks;
      if (checks === undefined) return yield* Effect.fail(templateUnchecked(fingerprint, "workerUnavailable", undefined, req.asset));
      const pass = yield* Effect.promise(() => checks.passing(fingerprint));
      // A check from the asset's file, in the background, as a look starts one (never fails).
      const ensure = (side?: number) =>
        Effect.gen(function* () {
          const path = yield* assetFile(deps.registry, req.projectId, req.asset, a);
          void checks.ensure(fingerprint, path, side);
        });
      if (pass !== undefined) {
        // A listing written before #238 names no class: the base check's.
        const side = pass.side ?? TEMPLATE_BASE_SIDE;
        // A file that cannot be found now leaves the pass as the answer (the sized check waits).
        if (req.side !== undefined && req.side > side && (pass.refused === undefined || req.side < pass.refused.side)) yield* ensure(req.side).pipe(Effect.ignore);
        return { state: "pass", blake3: pass.blake3, side, ...(pass.refused === undefined ? {} : { sizeRefusal: { side: pass.refused.side, reason: pass.refused.reason } }) } as const;
      }
      if (yield* Effect.promise(() => checks.refused(fingerprint))) return { state: "fail", code: "TEMPLATE_INVALID" } as const;
      yield* ensure();
      return { state: "checking" } as const;
    });
  return { answer };
}
