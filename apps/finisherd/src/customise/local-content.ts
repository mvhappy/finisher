// A person's own packs served beside installed ones (8I Task 7; `plugin.content.get`, so
// `fin style add --from @local/user:bold` works as for an installed pack). Native `packStyle`
// reads only the plugin store, so a style or a format template is served here: the model the
// native decoders made of the bytes `local-packs.ts` validated, the same an installed pack serves.
// The pack's folder is never opened again for it.

import type { FinError, PluginContentGetRequest, PluginContentResult, PluginContentStyle } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { LocalContent } from "../plugins/content.ts";
import type { LoadedPack, PackRead } from "./local-packs.ts";

/** A package file's JSON from the bytes validated. */
export function jsonOf(files: ReadonlyMap<string, Buffer>, rel: string): unknown {
  const bytes = files.get(rel);
  if (bytes === undefined) throw new Error(`${rel}: not in the pack`);
  return JSON.parse(bytes.toString("utf8")) as unknown;
}

const FIX = "Fix the pack's files; it is read again when they change.";
const notFound = (req: PluginContentGetRequest, what: string, available: ReadonlyArray<string>) =>
  finError("NOT_FOUND", `${req.id} has no ${what} ${req.name}`, { kind: req.kind, id: req.id, name: req.name, available: [...available] }, "Name one of the pack's own.");

/** The content of the person's packs, `readOf(id)` answering the pack an id names (`undefined`: not a person's pack). */
export function localContent(readOf: (id: string) => Promise<PackRead | undefined>): LocalContent {
  return {
    get: (req) =>
      Effect.flatMap(Effect.promise(() => readOf(req.id)), (read) => {
        if (read === undefined || "absent" in read) return Effect.succeed(undefined);
        if ("problem" in read) return Effect.fail(finError("PLUGIN_MANIFEST_INVALID", read.problem.message, { path: "", reason: "localPack" }, FIX));
        return serve(read.pack, req);
      }),
  };
}

/** One style or template of a validated person's pack, as decoded when it was validated. */
function serve(pack: LoadedPack, req: PluginContentGetRequest): Effect.Effect<PluginContentResult, FinError> {
  if (req.kind === "formatTemplate") {
    const found = pack.templates.find((t) => t.name === req.name);
    if (found === undefined) return Effect.fail(notFound(req, "format template", pack.templates.map((t) => t.name)));
    return Effect.succeed({ id: pack.id, version: pack.version, kind: "formatTemplate", name: found.name, ref: `${pack.id}:${found.name}`, template: found });
  }
  const entry = (pack.manifest.contributes?.captionStyles ?? []).find((s) => s.name === req.name);
  const style = entry === undefined ? undefined : pack.styles.get(entry.name);
  if (entry === undefined || style === undefined) return Effect.fail(notFound(req, "caption style", [...pack.styles.keys()]));
  const text = entry.title === undefined ? undefined : pack.messages[entry.title];
  const title = entry.title === undefined ? undefined : typeof text === "string" ? text : entry.title;
  return Effect.succeed({ id: pack.id, version: pack.version, kind: "captionStyle", name: entry.name, ...(title === undefined ? {} : { title }), style: style as PluginContentStyle["style"] });
}

/** `<messages>/en.json`, the catalogue path the validator reads (`fin-plugin-api` `catalogue_path`: a trailing `/` dropped). */
export function messagesPath(dir: string): string {
  return `${dir.replace(/\/+$/, "")}/en.json`;
}
