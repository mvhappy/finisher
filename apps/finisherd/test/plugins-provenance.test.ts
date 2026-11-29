// Every fc §2.3 row's answer, one source at a time (P0 Task 1): the module is the only place
// host code asks where a plugin came from, so what each answer is per source is pinned here.
import { describe, expect, it } from "vitest";
import { agentVisible, diagnostics, egressDefault, fallback, installedBy, publisherScopes, removable, shortName, verifiedBy, whatItIs } from "../src/plugins/provenance.ts";

const bundled = { source: "bundled", version: "1.0.0" } as const;
const registry = { source: "registry", version: "1.0.0" } as const;
const dev = { source: "dev", version: "0.0.0" } as const;

describe("plugins/provenance", () => {
  it("whatItIs: only a developer plugin lives one run from its own folder", () => {
    expect([bundled, registry, dev].map(whatItIs.hasStoreFolder)).toEqual([true, true, false]);
    expect([bundled, registry, dev].map(whatItIs.oneRun)).toEqual([false, false, true]);
    expect(whatItIs.dev).toBe("dev");
    expect(whatItIs.devTreeHash).toBe("dev");
    expect(whatItIs.validateClass(registry)).toBe("registry");
  });

  it("whatItIs: a person is shown the registry, else the source's name", () => {
    expect(whatItIs.ofRow({ source: "registry", registryId: "main" })).toEqual({ registry: "main" });
    expect(whatItIs.ofRow({ source: "registry" })).toEqual({ source: "registry" });
    expect(whatItIs.ofRow({ source: "bundled", registryId: "main" })).toEqual({ source: "bundled" });
    expect(whatItIs.ofPlan({ source: { kind: "registry", registryId: "r" } })).toEqual({ registry: "r" });
    expect(whatItIs.ofPlan({ source: { kind: "registry", registryId: null } })).toEqual({ source: "registry" });
    expect(whatItIs.ofPlan({ source: { kind: "dev" } })).toEqual({ source: "dev" });
  });

  it("verifiedBy: compiled-in hashes for bundled, a pinned root for registry", () => {
    expect([bundled, registry, dev].map(verifiedBy.compiledHash)).toEqual([true, false, false]);
    expect([bundled, registry, dev].map(verifiedBy.registryRoot)).toEqual([false, true, false]);
    const checks = [{ id: "a", ok: false }];
    expect(verifiedBy.shippedChecks({ bundled: { plugins: checks } })).toBe(checks);
    expect(verifiedBy.shippedChecks({})).toEqual([]);
  });

  it("installedBy: the app installs its own, registries update theirs", () => {
    expect([bundled, registry, dev].map(installedBy.byApp)).toEqual([true, false, false]);
    expect([bundled, registry, dev].map(installedBy.byRegistry)).toEqual([false, true, false]);
    expect(installedBy.app).toEqual({ kind: "system", id: "bundled", human: false, present: false });
    expect(installedBy.isApp(installedBy.app)).toBe(true);
    expect(installedBy.isApp({ ...installedBy.app })).toBe(false);
    expect(installedBy.appPlanSource("/r")).toEqual({ kind: "bundled", root: "/r" });
    expect(installedBy.appPlanRow).toEqual({ source: "bundled", byKind: "system", byId: "bundled", human: false });
  });

  it("installedBy: only a bundled plugin's files are restored at start", () => {
    expect(installedBy.facts(bundled)).toEqual({ version: "1.0.0", bundled: true });
    expect(installedBy.restoredAtStart(installedBy.facts(bundled))).toBe(true);
    expect(installedBy.restoredAtStart(installedBy.facts(registry))).toBe(false);
    expect(installedBy.restoredAtStart(undefined)).toBe(false);
  });

  it("removable: bundled is disable-only, dev is gone at stop", () => {
    expect([bundled, registry, dev].map(removable.disableOnly)).toEqual([true, false, false]);
    expect([bundled, registry, dev].map(removable.goneAtStop)).toEqual([false, false, true]);
  });

  it("publisherScopes: @dev is developer mode's; a bundled id held elsewhere is not the app's", () => {
    expect(publisherScopes.devId("@dev/x")).toBe(true);
    expect(publisherScopes.devId("@acme/x")).toBe(false);
    expect(publisherScopes.devId("dev/x")).toBe(false);
    expect([bundled, registry, dev].map(publisherScopes.heldElsewhere)).toEqual([false, true, true]);
  });

  it("diagnostics: bundled is named in the clear, every other source by keyed hash", () => {
    expect([bundled, registry, dev, undefined].map(diagnostics.inClear)).toEqual([true, false, false, false]);
    expect(diagnostics.logsInClear({ bundled: (id) => id === "a" }, "a")).toBe(true);
    expect(diagnostics.logsInClear({ bundled: (id) => id === "a" }, "b")).toBe(false);
    expect(diagnostics.logsInClear({}, "a")).toBe(false);
  });

  it("agentVisible: never a developer plugin", () => {
    expect([bundled, registry, dev].map(agentVisible.toAgents)).toEqual([true, true, false]);
  });

  it("egressDefault: the unasked tick is never offered for a developer plugin", () => {
    expect([bundled, registry, dev].map(egressDefault.offered)).toEqual([true, true, false]);
  });

  it("shortName and fallback: a bare name and the unnamed choice reach bundled only", () => {
    expect([bundled, registry, dev].map(shortName.flag)).toEqual([true, false, false]);
    expect(shortName.reaches({ bundled: true })).toBe(true);
    expect(shortName.reaches({ bundled: false })).toBe(false);
    expect(fallback.provides({ bundled: true })).toBe(true);
    expect(fallback.provides({ bundled: false })).toBe(false);
  });
});
