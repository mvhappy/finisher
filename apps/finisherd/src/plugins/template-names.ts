// The bundled-name step for format templates (P0 Task 8; fc §4.4 step 5, §2.5, Decision 8): a
// bare template name (`av1-web`) means the template of that name of the one bundled pack that
// defines it, `@finisher/formats` today, and nothing else. A registry or developer pack's
// template is reached only by its qualified id (`@pub/pack:name`), so installing a pack that
// ships `av1-web` changes nothing about what `av1-web` means. The index is built from the
// installed rows at each call (`content.definers`), so enabling or disabling the pack needs no
// restart. It lives beside the content packs, not under `media/`, whose code literals are read
// as codes a job can end with (`fin-errors` `tests/job_codes.rs`). No kernel fallback hides a disabled pack: with no serving bundled definer the name is
// `NAME_UNQUALIFIED {kind, name, candidates}` (step 6), whose `fix` names the disabled pack to
// enable, its id taken from the installed rows, never written here. Steps 1–4 (aliases, a
// person's and a project's definitions) are 8I's resolver, which replaces this module.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { TemplateDefiner } from "./content.ts";

/** The alias kind `NAME_UNQUALIFIED` names for a format template (fc §9). */
export const TEMPLATE_KIND = "formatTemplate";

/** Every installed content pack's template names (`content.definers`). */
export type TemplateDefiners = () => Effect.Effect<ReadonlyArray<TemplateDefiner>>;

/** The bare-name step: a bare template name to the qualified id it means (`@pub/pack:name`). */
export type BareTemplates = (name: string) => Effect.Effect<string, FinError>;

export interface TemplateNames {
  readonly resolve: BareTemplates;
  /** Each qualified id a bare name reaches, with that bare name (`--list-templates`' alias). */
  readonly aliases: () => Effect.Effect<ReadonlyMap<string, string>>;
}

const refOf = (d: TemplateDefiner, name: string): string => `${d.id}:${name}`;

/** The fix of a name no serving bundled pack defines: enable the one that does, else name one qualified. */
function fixOf(off: TemplateDefiner | undefined, candidates: ReadonlyArray<string>): string {
  if (off !== undefined && !off.enabled) return `An owner can enable ${off.id} (fin plugin enable ${off.id}), or name a template by its qualified id.`;
  if (candidates.length > 0) return `Name the template by its qualified id: ${candidates.join(", ")}.`;
  return "List the templates with fin render --list-templates.";
}

/** Step 5 over `all`, else step 6. */
export function bareTemplate(name: string, all: ReadonlyArray<TemplateDefiner>): Effect.Effect<string, FinError> {
  const defining = all.filter((d) => d.names.includes(name));
  const reached = defining.filter((d) => d.shortName);
  const on = reached.find((d) => d.serving);
  if (on !== undefined && reached.length === 1) return Effect.succeed(refOf(on, name));
  if (reached.length > 1) return Effect.fail(finError("INTERNAL", `format template ${name} is defined by more than one plugin that comes with the app: a build error`, { kind: TEMPLATE_KIND, name, ids: reached.map((d) => d.id) }));
  const candidates = defining.map((d) => refOf(d, name)).sort();
  return Effect.fail(finError("NAME_UNQUALIFIED", `no plugin that serves a short name defines format template ${name}`, { kind: TEMPLATE_KIND, name, candidates }, fixOf(reached[0], candidates)));
}

/**
 * The `NAME_UNQUALIFIED {kind, reason: noDefault}` of a command given no template whose default
 * (`name`, a bare name) does not resolve (fc §2.5): the step's own fix kept.
 */
export function noDefault(e: FinError, name: string): FinError {
  if (e.code !== "NAME_UNQUALIFIED") return e;
  return finError("NAME_UNQUALIFIED", `no template was named and the default ${name} does not resolve`, { kind: TEMPLATE_KIND, reason: "noDefault" }, e.fix);
}

/** The step over `definers`, read at each call. */
export function makeTemplateNames(definers: TemplateDefiners): TemplateNames {
  return {
    resolve: (name) => Effect.flatMap(definers(), (all) => bareTemplate(name, all)),
    aliases: () =>
      Effect.map(definers(), (all) => {
        const out = new Map<string, string>();
        for (const d of all.filter((x) => x.shortName && x.serving)) {
          for (const n of d.names) if (all.filter((x) => x.shortName && x.names.includes(n)).length === 1) out.set(refOf(d, n), n);
        }
        return out;
      }),
  };
}
