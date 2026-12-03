// Customisation reads one server data folder (`customise/wiring.ts`): the canonical one the
// installed store is read from too, resolved once at startup. A person's packs, their staging
// folder and the layer files are not reached through a link afresh at each read, so retargeting
// a linked server data folder later changes nothing customisation reads.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { BUNDLED_ROLES } from "../src/agent/roles.ts";
import { serverPackDir } from "../src/customise/paths.ts";
import { customiseWiring } from "../src/customise/wiring.ts";
import { PluginTables } from "../src/plugins/tables.ts";

let tmp: string;
let control: ControlStore;
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-customise-root-"));
});
afterEach(async () => {
  await control?.close();
  rmSync(tmp, { recursive: true, force: true });
});

/** `@local/server` in `serverData`: a content pack with the bundled `bold` caption style. */
function serverPack(serverData: string) {
  const dir = serverPackDir(serverData);
  mkdirSync(join(dir, "messages"), { recursive: true });
  mkdirSync(join(dir, "styles"));
  const contributes = { captionStyles: [{ name: "bold", file: "styles/bold.json" }] };
  writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ manifestVersion: 1, id: "@local/server", version: "0.1.0", kind: "content", hostApi: "^1.6", requires: ["kind:captionStyles"], license: "MIT", publisher: { name: "Me" }, messages: "messages", locales: ["en"], contributes }));
  writeFileSync(join(dir, "messages", "en.json"), "{}");
  writeFileSync(join(dir, "styles", "bold.json"), readFileSync(new URL("../../../resources/plugins/bundled/captions-basic/styles/bold.json", import.meta.url)));
}

test("a linked server data folder is resolved once: retargeting it later reads nothing new", async () => {
  const real = join(tmp, "real");
  const other = join(tmp, "other");
  const link = join(tmp, "link");
  mkdirSync(real);
  mkdirSync(other);
  serverPack(real);
  symlinkSync(real, link, "dir");
  control = openControlStore(real, { serverId: "sid", checkpoint: false });
  const c = customiseWiring({
    serverData: link,
    control,
    plugins: { tables: new PluginTables(control), content: { useLocal: () => {}, useOffer: () => {} } as never },
    agent: { rules: { serverData: real }, roles: BUNDLED_ROLES, ruleStore: { trustOf: () => undefined, moveCustomiseTrust: () => false } },
    projects: { dirOf: () => undefined, indexedDirOf: () => undefined },
    log: () => {},
  });
  // The link now leads to a folder with no pack: what customisation reads does not follow it.
  unlinkSync(link);
  symlinkSync(other, link, "dir");
  const built = await c.sources.build();
  expect(built.problems).toEqual([]);
  const ids = (await c.packs()).map((p) => p.id);
  expect(ids).toContain("@local/server");
});
