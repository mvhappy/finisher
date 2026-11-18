// Built-binary lookups honour CARGO_TARGET_DIR before the checkout's `target/`.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { cargoProfileDirs } from "../src/cargo-target.ts";
import { type AgentSettings, resolveFinPath } from "../src/agent/settings.ts";
import { resolveSandboxExecPath } from "../src/sandbox/exec.ts";
import { binRequired, debugBin, needBin, skipWithoutBin } from "./support/debug-bin.ts";

const NONE = {} as AgentSettings;
// Tests pass a bundled location that holds nothing, so a test build of fin-node beside the package does not win.
const NOWHERE = "/nonexistent-finisherd-bundle";
let repo: string;
beforeEach(() => {
  repo = mkdtempSync(join(tmpdir(), "finisherd-target-"));
});
afterEach(() => rmSync(repo, { recursive: true, force: true }));

const exe = (name: string) => (process.platform === "win32" ? `${name}.exe` : name);
const touch = (dir: string, name: string) => {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, exe(name)), "");
};

describe("cargoProfileDirs", () => {
  test("unset or empty: the checkout's target only", () => {
    const want = [join(repo, "target", "release"), join(repo, "target", "debug")];
    expect(cargoProfileDirs(repo, {})).toEqual(want);
    expect(cargoProfileDirs(repo, { CARGO_TARGET_DIR: "" })).toEqual(want);
  });

  test("an absolute CARGO_TARGET_DIR comes first, then the checkout's target", () => {
    const abs = join(repo, "elsewhere");
    expect(cargoProfileDirs(repo, { CARGO_TARGET_DIR: abs })).toEqual([
      join(abs, "release"),
      join(abs, "debug"),
      join(repo, "target", "release"),
      join(repo, "target", "debug"),
    ]);
  });

  test("a relative CARGO_TARGET_DIR is taken against the repository; target itself is not repeated", () => {
    expect(cargoProfileDirs(repo, { CARGO_TARGET_DIR: "out" })[0]).toBe(join(repo, "out", "release"));
    expect(cargoProfileDirs(repo, { CARGO_TARGET_DIR: "target" })).toHaveLength(2);
  });
});

describe("binary lookups", () => {
  test("fin: CARGO_TARGET_DIR's build beats a stale in-tree one", () => {
    const custom = join(repo, "custom");
    touch(join(repo, "target", "release"), "fin");
    touch(join(custom, "debug"), "fin");
    expect(resolveFinPath(NONE, { CARGO_TARGET_DIR: custom }, repo, NOWHERE)).toBe(join(custom, "debug", exe("fin")));
    expect(resolveFinPath(NONE, {}, repo, NOWHERE)).toBe(join(repo, "target", "release", exe("fin")));
  });

  test("fin: falls back to target/ when CARGO_TARGET_DIR has none; explicit finPath wins", () => {
    touch(join(repo, "target", "debug"), "fin");
    expect(resolveFinPath(NONE, { CARGO_TARGET_DIR: join(repo, "none") }, repo, NOWHERE)).toBe(join(repo, "target", "debug", exe("fin")));
    expect(resolveFinPath({ ...NONE, finPath: "/x/fin" }, { CARGO_TARGET_DIR: join(repo, "none") }, repo)).toBe("/x/fin");
  });

  test("fin-sandbox-exec: found under CARGO_TARGET_DIR", () => {
    const custom = join(repo, "custom");
    touch(join(custom, "release"), "fin-sandbox-exec");
    const got = resolveSandboxExecPath({ CARGO_TARGET_DIR: custom }, repo, join(repo, "bundled", exe("fin-sandbox-exec")));
    expect(got).toBe(join(custom, "release", exe("fin-sandbox-exec")));
  });
});

// XCUT-2: CI builds `--release`, so the test binaries (`fin`, `fake-claude`, `fake-codex`) are
// looked for in release then debug, under CARGO_TARGET_DIR first; with FIN_REQUIRE_SERVER=1 a
// missing one fails its test instead of skipping it.
describe("debugBin", () => {
  test("a release build wins over a debug one", () => {
    touch(join(repo, "target", "debug"), "fake-claude");
    touch(join(repo, "target", "release"), "fake-claude");
    expect(debugBin("fake-claude", repo, {})).toBe(join(repo, "target", "release", exe("fake-claude")));
  });

  test("a debug build is found without a release one", () => {
    touch(join(repo, "target", "debug"), "fin");
    expect(debugBin("fin", repo, {})).toBe(join(repo, "target", "debug", exe("fin")));
  });

  test("CARGO_TARGET_DIR is searched before the checkout's target", () => {
    const custom = join(repo, "custom");
    touch(join(repo, "target", "release"), "fin");
    touch(join(custom, "debug"), "fin");
    expect(debugBin("fin", repo, { CARGO_TARGET_DIR: custom })).toBe(join(custom, "debug", exe("fin")));
  });

  test("none built: the checkout's debug path, which does not exist", () => {
    expect(debugBin("fake-codex", repo, {})).toBe(join(repo, "target", "debug", exe("fake-codex")));
  });
});

describe("a missing test binary under FIN_REQUIRE_SERVER", () => {
  const missing = () => join(repo, "target", "release", exe("fin"));

  test("unset: the test skips", () => {
    expect(binRequired({})).toBe(false);
    expect(skipWithoutBin(missing(), {})).toBe(true);
  });

  test("FIN_REQUIRE_SERVER=1: the test runs, and needBin fails it naming the build", () => {
    const env = { FIN_REQUIRE_SERVER: "1" };
    expect(binRequired(env)).toBe(true);
    expect(skipWithoutBin(missing(), env)).toBe(false);
    expect(() => needBin(missing())).toThrow(/is missing: build it with cargo build/);
  });

  test("a built binary: never skipped, and needBin returns its path", () => {
    touch(join(repo, "target", "release"), "fin");
    expect(skipWithoutBin(missing(), {})).toBe(false);
    expect(needBin(missing())).toBe(missing());
  });
});
