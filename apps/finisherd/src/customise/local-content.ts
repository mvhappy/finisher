// A person's own packs served beside installed ones (8I Task 7; `plugin.content.get`, so
// `fin style add --from @local/user:bold` works as for an installed pack). Native `packStyle`
// reads only the plugin store, so a style or a format template is served here, and only from the
// bytes `local-packs.ts` validated: the pack's folder is never opened again for it.

import { FinError, type PluginContentGetRequest, type PluginContentResult, type PluginContentStyle } from "@finisher/contracts";
import type { FormatTemplate } from "@finisher/core-types";
import { Effect } from "effect";
import { firstLine } from "../agent/file-cache.ts";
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

/** One style or template of a validated person's pack, from its validated bytes. */
function serve(pack: LoadedPack, req: PluginContentGetRequest): Effect.Effect<PluginContentResult, FinError> {
  return Effect.try({
    try: (): PluginContentResult => {
      const c = pack.manifest.contributes;
      if (req.kind === "formatTemplate") {
        const templates = (c?.formatTemplates ?? []).map((file) => jsonOf(pack.files, file) as FormatTemplate);
        const found = templates.find((t) => t.name === req.name);
        if (found === undefined) throw notFound(req, "format template", templates.map((t) => t.name));
        return { id: pack.id, version: pack.version, kind: "formatTemplate", name: found.name, ref: `${pack.id}:${found.name}`, template: found };
      }
      const styles = c?.captionStyles ?? [];
      const entry = styles.find((s) => s.name === req.name);
      if (entry === undefined) throw notFound(req, "caption style", styles.map((s) => s.name));
      const style = jsonOf(pack.files, entry.file) as PluginContentStyle["style"];
      const title = entry.title === undefined ? undefined : titleOf(pack, entry.title);
      return { id: pack.id, version: pack.version, kind: "captionStyle", name: entry.name, ...(title === undefined ? {} : { title }), style };
    },
    catch: (e) => (e instanceof FinError ? e : finError("PLUGIN_MANIFEST_INVALID", `${pack.id}: ${firstLine(e)}`, { path: "", reason: "localPack" }, FIX)),
  });
}

/** A message key's English text from the pack's own catalogue, else the key (as fin-node's `title`). */
function titleOf(pack: LoadedPack, key: string): string {
  const messages = pack.manifest.messages;
  if (messages === undefined) return key;
  try {
    const text = (jsonOf(pack.files, `${messages}/en.json`) as Record<string, unknown>)[key];
    return typeof text === "string" ? text : key;
  } catch {
    return key;
  }
}
