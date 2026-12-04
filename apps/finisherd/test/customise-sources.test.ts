// The layer sources and the snapshot they build (8I Task 7; plugins-first-class §4.2, §4.6, §4.7).
// The native validator is a fake here (the `local` source class itself is fin-plugin-api's,
// tested in Rust): these tests are about which files are read, how they are cached and what a
// file that does not read does.

import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { Manifest, ValidationReport } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { customise0001 } from "../src/control/migrations/customise/0001.ts";
import { enablementOf, inputOf } from "../src/customise/enablement.ts";
import { KERNEL_CAPTION_PRESETS } from "../src/customise/kernel-names.ts";
import { LocalPacks, type PackFacts, type PackRead, type PackRow } from "../src/customise/local-packs.ts";
import { resolveName } from "../src/customise/names.ts";
import { resolveValues } from "../src/customise/resolve.ts";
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
  return { id, kind, version: "1.0.0", manifestVersion: 1, hostApi: "^1.6", requires: ["kind:captionStyles"], license: "MIT", publisher: { name: "Me" }, contributes } as unknown as Manifest;
}

/** Writes a person's pack and answers it valid as the fake validator's report. */
function writePack(dir: string, id: string, contributes: Record<string, unknown> = {}) {
  writeJson(join(dir, "finisher-plugin.json"), manifest(id, contributes));
  // Each style it names, so the pack's files are whole (their content is the decoder's, faked here).
  for (const st of (contributes.captionStyles ?? []) as Array<{ file: string }>) writeJson(join(dir, st.file), { name: "Style" });
}

/** A validator that answers each pack folder's `plugin.json`, counting its calls. */
function fakeValidate() {
  const calls: string[] = [];
  const validate = async (dir: string): Promise<ValidationReport> => {
    calls.push(dir);
    const m = JSON.parse(readFileSync(join(dir, "finisher-plugin.json"), "utf8")) as Manifest;
    return { ok: true, manifest: m };
  };
  return { calls, validate };
}

const row = (id: string, source: PackRow["source"], extra: Partial<PackRow> = {}): PackRow => ({ id, version: "1.0.0", dir: join(sd, "store", id), kind: "content", enabled: true, state: "active", source, ...extra });
const facts = (over: Partial<PackFacts> = {}): PackFacts => ({ settings: [], profiles: [], definitions: {}, titles: {}, ...over });

function sources(over: Partial<SourcesDeps> = {}, now?: () => number) {
  const v = fakeValidate();
  const canonical = { style: (b: Buffer) => JSON.parse(b.toString("utf8")) as unknown, template: (b: Buffer) => JSON.parse(b.toString("utf8")) as never };
  const packs = new LocalPacks({ serverData: sd, validate: v.validate, canonical, ...(now === undefined ? {} : { now }) });
  const deps: SourcesDeps = { files: files(), store, packs, rows: () => [], factsOfRow: async () => facts(), ...over };
  return { s: new LayerSources(deps), calls: v.calls };
}

describe("layer sources", () => {
  test("user_layer_is_settings_customise_key", async () => {
    writeJson(join(sd, "settings.json"), { agents: { rules: [] }, fonts: { autoFetch: true }, customise: { values: { "ui.theme": "@aa/bb:dark" }, names: { captionStyle: { bold: "@aa/bb:bold" } }, profiles: { active: ["@aa/bb:p"] } } });
    const { s } = sources();
    const { snapshot, problems } = await s.build();
    expect(problems).toEqual([]);
    expect(snapshot.user).toEqual({ values: { "ui.theme": "@aa/bb:dark" }, names: { captionStyle: { bold: "@aa/bb:bold" } }, profiles: { active: ["@aa/bb:p"] } });
    expect(snapshot.server).toEqual({});
    // The person's `profiles.active` is what the resolvers switch on (pins are Task 13's).
    expect(snapshot.activeProfiles.map((a) => [a.id, a.layer, a.current])).toEqual([["@aa/bb:p", "user", true]]);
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

  test("managed's kind terms name a switched-off or revoked plugin too (8I Task 11c review)", async () => {
    const rows = [row("@acme/brand", "registry"), row("@acme/off", "registry", { enabled: false }), row("@acme/gone", "registry", { state: "revoked", enabled: false })];
    const { s } = sources({ rows: () => rows, factsOfRow: async () => facts({ kinds: ["captionStyles", "commands"] }) });
    // Not read while `managed` forbids no kind.
    expect((await s.build()).snapshot.offKinds).toBeUndefined();
    writeJson(join(sd, "managed-settings.json"), { customise: { forbid: { kinds: ["captionStyles"] } } });
    const { snapshot } = await s.build();
    expect(snapshot.offKinds).toEqual({ "@acme/off": ["captionStyles", "commands"], "@acme/gone": ["captionStyles", "commands"] });
    const offer = enablementOf(inputOf(snapshot, rows, []));
    for (const id of ["@acme/brand", "@acme/off", "@acme/gone"]) expect(offer.get(id)?.narrowedBy).toContainEqual({ by: "managed", kind: "captionStyles" });
    expect(offer.get("@acme/off")?.narrowedBy).toEqual([{ by: "server" }, { by: "managed", kind: "captionStyles" }]);
  });

  test("an off plugin's manifest that did not read is read again at the next build (8I review)", async () => {
    const rows = [row("@acme/brand", "registry"), row("@acme/off", "registry", { enabled: false })];
    let failing = true;
    const { s } = sources({
      rows: () => rows,
      factsOfRow: async (r) => {
        if (r.id === "@acme/off" && failing) throw Object.assign(new Error("store busy"), { code: "PLUGIN_MANIFEST_INVALID" });
        return facts({ kinds: ["captionStyles"] });
      },
    });
    writeJson(join(sd, "managed-settings.json"), { customise: { forbid: { kinds: ["captionStyles"] } } });
    expect((await s.build()).snapshot.offKinds).toBeUndefined();
    failing = false;
    expect((await s.build()).snapshot.offKinds).toEqual({ "@acme/off": ["captionStyles"] });
  });

  test("saved_prompts_and_trusted_project_prompts", async () => {
    const { s } = sources({ prompts: (projectId, dir) => ({ settings: ["mine"], project: projectId === "p1" && dir === "/p1" ? ["theirs"] : [], bundle: ["rough-cut"] }) });
    const plain = (await s.build()).snapshot;
    expect(plain.savedPrompts).toEqual(["mine"]);
    expect(plain.kernelNames).toEqual({ captionStyle: KERNEL_CAPTION_PRESETS, prompt: ["rough-cut"] });
    expect(plain.project).toBeUndefined();
    // A project is read from the folder the chain captured, never looked up (T10 fourth review).
    const p1 = (await s.build("p1", { dir: "/p1" })).snapshot;
    // The project file's own trust is Task 8's: until then its layer is `null`.
    expect(p1.project).toEqual({ trusted: null, prompts: ["theirs"] });
    // No captured folder: no project prompts (and no project file), fail closed.
    expect((await s.build("p1")).snapshot.project).toEqual({ trusted: null, prompts: [] });
  });

  test("local_rows_per_project", async () => {
    store.setLocal("p1", { values: { "ui.theme": "@aa/bb:dark" } }, "person:local");
    const { s } = sources();
    expect((await s.build("p1")).snapshot.local).toEqual({ values: { "ui.theme": "@aa/bb:dark" } });
    expect((await s.build("p2")).snapshot.local).toBeUndefined();
    expect((await s.build()).snapshot.local).toBeUndefined();
    store.setLocal("p1", { profiles: { active: ["@aa/bb:p"] } }, "person:local");
    const again = (await s.build("p1")).snapshot;
    expect(again.local).toEqual({ profiles: { active: ["@aa/bb:p"] } });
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
    writeJson(join(sd, "managed-settings.json"), { customise: { locks: { "ui.theme": "@aa/bb:dark" }, forbid: { plugins: ["@x/y"], kinds: ["profiles"], profiles: ["@acme/brand:loud"] } } });
    const { s } = sources({ rows: () => rows });
    const fine = await s.build();
    expect(fine.snapshot.managed).toEqual({ values: { "ui.theme": "@aa/bb:dark" }, forbid: { plugins: ["@x/y"], kinds: ["profiles"], profiles: ["@acme/brand:loud"] } });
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
  test("managed_non_object_fails_closed", async () => {
    const rows = [row("@finisher/captions", "bundled"), row("@acme/brand", "registry")];
    const { s } = sources({ rows: () => rows });
    // A document that is not an object, or a `customise` that is not one, does not read.
    for (const bad of ["[]", "null", "7", '{"customise": []}', '{"customise": null}', '{"customise": "x"}']) {
      writeJson(join(sd, "managed-settings.json"), bad);
      const { snapshot, problems } = await s.build();
      expect([bad, snapshot.managed]).toEqual([bad, { forbid: { plugins: ["@acme/brand"] }, unreadable: true }]);
      expect(problems.map((p) => p.layer)).toEqual(["managed"]);
    }
    // The same for the `user` layer: `settings.json` that is not an object applies nothing and is listed.
    writeJson(join(sd, "managed-settings.json"), {});
    writeJson(join(sd, "settings.json"), "[]");
    expect((await s.build()).problems.map((p) => [p.layer, p.reason])).toEqual([["user", "unreadable"]]);
  });

  test("racy_pack_read_reaches_the_snapshot", async () => {
    // A person's pack whose folder looks the same (an edit within one timestamp tick) but whose
    // bytes, read again in the racy window, are another pack: the snapshot follows what was read.
    let definitions: string[] = ["bold"];
    let unsettled = true;
    const packs = {
      read: async (layer: "server" | "user"): Promise<PackRead> =>
        layer === "server"
          ? { absent: true }
          : ({
              pack: { id: "@local/user", version: "1.0.0", key: "same-identity", digest: `sha256:${definitions.join()}`, files: new Map(), manifest: manifest("@local/user"), facts: facts({ definitions: { captionStyle: definitions } }) },
              ...(unsettled ? { unsettled: true } : {}),
            } as unknown as PackRead),
    };
    const { s } = sources({ packs: packs as unknown as SourcesDeps["packs"] });
    const first = await s.build();
    expect(first.snapshot.packs[0]?.definitions).toEqual({ captionStyle: ["bold"] });
    // Never kept while racy, even unchanged.
    expect((await s.build()).snapshot).not.toBe(first.snapshot);
    definitions = ["calm"];
    expect((await s.build()).snapshot.packs[0]?.definitions).toEqual({ captionStyle: ["calm"] });
    // Settled: kept, and a later edit (another digest) is a new snapshot.
    unsettled = false;
    const settled = await s.build();
    expect((await s.build()).snapshot).toBe(settled.snapshot);
    definitions = ["loud"];
    expect((await s.build()).snapshot.packs[0]?.definitions).toEqual({ captionStyle: ["loud"] });
  });

  test("managed_lock_on_profiles_active_is_what_applies", async () => {
    const profiles = [
      { name: "p", title: "msg.p", values: { "ui.theme": "@acme/brand:pp" } },
      { name: "q", title: "msg.q", values: { "ui.theme": "@acme/brand:qq" } },
    ];
    writeJson(join(sd, "settings.json"), { customise: { profiles: { active: ["@acme/brand:p"] } } });
    writeJson(join(sd, "managed-settings.json"), { customise: { locks: { "profiles.active": ["@acme/brand:q"] } } });
    const { s } = sources({ rows: () => [row("@acme/brand", "registry")], factsOfRow: async () => facts({ profiles, definitions: { profile: ["p", "q"] } }) });
    const { snapshot } = await s.build();
    expect(snapshot.activeProfiles.map((a) => [a.id, a.layer])).toEqual([["@acme/brand:q", "managed"]]);
    const values = resolveValues(snapshot, { keys: ["profiles.active", "ui.theme"], audience: "person" }).values;
    expect(values["profiles.active"]?.value).toEqual(["@acme/brand:q"]);
    expect(values["ui.theme"]).toMatchObject({ value: "@acme/brand:qq", profile: "@acme/brand:q" });
    // A lock that is no list of ids switches none on.
    writeJson(join(sd, "managed-settings.json"), { customise: { locks: { "profiles.active": "nope" } } });
    expect((await s.build()).snapshot.activeProfiles).toEqual([]);
  });

  test("kernel_caption_presets_pinned_to_fin_core", async () => {
    const rust = readFileSync(new URL("../../../crates/fin-core/src/captions/presets.rs", import.meta.url), "utf8");
    // Every `"preset:…"` literal of the built-in list, however it is turned into a `String`.
    const presetIds = (text: string) => {
      const start = text.indexOf("fn built_in_presets");
      const end = text.indexOf("\nfn ", start + 1) === -1 ? text.indexOf("\npub fn ", start + 1) : Math.min(...[text.indexOf("\nfn ", start + 1), text.indexOf("\npub fn ", start + 1)].filter((i) => i !== -1));
      return [...text.slice(start, end === -1 ? undefined : end).matchAll(/"(preset:[^"\\]+)"/g)].map((m) => m[1]);
    };
    expect(presetIds('fn built_in_presets() { a("preset:a".into()); b("preset:b".to_owned()); c(String::from("preset:c")) }\nfn other() { "preset:z" }')).toEqual(["preset:a", "preset:b", "preset:c"]);
    const ids = presetIds(rust);
    expect(ids.length).toBeGreaterThan(0);
    expect([...KERNEL_CAPTION_PRESETS]).toEqual(ids);
    // An alias to a kernel preset resolves (it was `NAME_UNQUALIFIED` with no kernel names).
    writeJson(join(sd, "settings.json"), { customise: { names: { captionStyle: { big: "preset:bold" } } } });
    const { snapshot } = await sources().s.build();
    expect(resolveName(snapshot, "captionStyle", "big")).toEqual({ id: "preset:bold", step: 1, layer: "user" });
  });

  test("transient_installed_pack_failure_retried", async () => {
    let fail = true;
    const { s } = sources({
      rows: () => [row("@acme/brand", "registry")],
      factsOfRow: async () => {
        if (fail) throw Object.assign(new Error("EIO"), { code: "PLUGIN_MANIFEST_INVALID" });
        return facts({ definitions: { captionStyle: ["bold"] } });
      },
    });
    const first = await s.build();
    expect(first.snapshot.packs).toEqual([]);
    expect(first.problems.map((p) => [p.layer, p.reason])).toEqual([["plugin", "packInvalid"]]);
    fail = false;
    const second = await s.build();
    expect(second.snapshot.packs.map((p) => p.id)).toEqual(["@acme/brand"]);
    expect(second.problems).toEqual([]);
  });
  test("dangling_managed_link_fails_closed", async () => {
    const rows = [row("@finisher/captions", "bundled"), row("@acme/brand", "registry")];
    symlinkSync(join(sd, "nowhere.json"), join(sd, "managed-settings.json"));
    const { s } = sources({ rows: () => rows });
    const { snapshot, problems } = await s.build();
    expect(snapshot.managed).toEqual({ forbid: { plugins: ["@acme/brand"] }, unreadable: true });
    expect(problems.map((p) => [p.layer, p.reason])).toEqual([["managed", "unreadable"]]);
    // A link to a folder likewise; none at all is no policy.
    rmSync(join(sd, "managed-settings.json"));
    mkdirSync(join(sd, "elsewhere"));
    symlinkSync(join(sd, "elsewhere"), join(sd, "managed-settings.json"));
    expect((await s.build()).snapshot.managed).toMatchObject({ unreadable: true });
    rmSync(join(sd, "managed-settings.json"));
    expect((await s.build()).snapshot.managed).toEqual({});
  });
});

describe("profiles.active as the resolver admits it (Task 8 re-review)", () => {
  test("an invalid list switches nothing on, and the next layer's applies", async () => {
    store.setLocal("p1", { profiles: { active: ["@acme/brand:b", "@acme/brand:b"] } }, "person:me");
    writeJson(join(sd, "settings.json"), { customise: { profiles: { active: ["@acme/brand:a"] } } });
    const { s } = sources();
    // `local`'s list repeats an id: it switches nothing on, and `user`'s applies.
    const { snapshot } = await s.build("p1");
    expect(snapshot.activeProfiles.map((a) => [a.id, a.layer])).toEqual([["@acme/brand:a", "user"]]);
    expect(resolveValues(snapshot, { audience: "person" }).values["profiles.active"]).toMatchObject({ value: ["@acme/brand:a"], layer: "user" });
  });

  test("a server file's list switches nothing on (fc §4.7: user and local only; T10 review)", async () => {
    writeJson(serverCustomisePath(sd), { profiles: { active: ["@acme/brand:b"] } });
    const { s } = sources();
    const { snapshot } = await s.build();
    expect(snapshot.activeProfiles).toEqual([]);
    const r = resolveValues(snapshot, { audience: "person" });
    expect(r.values["profiles.active"]).toMatchObject({ value: [], layer: "kernel" });
    expect(r.ignored).toContainEqual({ layer: "server", key: "profiles.active", reason: "notInScope" });
  });
});

describe("profiles.active has one source (Task 8 third review)", () => {
  test("the snapshot and the resolver read profiles.active from profiles alone", async () => {
    store.setLocal("p1", { profiles: { active: ["@acme/brand:a"] }, values: { "profiles.active": ["@acme/brand:b"], "ui.theme": "@acme/brand:dark" } }, "person:me");
    writeJson(join(sd, "settings.json"), { customise: { values: { "profiles.active": ["@acme/brand:c"] } } });
    const { s } = sources();
    const { snapshot } = await s.build("p1");
    expect(snapshot.activeProfiles.map((a) => a.id)).toEqual(["@acme/brand:a"]);
    expect(resolveValues(snapshot, { audience: "person" }).values["profiles.active"]).toMatchObject({ value: ["@acme/brand:a"], layer: "local" });
    // Only under `values`: no profile is on, and the resolver agrees.
    store.setLocal("p1", { values: { "profiles.active": ["@acme/brand:b"] } }, "person:me");
    const again = (await s.build("p1")).snapshot;
    expect(again.activeProfiles).toEqual([]);
    expect(resolveValues(again, { audience: "person" }).values["profiles.active"]).toMatchObject({ value: [], layer: "kernel" });
  });
});
