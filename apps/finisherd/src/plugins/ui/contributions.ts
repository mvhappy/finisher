// `plugin.ui.contributions` (plan 8K Task 7; first-class spec §5.10, §6.4, §3.14 "Clients declare
// what they render"): the UI contributions of the plugins a project offers, as the asking client
// can show them, behind one digest (`digest.ts`).
//
// - **Which plugins:** installed, enabled and `active` (not revoked, not in the server-wide crash
//   loop), offered in the project (8I's enablement, `customise/offered.ts`: the caller passes the
//   project's `offered`), and not in a crash loop in that project (`CrashLoops`, 8J Task 1). Code
//   plugins and content packs alike: the answer is manifest data.
// - **No plugin process starts** (fc §6.4: 50 enabled plugins add at most 50 ms): each installed
//   version's `contributes.ui` is read once from its stored manifest (validated against this host,
//   as `plugin.commands` reads its commands) and kept per id, version and tree hash; a version
//   that no longer validates is left out, and read again on the next ask. The answer for one set
//   of plugin versions and one client is kept too (unless a read failed), so a repeated ask is a
//   map lookup; the client is keyed by what it shows (its served kinds and known gestures), so
//   two clients that show the same share an answer. A `--plugin-dir` row is read live, its files
//   edited in place under one version: neither its `ui` nor an answer holding it is kept.
// - **What the client shows** (`ServerHelloPayload.ui`; absent, the console's set: every served
//   `ui.*` kind and every gesture): a kind it does not name is cut (`kindUnsupported`), a tool
//   whose gesture it does not draw is cut (`UI_TOOL_GESTURE_UNSUPPORTED {tool, gesture}`, fc
//   §5.12), and a layout's docked surface that is not served here is cut from the layout
//   (`surfaceAbsent`, fc §5.7: a ref to a plugin not offered, to no dockable surface (a pane, a
//   panel or an editor), or to one cut for this client; a bare name is the layout's own
//   plugin's dockable surface when it declares one by that id, else a kernel surface, which
//   stays). Each cut is listed in `skipped`.
// - Not here: managed `forbid.kinds` (8I Task 11c will narrow by kind), panels (8K Task 17).
import type { FinError } from "@finisher/contracts";
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import type { ContributionKind, Gesture, PluginUi, PluginUiContributions, UiContributions, UiSkipped, ValidationReport } from "@finisher/core-types";
import { validateManifest } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { storeDirOf } from "../host/program.ts";
import { whatItIs } from "../provenance.ts";
import type { InstalledFull } from "../tables.ts";
import { uiDigest } from "./digest.ts";

/** What a client renders: its `ui.*` surface kinds and the tool gestures it draws. */
export interface ClientUi {
  readonly surfaces: ReadonlyArray<string>;
  readonly gestures: ReadonlyArray<string>;
}

/** The served `ui.*` kinds among the host's feature ids (`kind:ui.<surface>`). */
export const servedUiKinds = (features: ReadonlyArray<string>): ContributionKind[] =>
  features.filter((f) => f.startsWith("kind:ui.")).map((f) => f.slice("kind:".length) as ContributionKind);

/** The console's set: every served kind and every gesture. */
export const consoleUi = (served: ReadonlyArray<string>, gestures: ReadonlyArray<string>): ClientUi => ({ surfaces: [...served], gestures: [...gestures] });

/** A plugin version's `contributes.ui` (none: it contributes no UI). */
export type ReadUi = (row: InstalledFull) => Promise<UiContributions | undefined>;

/** The stored manifest's `ui`, validated against this host (`validateManifest`, as `plugin.commands` reads). */
export function storedUi(serverData: string): ReadUi {
  return async (row) => {
    const report = JSON.parse(await validateManifest(storeDirOf(serverData, row), whatItIs.validateClass(row), serverData)) as ValidationReport;
    if (!report.ok || report.manifest == null) {
      throw finError("PLUGIN_MANIFEST_INVALID", `${row.id}@${row.version}'s manifest no longer validates`, { plugin: row.id, version: row.version });
    }
    return report.manifest.contributes?.ui ?? undefined;
  };
}

export interface ContributionsDeps {
  /** Every installed plugin, full rows. */
  readonly rows: () => ReadonlyArray<InstalledFull>;
  /** Whether the plugin is in a crash loop in the project's scope. */
  readonly looped: (pluginId: string, projectId: string) => boolean;
  readonly readUi: ReadUi;
  /** The `ui.*` kinds this host serves (`servedUiKinds(pluginHostFeatures())`). */
  readonly served: ReadonlyArray<ContributionKind>;
  /** How many answers are kept (one per set of plugin versions and client); default 64. */
  readonly keep?: number;
}

export interface UiContributionsService {
  /** `projectId`'s answer for `client`, its plugins narrowed by `offered`. */
  readonly forProject: (projectId: string, offered: (pluginId: string) => boolean, client: ClientUi) => Effect.Effect<PluginUiContributions, FinError>;
}

export function makeUiContributions(d: ContributionsDeps): UiContributionsService {
  const versions = new Map<string, Promise<UiContributions | undefined>>();
  const answers = new Map<string, PluginUiContributions>();
  const keep = d.keep ?? 64;

  /** A `--plugin-dir` row: its files are read live, edited under one version. */
  const live = (row: InstalledFull): boolean => !whatItIs.hasStoreFolder(row);
  const gestureSet = new Set<string>(UI_TABLES.gestures);

  const uiOf = (row: InstalledFull): Promise<UiContributions | undefined> => {
    if (live(row)) return d.readUi(row);
    const key = `${row.id}@${row.version}#${row.treeHash}`;
    let p = versions.get(key);
    if (p === undefined) {
      p = d.readUi(row);
      versions.set(key, p);
      // A failed read is not kept: the next ask reads again.
      const mine = p;
      p.catch(() => versions.get(key) === mine && versions.delete(key));
    }
    return p;
  };

  return {
    forProject: (projectId, offered, client) =>
      Effect.suspend(() => {
        const rows = d
          .rows()
          .filter((r) => r.enabled && r.state === "active" && offered(r.id) && !d.looped(r.id, projectId))
          .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
        // What the client shows, not how it said it: unknown names and repeats do not change the answer.
        const shows = (names: ReadonlyArray<string>, known: (n: string) => boolean) => [...new Set(names.filter(known))].sort();
        const key = JSON.stringify([rows.map((r) => [r.id, r.version, r.treeHash]), shows(client.surfaces, (n) => d.served.includes(n as ContributionKind)), shows(client.gestures, (n) => gestureSet.has(n))]);
        const hit = answers.get(key);
        if (hit !== undefined) {
          answers.delete(key);
          answers.set(key, hit);
          return Effect.succeed(hit);
        }
        return Effect.map(
          Effect.tryPromise({
            // A version whose manifest no longer reads is left out (as `plugin.commands` leaves its commands out).
            try: () => Promise.all(rows.map((r) => uiOf(r).then((ui) => ({ id: r.id, version: r.version, ui, ok: true }), () => ({ id: r.id, version: r.version, ui: undefined, ok: false })))),
            catch: toFinError,
          }),
          (read) => {
            const answer = serve(read, client, d.served);
            // An answer missing a version that failed to read is not kept: the next ask reads it again.
            if (read.every((p) => p.ok) && !rows.some(live)) {
              answers.set(key, answer);
              while (answers.size > keep) answers.delete(answers.keys().next().value!);
            }
            return answer;
          },
        );
      }),
  };
}

/** One offered plugin version as read. */
export interface ReadPlugin {
  readonly id: string;
  readonly version: string;
  readonly ui: UiContributions | undefined;
}

type Members = Partial<Record<keyof UiContributions, unknown>>;

/** The members holding each kind (a sub-kind's inside its parent's object). */
const MEMBERS: ReadonlyArray<readonly [ContributionKind, keyof UiContributions, string | undefined]> = [
  ["ui.surfaces", "surfaces", "statusItems"],
  ["ui.surfaces", "surfaces", "badges"],
  ["ui.surfaces", "surfaces", "toasts"],
  ["ui.surfaces", "surfaces", "panes"],
  ["ui.surfaces.cards", "surfaces", "cards"],
  ["ui.inspectors", "inspectors", undefined],
  ["ui.overlays", "overlays", "timeline"],
  ["ui.overlays", "overlays", "preview"],
  ["ui.overlays.clip", "overlays", "clip"],
  ["ui.railItems", "railItems", undefined],
  ["ui.menus", "menus", undefined],
  ["ui.keybindings", "keybindings", undefined],
  ["ui.keymaps", "keymaps", undefined],
  ["ui.themes", "themes", undefined],
  ["ui.layouts", "layouts", undefined],
  ["ui.panels", "panels", undefined],
  ["ui.handles", "handles", undefined],
  ["ui.tools", "tools", undefined],
  ["ui.editors", "editors", undefined],
];

/** The kind table's order of the `ui.*` kinds (`ContributionKind::ALL`). */
const KIND_ORDER: ReadonlyArray<ContributionKind> = [
  "ui.surfaces",
  "ui.inspectors",
  "ui.overlays",
  "ui.railItems",
  "ui.menus",
  "ui.keybindings",
  "ui.keymaps",
  "ui.themes",
  "ui.layouts",
  "ui.panels",
  "ui.handles",
  "ui.tools",
  "ui.overlays.clip",
  "ui.editors",
  "ui.surfaces.cards",
];

const memberOf = (ui: UiContributions, top: keyof UiContributions, sub: string | undefined): unknown => {
  const v = (ui as Members)[top];
  return sub === undefined ? v : (v as Record<string, unknown> | undefined)?.[sub];
};

/** The `ui.*` kinds `ui` holds, in the kind table's order (`UiContributions::kinds`). */
export function kindsOf(ui: UiContributions): ContributionKind[] {
  const present = new Set(MEMBERS.filter(([, top, sub]) => memberOf(ui, top, sub) !== undefined).map(([k]) => k));
  return KIND_ORDER.filter((k) => present.has(k));
}

/** `ui` without `kind`'s members (an emptied parent object goes too). */
function without(ui: UiContributions, kind: ContributionKind): UiContributions {
  const out: Record<string, unknown> = { ...ui };
  for (const [k, top, sub] of MEMBERS) {
    if (k !== kind) continue;
    if (sub === undefined) delete out[top];
    else if (out[top] !== undefined) {
      const inner: Record<string, unknown> = { ...(out[top] as Record<string, unknown>) };
      delete inner[sub];
      if (Object.keys(inner).length === 0) delete out[top];
      else out[top] = inner;
    }
  }
  return out as UiContributions;
}

/** The members a layout docks (fc §5.7: panes and panels; an editor names its zones too, §5.14). */
const DOCKABLE = MEMBERS.filter(([, top, sub]) => sub === "panes" || top === "panels" || top === "editors");

/** The ids of `ui`'s contributions in `members` (every entry with an `id`), as `<plugin>:<id>` refs. */
function surfaceRefs(plugin: string, ui: UiContributions, members: typeof MEMBERS = MEMBERS): string[] {
  const refs: string[] = [];
  for (const [, top, sub] of members) {
    const v = memberOf(ui, top, sub);
    if (!Array.isArray(v)) continue;
    for (const e of v) if (typeof (e as { id?: unknown }).id === "string") refs.push(`${plugin}:${(e as { id: string }).id}`);
  }
  return refs;
}

/** `ref` as a qualified surface ref of `plugin`'s layout: a bare name is its own plugin's. */
const qualified = (plugin: string, ref: string): string => (ref.startsWith("@") ? ref : `${plugin}:${ref}`);

/** The answer for `read` (offered plugins, by id) as `client` shows them, with its digest. Pure. */
export function serve(read: ReadonlyArray<ReadPlugin>, client: ClientUi, served: ReadonlyArray<ContributionKind>): PluginUiContributions {
  const shown = new Set<string>(served.filter((k) => client.surfaces.includes(k)));
  const gestures = new Set(client.gestures);
  const skipped: UiSkipped[] = [];
  /** Surfaces cut for this client, `<plugin>:<id>`. */
  const cut = new Set<string>();
  const kept: Array<{ id: string; version: string; ui: UiContributions }> = [];

  for (const p of read) {
    if (p.ui === undefined) continue;
    let ui = p.ui;
    for (const kind of kindsOf(ui)) {
      if (shown.has(kind)) continue;
      const alone = without(ui, kind);
      for (const ref of surfaceRefs(p.id, ui)) if (!surfaceRefs(p.id, alone).includes(ref)) cut.add(ref);
      ui = alone;
      skipped.push({ plugin: p.id, surface: kind, reason: "kindUnsupported", kind });
    }
    if (ui.tools !== undefined) {
      const tools = ui.tools.filter((t) => {
        if (gestures.has(t.gesture)) return true;
        cut.add(`${p.id}:${t.id}`);
        skipped.push({ plugin: p.id, surface: `${p.id}:${t.id}`, reason: "UI_TOOL_GESTURE_UNSUPPORTED", tool: t.id, gesture: t.gesture as Gesture });
        return false;
      });
      ui = { ...ui, tools };
    }
    kept.push({ id: p.id, version: p.version, ui });
  }

  // Layouts last: they name surfaces of every plugin served here, and only dockable ones stay.
  const available = new Set(kept.flatMap((p) => surfaceRefs(p.id, p.ui, DOCKABLE)));
  // What each plugin declares dockable, served or cut: a bare name resolves against it only.
  const declared = new Set(read.flatMap((p) => (p.ui === undefined ? [] : surfaceRefs(p.id, p.ui, DOCKABLE))));
  const plugins: PluginUi[] = [];
  for (const p of kept) {
    let ui = p.ui;
    if (ui.layouts !== undefined) {
      const layouts = ui.layouts.map((layout) => ({
        ...layout,
        docks: layout.docks.map((dock) => ({
          ...dock,
          surfaces: dock.surfaces.filter((ref) => {
            const q = qualified(p.id, ref);
            // A bare name is the layout's own dockable surface when it declares one, else a kernel surface.
            const absent = (ref.startsWith("@") || declared.has(q)) && !available.has(q);
            if (absent) skipped.push({ plugin: p.id, surface: ref, reason: "surfaceAbsent", layout: layout.name });
            return !absent;
          }),
        })),
      }));
      ui = { ...ui, layouts };
    }
    const kinds = kindsOf(ui);
    if (kinds.length > 0) plugins.push({ id: p.id, version: p.version, kinds, ui });
  }
  const body = { plugins, skipped };
  return { digest: uiDigest(body), ...body };
}
