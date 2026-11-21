// #400: the vitest global setup brings every cargo-built binary the tests run up to date where the
// tests would find it (`$CARGO_TARGET_DIR` before the checkout's `target/`, release before debug),
// so a binary an earlier `pnpm e2e` left there is never run stale; and the list it uses names
// every binary a test resolves that way.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { REPO_ROOT } from "../src/cargo-target.ts";
import { FRESH_BINS, freshBuilds } from "./support/fresh-bins.ts";

let repo: string;
beforeEach(() => {
  repo = mkdtempSync(join(tmpdir(), "finisherd-fresh-"));
});
afterEach(() => rmSync(repo, { recursive: true, force: true }));

const exe = (name: string) => (process.platform === "win32" ? `${name}.exe` : name);
const touch = (dir: string, name: string) => {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, exe(name)), "");
};
const args = (b: { args: readonly string[] }) => b.args.join(" ");

describe("freshBuilds", () => {
  test("nothing built: nothing planned (none is built anew)", () => {
    expect(freshBuilds(repo, {})).toEqual([]);
    expect(freshBuilds(repo, { CARGO_TARGET_DIR: join(repo, "elsewhere") })).toEqual([]);
  });

  test("a release fin and fake-claude under CARGO_TARGET_DIR: rebuilt there, one call per package", () => {
    for (const custom of [join(repo, "ct"), "ct"]) {
      const root = join(repo, "ct");
      touch(join(root, "release"), "fin");
      touch(join(root, "release"), "fake-claude");
      // The checkout's own copies lose to CARGO_TARGET_DIR's, so they are not built.
      touch(join(repo, "target", "debug"), "fin");
      touch(join(repo, "target", "debug"), "fake-claude");
      const got = freshBuilds(repo, { CARGO_TARGET_DIR: custom });
      expect(got.map((b) => b.targetDir)).toEqual([root, root]);
      expect(got.map(args)).toEqual(["build --release -p fin", "build --release -p fin-agent-fakes --bin fake-claude"]);
      rmSync(root, { recursive: true, force: true });
      rmSync(join(repo, "target"), { recursive: true, force: true });
    }
  });

  test("only the copy the tests would run: release over debug in one root", () => {
    touch(join(repo, "target", "release"), "fin");
    touch(join(repo, "target", "debug"), "fin");
    touch(join(repo, "target", "debug"), "fake-codex");
    touch(join(repo, "target", "debug"), "fin-eval");
    const got = freshBuilds(repo, {});
    expect(got.map((b) => b.targetDir)).toEqual([join(repo, "target"), join(repo, "target"), join(repo, "target")]);
    expect(got.map(args)).toEqual(["build --release -p fin", "build -p fin-eval", "build -p fin-agent-fakes --bin fake-codex"]);
  });

  test("CARGO_TARGET_DIR without the binary: the checkout's copy is the one run, and rebuilt", () => {
    mkdirSync(join(repo, "ct", "release"), { recursive: true });
    touch(join(repo, "target", "debug"), "fake-claude");
    const got = freshBuilds(repo, { CARGO_TARGET_DIR: join(repo, "ct") });
    expect(got).toEqual([{ targetDir: join(repo, "target"), args: ["build", "-p", "fin-agent-fakes", "--bin", "fake-claude"] }]);
  });

  test("CARGO_TARGET_DIR naming the checkout's target: each binary planned once", () => {
    touch(join(repo, "target", "release"), "fin");
    expect(freshBuilds(repo, { CARGO_TARGET_DIR: "target" }).map(args)).toEqual(["build --release -p fin"]);
  });
});

/** Every `.ts` file under `dir`, skipping `node_modules`. */
function tsFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.name === "node_modules") return [];
    const p = join(dir, e.name);
    return e.isDirectory() ? tsFiles(p) : e.name.endsWith(".ts") ? [p] : [];
  });
}
const names = (files: readonly string[], call: string) =>
  files.flatMap((f) => [...readFileSync(f, "utf8").matchAll(new RegExp(`\\b${call}\\(\\s*"([^"]+)"`, "g"))].map((m) => m[1]!));

// A guard for the call shapes it checks (a literal name; an aliased import or a computed name
// is not seen), across every package's tests.
describe("FRESH_BINS covers every binary the tests resolve from a cargo target dir", () => {
  const tests = [join(REPO_ROOT, "apps"), join(REPO_ROOT, "packages")].flatMap(tsFiles).filter((f) => f.split(/[\\/]/).includes("test"));
  const evalSrc = tsFiles(join(REPO_ROOT, "packages", "eval", "src"));

  test("debugBin and findBinary names, and resolveFinPath's fin", () => {
    const used = new Set(["fin", ...names(tests, "debugBin"), ...names(evalSrc, "findBinary")]);
    expect(used.size).toBeGreaterThanOrEqual(4);
    expect([...used].filter((n) => !(n in FRESH_BINS))).toEqual([]);
  });

  test("no test looks a binary up in the target dirs by itself", () => {
    const allowed = new Set(["apps/finisherd/test/support/debug-bin.ts", "apps/finisherd/test/support/fresh-bins.ts", "apps/finisherd/test/cargo-target.test.ts"]);
    const direct = tests.filter((f) => !allowed.has(relative(REPO_ROOT, f).split("\\").join("/")) && /\bcargoProfileDirs\(/.test(readFileSync(f, "utf8")));
    expect(direct.map((f) => relative(REPO_ROOT, f))).toEqual([]);
  });
});
