// The content of the packs that come with the app (8J Task 10): what each bundled pack's manifest
// lists under `contributes.prompts`, read from the folders under `resources/plugins/bundled`. The
// build check (`test/agent-bundled-prompt-names.test.ts`) runs `checkBundleNames` over it, so a
// bundled pack that repeats a local name fails CI before it ships.
// T8: the manifest-backed `PackContent` reads the validated `contributes` of the enabled rows and
// replaces this reader; roles (T9) and skills (T11) join the same walk.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { isAbsolute, join, relative, resolve } from "node:path";
import { parseSavedPrompt } from "@finisher/fin-node";
import { type InMemoryPack, inMemoryPackContent, type PackContent } from "./pack-content.ts";

/** `root`'s bundled packs' prompts; a prompt that cannot be read or does not parse throws, naming its file. */
export function bundledPackContent(root: string): PackContent {
  const packs: InMemoryPack[] = [];
  for (const entry of readdirSync(root, { withFileTypes: true })) {
    const dir = join(root, entry.name);
    const manifest = join(dir, "finisher-plugin.json");
    if (!entry.isDirectory() || !existsSync(manifest)) continue;
    const m = JSON.parse(readFileSync(manifest, "utf8")) as { id?: unknown; contributes?: { prompts?: unknown } };
    const files = m.contributes?.prompts;
    if (typeof m.id !== "string" || !Array.isArray(files)) continue;
    const prompts = files.map((f) => {
      const path = resolve(dir, String(f));
      const inside = relative(dir, path);
      if (inside.startsWith("..") || isAbsolute(inside)) throw new Error(`bundled pack ${entry.name}: ${String(f)} is outside the pack`);
      let text: string;
      try {
        text = readFileSync(path, "utf8");
      } catch (e) {
        throw new Error(`bundled pack ${entry.name}: ${String(f)} cannot be read: ${(e as Error).message}`);
      }
      const parsed = parseSavedPrompt(text);
      if (!parsed.ok) throw new Error(`bundled pack ${entry.name}: ${String(f)}: ${parsed.field === "" ? "" : `${parsed.field}: `}${parsed.message}`);
      return parsed.definition as unknown;
    });
    packs.push({ pack: m.id, source: "bundled", prompts });
  }
  return inMemoryPackContent(packs);
}
