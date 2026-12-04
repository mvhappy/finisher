// The headers panel files are served with (first-class spec §5.8 "Served by the host, with
// headers the plugin cannot set"; plan 8K Task 16): read from the exported table
// (`fin-plugin-api`'s `panel::headers`, mirrored as `PANEL_TABLES`), never a copy, so
// `finisherd`, `fin-plugin dev-ui` and the shell's pass-through agree.
import { PANEL_TABLES, type PanelPackage, panelOrigin } from "@finisher/contracts/panel";

const record = (rows: ReadonlyArray<{ readonly name: string; readonly value: string }>, map: (v: string) => string = (v) => v) =>
  Object.fromEntries(rows.map((r) => [r.name, map(r.value)])) as Readonly<Record<string, string>>;

/** The headers of every package file served from a panel origin. */
export const PANEL_HEADERS: Readonly<Record<string, string>> = record(PANEL_TABLES.panelHeaders);

/**
 * The host frame document's headers for an instance of `pkg`: its CSP names the package's panel
 * origin, computed here from the id and tree hash (`panelOrigin`: `fin-panel://<base32>.<name>.
 * <publisher>`, each part checked), never spliced from a caller's string, so no `;`, space or `*`
 * reaches the header. A package with no panel origin throws.
 */
export function frameDocumentHeaders(pkg: PanelPackage): Readonly<Record<string, string>> {
  const origin = panelOrigin(pkg);
  if (origin === undefined) throw new Error(`${JSON.stringify(pkg.id)} has no panel origin`);
  return record(PANEL_TABLES.frameHeaders, (v) => v.split(PANEL_TABLES.framePanelOriginToken).join(origin));
}

const MEDIA = new Map(PANEL_TABLES.mediaTypes.map((m) => [m.ext, m.contentType]));

/** What a package file at `path` is served as, or `undefined` (not served). */
export function mediaTypeOf(path: string): string | undefined {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot < 0 ? undefined : MEDIA.get(name.slice(dot + 1).toLowerCase());
}
