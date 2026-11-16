// The export preflight's facts (6E plan Task 8b, Decision 9): what `finisherd` gathers and hands
// to fin-node's pure `exportPreflight`. Nothing is submitted, no job directory is touched and
// nothing is made: the render facts (`Engine.renderFacts`, read-only, at the head or a given
// rev), the destination checked without creating it (`media/destination.ts`), the free space on
// its volume and on the server data's (`media/space.ts`), the capability answer **already
// cached** (`media/caps.ts` `current`: asking would run a `media.capabilities` job, so with no
// answer yet the preflight decides from the static tables), and the layer verdicts this build
// can give before rendering (`layerFacts`).
//
// The template comes resolved: a bare name is a first-party template (`resolveTemplate` over
// `templateFind`), `@pub/pack:name` a content pack's (`content.templateByRef`, Task 2b). Which
// template a request without one takes is the RPC's (Task 14, owner question 12).
import type { FinError } from "@finisher/contracts";
import type { FormatTemplate, ItemKind, LayerFact, MediaCapabilities, PreflightFacts, PreflightReport, RangeRefs, RenderFacts, RenderPurpose } from "@finisher/core-types";
import { exportPreflight, templateFind } from "@finisher/fin-node";
import { Effect } from "effect";
import { dirname } from "node:path";
import { attempt, finError, toFinError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { type ExportDestination, exportDestination } from "./destination.ts";
import { freeBytes } from "./space.ts";

/**
 * The item kinds the export path cannot draw yet: an export renders through `fin-workers`'
 * `Sources` (`SourceMode::Render`, originals only), a clips-only `SourceProvider`, not 6D's
 * `Pictures` that looks use. Through it `fin-compositor`'s layer walk (`source.rs` `walk`) draws
 * - `clip`: its frame from the original;
 * - `adjustment`: its effects whose stage has landed (`adjust::build` asks the provider for
 *   nothing else);
 * and leaves out, `LAYER_UNAVAILABLE {reason: notYet}` on every frame they are in:
 * - `image`: the `SourceProvider` adapter has no picture but a clip's (`picture.rs`);
 * - `caption`, `graphic`: not drawable kinds in the walk;
 * - `nested`: a group layer (`children`), not drawn by the walk.
 * What the kinds cannot show (a LUT, a matte, or an effect whose stage has not landed, on a
 * drawn clip or adjustment layer) is left to the worker's backstop (`export::severity` on every
 * frame's skips). **Task 19 replaces this list** when export moves onto `Pictures` after 6D.
 */
export const EXPORT_UNDRAWN_KINDS: ReadonlyArray<ItemKind> = ["caption", "graphic", "image", "nested"];

/** The layer verdicts of a range (`RangeRefs.items`): each item of a kind in [`EXPORT_UNDRAWN_KINDS`], so the export is refused before it is submitted, as the worker would refuse it on its first frame. */
export function layerFacts(refs: RangeRefs): LayerFact[] {
  return refs.items.filter((i) => EXPORT_UNDRAWN_KINDS.includes(i.kind)).map((i) => ({ code: "LAYER_UNAVAILABLE", item: i.item, details: { reason: "notYet", kind: i.kind } }));
}

/** A pack template reference's resolver (`content.templateByRef`, Task 2b). */
export type PackTemplates = (ref: string) => Effect.Effect<{ readonly template: FormatTemplate }, FinError>;

/**
 * The template `name` names: `@pub/pack:name` through `packs` (8A's codes: `PLUGIN_DISABLED`,
 * `PLUGIN_NOT_INSTALLED`, `NOT_FOUND`), any other name a first-party one (a pack never shadows
 * it), else `NOT_FOUND {template}`.
 */
export function resolveTemplate(name: string, packs?: PackTemplates): Effect.Effect<FormatTemplate, FinError> {
  const notFound = (): FinError => finError("NOT_FOUND", `no format template ${name}`, { template: name }, "list the templates with fin render --list-templates");
  if (name.startsWith("@")) return packs === undefined ? Effect.fail(notFound()) : Effect.map(packs(name), (t) => t.template);
  return Effect.suspend(() => {
    const t = templateFind(name);
    return t === null ? Effect.fail(notFound()) : Effect.succeed(t);
  });
}

/**
 * The free bytes the facts carry when the room is unknown (a destination already refused, or a
 * measure that failed): never below a cap, so no `space` refusal is raised on a guess; the
 * commit's own write is then the check (`EXPORT_DESTINATION {reason: space}` on `ENOSPC`, Task 13).
 */
export const UNKNOWN_FREE_BYTES = Number.MAX_SAFE_INTEGER;

export interface ExportPreflightDeps {
  /** `<server-data>`: protected from every destination, and the job's `out/` volume. */
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "onBranch" | "dirOf">;
  /** The capability answer cached so far (`CapabilitiesCache.current`); never asked for here. */
  readonly caps?: () => MediaCapabilities | undefined;
  /** Free bytes on a path's volume (`space.ts` `freeBytes`; tests stub it). */
  readonly freeBytes?: (path: string) => Promise<number>;
}

export interface ExportPreflightRequest {
  readonly projectId: string;
  /** The branch (resolved by the RPC's chain). */
  readonly branch: string;
  /** The timeline's id. */
  readonly timeline: string;
  /** Exact rationals; `[0, end)` when absent. */
  readonly from?: string | undefined;
  readonly to?: string | undefined;
  /** The rev to check; the head when absent (the job then renders `facts.render.rev`). */
  readonly rev?: number | undefined;
  readonly template: FormatTemplate;
  readonly purpose: RenderPurpose;
  /** `--out`: absolute, or relative to the project folder. */
  readonly out?: string | undefined;
  readonly overwrite?: boolean | undefined;
}

export interface ExportPreflight {
  readonly facts: PreflightFacts;
  readonly report: PreflightReport;
  /** The destination checked (its absolute `path` is the commit's, never reported). */
  readonly destination: ExportDestination;
}

/**
 * The facts of an export of `req` and the preflight's report over them. Fails (rather than
 * reporting) only when the facts cannot be gathered: an unknown project, branch or timeline, a
 * range `renderFacts` refuses (`INVALID_RANGE`), a rev it cannot read (`REV_UNAVAILABLE`).
 */
export function exportPreflightOf(deps: ExportPreflightDeps, req: ExportPreflightRequest): Effect.Effect<ExportPreflight, FinError> {
  return Effect.gen(function* () {
    const render = yield* deps.projects.onBranch<RenderFacts>(req.projectId, req.branch, (engine, branch) =>
      engine.renderFacts(branch, req.timeline, req.from ?? null, req.to ?? null, req.rev === undefined ? null : { rev: req.rev }),
    );
    const dir = deps.projects.dirOf(req.projectId);
    if (dir === undefined) return yield* Effect.fail(finError("PROJECT_NOT_FOUND", `project ${req.projectId} is not open here`, { projectId: req.projectId }));
    const destination = yield* attempt(() => exportDestination(dir, req.out, req.purpose, `${render.timeline}-${req.template.name}`, req.overwrite === true, [deps.serverData]));
    // A destination with a problem is refused whatever the room there, and its folder may be
    // one this process cannot enter: not measured. A measure that fails is unknown.
    const measure = (path: string): Promise<number> => (deps.freeBytes ?? freeBytes)(path).catch(() => UNKNOWN_FREE_BYTES);
    const [free, serverDataFree] = yield* attempt(() => Promise.all([destination.problem === undefined ? measure(dirname(destination.path)) : Promise.resolve(UNKNOWN_FREE_BYTES), measure(deps.serverData)]));
    const caps = deps.caps?.();
    const layers = layerFacts(render.refs);
    const facts: PreflightFacts = {
      template: req.template,
      purpose: req.purpose,
      ...(caps === undefined ? {} : { caps }),
      render,
      destination: {
        file: destination.file,
        ...(destination.problem === undefined ? {} : { problem: destination.problem }),
        freeBytes: free,
        serverDataFreeBytes: serverDataFree,
      },
      ...(layers.length === 0 ? {} : { layers }),
    };
    const report = yield* Effect.try({ try: () => exportPreflight(facts), catch: toFinError });
    return { facts, report, destination };
  });
}
