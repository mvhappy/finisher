// 8K Task 4's consumer of 8I's class-V keys `ui.theme` and `ui.layout`, end to end: the layers go
// through the value resolver (`customise/resolve.ts`) and the winning refs through fin-node's
// `Registry.uiSelection` over a real plugin store, so a trusted project's value that were ignored,
// or lost to another layer, would select another theme or layout here.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { Registry } from "@finisher/fin-node";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { Snapshot } from "../src/customise/types.ts";
import { type AppearanceAsk, uiAppearance } from "../src/plugins/ui/appearance.ts";

/** The store folder of the pack (`control.db`'s `dir`). */
const PACK = "store/@acme/brand/1.0.0-000000000000";
/** A second pack, installed but not offered in the project (say, switched off there). */
const OTHER = "store/@other/look/1.0.0-000000000000";

function writePack(serverData: string, dir: string, id: string, ui: object): void {
  const at = join(serverData, "plugins", ...dir.split("/"));
  mkdirSync(at, { recursive: true });
  const manifest = {
    manifestVersion: 1,
    id,
    version: "1.0.0",
    kind: "content",
    license: "MIT",
    publisher: { name: "Acme" },
    hostApi: "^1.6.0",
    preview: ["ui.themes", "ui.layouts"],
    requires: ["kind:ui.themes", "kind:ui.layouts", "field:preview"],
    contributes: { ui },
  };
  writeFileSync(join(at, "finisher-plugin.json"), JSON.stringify(manifest));
}

let tmp: string;
let registry: Registry;

beforeAll(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-ui-appearance-"));
  const serverData = join(tmp, "server-data");
  writePack(serverData, PACK, "@acme/brand", {
    themes: [
      { name: "midnight", base: "dark", tokens: { "bg-canvas": "#050608" } },
      { name: "daylight", base: "light", tokens: {} },
    ],
    layouts: [
      {
        name: "edit",
        docks: [
          { zone: "left", surfaces: ["@acme/brand:looks", "@absent/pack:ghost"], sizeFraction: 0.25 },
          { zone: "right", surfaces: ["inspector"] },
        ],
      },
      { name: "review", docks: [{ zone: "bottom", surfaces: ["inspector"] }] },
    ],
  });
  writePack(serverData, OTHER, "@other/look", {
    themes: [{ name: "neon", base: "dark", tokens: {} }],
    layouts: [{ name: "wide", docks: [{ zone: "left", surfaces: ["inspector"] }] }],
  });
  registry = Registry.open(serverData);
});

afterAll(() => {
  rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

const select = (json: string) => registry.uiSelection(json);

function snapshot(over: Partial<Snapshot> = {}): Snapshot {
  return { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [], ...over };
}

const inProject: AppearanceAsk = { projectId: "p1", base: "light", packs: [PACK], surfaces: ["@acme/brand:looks", "inspector"] };

describe("ui.theme and ui.layout through the layers", () => {
  test("ui_theme_key_resolves_theme_ref", async () => {
    // A trusted project's `ui.theme` naming an installed theme selects it over the person's own.
    const layered = snapshot({
      server: { values: { "ui.theme": "@acme/brand:daylight" } },
      user: { values: { "ui.theme": "@acme/brand:daylight" } },
      project: { trusted: { values: { "ui.theme": "@acme/brand:midnight" } } },
    });
    const picked = await uiAppearance(layered, inProject, select);
    expect(picked.theme.layer).toBe("project");
    expect(picked.theme.selected).toBe("@acme/brand:midnight");
    expect(picked.theme.requested).toBe("@acme/brand:midnight");
    expect(picked.theme.fallback).toBeUndefined();
    expect(picked.theme.base).toBe("dark");
    expect(picked.theme.tokens["bg-canvas"]).toBe("#050608");

    // While the project file is untrusted, or no project is asked about, the person's stands.
    const untrusted = await uiAppearance({ ...layered, project: { trusted: null } }, inProject, select);
    expect([untrusted.theme.layer, untrusted.theme.selected]).toEqual(["user", "@acme/brand:daylight"]);
    const { projectId: _, ...outside } = inProject;
    const noProject = await uiAppearance(layered, outside, select);
    expect([noProject.theme.layer, noProject.theme.selected]).toEqual(["user", "@acme/brand:daylight"]);

    // `local` is stronger than the project's file.
    const local = await uiAppearance({ ...layered, local: { values: { "ui.theme": "@acme/brand:daylight" } } }, inProject, select);
    expect([local.theme.layer, local.theme.selected]).toEqual(["local", "@acme/brand:daylight"]);

    // An unknown ref falls back to the base theme and says so, naming the ref and its layer.
    const gone = await uiAppearance(
      snapshot({ user: { values: { "ui.theme": "@acme/brand:daylight" } }, project: { trusted: { values: { "ui.theme": "@acme/brand:gone" } } } }),
      inProject,
      select,
    );
    expect(gone.theme.layer).toBe("project");
    expect(gone.theme.selected).toBeUndefined();
    expect(gone.theme.requested).toBe("@acme/brand:gone");
    expect(gone.theme.fallback).toBe("unknownRef");
    expect(gone.theme.base).toBe("light");
    const base = await uiAppearance(snapshot(), inProject, select);
    expect(gone.theme.tokens).toEqual(base.theme.tokens);
    expect(gone.theme.tokens["bg-canvas"]).not.toBe("#050608");

    // A theme of an installed pack not offered in this project is unknown here.
    const notOffered = await uiAppearance(snapshot({ project: { trusted: { values: { "ui.theme": "@other/look:neon" } } } }), inProject, select);
    expect([notOffered.theme.fallback, notOffered.theme.requested]).toEqual(["unknownRef", "@other/look:neon"]);

    // Unset everywhere: the kernel's default (`null`), the base theme.
    const unset = await uiAppearance(snapshot(), inProject, select);
    expect([unset.theme.layer, unset.theme.fallback]).toEqual(["kernel", "unset"]);
  });

  test("ui_layout_key_resolves_layout_ref", async () => {
    // A trusted project's `ui.layout` naming an installed layout selects it over the server's;
    // surfaces the client cannot show are skipped and listed (fc §5.7).
    const layered = snapshot({
      server: { values: { "ui.layout": "@acme/brand:review" } },
      project: { trusted: { values: { "ui.layout": "@acme/brand:edit" } } },
    });
    const picked = await uiAppearance(layered, inProject, select);
    expect(picked.layout.layer).toBe("project");
    expect(picked.layout.selected).toBe("@acme/brand:edit");
    expect(picked.layout.fallback).toBeUndefined();
    expect(picked.layout.docks.map((d) => [d.zone, d.surfaces])).toEqual([
      ["left", ["@acme/brand:looks"]],
      ["right", ["inspector"]],
    ]);
    expect(picked.layout.skippedSurfaces).toEqual(["@absent/pack:ghost"]);

    // Untrusted: the server's layout stands.
    const untrusted = await uiAppearance({ ...layered, project: { trusted: null } }, inProject, select);
    expect([untrusted.layout.layer, untrusted.layout.selected]).toEqual(["server", "@acme/brand:review"]);

    // An unknown ref falls back to the default layout and says so.
    const gone = await uiAppearance(snapshot({ project: { trusted: { values: { "ui.layout": "@acme/brand:gone" } } } }), inProject, select);
    expect(gone.layout.layer).toBe("project");
    expect(gone.layout.selected).toBeUndefined();
    expect(gone.layout.requested).toBe("@acme/brand:gone");
    expect(gone.layout.fallback).toBe("unknownRef");
    expect(gone.layout.docks.map((d) => d.zone)).toEqual(["left", "right", "bottom"]);
    expect(gone.layout.docks.every((d) => d.surfaces.length === 0)).toBe(true);

    // Not offered in this project: unknown here too.
    const notOffered = await uiAppearance(snapshot({ project: { trusted: { values: { "ui.layout": "@other/look:wide" } } } }), inProject, select);
    expect(notOffered.layout.fallback).toBe("unknownRef");
  });
});
