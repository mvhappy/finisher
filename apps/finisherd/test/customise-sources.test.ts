// The layer sources and the snapshot they build (8I Task 7; plugins-first-class §4.2, §4.6, §4.7).
// The native validator is a fake here (the `local` source class itself is fin-plugin-api's,
// tested in Rust): these tests are about which files are read, how they are cached and what a
// file that does not read does.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { Manifest, ValidationReport } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { customise0001 } from "../src/control/migrations/customise/0001.ts";
import { LocalPacks, type PackFacts, type PackRow } from "../src/customise/local-packs.ts";
import { layerFiles, serverCustomisePath, serverPackDir, userPackDir } from "../src/customise/paths.ts";
import { LayerSources, type SourcesDeps } from "../src/customise/sources.ts";
import { CustomiseStore } from "../src/customise/store.ts";

let sd: string;
let db: DatabaseSync;
let store: CustomiseStore;

beforeEach(() => {
  sd = mkdtempSync(join(tmpdir(), "fin-customise-"));
  db = new DatabaseSync(":memory:");
  customise0001.up(db);
  store = new CustomiseStore({ db, tx: (f) => f() }, () => 1000);
});
afterEach(() => {
  db.close();
  rmSync(sd, { recursive: true, force: true });
});

const files = () => layerFiles(sd, { settings: join(sd, "settings.json"), managed: join(sd, "managed-settings.json") });
const writeJson = (path: string, value: unknown) => {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, typeof value === "string" ? value : JSON.stringify(value));
};

/** A content pack's manifest as the validator answers it. */
function manifest(id: string, contributes: Record<string, unknown> = {}, kind: "content" | "code" = "content"): Manifest {
  return { id, kind, version: "1.0.0", manifestVersion: 1, hostApi: "^1.0", license: "MIT", publisher: { name: "me" }, contributes } as unknown as Manifest;
}

/** Writes a person's pack and answers it valid as the fake validator's report. */
function writePack(dir: string, id: string, contributes: Record<string, unknown> = {}) {
  writeJson(join(dir, "plugin.json"), manifest(id, contributes));
}

/** A validator that answers each pack folder's `plugin.json`, counting its calls. */
function fakeValidate() {
  const calls: string[] = [];
  const validate = async (dir: string): Promise<ValidationReport> => {
    calls.push(dir);
    const { readFileSync } = await import("node:fs");
    const m = JSON.parse(readFileSync(join(dir, "plugin.json"), "utf8")) as Manifest;
    return { ok: true, manifest: m };
  };
  return { calls, validate };
}

const row = (id: string, source: PackRow["source"], extra: Partial<PackRow> = {}): PackRow => ({ id, version: "1.0.0", dir: join(sd, "store", id), kind: "content", enabled: true, state: "active", source, ...extra });
const facts = (over: Partial<PackFacts> = {}): PackFacts => ({ settings: [], profiles: [], definitions: {}, titles: {}, ...over });

function sources(over: Partial<SourcesDeps> = {}, now?: () => number) {
  const v = fakeValidate();
  const packs = new LocalPacks({ dirs: { server: serverPackDir(sd), user: userPackDir(sd) }, validate: v.validate, ...(now === undefined ? {} : { now }) });
  const deps: SourcesDeps = { files: files(), store, packs, rows: () => [], factsOfRow: async () => facts(), ...over };
  return { s: new LayerSources(deps), calls: v.calls };
}

describe("layer sources", () => {
  test("user_layer_is_settings_customise_key", async () => {
    writeJson(join(sd, "settings.json"), { agents: { rules: [] }, fonts: { autoFetch: true }, customise: { values: { "ui.theme": "@a/b:dark" }, names: { captionStyle: { bold: "@a/b:bold" } }, profiles: { active: ["@a/b:p"] } } });
    const { s } = sources();
    const { snapshot, problems } = await s.build();
    expect(problems).toEqual([]);
    expect(snapshot.user).toEqual({ values: { "ui.theme": "@a/b:dark" }, names: { captionStyle: { bold: "@a/b:bold" } }, profiles: { active: ["@a/b:p"] } });
    expect(snapshot.server).toEqual({});
    // The person's `profiles.active` is what the resolvers switch on (pins are Task 13's).
    expect(snapshot.activeProfiles.map((a) => [a.id, a.layer, a.current])).toEqual([["@a/b:p", "user", true]]);
    // No `customise` key: an empty layer, not a problem.
    writeJson(join(sd, "settings.json"), { fonts: { autoFetch: true } });
    expect((await s.build()).snapshot.user).toEqual({});
  });

  test("server_layer_file_and_pack_paths", async () => {
    expect(serverCustomisePath(sd)).toBe(join(sd, "server", "customise.json"));
    expect(serverPackDir(sd)).toBe(join(sd, "server", "pack"));
    expect(userPackDir(sd)).toBe(join(sd, "user", "pack"));
    writeJson(serverCustomisePath(sd), { values: { "defaults.captions.style": "@local/server:house" } });
    writePack(serverPackDir(sd), "@local/server", { captionStyles: [{ name: "house", file: "styles/house.json", title: "msg.house" }] });
    writePack(userPackDir(sd), "@local/user", { captionStyles: [{ name: "bold", file: "styles/bold.json" }] });
    const { s } = sources();
    const { snapshot, problems } = await s.build();
    expect(problems).toEqual([]);
    expect(snapshot.server).toEqual({ values: { "defaults.captions.style": "@local/server:house" } });
    const own = snapshot.packs.filter((p) => p.person === true).map((p) => ({ id: p.id, home: p.home, definitions: p.definitions, titles: p.titles }));
    expect(own).toEqual([
      { id: "@local/server", home: "server", definitions: { captionStyle: ["house"] }, titles: { captionStyle: { house: "msg.house" } } },
      { id: "@local/user", home: "user", definitions: { captionStyle: ["bold"] }, titles: {} },
    ]);
    // A pack in the other's folder is not the person's pack there: left out and reported.
    writePack(userPackDir(sd), "@local/server");
    const wrong = await s.build();
    expect(wrong.snapshot.packs.map((p) => p.id)).toEqual(["@local/server"]);
    expect(wrong.problems).toEqual([{ layer: "user", reason: "packInvalid", code: "PLUGIN_MANIFEST_INVALID", message: expect.stringContaining("@local/user") }]);
  });

  test("installed_rows_become_packs_by_provenance", async () => {
    const rows = [row("@finisher/captions", "bundled"), row("@acme/brand", "registry"), row("@acme/off", "registry", { enabled: false }), row("@acme/gone", "registry", { state: "revoked", enabled: false })];
    const seen: string[] = [];
    const { s } = sources({
      rows: () => rows,
      factsOfRow: async (r) => (seen.push(r.id), facts({ definitions: { captionStyle: [r.id.split("/")[1]!] } })),
    });
    const { snapshot } = await s.build();
    expect(snapshot.packs.map((p) => [p.id, p.home, p.shortName === true])).toEqual([
      ["@acme/brand", "plugin", false],
      ["@finisher/captions", "bundled", true],
    ]);
    expect(seen.sort()).toEqual(["@acme/brand", "@finisher/captions"]);
    // Kept by store folder; a developer plugin's folder is read live, at every build.
    rows.push(row("@dev/try", "dev"));
    await s.build();
    await s.build();
    expect(seen.filter((id) => id === "@dev/try")).toHaveLength(2);
    expect(seen.filter((id) => id === "@acme/brand")).toHaveLength(1);
  });

  test("saved_prompts_and_trusted_project_prompts", async () => {
    const { s } = sources({ prompts: (projectId) => ({ settings: ["mine"], project: projectId === "p1" ? ["theirs"] : [], bundle: ["rough-cut"] }) });
    const plain = (await s.build()).snapshot;
    expect(plain.savedPrompts).toEqual(["mine"]);
    expect(plain.kernelNames).toEqual({ prompt: ["rough-cut"] });
    expect(plain.project).toBeUndefined();
    const p1 = (await s.build("p1")).snapshot;
    // The project file's own trust is Task 8's: until then its layer is `null`.
    expect(p1.project).toEqual({ trusted: null, prompts: ["theirs"] });
  });

  test("local_rows_per_project", async () => {
    store.setLocal("p1", { values: { "ui.theme": "@a/b:dark" } }, "person:local");
    const { s } = sources();
    expect((await s.build("p1")).snapshot.local).toEqual({ values: { "ui.theme": "@a/b:dark" } });
    expect((await s.build("p2")).snapshot.local).toBeUndefined();
    expect((await s.build()).snapshot.local).toBeUndefined();
    store.setLocal("p1", { profiles: { active: ["@a/b:p"] } }, "person:local");
    const again = (await s.build("p1")).snapshot;
    expect(again.local).toEqual({ profiles: { active: ["@a/b:p"] } });
    // `local` beats `user` for `profiles.active` as for any value.
    expect(again.activeProfiles.map((a) => a.layer)).toEqual(["local"]);
    store.setLocal("p1", {}, "person:local");
    expect(store.local("p1")).toBeUndefined();
  });

  test("unreadable_layer_reported_not_applied", async () => {
    writeJson(join(sd, "settings.json"), '{"customise": {"values": {"ui.theme": "x"}},');
    writeJson(serverCustomisePath(sd), { values: "not an object" });
    store.setLocal("p1", { values: { "ui.theme": "y" } }, "person:local");
    db.prepare("UPDATE customise_local SET doc = ? WHERE projectId = ?").run("{broken", "p1");
    const { s } = sources();
    const { snapshot, problems } = await s.build("p1");
    expect(snapshot.user).toEqual({});
    expect(snapshot.server).toEqual({});
    expect(snapshot.local).toBeUndefined();
    expect(problems.map((p) => [p.layer, p.reason])).toEqual([
      ["server", "unreadable"],
      ["user", "unreadable"],
      ["local", "unreadable"],
    ]);
    // A layer that is fine still applies beside one that is not.
    writeJson(serverCustomisePath(sd), { values: { "ui.theme": "z" } });
    expect((await s.build("p1")).snapshot.server).toEqual({ values: { "ui.theme": "z" } });
  });

  test("unreadable_managed_fails_closed", async () => {
    const rows = [row("@finisher/captions", "bundled"), row("@acme/brand", "registry")];
    writeJson(join(sd, "managed-settings.json"), { customise: { locks: { "ui.theme": "@a/b:dark" }, forbid: { plugins: ["@x/y"], kinds: ["profiles"], profiles: ["@acme/brand:loud"] } } });
    const { s } = sources({ rows: () => rows });
    const fine = await s.build();
    expect(fine.snapshot.managed).toEqual({ values: { "ui.theme": "@a/b:dark" }, forbid: { plugins: ["@x/y"], kinds: ["profiles"], profiles: ["@acme/brand:loud"] } });
    writeJson(join(sd, "managed-settings.json"), "{ not json");
    const broken = await s.build();
    // Locks nothing, forbids every plugin that did not come with the app until it is fixed.
    expect(broken.snapshot.managed).toEqual({ forbid: { plugins: ["@acme/brand"] }, unreadable: true });
    expect(broken.problems.map((p) => [p.layer, p.reason])).toEqual([["managed", "unreadable"]]);
    // A managed file without a `customise` key forbids nothing.
    writeJson(join(sd, "managed-settings.json"), { agents: { rules: [] } });
    expect((await s.build()).snapshot.managed).toEqual({});
  });

  test("cache_hit_without_change", async () => {
    writeJson(join(sd, "settings.json"), { customise: { values: { "ui.theme": "a" } } });
    writePack(userPackDir(sd), "@local/user", { captionStyles: [{ name: "bold", file: "styles/bold.json" }] });
    let rowReads = 0;
    const rows = [row("@acme/brand", "registry")];
    // A test clock past every file's racy window: the packs' reads are kept.
    const { s, calls } = sources({ rows: () => rows, factsOfRow: async () => (rowReads++, facts()) }, () => 8.64e15);
    const first = await s.build();
    const second = await s.build();
    expect(second.snapshot).toBe(first.snapshot);
    expect(calls).toHaveLength(1);
    expect(rowReads).toBe(1);
    // A change anywhere is a new snapshot: a layer file, the rows, the local rows.
    writeJson(join(sd, "settings.json"), { customise: { values: { "ui.theme": "b" } } });
    const third = await s.build();
    expect(third.snapshot).not.toBe(first.snapshot);
    expect(third.snapshot.user.values).toEqual({ "ui.theme": "b" });
    rows.push(row("@acme/more", "registry"));
    expect((await s.build()).snapshot.packs.map((p) => p.id)).toContain("@acme/more");
    const before = (await s.build("p1")).snapshot;
    store.setLocal("p1", { values: { "ui.theme": "c" } }, "person:local");
    expect((await s.build("p1")).snapshot).not.toBe(before);
    expect(calls).toHaveLength(1);
  });

  test("racy_write_not_cached", async () => {
    writePack(userPackDir(sd), "@local/user");
    let now = Date.now();
    const { s, calls } = sources({}, () => now);
    await s.build();
    await s.build();
    // Written within the racy window of each read: validated again each time.
    expect(calls).toHaveLength(2);
    now += 60_000;
    await s.build();
    await s.build();
    expect(calls).toHaveLength(3);
  });
});
