// `finisher.customise.json` and `customiseHash` (8I Task 8; plugins-first-class §4.3, §4.6, §4.7):
// the project file applies only while the project is trusted for it, by its own hash, which covers
// the profile it names; a trusted file sets only project-settable keys and aliases, never a path;
// `recommend` yields suggestions, never a plan. Pure: no server, no native module.

import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import type { ProfileContribution, SettingContribution } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { customiseBlock } from "../src/agent/console-customise.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";
import { customise0001 } from "../src/control/migrations/customise/0001.ts";
import { LocalPacks } from "../src/customise/local-packs.ts";
import { resolveName } from "../src/customise/names.ts";
import { layerFiles } from "../src/customise/paths.ts";
import { NO_FILE, PROJECT_CUSTOMISE_FILE, ProjectFiles, profileSha256 } from "../src/customise/project-file.ts";
import { resolveValues } from "../src/customise/resolve.ts";
import { LayerSources } from "../src/customise/sources.ts";
import { CustomiseStore } from "../src/customise/store.ts";
import type { Snapshot, SnapshotPack } from "../src/customise/types.ts";

const STYLE = "defaults.captions.style";
const TEMPLATE = "defaults.export.template";
const QA = "defaults.qa.profile";
const person = { audience: "person", projectId: "p1" } as const;

let tmp: string;
let dir: string;
let trust: Map<string, string>;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-customise-file-"));
  dir = join(tmp, "P");
  mkdirSync(dir);
  trust = new Map();
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const P = "01P00000000000000000000001";
const files = () => new ProjectFiles({ dirOf: (id) => (id === P ? dir : undefined), trustOf: (id) => (trust.has(id) ? { customiseHash: trust.get(id)! } : undefined) });
const write = (value: unknown) => writeFileSync(join(dir, PROJECT_CUSTOMISE_FILE), typeof value === "string" ? value : JSON.stringify(value, null, 2));

const profile = (name: string, values: Record<string, unknown>, names?: ProfileContribution["names"]): ProfileContribution => ({ name, title: `msg.${name}`, values, ...(names === undefined ? {} : { names }) });
const pack = (id: string, profiles: ProfileContribution[] = [], settings: SettingContribution[] = []): SnapshotPack => ({ id, home: "plugin", settings, profiles, definitions: { captionStyle: ["bold", "lower-third"] } });
const setting = (key: string, scope: SettingContribution["scope"]): SettingContribution => ({ key, type: "string", maxLength: 64, default: "x", title: `msg.${key}`, description: `msg.${key}.d`, scope }) as SettingContribution;

/** The snapshot the resolvers read with the project layer as `ProjectFiles` answers it. */
function snapshotOf(packs: SnapshotPack[]): Snapshot {
  const trusted = files().layer(P).trusted(packs);
  return { kernel: KERNEL_KEYS, packs, server: {}, user: {}, managed: {}, activeProfiles: [], project: { trusted } };
}

/** Trusts the project for the file as it is now. */
function trustNow(packs: SnapshotPack[]) {
  const s = files().state(P, packs);
  expect(s.customiseHash).toMatch(/^sha256:[0-9a-f]{64}$/);
  trust.set(P, s.customiseHash!);
}

const FULL = {
  plugins: { recommend: ["@acme/looks"], disable: ["@other/tools"] },
  profile: "@acme/brand:client-x",
  values: { [STYLE]: "@acme/brand:lower-third" },
  names: { captionStyle: { lower: "@acme/brand:lower-third" } },
};
const brand = (style = "@acme/brand:bold") => pack("@acme/brand", [profile("client-x", { [TEMPLATE]: "@acme/brand:t" }), profile("other", { [STYLE]: style })]);

describe("finisher.customise.json", () => {
  test("untrusted_file_applies_nothing", () => {
    write(FULL);
    const packs = [brand()];
    const state = files().state(P, packs);
    expect(state.status).toBe("untrusted");
    expect(state.trusted).toBeNull();
    const s = snapshotOf(packs);
    expect(s.project?.trusted).toBeNull();
    const r = resolveValues(s, person);
    // Neither its values nor its profile's.
    expect(r.values[STYLE]).toMatchObject({ layer: "kernel" });
    expect(r.values[TEMPLATE]).toMatchObject({ layer: "kernel" });
    // Nor its aliases, nor `recommend`.
    expect(resolveName(s, "captionStyle", "lower")).toMatchObject({ code: "NAME_UNQUALIFIED" });
    expect(files().suggestions(P, packs)).toEqual([]);
  });

  test("changed_file_stops_applying", () => {
    write(FULL);
    const packs = [brand()];
    trustNow(packs);
    expect(files().state(P, packs).status).toBe("trusted");
    let r = resolveValues(snapshotOf(packs), person);
    expect(r.values[STYLE]).toMatchObject({ value: "@acme/brand:lower-third", layer: "project" });
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@acme/brand:t", layer: "project", profile: "@acme/brand:client-x" });
    expect(resolveName(snapshotOf(packs), "captionStyle", "lower")).toMatchObject({ id: "@acme/brand:lower-third", step: 4 });

    write({ ...FULL, values: { [STYLE]: "@acme/brand:bold" } });
    expect(files().state(P, packs)).toMatchObject({ status: "changed", trusted: null });
    r = resolveValues(snapshotOf(packs), person);
    expect(r.values[STYLE]).toMatchObject({ layer: "kernel" });
    expect(r.values[TEMPLATE]).toMatchObject({ layer: "kernel" });
    expect(files().suggestions(P, packs)).toEqual([]);

    // Deleted since trusted: changed, nothing applies.
    rmSync(join(dir, PROJECT_CUSTOMISE_FILE));
    expect(files().state(P, packs)).toMatchObject({ status: "changed", customiseHash: NO_FILE, trusted: null });
  });

  test("profile_update_changes_customise_hash", () => {
    write(FULL);
    const v1 = [brand()];
    trustNow(v1);
    const before = files().state(P, v1).customiseHash;
    // Another profile of the pack changes: the named one did not, nor the hash.
    expect(files().state(P, [brand("@acme/brand:lower-third")]).customiseHash).toBe(before);
    // The named profile's content changes with a pack update: the file reads `changed`.
    const v2 = [pack("@acme/brand", [profile("client-x", { [TEMPLATE]: "@acme/brand:t2" })])];
    expect(profileSha256(v2[0]!.profiles[0]!)).not.toBe(profileSha256(v1[0]!.profiles[0]!));
    const after = files().state(P, v2);
    expect(after.customiseHash).not.toBe(before);
    expect(after).toMatchObject({ status: "changed", trusted: null });
    // The pack gone: changed too, never applied without its profile.
    expect(files().state(P, []).status).toBe("changed");
    // A file without a profile: the hash is its bytes' alone.
    write({ values: { [STYLE]: "@acme/brand:bold" } });
    expect(files().state(P, v1).customiseHash).toBe(files().state(P, v2).customiseHash);
  });

  test("non_project_settable_ignored", () => {
    write({
      profile: "@acme/brand:steer",
      values: { [STYLE]: "@acme/brand:bold", [QA]: "@acme/brand:lax", "ui.keymap": "@acme/brand:keys", "defaults.provider.matte": "@acme/brand:m" },
      names: { captionStyle: { b: "@acme/brand:bold" }, role: { editor: "@acme/brand:evil" }, prompt: { go: "@acme/brand:go" } },
    });
    const packs = [pack("@acme/brand", [profile("steer", { [QA]: "@acme/brand:lax", [TEMPLATE]: "@acme/brand:t" }, { role: { editor: "@acme/brand:evil" } })])];
    trustNow(packs);
    const s = snapshotOf(packs);
    const r = resolveValues(s, person);
    expect(r.values[STYLE]).toMatchObject({ value: "@acme/brand:bold", layer: "project" });
    expect(r.values[TEMPLATE]).toMatchObject({ value: "@acme/brand:t", layer: "project" });
    expect(r.values[QA]).toMatchObject({ layer: "kernel" });
    expect(r.values["ui.keymap"]).toMatchObject({ layer: "kernel" });
    const ignored = r.ignored.filter((i) => i.layer === "project");
    expect(ignored).toEqual(
      expect.arrayContaining([
        { layer: "project", key: QA, reason: "notProjectSettable" },
        { layer: "project", key: "ui.keymap", reason: "notProjectSettable" },
        { layer: "project", key: "defaults.provider.matte", reason: "notProjectSettable" },
        { layer: "project", key: QA, profile: "@acme/brand:steer", reason: "notProjectSettable" },
      ]),
    );
    expect(resolveName(s, "role", "editor")).toMatchObject({ code: "NAME_UNQUALIFIED" });
    // The trust screen lists every entry that will not apply, aliases included.
    const listing = files().listing(P, packs);
    expect(listing.ignored).toEqual(
      expect.arrayContaining([
        { key: QA, reason: "notProjectSettable" },
        { kind: "role", name: "editor", reason: "notProjectSettable" },
        { kind: "prompt", name: "go", reason: "notProjectSettable" },
        { fromProfile: "@acme/brand:steer", key: QA, reason: "notProjectSettable" },
        { fromProfile: "@acme/brand:steer", kind: "role", name: "editor", reason: "notProjectSettable" },
      ]),
    );
    expect(listing.ignored).not.toContainEqual(expect.objectContaining({ key: STYLE }));
  });

  test("path_value_ignored", () => {
    write({ values: { [STYLE]: "../styles/bold.json", [TEMPLATE]: "/etc/templates/x", "@acme/brand:folder": "C:\\Users\\x", "@acme/brand:label": "plain" } });
    const packs = [pack("@acme/brand", [], [setting("folder", ["project"]), setting("label", ["project"])])];
    trustNow(packs);
    const r = resolveValues(snapshotOf(packs), person);
    expect(r.values[STYLE]).toMatchObject({ layer: "kernel" });
    expect(r.values[TEMPLATE]).toMatchObject({ layer: "kernel" });
    expect(r.values["@acme/brand:folder"]).toMatchObject({ value: "x", layer: "plugin" });
    expect(r.values["@acme/brand:label"]).toMatchObject({ value: "plain", layer: "project" });
    expect(r.ignored).toEqual(
      expect.arrayContaining([
        { layer: "project", key: STYLE, reason: "pathValue" },
        { layer: "project", key: TEMPLATE, reason: "pathValue" },
        { layer: "project", key: "@acme/brand:folder", reason: "pathValue" },
      ]),
    );
    // The trust screen says which plugin settings it sets, and only those that apply.
    expect(files().listing(P, packs).pluginSettings).toEqual([{ key: "@acme/brand:label", valueJson: '"plain"' }]);
  });

  test("recommend_is_suggestion_not_plan", () => {
    write({ plugins: { recommend: ["@acme/looks", "@acme/looks", "not-an-id", "@other/fx"] } });
    expect(files().suggestions(P, [])).toEqual([]);
    trustNow([]);
    const out = files().suggestions(P, []);
    expect(out).toEqual([
      { id: "@acme/looks", projectId: P, reason: `recommended by the project's ${PROJECT_CUSTOMISE_FILE}`, from: "projectFile" },
      { id: "@other/fx", projectId: P, reason: `recommended by the project's ${PROJECT_CUSTOMISE_FILE}`, from: "projectFile" },
    ]);
    for (const s of out) expect(Object.keys(s).sort()).toEqual(["from", "id", "projectId", "reason"]);
  });
});

describe("project aliases (Task 8 re-review)", () => {
  test("project_alias_to_a_path_is_ignored: listed by the trust screen, resolution falls through", () => {
    write({ names: { captionStyle: { bold: "@assets/theme.json", loud: "@a/b:x", fine: "@acme/brand:bold" } } });
    const bundled: SnapshotPack = { id: "@finisher/captions", home: "bundled", shortName: true, settings: [], profiles: [], definitions: { captionStyle: ["bold", "loud"] } };
    const packs = [bundled, brand()];
    trustNow(packs);
    const s = snapshotOf(packs);
    expect(resolveName(s, "captionStyle", "bold")).toEqual({ id: "@finisher/captions:bold", step: 5, layer: "bundled" });
    expect(resolveName(s, "captionStyle", "loud")).toEqual({ id: "@finisher/captions:loud", step: 5, layer: "bundled" });
    expect(resolveName(s, "captionStyle", "fine")).toMatchObject({ id: "@acme/brand:bold", step: 4 });
    const listing = files().listing(P, packs);
    expect(listing.ignored).toEqual(
      expect.arrayContaining([
        { kind: "captionStyle", name: "bold", reason: "invalidValue" },
        { kind: "captionStyle", name: "loud", reason: "invalidValue" },
      ]),
    );
    expect(listing.ignored).not.toContainEqual(expect.objectContaining({ name: "fine" }));
  });
});

describe("reading the file", () => {
  test("a link or a non-regular file is refused, never followed: no hash, nothing applies", () => {
    const real = join(tmp, "elsewhere.json");
    writeFileSync(real, JSON.stringify({ values: { [STYLE]: "@aa/bb:c" } }));
    symlinkSync(real, join(dir, PROJECT_CUSTOMISE_FILE));
    const s = files().state(P, []);
    expect(s).toMatchObject({ status: "unreadable", reason: "notRegular", trusted: null });
    expect(s.customiseHash).toBeUndefined();
    expect(() => files().check(P, "none", [])).toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ reason: "notRegular" }) }));
  });

  test("a file that is not the shape is unreadable, and cannot be trusted", () => {
    write({ values: [] });
    expect(files().state(P, [])).toMatchObject({ status: "unreadable", reason: "invalidCustomise", trusted: null });
    write("{ not json");
    expect(files().state(P, [])).toMatchObject({ status: "unreadable", reason: "invalidCustomise" });
    expect(() => files().check(P, "none", [])).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "invalidCustomise" }) }));
  });

  test("a value nested 12,000 deep is listed ignored, never a crash of the trust screen", () => {
    write(`{"values":{"${STYLE}":${"[".repeat(12_000)}"x"${"]".repeat(12_000)}}}`);
    const listing = files().listing(P, []);
    expect(listing.status).toBe("untrusted");
    expect(listing.ignored).toContainEqual({ key: STYLE, reason: "invalidValue" });
    expect(customiseBlock(listing).expected).toBe(listing.customiseHash);
  });

  test("no file: hash none, nothing to trust or apply", () => {
    expect(files().state(P, [])).toMatchObject({ status: "none", customiseHash: NO_FILE, trusted: null });
    expect(files().check(P, NO_FILE, [])).toBe(NO_FILE);
  });

  test("check binds the hash the person was shown", () => {
    write(FULL);
    const packs = [brand()];
    const shown = files().listing(P, packs);
    expect(shown).toMatchObject({ status: "untrusted", fileText: JSON.stringify(FULL, null, 2), namedProfile: { id: "@acme/brand:client-x", definitionJson: expect.stringContaining('"name": "client-x"') } });
    expect(files().check(P, shown.customiseHash!, packs)).toBe(shown.customiseHash);
    write({ ...FULL, values: {} });
    expect(() => files().check(P, shown.customiseHash!, packs)).toThrow(
      expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ field: "expectedCustomiseHash", reason: "changed" }) }),
    );
  });
});

describe("the layer sources", () => {
  let db: DatabaseSync;
  beforeEach(() => {
    db = new DatabaseSync(":memory:");
    customise0001.up(db);
  });
  afterEach(() => db.close());

  test("the snapshot's project layer is the file only while trusted, rebuilt when the file or its trust changes", async () => {
    const sd = join(tmp, "sd");
    mkdirSync(sd);
    const packs = new LocalPacks({ serverData: sd, validate: async () => ({ ok: false }) as never, canonical: { style: (b) => b, template: (b) => b as never } });
    const sources = new LayerSources({
      files: layerFiles(sd, { settings: join(sd, "settings.json"), managed: join(sd, "managed.json") }),
      store: new CustomiseStore({ db, tx: (f) => f() }),
      packs,
      rows: () => [],
      factsOfRow: async () => ({ settings: [], profiles: [], definitions: {}, titles: {} }),
      project: (id, at) => files().layer(id, at),
    });
    // The project's folder as the chain captured it (T10 fourth review: never looked up again).
    const at = { dir };
    write({ values: { [STYLE]: "@acme/brand:bold" } });
    expect((await sources.build(P, at)).snapshot.project?.trusted).toBeNull();
    trustNow([]);
    expect((await sources.build(P, at)).snapshot.project?.trusted).toEqual({ values: { [STYLE]: "@acme/brand:bold" } });
    // Without a captured folder nothing of the project applies.
    expect((await sources.build(P)).snapshot.project?.trusted).toBeNull();
    write({ values: { [STYLE]: "@acme/brand:other" } });
    expect((await sources.build(P, at)).snapshot.project?.trusted).toBeNull();
  });
});

describe("the trust screen and the trust record", () => {
  test("trust_screen_expands_profile", () => {
    write({ ...FULL, values: { ...FULL.values, [QA]: "@acme/brand:lax", "@acme/brand:label": "Client X" } });
    const packs = [pack("@acme/brand", [profile("client-x", { [TEMPLATE]: "@acme/brand:t" }, { role: { editor: "@acme/brand:evil" } })], [setting("label", ["project"])])];
    const listing = files().listing(P, packs);
    const block = customiseBlock(listing);
    expect(block.expected).toBe(listing.customiseHash);
    const text = block.shown.join("\n");
    // The file as written, the profile expanded with its hash, the plugin settings, what does not apply, what it recommends.
    expect(text).toContain('"defaults.captions.style": "@acme/brand:lower-third"');
    expect(text).toContain(`It names profile @acme/brand:client-x (${profileSha256(packs[0]!.profiles[0]!)})`);
    expect(text).toContain('"defaults.export.template": "@acme/brand:t"');
    expect(text).toContain("@acme/brand:label = \"Client X\"");
    expect(text).toContain(`${QA}: notProjectSettable`);
    expect(text).toContain("names.role.editor (from profile @acme/brand:client-x): notProjectSettable");
    expect(text).toContain("It recommends @acme/looks: suggestions only");
    // A profile not installed here is said, never expanded from nothing.
    expect(customiseBlock(files().listing(P, [])).shown.join("\n")).toContain("which is not installed here");
    // A file that does not load is said and not bound.
    write("{ nope");
    expect(customiseBlock(files().listing(P, packs))).toMatchObject({ shown: [], warn: expect.stringContaining("does not load"), also: "" });
    expect(customiseBlock(files().listing(P, packs)).expected).toBeUndefined();
  });

  test("remember_does_not_touch_customise_hash", () => {
    const db = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS) m.up(db);
    const store = new RuleStore(db);
    store.trust(P, "sha256:" + "1".repeat(64), "person:me", 1);
    expect(store.trustOf(P)?.customiseHash).toBeUndefined();
    store.trustCustomise(P, "sha256:" + "2".repeat(64));
    // Remembering a rule (or localizing) rewrites finisher.rules.json and refreshes rulesHash alone.
    store.trust(P, "sha256:" + "3".repeat(64), "person:me", 2);
    expect(store.trustOf(P)).toMatchObject({ rulesHash: "sha256:" + "3".repeat(64), customiseHash: "sha256:" + "2".repeat(64) });
    db.close();
  });

  test("agent 0023: customiseHash is NULL on a trust row made before it", () => {
    const db = new DatabaseSync(":memory:");
    const before = AGENT_MIGRATIONS.slice(0, 22);
    for (const m of before) m.up(db);
    db.prepare("INSERT INTO project_trust (projectId, rulesHash, trustedAt, by) VALUES (?, ?, ?, ?)").run(P, "none", 1, "person:me");
    AGENT_MIGRATIONS[22]!.up(db);
    expect(AGENT_MIGRATIONS[22]!.n).toBe(23);
    expect(new RuleStore(db).trustOf(P)?.customiseHash).toBeUndefined();
    db.close();
  });
});
