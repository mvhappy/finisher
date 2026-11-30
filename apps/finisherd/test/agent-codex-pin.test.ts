// The pin is the drift reference, not the binary Finisher runs (#874, owner decision A):
// `FIN_CODEX_BIN` stands in only in a test-hooks build; otherwise the user's Codex is searched for.
import { existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { codexTarget, defaultPinDeps, devCodexBinary, type PinDeps, pinnedCodexVersion } from "../src/agent/codex/pin.ts";

function deps(over: Partial<PinDeps> & { files?: string[] }): PinDeps {
  const files = new Set(over.files ?? []);
  return { env: {}, testHooks: false, version: "0.167.0", exists: (p) => files.has(p), ...over };
}

describe("the pin as the drift reference (#874)", () => {
  it("FIN_CODEX_BIN stands in only in a test-hooks build; otherwise nothing is bundled to fall back on", () => {
    const env = { FIN_CODEX_BIN: "/fake/codex" };
    expect(devCodexBinary(deps({ env, testHooks: true, files: ["/fake/codex"] }))).toBe("/fake/codex");
    // A release build never reads it: the user's Codex is searched for (`codex/locate.ts`).
    expect(devCodexBinary(deps({ env, testHooks: false, files: ["/fake/codex"] }))).toBeUndefined();
    expect(devCodexBinary(deps({ testHooks: true }))).toBeUndefined();
  });
  it("a set FIN_CODEX_BIN that does not exist, or is relative, is refused, never skipped", () => {
    expect(() => devCodexBinary(deps({ env: { FIN_CODEX_BIN: "/nope" }, testHooks: true }))).toThrow(/FIN_CODEX_BIN/);
    expect(() => devCodexBinary(deps({ env: { FIN_CODEX_BIN: "fake/codex" }, testHooks: true, files: ["fake/codex"] }))).toThrow(/absolute/);
  });
  it("the pinned version is the committed vendor/codex/pin.json's, with its schema and feature list beside it", () => {
    const root = fileURLToPath(new URL("../../../", import.meta.url));
    const v = pinnedCodexVersion();
    expect(v).toMatch(/^\d+\.\d+\.\d+$/);
    expect(defaultPinDeps().version).toBe(v);
    expect(existsSync(join(root, "vendor", "codex", v, "features.txt"))).toBe(true);
    expect(codexTarget("darwin", "arm64")).toBe("darwin-arm64");
    expect(codexTarget("freebsd", "x64")).toBeUndefined();
  });
});
