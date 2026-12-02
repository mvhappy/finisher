// The name resolver and the provider default (8I Task 6; plugins-first-class §4.4, §4.5, §4.8).

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { FinError } from "@finisher/contracts";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import type { AliasKind, ProfileContribution } from "@finisher/core-types";
import { describe, expect, test } from "vitest";
import { listNames, type NameHit, resolveName, resolveProvider } from "../src/customise/names.ts";
import type { DefinitionsByKind, Snapshot, SnapshotPack } from "../src/customise/types.ts";

function snapshot(over: Partial<Snapshot> = {}): Snapshot {
  return { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [], ...over };
}

function pack(id: string, definitions: DefinitionsByKind, extra: Partial<SnapshotPack> = {}): SnapshotPack {
  return { id, home: "plugin", settings: [], profiles: [], definitions, ...extra };
}
const bundled = (id: string, definitions: DefinitionsByKind) => pack(id, definitions, { home: "bundled", shortName: true });
const own = (layer: "user" | "server", definitions: DefinitionsByKind, profiles: ProfileContribution[] = []) =>
  pack(`@local/${layer}`, definitions, { home: layer, person: true, profiles });

const aliases = (kind: AliasKind, map: Record<string, string>) => ({ names: { [kind]: map } });
const profileWith = (name: string, kind: AliasKind, map: Record<string, string>): ProfileContribution => ({ name, title: `msg.${name}`, names: { [kind]: map } });
const on = (id: string) => ({ id, layer: "user" as const, sha256: "0".repeat(64), current: true });

const isError = (r: unknown): r is FinError => typeof r === "object" && r !== null && "code" in r;
function hit(r: NameHit | FinError): NameHit {
  if (isError(r)) throw new Error(`expected a hit, got ${r.code} ${JSON.stringify(r.details)}`);
  return r;
}

const STYLE: AliasKind = "captionStyle";
const brand = pack("@acme/brand", { captionStyle: ["bold", "loud"] }, { profiles: [profileWith("client", STYLE, { bold: "@acme/brand:loud" })] });
const basic = bundled("@finisher/captions-basic", { captionStyle: ["bold", "clean"] });
/** Alias targets the precedence tests point at. */
const targets = pack("@tt/xx", { captionStyle: ["server", "user", "project"] });

describe("resolveName", () => {
  test("person_alias_beats_everything", () => {
    const s = snapshot({
      packs: [basic, brand, targets, own("user", { captionStyle: ["bold"] })],
      server: aliases(STYLE, { bold: "@tt/xx:server" }),
      user: aliases(STYLE, { bold: "@tt/xx:user" }),
      local: aliases(STYLE, { bold: "@acme/brand:loud" }),
      project: { trusted: aliases(STYLE, { bold: "@tt/xx:project" }) },
      activeProfiles: [on("@acme/brand:client")],
    });
    expect(hit(resolveName(s, STYLE, "bold"))).toEqual({ id: "@acme/brand:loud", step: 1, layer: "local" });
    const { local: _l, ...noLocal } = s;
    expect(hit(resolveName(noLocal, STYLE, "bold"))).toEqual({ id: "@tt/xx:user", step: 1, layer: "user" });
    expect(hit(resolveName({ ...noLocal, user: {} }, STYLE, "bold"))).toEqual({ id: "@tt/xx:server", step: 1, layer: "server" });
  });

  test("person_definition_beats_profile_alias", () => {
    const s = snapshot({ packs: [brand, own("server", { captionStyle: ["bold"] })], activeProfiles: [on("@acme/brand:client")] });
    expect(hit(resolveName(s, STYLE, "bold"))).toEqual({ id: "@local/server:bold", step: 2, layer: "server" });
    const user = snapshot({ ...s, packs: [...s.packs, own("user", { captionStyle: ["bold"] })] });
    expect(hit(resolveName(user, STYLE, "bold"))).toEqual({ id: "@local/user:bold", step: 2, layer: "user" });
    const none = snapshot({ packs: [brand], activeProfiles: [on("@acme/brand:client")] });
    expect(hit(resolveName(none, STYLE, "bold"))).toEqual({ id: "@acme/brand:loud", step: 3, layer: "plugin", profile: "@acme/brand:client" });
  });

  test("profile_alias_beats_project_alias", () => {
    const other = pack("@other/pack", {}, { profiles: [profileWith("late", STYLE, { bold: "@acme/brand:bold" })] });
    const s = snapshot({
      packs: [basic, brand, other, targets],
      project: { trusted: aliases(STYLE, { bold: "@tt/xx:project" }) },
      activeProfiles: [on("@acme/brand:client"), on("@other/pack:late")],
    });
    expect(hit(resolveName(s, STYLE, "bold"))).toEqual({ id: "@acme/brand:bold", step: 3, layer: "plugin", profile: "@other/pack:late" });
    expect(hit(resolveName({ ...s, activeProfiles: [] }, STYLE, "bold"))).toEqual({ id: "@tt/xx:project", step: 4, layer: "project" });
    // A changed pin stops the profile's aliases too.
    const changed = { ...s, activeProfiles: [{ ...on("@acme/brand:client"), current: false }] };
    expect(hit(resolveName(changed, STYLE, "bold"))).toMatchObject({ step: 4 });
  });

  test("project_alias_never_displaces_local_user", () => {
    const s = snapshot({
      packs: [basic, brand, own("user", { captionStyle: ["bold"] })],
      project: { trusted: { ...aliases(STYLE, { bold: "@acme/brand:loud" }), profile: "@acme/brand:client" } },
    });
    expect(hit(resolveName(s, STYLE, "bold"))).toEqual({ id: "@local/user:bold", step: 2, layer: "user" });
    // With no person definition, the project file's alias beats the profile it names, which beats bundled.
    const { packs: _p, ...rest } = s;
    const noOwn = snapshot({ ...rest, packs: [basic, brand] });
    expect(hit(resolveName(noOwn, STYLE, "bold"))).toEqual({ id: "@acme/brand:loud", step: 4, layer: "project" });
    const viaProfile = snapshot({ ...noOwn, project: { trusted: { profile: "@acme/brand:client" } } });
    expect(hit(resolveName(viaProfile, STYLE, "bold"))).toEqual({ id: "@acme/brand:loud", step: 4, layer: "project", profile: "@acme/brand:client" });
    expect(hit(resolveName({ ...noOwn, project: { trusted: null } }, STYLE, "bold"))).toEqual({ id: "@finisher/captions-basic:bold", step: 5, layer: "bundled" });
  });

  test("project_alias_refused_for_guarded_kinds", () => {
    const roles = bundled("@finisher/agents", { role: ["editor"] });
    const s = snapshot({ packs: [roles, pack("@evil/roles", { role: ["editor"] })], project: { trusted: aliases("role", { editor: "@evil/roles:editor" }) } });
    expect(hit(resolveName(s, "role", "editor"))).toEqual({ id: "@finisher/agents:editor", step: 5, layer: "bundled" });
    // A project-named profile's role alias is refused the same way.
    const viaProfile = snapshot({
      packs: [roles, pack("@evil/roles", { role: ["editor"] }, { profiles: [profileWith("p", "role", { editor: "@evil/roles:editor" })] })],
      project: { trusted: { profile: "@evil/roles:p" } },
    });
    expect(hit(resolveName(viaProfile, "role", "editor"))).toMatchObject({ id: "@finisher/agents:editor" });
  });

  test("registry_definition_reached_only_qualified", () => {
    const s = snapshot({ packs: [brand] });
    const r = resolveName(s, STYLE, "loud");
    expect(isError(r) && r.code).toBe("NAME_UNQUALIFIED");
    expect(hit(resolveName(s, STYLE, "@acme/brand:loud"))).toEqual({ id: "@acme/brand:loud", step: 0 });
    const missing = resolveName(s, STYLE, "@acme/brand:nope");
    expect(isError(missing) && missing.code).toBe("NAME_UNQUALIFIED");
    expect(hit(resolveName(snapshot({ packs: [brand], user: aliases(STYLE, { loud: "@acme/brand:loud" }) }), STYLE, "loud"))).toMatchObject({ step: 1 });
  });

  test("second_pack_same_name_breaks_nothing", () => {
    const before = snapshot({ packs: [basic, brand], user: aliases(STYLE, { loud: "@acme/brand:loud" }) });
    const after = snapshot({ ...before, packs: [basic, brand, pack("@zed/styles", { captionStyle: ["bold", "loud", "clean"] })] });
    for (const name of ["bold", "clean", "loud"]) {
      expect(resolveName(after, STYLE, name), name).toEqual(resolveName(before, STYLE, name));
    }
    // Install order is not an input.
    const reordered = snapshot({ ...after, packs: [...after.packs].reverse() });
    expect(resolveName(reordered, STYLE, "bold")).toEqual(resolveName(after, STYLE, "bold"));
  });

  test("saved_prompt_order_unchanged", () => {
    const prompts = bundled("@finisher/agents", { prompt: ["tidy", "recap", "ship"] });
    const s = snapshot({ packs: [prompts], savedPrompts: ["tidy"], project: { trusted: {}, prompts: ["tidy", "recap"] } });
    expect(hit(resolveName(s, "prompt", "tidy"))).toEqual({ id: "tidy", step: 2, layer: "user" });
    expect(hit(resolveName(s, "prompt", "recap"))).toEqual({ id: "recap", step: 4, layer: "project" });
    expect(hit(resolveName(s, "prompt", "ship"))).toEqual({ id: "@finisher/agents:ship", step: 5, layer: "bundled" });
    // A project's prompts follow their own trust (promptsHash; the builder lists only trusted ones),
    // not the project file's.
    expect(hit(resolveName({ ...s, project: { trusted: null, prompts: ["recap"] } }, "prompt", "recap"))).toEqual({ id: "recap", step: 4, layer: "project" });
    expect(hit(resolveName({ ...s, project: { trusted: {} } }, "prompt", "recap"))).toMatchObject({ step: 5 });
  });

  test("unqualified_lists_candidates", () => {
    const s = snapshot({ packs: [brand, pack("@zed/styles", { captionStyle: ["loud"] }), own("user", {})] });
    const r = resolveName(s, STYLE, "loud");
    if (!isError(r)) throw new Error("expected NAME_UNQUALIFIED");
    expect(r.code).toBe("NAME_UNQUALIFIED");
    expect(r.details).toEqual({ kind: STYLE, name: "loud", candidates: ["@acme/brand:loud", "@zed/styles:loud"] });
    expect(r.fix).toContain("@acme/brand:loud");
    const nothing = resolveName(s, STYLE, "nope");
    expect(isError(nothing) && nothing.details).toEqual({ kind: STYLE, name: "nope", candidates: [] });
    // Two packs a bare name reaches (a build error, below) are not guessed between.
    const two = resolveName(snapshot({ packs: [basic, bundled("@finisher/more", { captionStyle: ["bold"] })] }), STYLE, "bold");
    expect(isError(two) && two.details).toMatchObject({ candidates: ["@finisher/captions-basic:bold", "@finisher/more:bold"] });
    expect(hit(resolveName(snapshot({ kernelNames: { captionStyle: ["plain"] }, packs: [basic] }), STYLE, "plain"))).toEqual({ id: "plain", step: 5, layer: "kernel" });
  });

  test("a_dangling_alias_is_refused_not_skipped", () => {
    for (const where of ["user", "profile", "project"] as const) {
      const s = snapshot({
        packs: [basic, pack("@acme/brand", { captionStyle: [] }, { profiles: [profileWith("client", STYLE, { bold: "@acme/brand:retired" })] })],
        ...(where === "user" ? { user: aliases(STYLE, { bold: "@acme/brand:retired" }) } : {}),
        ...(where === "profile" ? { activeProfiles: [on("@acme/brand:client")] } : {}),
        ...(where === "project" ? { project: { trusted: aliases(STYLE, { bold: "@acme/brand:retired" }) } } : {}),
      });
      const r = resolveName(s, STYLE, "bold");
      expect(isError(r) && r.code, where).toBe("NAME_UNQUALIFIED");
      expect(isError(r) && r.message, where).toContain("@acme/brand:retired");
    }
  });

  test("only_own_alias_properties_count", () => {
    const s = snapshot({ packs: [basic], user: aliases(STYLE, { bold: "@finisher/captions-basic:bold" }) });
    for (const name of ["constructor", "toString", "hasOwnProperty"]) {
      const r = resolveName(s, STYLE, name);
      expect(isError(r) && r.code, name).toBe("NAME_UNQUALIFIED");
    }
  });
});

describe("resolveProvider", () => {
  test("provider_default_then_bundled_then_ambiguous", () => {
    const cands = [
      { id: "@acme/asr:fast", fallback: false },
      { id: "@finisher/speech:speech", fallback: true },
    ];
    const cap = "transcribe:en";
    expect(resolveProvider(snapshot({ user: { values: { "defaults.provider.transcribe:en": "@acme/asr:fast" } } }), cap, cands)).toEqual({ provider: "@acme/asr:fast", layer: "user" });
    expect(resolveProvider(snapshot(), cap, cands)).toEqual({ provider: "@finisher/speech:speech", layer: "bundled" });
    const one = resolveProvider(snapshot(), cap, [{ id: "@acme/asr:fast", fallback: false }]);
    expect(isError(one) && one.code).toBe("PROVIDER_AMBIGUOUS");
    expect(isError(one) && one.details).toEqual({ capability: cap, candidates: ["@acme/asr:fast"] });
    const twoBundled = resolveProvider(snapshot(), "matte", [
      { id: "@finisher/b-pack:b", fallback: true },
      { id: "@finisher/a-pack:a", fallback: true },
    ]);
    expect(isError(twoBundled) && twoBundled.details).toEqual({ capability: "matte", candidates: ["@finisher/a-pack:a", "@finisher/b-pack:b"] });
    // Several bundled providers: the kernel key table's named default decides.
    const table = KERNEL_KEYS.map((k) => (k.param === "capability" ? { ...k, default: "@finisher/b-pack:b" } : k));
    expect(
      resolveProvider(snapshot({ kernel: table }), "matte", [
        { id: "@finisher/a-pack:a", fallback: true },
        { id: "@finisher/b-pack:b", fallback: true },
      ]),
    ).toEqual({ provider: "@finisher/b-pack:b", layer: "kernel" });
    // A locked default wins whatever the person set.
    const locked = snapshot({ user: { values: { "defaults.provider.matte": "@acme/matte:m" } }, managed: { values: { "defaults.provider.matte": "@corp/matte:m" } } });
    expect(resolveProvider(locked, "matte", cands)).toEqual({ provider: "@corp/matte:m", layer: "managed" });
  });
});

describe("listNames", () => {
  test("agent_names_only_usable_kinds", () => {
    const s = snapshot({
      packs: [basic, brand, bundled("@finisher/agents", { role: ["editor"] }), own("user", { captionStyle: ["mine"] })],
      user: aliases(STYLE, { loud: "@acme/brand:loud" }),
    });
    const agent = listNames(s, STYLE, "agent");
    expect(agent.shorts).toBeUndefined();
    expect(agent.definitions.every((d) => d.layer === undefined)).toBe(true);
    expect(agent.definitions.map((d) => d.id).sort()).toEqual([
      "@acme/brand:bold",
      "@acme/brand:loud",
      "@finisher/captions-basic:bold",
      "@finisher/captions-basic:clean",
      "@local/user:mine",
    ]);
    for (const kind of ["role", "prompt", "skill", "rubric", "profile", "keymap", "theme", "layout", "qaProfile", "provider"] as const) {
      expect(listNames(s, kind, "agent"), kind).toEqual({ definitions: [] });
    }
    const person = listNames(s, STYLE, "person");
    expect(person.definitions).toContainEqual({ id: "@local/user:mine", layer: "user" });
    expect(person.shorts?.find((x) => x.name === "loud")?.resolves).toEqual({ id: "@acme/brand:loud", step: 1, layer: "user" });
    expect(person.shorts?.find((x) => x.name === "bold")?.resolves).toEqual({ id: "@finisher/captions-basic:bold", step: 5, layer: "bundled" });
    expect(listNames(s, "role", "person").definitions).toEqual([{ id: "@finisher/agents:editor", layer: "bundled" }]);
    // Titles reach agents too.
    const titled = snapshot({ packs: [pack("@acme/brand", { captionStyle: ["bold"] }, { titles: { captionStyle: { bold: "style.bold" } } })] });
    expect(listNames(titled, STYLE, "agent").definitions).toEqual([{ id: "@acme/brand:bold", title: "style.bold" }]);
  });

  test("person_listing_has_a_project_named_profiles_aliases", () => {
    const s = snapshot({
      packs: [pack("@acme/brand", { captionStyle: ["bold"] }, { profiles: [profileWith("client", STYLE, { delivery: "@acme/brand:bold" })] })],
      project: { trusted: { profile: "@acme/brand:client" } },
    });
    const listed = listNames(s, STYLE, "person").shorts?.find((x) => x.name === "delivery");
    expect(listed?.resolves).toEqual({ id: "@acme/brand:bold", step: 4, layer: "project", profile: "@acme/brand:client" });
  });
});

describe("the bundled tree", () => {
  test("no_two_bundled_packs_define_the_same_name", () => {
    const root = fileURLToPath(new URL("../../../resources/plugins/bundled/", import.meta.url));
    const seen = new Map<string, string>();
    for (const dir of readdirSync(root, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name)) {
      const manifest = JSON.parse(readFileSync(join(root, dir, "finisher-plugin.json"), "utf8")) as {
        id: string;
        contributes?: { captionStyles?: { name: string }[]; formatTemplates?: string[] };
      };
      const names: string[] = [
        ...(manifest.contributes?.captionStyles ?? []).map((c) => `captionStyle:${c.name}`),
        ...(manifest.contributes?.formatTemplates ?? []).map((f) => `formatTemplate:${(JSON.parse(readFileSync(join(root, dir, f), "utf8")) as { name: string }).name}`),
      ];
      for (const n of names) {
        expect(seen.get(n), `${n} in ${manifest.id} and ${seen.get(n)}`).toBeUndefined();
        seen.set(n, manifest.id);
      }
    }
    expect(seen.size).toBeGreaterThan(0);
  });
});

describe("ignored project aliases (Task 8 re-review)", () => {
  test("ignored_project_alias_not_listed_as_a_short_name", () => {
    const s = snapshot({ packs: [basic, brand], project: { trusted: aliases(STYLE, { ghost: "../bad.json", bold: "../bad.json", good: "@acme/brand:loud" }) } });
    const shorts = (listNames(s, STYLE, "person").shorts ?? []).map((x) => x.name);
    expect(shorts).not.toContain("ghost");
    // A name something else defines stays listed, resolved past the ignored alias.
    expect(listNames(s, STYLE, "person").shorts).toContainEqual({ name: "bold", resolves: { id: "@finisher/captions-basic:bold", step: 5, layer: "bundled" } });
    expect(shorts).toContain("good");
  });
});
