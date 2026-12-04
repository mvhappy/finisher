// The export preflight's facts (6E plan Task 8b, Decision 9): what `finisherd` gathers and hands
// to fin-node's pure `exportPreflight`. Nothing is submitted, no job directory is touched and
// nothing is made: the render facts (`Engine.renderFacts`, read-only, at the head or a given
// rev), the destination checked without creating it (`media/destination.ts`), the free space on
// its volume and on the server data's (`media/space.ts`), the capability answer **already
// cached** (`media/caps.ts` `current`: asking would run a `media.capabilities` job, so with no
// answer yet the preflight decides from the static tables), and the layer verdicts this build
// can give before rendering (`layerFacts`, the mask list's included, arch D47), and the template
// and SVG checks run before the job (`preflight-graphics.ts`, Task 19).
//
// The template comes resolved: `@pub/pack:name` is a content pack's (`content.templateByRef`,
// Task 2b), and a bare name the bundled pack's that defines it (P0 Task 8, fc §4.4 step 5,
// `plugins/template-names.ts`): the kernel keeps no template of its own (fc §2.5). Which
// template a request without one takes is the RPC's (`media/render.ts`, owner question 12). The
// assets whose original is gone are asked of the media cache (`proxies`, Task 14), so their
// `ORIGINALS_MISSING` rows say where a proxy exists: an export never uses one (owner answer 4).
import type { FinError } from "@finisher/contracts";
import type { FormatTemplate, ItemKind, LayerFact, MediaCapabilities, OriginalFact, PreflightFacts, PreflightReport, RangeRefs, RenderFacts, RenderPurpose, TemplatePack } from "@finisher/core-types";
import { exportPreflight } from "@finisher/fin-node";
import { Effect } from "effect";
import { dirname } from "node:path";
import { explainChecking } from "./encoder-quality.ts";
import { type BareTemplates, bareTemplate } from "../plugins/template-names.ts";
import { attempt, finError, toFinError } from "../errors.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { type ExportDestination, exportDestination, replaceUnsupported } from "./destination.ts";
import { freeBytes } from "./space.ts";
import type { AutoRefresh } from "./refresh.ts";
import { ORIGINAL_FS } from "./original-fs.ts";
import { type PreflightGraphicsDeps, graphicFacts } from "./preflight-graphics.ts";

/**
 * The item kinds the export path cannot draw: an export renders through `fin-workers`' `Pictures`
 * (`SourceMode::Render`, originals only), the provider looks use (6E Task 19), so clips, images,
 * SVGs, Lottie templates, captions, nested groups and adjustment layers are drawn, each through
 * its 6D module, and what one of them cannot show is refused by the worker's backstop
 * (`export::severity` on every frame's skips) or, for templates and SVGs, up front
 * (`preflight-graphics.ts`). Left out, `LAYER_UNAVAILABLE {reason: notYet}` on every frame it is in:
 * - `generator`: no source until 8H's pins (arch D47).
 */
export const EXPORT_UNDRAWN_KINDS: ReadonlyArray<ItemKind> = ["generator"];

/** The most enabled entries a mask list the compositor folds (fin-core `eval::range::MAX_MASKS`, `fin-compositor` `mask_combine`). */
export const MAX_MASKS = 16;

/** The most track matte composites one frame makes (`fin-compositor` `matte_track::MAX_MATTE_TRACKS`). */
export const MAX_MATTE_TRACKS = 4;

/** A layer a matte track holds that an export cannot draw, as its reader's compositor note says it (`source/mattes.rs` `note`). */
interface MatteNote {
  readonly mask: string;
  readonly track: string;
  readonly source: string;
  /** The links through nested matte tracks, outermost first. */
  readonly via: ReadonlyArray<{ readonly track: string; readonly source: string; readonly mask: string }>;
}

/**
 * The layer verdicts of a range, so the export is refused before it is submitted, as the worker
 * would refuse it on its first frame (or mid-job):
 * - each item of a kind in [`EXPORT_UNDRAWN_KINDS`] (`RangeRefs.items`);
 * - both sides of each transition this build does not draw or mix (`RangeRefs.transitions`: a
 *   pack's, arch D47, until 8H; an audio track's included), with the transition's id and kind;
 * - the mask list's (arch D47, #314), as the compositor reports them: on each layer whose
 *   folded list reads a track (`RangeRefs.mattes`), every layer of that track an export cannot
 *   draw, with the reader's `mask`, the `track` and the `source`, and through nested matte
 *   tracks the deepest one with `via` (`{track, source, mask}`, outermost first); each entry
 *   whose `matte` asset is unavailable (`originals`: no matte asset of the project,
 *   `notAMatte`; its original unreadable, `missing`), `MATTE_MISSING {item, mask, matte,
 *   reason}`; a list past [`MAX_MASKS`] entries, `MEDIA_LIMIT {limit: masks}` (its entries are
 *   not folded, so not checked); and a range whose most composites at once
 *   (`RangeRefs.composites`) pass [`MAX_MATTE_TRACKS`], `MEDIA_LIMIT {limit: matteTracks}`.
 */
export function layerFacts(refs: RangeRefs, originals: ReadonlyArray<OriginalFact> = []): LayerFact[] {
  const undrawn = new Set(refs.items.filter((i) => EXPORT_UNDRAWN_KINDS.includes(i.kind)).map((i) => i.item));
  const items: LayerFact[] = refs.items.filter((i) => undrawn.has(i.item)).map((i) => ({ code: "LAYER_UNAVAILABLE", item: i.item, details: { reason: "notYet", kind: i.kind } }));
  const transitions: LayerFact[] = (refs.transitions ?? []).flatMap((t) => t.between.map((item) => ({ code: "LAYER_UNAVAILABLE", item, details: { reason: "notYet", transition: t.id, transitionKind: t.kind } })));
  const readers = refs.items.filter((i) => !undrawn.has(i.item) && (refs.mattes ?? []).some((m) => m.item === i.item));
  const notes: LayerFact[] = readers.flatMap((r) => matteNotes(refs, undrawn, r.item, new Set([r.item])).map((n) => ({ code: "LAYER_UNAVAILABLE", item: r.item, details: { reason: "notYet", mask: n.mask, track: n.track, source: n.source, ...(n.via.length === 0 ? {} : { via: n.via }) } })));
  const lists: LayerFact[] = [];
  const limits: LayerFact[] = [];
  for (const i of refs.items) {
    const masks = i.masks ?? [];
    if (masks.length > MAX_MASKS) {
      limits.push({ code: "MEDIA_LIMIT", item: i.item, details: { limit: "masks", count: masks.length, max: MAX_MASKS } });
      continue;
    }
    for (const m of masks) {
      const reason = m.matte === undefined ? undefined : matteUnavailable(m.matte, originals);
      if (reason !== undefined) lists.push({ code: "MATTE_MISSING", item: i.item, details: { matte: m.matte, mask: m.mask, reason } });
    }
  }
  const composites = refs.composites ?? 0;
  if (composites > MAX_MATTE_TRACKS) limits.push({ code: "MEDIA_LIMIT", details: { limit: "matteTracks", count: composites, max: MAX_MATTE_TRACKS } });
  return [...items, ...transitions, ...notes, ...lists, ...limits];
}

/** Why a list entry's `matte` gives no frame, as the worker's `MATTE_MISSING` says it: none when it can. */
function matteUnavailable(matte: string, originals: ReadonlyArray<OriginalFact>): string | undefined {
  const row = originals.find((o) => o.asset === matte);
  if (row?.kind !== "matte") return "notAMatte";
  return row.state === "ok" ? undefined : "missing";
}

/** What the tracks `reader` reads leave out (layers an export cannot draw), through the tracks their layers read (`seen` ends a cycle). */
function matteNotes(refs: RangeRefs, undrawn: ReadonlySet<string>, reader: string, seen: ReadonlySet<string>): MatteNote[] {
  return (refs.mattes ?? [])
    .filter((m) => m.item === reader)
    .flatMap((m) =>
      m.items.flatMap((source): MatteNote[] => {
        if (undrawn.has(source)) return [{ mask: m.mask, track: m.track, source, via: [] }];
        if (seen.has(source)) return [];
        return matteNotes(refs, undrawn, source, new Set([...seen, source])).map((n) => ({ ...n, mask: m.mask, via: [{ track: m.track, source, mask: n.mask }, ...n.via] }));
      }),
    );
}

/** A content pack's template (`content.templateByRef`'s answer, Task 2b): the pack's id and version beside it. */
export interface PackTemplate {
  readonly id: string;
  readonly version: string;
  readonly template: FormatTemplate;
}

/** A pack template reference's resolver (`content.templateByRef`, Task 2b). */
export type PackTemplates = (ref: string) => Effect.Effect<PackTemplate, FinError>;

/** A template as a render takes it: the template, and the pack it came from. */
export interface ResolvedTemplate {
  readonly template: FormatTemplate;
  readonly pack?: TemplatePack;
}

/**
 * The template `name` names, with its pack: `@pub/pack:name` through `packs` (8A's codes:
 * `PLUGIN_DISABLED`, `PLUGIN_NOT_INSTALLED`, `NOT_FOUND`), a bare name through the bundled-name
 * step `bare` to the qualified id it means (`NAME_UNQUALIFIED` when none: no step, no fallback).
 */
export function resolveTemplateRef(name: string, packs?: PackTemplates, bare?: BareTemplates): Effect.Effect<ResolvedTemplate, FinError> {
  const notFound = (): FinError => finError("NOT_FOUND", `no format template ${name}`, { template: name }, "list the templates with fin render --list-templates");
  const byRef = (ref: string): Effect.Effect<ResolvedTemplate, FinError> =>
    packs === undefined ? Effect.fail(notFound()) : Effect.map(packs(ref), (t) => ({ template: t.template, pack: { id: t.id, version: t.version } }));
  if (name.startsWith("@")) return byRef(name);
  return Effect.flatMap(bare === undefined ? bareTemplate(name, []) : bare(name), byRef);
}

/** [`resolveTemplateRef`]'s template alone. */
export const resolveTemplate = (name: string, packs?: PackTemplates, bare?: BareTemplates): Effect.Effect<FormatTemplate, FinError> => Effect.map(resolveTemplateRef(name, packs, bare), (r) => r.template);

/**
 * The free bytes the facts carry when the room is unknown (a destination already refused, or a
 * measure that failed): never below a cap, so no `space` refusal is raised on a guess; the
 * commit's own write is then the check (`EXPORT_DESTINATION {reason: space}` on `ENOSPC`, Task 13).
 */
export const UNKNOWN_FREE_BYTES = Number.MAX_SAFE_INTEGER;

export interface ExportPreflightDeps {
  /** `<server-data>`: protected from every destination, and the job's `out/` volume. */
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "onBranch" | "dirOf" | "rootsOf">;
  /** The capability answer cached so far (`CapabilitiesCache.current`); never asked for here. */
  readonly caps?: () => MediaCapabilities | undefined;
  /** The encoders of a codec whose check is running or about to, when only hardware ones encode it (`CapabilitiesCache.checking`): a `notQualified` refusal says so. */
  readonly checking?: (codec: string) => ReadonlyArray<string>;
  /** Free bytes on a path's volume (`space.ts` `freeBytes`; tests stub it). */
  readonly freeBytes?: (path: string) => Promise<number>;
  /** Which of `assets` (of `projectId` on `branch`) have a proxy in the media cache; absent: none known. */
  readonly proxies?: (projectId: string, branch: string, assets: ReadonlyArray<string>) => Effect.Effect<ReadonlyArray<string>, FinError>;
  /** 6E Task 27: the automatic refresh, asked about the changed originals and started for them (never inline). */
  readonly refresh?: Pick<AutoRefresh, "refreshable" | "consider">;
  /** 6E Task 19: the template and SVG checks run before an export (`preflight-graphics.ts`); absent: each such original is refused unchecked. */
  readonly graphics?: PreflightGraphicsDeps;
  /** The OS the export commits on (`process.platform`; tests stub it). */
  readonly platform?: NodeJS.Platform;
}

/** The assets the range reaches whose original cannot be read (or has no row): the ones an `ORIGINALS_MISSING` row names. */
export function goneAssets(render: RenderFacts): string[] {
  const rows = new Set(render.originals.map((o) => o.asset));
  const gone = new Set(render.originals.filter((o) => o.state !== "ok").map((o) => o.asset));
  for (const a of render.refs.assets) if (!rows.has(a)) gone.add(a);
  return [...gone].sort();
}

/** The originals the range reaches whose file opened but is not the model's (`ASSET_CHANGED`). */
export function changedAssets(render: RenderFacts): string[] {
  return [...new Set(render.originals.filter((o) => o.state === "ok" && o.fingerprintMatches !== true).map((o) => o.asset))].sort();
}

/**
 * 6E Task 27: each `ASSET_CHANGED` row says whether its asset refreshes on its own
 * (`refreshable: auto | confirm | no`), and the refresh of the changed originals starts in the
 * background: the preflight never refreshes inline (Decision 9's checked rev), the next render
 * sees the new rev. A lookup that fails names nothing.
 */
function refreshableOf(refresh: ExportPreflightDeps["refresh"], projectId: string, branch: string, render: RenderFacts, report: PreflightReport): Effect.Effect<PreflightReport> {
  return Effect.gen(function* () {
    const changed = changedAssets(render);
    if (refresh === undefined || changed.length === 0) return report;
    const can = yield* refresh.refreshable(projectId, branch, changed).pipe(Effect.orElseSucceed(() => ({}) as Record<string, string>));
    void refresh.consider(projectId, branch, changed).catch(() => undefined);
    const refusals = report.refusals.map((r) => {
      if (r.code !== "ASSET_CHANGED") return r;
      const d = (r.details ?? {}) as { assets?: ReadonlyArray<{ asset: string }> };
      const assets = (d.assets ?? []).map((a) => (can[a.asset] === undefined ? a : { ...a, refreshable: can[a.asset] }));
      return { ...r, details: { ...d, assets } };
    });
    return { ...report, refusals };
  });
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
  /** An agent's or an MCP principal's export: the destination's real folder must lie inside the project's (review B1). */
  readonly confine?: boolean | undefined;
  /** The project's asset records at `rev` (the snapshot the RPC read): the templates and SVGs are checked from their originals (Task 19); absent, they are left to the worker. */
  readonly assets?: Readonly<Record<string, unknown>> | undefined;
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
    const render = yield* deps.projects.onBranch<RenderFacts>(req.projectId, req.branch, (engine, branch, roots) =>
      // It reads every original's headers on the libuv pool: one place under the limiter for originals (#218).
      ORIGINAL_FS.call(`the render facts of timeline ${req.timeline}`, () => engine.renderFacts(roots, branch, req.timeline, req.from ?? null, req.to ?? null, req.rev === undefined ? null : { rev: req.rev }), { kind: "batch", mark: false }),
    );
    const dir = deps.projects.dirOf(req.projectId);
    if (dir === undefined) return yield* Effect.fail(finError("PROJECT_NOT_FOUND", `project ${req.projectId} is not open here`, { projectId: req.projectId }));
    const destination = yield* attempt(() => exportDestination(dir, req.out, req.purpose, `${render.timeline}-${req.template.name}`, req.overwrite === true, [deps.serverData], { confine: req.confine === true }));
    // On Windows no export replaces a file until plan 6E Batch G (#1057 ruling): an `--overwrite`
    // onto one is refused here, before any work; the commit refuses a file that arrives later.
    if (destination.replaces === true && (deps.platform ?? process.platform) === "win32") return yield* Effect.fail(replaceUnsupported(destination.file));
    // A destination with a problem is refused whatever the room there, and its folder may be
    // one this process cannot enter: not measured. A measure that fails is unknown.
    const measure = (path: string): Promise<number> => (deps.freeBytes ?? freeBytes)(path).catch(() => UNKNOWN_FREE_BYTES);
    const [free, serverDataFree] = yield* attempt(() => Promise.all([destination.problem === undefined ? measure(dirname(destination.path)) : Promise.resolve(UNKNOWN_FREE_BYTES), measure(deps.serverData)]));
    const caps = deps.caps?.();
    const graphics = req.assets === undefined ? [] : yield* graphicFacts(deps.graphics ?? {}, deps.projects, { projectId: req.projectId, assets: req.assets, render, template: req.template });
    const layers = [...layerFacts(render.refs, render.originals), ...graphics];
    // A proxy is only named in the refusal, never used; a lookup that fails names none.
    const gone = goneAssets(render);
    const proxies = gone.length === 0 || deps.proxies === undefined ? [] : yield* deps.proxies(req.projectId, req.branch, gone).pipe(Effect.orElseSucceed(() => [] as ReadonlyArray<string>));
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
      ...(proxies.length === 0 ? {} : { proxies: [...new Set(proxies)].sort() }),
      ...(layers.length === 0 ? {} : { layers }),
    };
    const raw = yield* Effect.try({ try: () => exportPreflight(facts), catch: toFinError });
    const checking = deps.checking;
    const explained = checking === undefined ? raw : { ...raw, refusals: raw.refusals.map((r) => explainChecking(r, checking)) };
    const report = yield* refreshableOf(deps.refresh, req.projectId, req.branch, render, explained);
    return { facts, report, destination };
  });
}
