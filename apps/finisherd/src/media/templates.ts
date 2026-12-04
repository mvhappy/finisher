// `media.templates` (6E plan Task 15, owner answer 6 (b)): `fin render --list-templates`. Each
// serving content pack's templates (`content.templates`), named by their qualified id
// `@pub/pack:name` (P0 Task 8, Decided here 4: the kernel lists none of its own), with `alias` the
// bare name that reaches it (the bundled-name step, `plugins/template-names.ts`), and whether this
// machine can produce it under the purpose: the export
// encoder choice (`exportTemplateSupport`) over the capability answer **already cached**, as the
// preflight reads it (`media/preflight.ts`: asking would run a `media.capabilities` job), else the
// static tables. Only the encoders are asked: a template's size and H.264 level depend on a
// timeline, which `fin render --check` checks. An unsupported template says why (`note`: for H.264
// and HEVC "needs the codec plugin; try av1-web", the refusal's offer) and carries the refusal.
// With `projectId` (8I Task 11a), only the packs that project offers, its project file read from
// the folder the chain captured (`projectReach`).
import type { FinError } from "@finisher/contracts";
import type { CoreError, FormatTemplate, MediaCapabilities, RenderPurpose } from "@finisher/core-types";
import { exportTemplateSupport } from "@finisher/fin-node";
import { Effect } from "effect";
import { toFinError } from "../errors.ts";
import type { TemplateNames } from "../plugins/template-names.ts";

const sync = <A>(f: () => A): Effect.Effect<A, FinError> => Effect.try({ try: f, catch: toFinError });

/** A pack's template as `content.templates` lists it. */
export interface ListedPackTemplate {
  readonly id: string;
  readonly version: string;
  readonly ref: string;
  readonly template: FormatTemplate;
}

export interface TemplatesDeps {
  /** The capability answer cached so far; absent or `undefined`: the static tables. */
  readonly caps?: () => MediaCapabilities | undefined;
  /** Every serving pack's templates (`content.templates`); absent: none. */
  readonly packs?: () => Effect.Effect<ReadonlyArray<ListedPackTemplate>>;
  /** The bundled-name step's aliases; absent: none. */
  readonly names?: Pick<TemplateNames, "aliases">;
  /** Whether a project (none: the server, `managed` alone; Task 11b) offers a pack (8I Task 11a, `customise/offered.ts`); absent: every pack. */
  readonly offered?: (projectId: string | undefined) => Effect.Effect<(packId: string) => boolean, FinError>;
}

export interface ListedTemplate {
  /** The qualified id `@pub/pack:name`. */
  readonly name: string;
  /** The bare name that reaches it (fc §4.4 step 5), when one does. */
  readonly alias?: string;
  readonly title: string;
  readonly templateVersion: number;
  readonly videoCodec: string;
  readonly audioCodec: string;
  /** `software` when the template forces a software encoder (6E Task 32); absent for `auto`. */
  readonly encoder?: "software";
  readonly pack: { readonly id: string; readonly version: string };
  readonly supported: boolean;
  readonly note?: string;
  readonly unsupported?: CoreError;
}

/** Why a refusal says the template cannot be produced here, in a few words. */
export function noteOf(e: CoreError): string {
  const details = (e.details ?? {}) as { offer?: unknown };
  if (details.offer === "av1-web") return "needs the codec plugin; try av1-web";
  return e.fix ?? e.message;
}

function listed(t: FormatTemplate, purpose: RenderPurpose, caps: MediaCapabilities | undefined, name: string, pack: { id: string; version: string }, alias: string | undefined): ListedTemplate {
  const refusal = exportTemplateSupport(t, purpose, caps ?? null);
  return {
    name,
    ...(alias === undefined ? {} : { alias }),
    title: t.title,
    templateVersion: t.version,
    videoCodec: t.video.codec,
    audioCodec: t.audio.codec,
    ...(t.video.encoder === "software" ? { encoder: "software" as const } : {}),
    pack,
    supported: refusal === null,
    ...(refusal === null ? {} : { note: noteOf(refusal), unsupported: refusal }),
  };
}

/** `media.templates`. */
export function templates(deps: TemplatesDeps, req: { readonly purpose?: RenderPurpose | undefined; readonly projectId?: string }): Effect.Effect<{ templates: ListedTemplate[] }, FinError> {
  return Effect.gen(function* () {
    const purpose = req.purpose ?? "export";
    const caps = deps.caps?.();
    const aliases = deps.names === undefined ? new Map<string, string>() : yield* deps.names.aliases();
    const offered = deps.offered === undefined ? () => true : yield* deps.offered(req.projectId);
    const out: ListedTemplate[] = [];
    for (const p of deps.packs === undefined ? [] : yield* deps.packs()) {
      if (!offered(p.id)) continue;
      out.push(yield* sync(() => listed(p.template, purpose, caps, p.ref, { id: p.id, version: p.version }, aliases.get(p.ref))));
    }
    return { templates: out };
  });
}
