// What a Codex process reads of its install, and the refusal when the agent profile denies it
// (`codex/install.ts`; #874, lane B's #831 review): Codex's standalone installer keeps its release
// in the Codex home (`~/.codex`, a denied path), where only the binary file is granted.
import { finError } from "../src/errors.ts";
import { describe, expect, test } from "vitest";
import { binaryDeniedRefusal, codexInstallRead } from "../src/agent/codex/install.ts";

const HOME = "/Users/u";
const STANDALONE = `${HOME}/.codex/packages/standalone/releases/0.167.0-aarch64-apple-darwin/bin/codex`;

describe("codexInstallRead", () => {
  test("a standalone release in the Codex home is read as its one file", () => {
    for (const platform of ["darwin", "linux"] as const) expect(codexInstallRead(STANDALONE, platform, { dev: false, home: HOME })).toEqual([STANDALONE]);
  });

  test("an npm layout inside the Codex home is read as its one file, never the folder", () => {
    const inHome = `${HOME}/.codex/npm/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex`;
    expect(codexInstallRead(inHome, "darwin", { dev: false, home: HOME })).toEqual([inHome]);
    // A test-hooks stand-in there too: its folder is never granted inside the Codex home.
    const fake = `${HOME}/.codex/bin/codex`;
    expect(codexInstallRead(fake, "darwin", { dev: true, home: HOME })).toEqual([fake]);
  });

  test("an npm layout elsewhere keeps its triple folder (rg beside codex)", () => {
    const npm = "/opt/homebrew/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex";
    expect(codexInstallRead(npm, "darwin", { dev: false, home: HOME })).toEqual(["/opt/homebrew/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin"]);
  });

  test("a folder named like the Codex home but beside it is not inside it", () => {
    const beside = `${HOME}/.codex-tools/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin/bin/codex`;
    expect(codexInstallRead(beside, "darwin", { dev: false, home: HOME })).toEqual([`${HOME}/.codex-tools/lib/node_modules/@openai/codex-darwin-arm64/vendor/aarch64-apple-darwin`]);
  });
});

describe("binaryDeniedRefusal", () => {
  const denied = (real: string, root: string) => finError("SANDBOX_UNAVAILABLE", "the agent policy was refused", { profile: "agent", need: `toolchains: ${real} is inside the denied path ${root}` } as never);

  test("the profile's refusal of the binary's grant is binaryDenied, with the path and the fix", () => {
    const real = "C:\\Users\\u\\.codex\\packages\\standalone\\releases\\0.167.0-x86_64-pc-windows-msvc\\bin\\codex.exe";
    const e = binaryDeniedRefusal(denied(real, "C:\\Users\\u\\.codex"), real, "C:\\Users\\u\\.local\\bin\\codex.exe");
    expect(e.code).toBe("PROVIDER_UNAVAILABLE");
    expect(e.details).toEqual({ harness: "codex", reason: "binaryDenied", at: "C:\\Users\\u\\.local\\bin\\codex.exe" });
    expect(e.message).toContain(real);
    expect(e.message).toContain("inside C:\\Users\\u\\.codex");
    expect(e.fix).toContain("install Codex outside C:\\Users\\u\\.codex");
    expect(e.fix).toContain("agents.codex.path");
  });

  test("any other refusal, or another path's, is passed on as it is", () => {
    const other = denied("/opt/x/node", "/Users/u/.ssh");
    expect(binaryDeniedRefusal(other, STANDALONE)).toBe(other);
    const unrelated = finError("SANDBOX_UNAVAILABLE", "no Seatbelt", { profile: "agent", need: "Seatbelt" } as never);
    expect(binaryDeniedRefusal(unrelated, STANDALONE)).toBe(unrelated);
    const internal = finError("INTERNAL", "boom", {} as never);
    expect(binaryDeniedRefusal(internal, STANDALONE)).toBe(internal);
  });
});
