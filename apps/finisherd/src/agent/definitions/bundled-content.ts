// The content of the packs that come with the app (8J Task 10): what each bundled pack's manifest
// lists under `contributes.prompts`, read from the folders under `resources/plugins/bundled`
// (`bundled-files.ts`). The build check (`test/agent-bundled-prompt-names.test.ts`) and the
// packaging step (`scripts/bundle-native-plugins.mjs`) run the duplicate-name check over it, so a
// bundled pack that repeats a local name fails before it ships.
// The server reads installed packs through the manifest-backed `PackContent` (`pack-content.ts`);
// this reader is the build's, over the source tree, before anything is installed.
import { parseSavedPrompt } from "@finisher/fin-node";
import { bundledFiles } from "./bundled-files.ts";
import { type InMemoryPack, inMemoryPackContent, type PackContent } from "./pack-content.ts";

/** `root`'s bundled packs' prompts; a prompt that cannot be read or does not parse throws, naming its file. */
export function bundledPackContent(root: string): PackContent {
  const packs = new Map<string, { pack: string; prompts: unknown[] }>();
  for (const f of bundledFiles(root, "prompts")) {
    const parsed = parseSavedPrompt(f.text);
    if (!parsed.ok) throw new Error(`bundled pack ${f.folder}: ${f.file}: ${parsed.field === "" ? "" : `${parsed.field}: `}${parsed.message}`);
    const held = packs.get(f.pack) ?? { pack: f.pack, prompts: [] };
    held.prompts.push(parsed.definition);
    packs.set(f.pack, held);
  }
  const all: InMemoryPack[] = [...packs.values()].map((p) => ({ pack: p.pack, source: "bundled", prompts: p.prompts }));
  return inMemoryPackContent(all);
}
