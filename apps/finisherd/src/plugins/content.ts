// What enabled content packs contribute (8A Task 12a, Decisions 22 and 26, spec §4.2).
//
// - **Font catalogs** merge into the server's catalog (`fonts.catalog`, `fonts.fetch`, new
//   pins) by entry id, through fin-fonts: the same pinning, SHA-256, licence, https and
//   source-host checks as the built-in catalog, and no pack replaces a built-in id or another
//   pack's (`catalogIdTaken`; a pack that clashes is left out whole and listed in
//   `plugin.list` `problems`). `sync()` computes the set from the `plugins` rows (enabled,
//   active, content), so it runs after every change to them and at start; disabling, removing
//   or revoking a pack takes its entries out of the catalog for new pins, while the font files
//   a project pinned stay in the cache and keep working (fonts are content-addressed).
// - **Caption styles** are read by `plugin.content.get` and copied into a project by
//   `fin style add --from @pub/pack:<name>` (Task 12c) through `style.add`. A pack that is not
//   installed, is disabled or is revoked (a bundled pack whose files no longer match the app
//   included) serves nothing.
// - **Format templates** (6E Task 2b, host API 1.3) are read by `plugin.content.get {kind:
//   formatTemplate}`, listed by `templates()` (`fin render --list-templates`) and resolved from a
//   `@pub/pack:name` reference by `templateByRef` (`fin render --template`), the reference parsed
//   by fin-node's `Registry.parseContentRef` (the parser `fin` uses). A template is exactly a
//   first-party template file, named by its own `name` and served only under its reference, so a
//   pack can never shadow a first-party template. Every read parses the pack's template files
//   again (they are small); nothing is cached. A bare name reaches a template only through the
//   bundled-name step (fc §4.4 step 5, P0 Task 8, `template-names.ts`), over `definers`:
//   every installed content pack's template names, whether it serves them, and whether a short
//   name may reach it (fc §2.3 `shortName`, asked of `provenance.ts`). Two bundled packs
//   defining one name is a build error, refused at start (`checkBundledNames`).
//
// - **A person's own packs** (`@local/user`, `@local/server`, 8I Task 7) are no rows: they are
//   served through `useLocal` (`customise/local-packs.ts`), asked only for an id no row holds, so
//   `fin style add --from @local/user:bold` works as for an installed pack.
//
// - **Per project (8I Task 11a, fc §4.6):** a read that names a project (`plugin.content.get
//   {projectId}`, its project file read from the folder the chain captured; a render's
//   `@pub/pack:name` template, from the open folder) first asks whether the project offers the
//   pack (`useOffer`, installed by `customise/wiring.ts`); one it does not answers
//   `PLUGIN_NOT_ENABLED_FOR_PROJECT {by}`. A person's own packs are no plugins and are not narrowed,
//   except by a kind `managed` forbids (Task 11c): every read is asked with its kind, a person's
//   pack's too, and the font catalogs of a sync go nowhere while `fontCatalogs` is forbidden, nor
//   a pack's while `managed` forbids that plugin (`useForbidden`).
//
// Everything is read from the pack's store folder by fin-node, which validates each file again
// as the install did: `Registry.packContent` for the font catalogs of a sync, and
// `Registry.packStyle` for `plugin.content.get`, which parses only the style it serves. A
// served style is cached per store folder (`row.dir` holds the version and the tree hash, so a
// changed pack is a new key; a folder that is gone or damaged is found by the next sync, which
// reads it whole).
//
// **What a plan counts (review L4).** The plan-time catalog rule (`first_unmergeable`, in
// fin-registry's plan and `fin-plugin validate`) merges onto the built-in catalog plus the packs
// *installed*, whether enabled, disabled or revoked; `sync()` merges only the serving ones. So
// a pack that is switched off, or revoked, still holds its entry ids and families against a
// new plan: turning it back on can never find its ids taken. The cost is that removing it is
// the way to free them.
import type { FinError, PluginContentGetRequest, PluginContentResult, PluginContentStyle, PluginContentTemplate } from "@finisher/contracts";
import type { FormatTemplate } from "@finisher/core-types";
import { Registry } from "@finisher/fin-node";
import { Effect, Semaphore } from "effect";
import { attemptJson, finError } from "../errors.ts";
import type { InstalledFull, PluginTables } from "./tables.ts";
import type { Where } from "../customise/offered.ts";
import { offeredContent } from "./offer-filter.ts";
import { shortName, verifiedBy } from "./provenance.ts";

/** A pack's font catalogs, as the font manager takes them. */
export interface FontPack {
  readonly id: string;
  /** The text of each `catalog.json` the pack ships. */
  readonly catalogs: ReadonlyArray<string>;
}

/** A pack the font manager left out. */
export interface PackRejected {
  readonly id: string;
  readonly code: string;
  readonly message: string;
}

/** Where the enabled packs' font catalogs go (the font manager's `setExtraCatalogs`). */
export type FontSink = (packs: ReadonlyArray<FontPack>) => Effect.Effect<ReadonlyArray<PackRejected>, FinError>;

/** A pack whose contributions are not in use, listed in `plugin.list` `problems`. */
export interface ContentProblem {
  readonly id: string;
  readonly version: string;
  readonly reason: "contentInvalid" | "fontCatalogRejected";
  readonly code?: string;
}

interface PackContent {
  readonly id: string;
  readonly version: string;
  readonly fontCatalogs: ReadonlyArray<string>;
  readonly captionStyles: ReadonlyArray<{ readonly name: string; readonly title?: string; readonly style: PluginContentStyle["style"] }>;
}

export interface ContentDeps {
  readonly native: Registry;
  readonly tables: PluginTables;
  /** Absent: no font manager to feed (tests of the lifecycle alone). */
  readonly fonts?: FontSink | undefined;
}

/** Whether the pack's contributions are served: a content pack that is enabled and active. */
const serving = (r: { readonly kind: string; readonly enabled: boolean; readonly state: string }): boolean => r.kind === "content" && r.enabled && r.state === "active";

/** How many served styles are kept (each is a few KiB). */
const STYLE_CACHE_MAX = 64;

interface PackStyle {
  readonly id: string;
  readonly version: string;
  readonly available: ReadonlyArray<string>;
  readonly found?: { readonly name: string; readonly title?: string; readonly style: PluginContentStyle["style"] };
}

interface PackTemplate {
  readonly id: string;
  readonly version: string;
  readonly available: ReadonlyArray<string>;
  readonly found?: FormatTemplate;
}

interface PackTemplates {
  readonly id: string;
  readonly version: string;
  readonly templates: ReadonlyArray<FormatTemplate>;
}

/**
 * An installed content pack's format template names (P0 Task 8): whether it is switched on,
 * whether it serves them now, and whether a bare name may reach it (fc §2.3 "A short name
 * without an alias", §4.4 step 5).
 */
export interface TemplateDefiner {
  readonly id: string;
  readonly version: string;
  readonly enabled: boolean;
  readonly serving: boolean;
  readonly shortName: boolean;
  readonly names: ReadonlyArray<string>;
}

const templateOf = (id: string, version: string, template: FormatTemplate): PluginContentTemplate => ({
  id,
  version,
  kind: "formatTemplate",
  name: template.name,
  ref: `${id}:${template.name}`,
  template,
});

/** Packs served beside the installed ones (8I Task 7): `undefined` when `req.id` is none of them. */
export interface LocalContent {
  readonly get: (req: PluginContentGetRequest) => Effect.Effect<PluginContentResult | undefined, FinError>;
}

export function makeContent({ native, tables, fonts }: ContentDeps) {
  let problems: ReadonlyArray<ContentProblem> = [];
  let local: LocalContent | undefined;
  /** Whether a project offers a pack (`customise/offered.ts`); none installed, nothing is narrowed. */
  let offer: OfferCheck | undefined;
  /** Whether `managed` forbids a contribution kind, or a plugin, now (Task 11c); none installed, none is. */
  let forbidden: ((kind: string, pluginId: string) => boolean) | undefined;
  const checkedAt =
    (where: Where) =>
    (projectId: string | undefined, pluginId: string, kind?: string): Effect.Effect<void, FinError> =>
      // A plugin no row holds (a person's pack) is asked only for its kind.
      offer === undefined || (kind === undefined && tables.installedFull(pluginId) === undefined) ? Effect.void : offer(projectId, pluginId, where, kind);
  // `<store folder>\n<style name>` → the style, least recently used first.
  const served = new Map<string, PluginContentStyle>();
  // What the font manager has now: the packs and their folders, so an unchanged set costs nothing.
  let applied: string | undefined;

  // One sync at a time, each reading what is forbidden once it holds the lock: an older sync
  // never applies its set after a newer one (8I review: a stale allowed set restoring catalogs).
  const syncing = Semaphore.makeUnsafe(1);

  /** The font catalogs of the serving packs go to the font manager; fails only when the manager refuses the replacement (a damaged pack is a problem). */
  const apply = (): Effect.Effect<void, FinError> =>
    syncing.withPermits(1)(Effect.gen(function* () {
      if (fonts === undefined) return;
      const rows: InstalledFull[] = tables.installed().flatMap((r) => {
        const full = tables.installedFull(r.id);
        return full !== undefined && serving(full) ? [full] : [];
      });
      rows.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
      // One reading of what is forbidden, before the reads: the key and the set sent are both of
      // it (8I review), so the manager never holds a set under a key that says otherwise.
      const allowed = new Map(rows.map((r) => [r.id, forbidden?.("fontCatalogs", r.id) !== true] as const));
      const fontsOf = (id: string): boolean => allowed.get(id) === true;
      const key = JSON.stringify(rows.map((r) => [r.id, r.version, r.dir, fontsOf(r.id)]));
      if (key === applied) return;
      const found: ContentProblem[] = [];
      const packs: FontPack[] = [];
      for (const r of rows) {
        const read = yield* Effect.result(attemptJson<PackContent>(() => native.packContent(r.dir)));
        if (read._tag === "Failure") {
          found.push({ id: r.id, version: r.version, reason: "contentInvalid", code: read.failure.code });
          continue;
        }
        if (read.success.fontCatalogs.length > 0 && fontsOf(r.id)) packs.push({ id: r.id, catalogs: read.success.fontCatalogs });
      }
      const sent = yield* Effect.result(fonts(packs));
      if (sent._tag === "Failure") {
        // Not applied: the next sync tries again (`applied` stays the set the manager has).
        applied = undefined;
        return yield* Effect.fail(sent.failure);
      }
      for (const rej of sent.success) {
        found.push({ id: rej.id, version: rows.find((r) => r.id === rej.id)?.version ?? "", reason: "fontCatalogRejected", code: rej.code });
      }
      problems = found;
      applied = key;
    }));

  /** `apply` for a trigger with no caller to answer (a plugin change, the start): a failure is logged. */
  const sync = (): Effect.Effect<void> => Effect.catch(apply(), (e) => Effect.logWarning(`finisherd: plugin font catalogs could not be applied: ${e.code}`));

  /** The serving content pack `req.id`, or why it serves nothing (8A's codes). */
  const servingPack = (req: PluginContentGetRequest): Effect.Effect<InstalledFull, FinError> =>
    Effect.gen(function* () {
      const row = tables.installedFull(req.id);
      if (row === undefined) {
        return yield* Effect.fail(finError("PLUGIN_NOT_INSTALLED", `${req.id} is not installed`, { id: req.id }, "Check the plugin's id in the list of installed plugins."));
      }
      if (row.kind !== "content") {
        const what = req.kind === "captionStyle" ? "caption styles" : "format templates";
        return yield* Effect.fail(finError("NOT_FOUND", `${req.id} is a code plugin and has no ${what}`, { kind: req.kind, id: req.id, name: req.name }, "Name a content pack."));
      }
      if (row.state === "revoked") {
        const bundled = verifiedBy.compiledHash(row);
        return yield* Effect.fail(
          finError(
            bundled ? "PLUGIN_BUNDLED_MISMATCH" : "PLUGIN_REVOKED",
            bundled ? `${req.id} does not match the app it came with` : `${req.id} ${row.version} was revoked by a signed advisory`,
            { id: req.id, version: row.version },
            bundled ? "Reinstall Finisher." : "Install a version the advisory does not name.",
          ),
        );
      }
      if (!row.enabled) {
        return yield* Effect.fail(finError("PLUGIN_DISABLED", `${req.id} is disabled`, { id: req.id }, "An owner can enable it."));
      }
      return row;
    });

  /** One format template of a serving pack, its files parsed again. */
  const getTemplate = (req: PluginContentGetRequest): Effect.Effect<PluginContentTemplate, FinError> =>
    Effect.gen(function* () {
      const row = yield* servingPack(req);
      const pack = yield* attemptJson<PackTemplate>(() => native.packTemplate(row.dir, req.name));
      if (pack.found === undefined) {
        return yield* Effect.fail(
          finError("NOT_FOUND", `${req.id} has no format template ${req.name}`, { kind: "formatTemplate", id: req.id, name: req.name, available: [...pack.available] }, "Name one of the pack's templates."),
        );
      }
      return templateOf(pack.id, pack.version, pack.found);
    });

  /** `plugin.content.get`: why a pack serves nothing, or the style or template (an installed pack's, else a person's own); with `projectId`, only a pack that project offers. */
  const get = (req: PluginContentGetRequest, where: Where = { captured: undefined }): Effect.Effect<PluginContentResult, FinError> => offeredContent(readContent, checkedAt(where))(req);

  const readContent = (req: PluginContentGetRequest): Effect.Effect<PluginContentResult, FinError> => {
    const installed = () => (req.kind === "formatTemplate" ? getTemplate(req) : getStyle(req));
    if (local === undefined || tables.installedFull(req.id) !== undefined) return installed();
    return Effect.flatMap(local.get(req), (got) => (got === undefined ? installed() : Effect.succeed(got)));
  };

  const getStyle = (req: PluginContentGetRequest): Effect.Effect<PluginContentStyle, FinError> =>
    Effect.gen(function* () {
      const row = yield* servingPack(req);
      const key = `${row.dir}\n${req.name}`;
      const hit = served.get(key);
      if (hit !== undefined) {
        served.delete(key); // most recently used goes last
        served.set(key, hit);
        return hit;
      }
      const pack = yield* attemptJson<PackStyle>(() => native.packStyle(row.dir, req.name));
      const found = pack.found;
      if (found === undefined) {
        return yield* Effect.fail(
          finError("NOT_FOUND", `${req.id} has no caption style ${req.name}`, { kind: "captionStyle", id: req.id, name: req.name, available: [...pack.available] }, "Name one of the pack's styles."),
        );
      }
      const result: PluginContentStyle = {
        id: pack.id,
        version: pack.version,
        kind: "captionStyle" as const,
        name: found.name,
        ...(found.title === undefined ? {} : { title: found.title }),
        style: found.style,
      };
      served.set(key, result);
      if (served.size > STYLE_CACHE_MAX) served.delete(served.keys().next().value!);
      return result;
    });

  /** Every serving pack's format templates, by pack id then manifest order; a damaged pack is left out (`get` names why). */
  const templates = (): Effect.Effect<ReadonlyArray<PluginContentTemplate>> =>
    Effect.gen(function* () {
      const rows = tables.installed().flatMap((r) => {
        const full = tables.installedFull(r.id);
        return full !== undefined && serving(full) ? [full] : [];
      });
      rows.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
      const out: PluginContentTemplate[] = [];
      for (const r of rows) {
        const read = yield* Effect.result(attemptJson<PackTemplates>(() => native.packTemplates(r.dir)));
        if (read._tag === "Success") out.push(...read.success.templates.map((t) => templateOf(read.success.id, read.success.version, t)));
      }
      return out;
    });

  /**
   * Every installed content pack's template names, by pack id, read from its store folder at each
   * call (so enabling or disabling a pack needs no restart); a pack whose files do not read
   * defines nothing.
   */
  const definers = (): Effect.Effect<ReadonlyArray<TemplateDefiner>> =>
    Effect.gen(function* () {
      const rows = tables.installed().flatMap((r) => {
        const full = tables.installedFull(r.id);
        return full !== undefined && full.kind === "content" ? [full] : [];
      });
      rows.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
      const out: TemplateDefiner[] = [];
      for (const r of rows) {
        const read = yield* Effect.result(attemptJson<PackTemplates>(() => native.packTemplates(r.dir)));
        if (read._tag === "Failure" || read.success.templates.length === 0) continue;
        out.push({ id: r.id, version: r.version, enabled: r.enabled, serving: serving(r), shortName: shortName.flag(r), names: read.success.templates.map((t) => t.name) });
      }
      return out;
    });

  /** Fails (`INTERNAL`) when two packs a short name reaches define one template name: a build error (fc §4.4 step 5). */
  const checkBundledNames = (): Effect.Effect<void, FinError> =>
    Effect.flatMap(definers(), (all) => {
      const by = new Map<string, string[]>();
      for (const d of all.filter((x) => x.shortName)) for (const n of d.names) by.set(n, [...(by.get(n) ?? []), d.id]);
      const clash = [...by].find(([, ids]) => ids.length > 1);
      if (clash === undefined) return Effect.void;
      const [name, ids] = clash;
      return Effect.fail(finError("INTERNAL", `format template ${name} is defined by more than one plugin that comes with the app (${ids.join(", ")}): a build error`, { kind: "formatTemplate", name, ids }));
    });

  /**
   * The template a `@pub/pack:name` reference names; a bare name is refused (`INVALID_OP {reason:
   * refShape}`): it goes through the bundled-name step. With `projectId`, only a pack it offers.
   */
  const templateByRef = (ref: string, projectId?: string): Effect.Effect<PluginContentTemplate, FinError> =>
    Effect.flatMap(
      Effect.try({ try: () => JSON.parse(Registry.parseContentRef(ref)) as { readonly id: string; readonly name: string }, catch: (e) => e as FinError }),
      // A person's own pack too (`get`): a `formatTemplate` request answers a template.
      ({ id, name }) => Effect.map(get({ id, kind: "formatTemplate", name, ...(projectId === undefined ? {} : { projectId }) }, "open"), (t) => t as PluginContentTemplate),
    );

  return {
    sync,
    /** `sync` for a caller that reads the fonts next (`media/rpc.ts`): a replacement the manager refuses fails it. */
    syncFonts: apply,
    get,
    templates,
    templateByRef,
    definers,
    checkBundledNames,
    problems: (): ReadonlyArray<ContentProblem> => problems,
    /** Serves a person's own packs from now on (`customise/wiring.ts`). */
    useLocal: (l: LocalContent): void => {
      local = l;
    },
    /** Narrows reads that name a project to the packs it offers from now on (`customise/wiring.ts`). */
    useOffer: (check: OfferCheck): void => {
      offer = check;
    },
    /** Serves no pack's font catalog `forbidden` names (`fontCatalogs`, or the plugin), from the next sync (`customise/wiring.ts`; the `fonts.*` RPCs sync first, `media/rpc.ts`). */
    useForbidden: (kind: (k: string, pluginId: string) => boolean): void => {
      forbidden = kind;
    },
  };
}

export type Content = ReturnType<typeof makeContent>;

/** Whether a project offers a pack, its project file read from `where` (`customise/offered.ts`). */
export type OfferCheck = (projectId: string | undefined, pluginId: string, where: Where, kind?: string) => Effect.Effect<void, FinError>;
