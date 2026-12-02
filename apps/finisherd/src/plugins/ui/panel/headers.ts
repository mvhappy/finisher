// The headers panel files are served with (first-class spec §5.8 "Served by the host, with
// headers the plugin cannot set"; plan 8K Task 16): read from the exported table
// (`fin-plugin-api`'s `panel::headers`, mirrored as `PANEL_TABLES`), never a copy, so
// `finisherd`, `fin-plugin dev-ui` and the shell's pass-through agree.
import { PANEL_TABLES } from "@finisher/contracts/panel";

const record = (rows: ReadonlyArray<{ readonly name: string; readonly value: string }>, map: (v: string) => string = (v) => v) =>
  Object.fromEntries(rows.map((r) => [r.name, map(r.value)])) as Readonly<Record<string, string>>;

/** The headers of every package file served from a panel origin. */
export const PANEL_HEADERS: Readonly<Record<string, string>> = record(PANEL_TABLES.panelHeaders);

/** The host frame document's headers for an instance whose package origin is `panelOrigin`. */
export function frameDocumentHeaders(panelOrigin: string): Readonly<Record<string, string>> {
  return record(PANEL_TABLES.frameHeaders, (v) => v.split(PANEL_TABLES.framePanelOriginToken).join(panelOrigin));
}

const MEDIA = new Map(PANEL_TABLES.mediaTypes.map((m) => [m.ext, m.contentType]));

/** What a package file at `path` is served as, or `undefined` (not served). */
export function mediaTypeOf(path: string): string | undefined {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot < 0 ? undefined : MEDIA.get(name.slice(dot + 1).toLowerCase());
}
