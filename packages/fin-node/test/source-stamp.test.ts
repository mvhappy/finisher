// The dev checkout's source stamp (#1103): a binary loads only beside a stamp of the checkout's
// Rust sources. Driven against a throwaway git repository and with injected runners.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { loadNative } from "../loader.js";
import { checkNativeSources, gitIn, type GitRunner, SOURCES_STAMP, sourceFingerprint, stampJson } from "../source-stamp.js";

const roots: string[] = [];
afterEach(() => {
  for (const r of roots.splice(0)) rmSync(r, { recursive: true, force: true });
});

const cleanEnv = () => {
  const env = { ...process.env };
  for (const k of Object.keys(env)) if (k.startsWith("GIT_")) delete env[k];
  return env;
};

/** A repository with a crate committed, and a binary dir (`bin/`, git-ignored) beside it. */
function repo(): { root: string; bin: string; git: GitRunner; sh: (...args: string[]) => void } {
  const root = mkdtempSync(join(tmpdir(), "fin-stamp-"));
  roots.push(root);
  const sh = (...args: string[]) => {
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", ...args], { cwd: root, env: cleanEnv(), stdio: "ignore" });
  };
  sh("init", "-q");
  mkdirSync(join(root, "crates", "a", "src"), { recursive: true });
  writeFileSync(join(root, "crates", "a", "src", "lib.rs"), "pub fn a() {}\n");
  writeFileSync(join(root, "Cargo.toml"), "[workspace]\n");
  writeFileSync(join(root, "README.md"), "docs\n");
  writeFileSync(join(root, ".gitignore"), "bin/\n");
  sh("add", "-A");
  sh("commit", "-q", "-m", "init");
  const bin = join(root, "bin") + sep;
  mkdirSync(bin);
  return { root, bin, git: gitIn(root), sh };
}

/** Stamps `bin` with the sources now, as a build does. */
function stamp(r: ReturnType<typeof repo>): void {
  const fp = sourceFingerprint(r.git);
  if (!fp) throw new Error("no fingerprint");
  writeFileSync(r.bin + SOURCES_STAMP, stampJson(fp, "c".repeat(40)));
}

const fsOps = { exists: existsSync, readFile: (p: string) => readFileSync(p, "utf8") };
const check = (r: ReturnType<typeof repo>, env: Record<string, string> = {}) => checkNativeSources({ dir: r.bin, repo: r.root, env, ...fsOps, git: () => r.git });

describe("checkNativeSources", () => {
  test("a stamp of the sources now loads", () => {
    const r = repo();
    stamp(r);
    expect(check(r)).toBe("fresh");
  });

  test("a change outside the Rust inputs keeps the stamp fresh", () => {
    const r = repo();
    stamp(r);
    writeFileSync(join(r.root, "README.md"), "more docs\n");
    r.sh("commit", "-q", "-am", "docs");
    writeFileSync(join(r.root, "notes.rs"), "// not under crates\n");
    expect(check(r)).toBe("fresh");
  });

  test("a committed change to the Rust tree fails, naming the stamp, the sources and the ways out", () => {
    const r = repo();
    stamp(r);
    writeFileSync(join(r.root, "crates", "a", "src", "lib.rs"), "pub fn a() { }\n");
    r.sh("commit", "-q", "-am", "edit");
    let message = "";
    try {
      check(r);
    } catch (e) {
      message = (e as Error).message;
    }
    expect(message).toContain(`the native binary in ${r.bin} was built from other Rust sources`);
    expect(message).toMatch(/stamp [0-9a-f]{12} \(commit c{12}\), sources now [0-9a-f]{12} \(commit [0-9a-f]{12}\)/);
    for (const s of ["pnpm --filter @finisher/fin-node build`", "pnpm --filter @finisher/fin-node build:test`", "FIN_NODE_BINARY_DIR", "FIN_NODE_ALLOW_STALE=1"]) expect(message).toContain(s);
  });

  test("an uncommitted Rust edit fails", () => {
    const r = repo();
    stamp(r);
    writeFileSync(join(r.root, "crates", "a", "src", "lib.rs"), "pub fn a() {} // edited\n");
    expect(() => check(r)).toThrow(/sources now [0-9a-f]{12} \(commit [0-9a-f]{12} \+ uncommitted changes\)/);
  });

  test("a new untracked .rs file fails, and so does a later edit of it", () => {
    const r = repo();
    stamp(r);
    const added = join(r.root, "crates", "a", "src", "b.rs");
    writeFileSync(added, "pub fn b() {}\n");
    expect(() => check(r)).toThrow(/other Rust sources/);
    stamp(r);
    expect(check(r)).toBe("fresh");
    writeFileSync(added, "pub fn b() { }\n");
    expect(() => check(r)).toThrow(/other Rust sources/);
  });

  test("a missing stamp fails", () => {
    const r = repo();
    expect(() => check(r)).toThrow(`has no source stamp (${r.bin}${SOURCES_STAMP})`);
  });

  test("FIN_NODE_ALLOW_STALE=1 loads a stale binary without running git", () => {
    const r = repo();
    const git = () => {
      throw new Error("must not run git");
    };
    expect(checkNativeSources({ dir: r.bin, repo: r.root, env: { FIN_NODE_ALLOW_STALE: "1" }, ...fsOps, git })).toBe("allowed");
  });

  test("no crates/ beside the package (an installed one): skipped, git never made or run", () => {
    const git = () => {
      throw new Error("must not run git");
    };
    expect(checkNativeSources({ dir: "/app/", repo: "/app/node_modules/", env: {}, exists: () => false, readFile: () => "", git })).toBe("no checkout");
  });

  test("git failing (not installed, not a repository, no crates at HEAD): skipped", () => {
    const failing: GitRunner = () => null;
    const noCrates: GitRunner = (args) => (args[0] === "ls-tree" ? "100644 blob 0123\tCargo.toml\n" : "");
    for (const run of [failing, noCrates]) {
      expect(checkNativeSources({ dir: "/repo/bin/", repo: "/repo", env: {}, exists: () => true, readFile: () => "{}", git: () => run })).toBe("no git");
    }
    const outside = mkdtempSync(join(tmpdir(), "fin-stamp-nogit-"));
    roots.push(outside);
    mkdirSync(join(outside, "crates"));
    expect(checkNativeSources({ dir: outside + sep, repo: outside, env: {}, ...fsOps, git: () => gitIn(outside, undefined, cleanEnv()) })).toBe("no git");
  });

  test("a clean tree takes at most three git calls", () => {
    const r = repo();
    stamp(r);
    const calls: string[] = [];
    const counted: GitRunner = (args, input) => (calls.push(args[0] ?? ""), r.git(args, input));
    expect(checkNativeSources({ dir: r.bin, repo: r.root, env: {}, ...fsOps, git: () => counted })).toBe("fresh");
    expect(calls).toEqual(["ls-tree", "diff", "ls-files"]);
  });
});

describe("loadNative's verify", () => {
  const base = { dir: "/bin/", platform: "darwin", arch: "arm64", exists: () => true };

  test("runs before any load, and its refusal is the load's error", () => {
    const load = () => {
      throw new Error("must not load");
    };
    const verify = (dir: string) => {
      throw new Error(`stale ${dir}`);
    };
    expect(() => loadNative({ ...base, load, verify })).toThrow("stale /bin/");
  });

  test("passing, the binary loads", () => {
    const seen: string[] = [];
    expect(loadNative({ ...base, load: (p: string) => ({ from: p }), verify: (d: string) => void seen.push(d) })).toEqual({ from: "/bin/fin-node.darwin-arm64.node" });
    expect(seen).toEqual(["/bin/"]);
  });

  test("no binary at all: the missing-binary error, not the stamp's", () => {
    const verify = () => {
      throw new Error("must not verify");
    };
    expect(() => loadNative({ ...base, exists: () => false, load: () => ({}), verify })).toThrow(/no native binary/);
  });
});

describe("review fixes", () => {
  test("an untracked Rust input whose name holds a newline is hashed by itself, and its edit is seen", () => {
    if (process.platform === "win32") return; // NTFS refuses a newline in a name
    const r = repo();
    const odd = join(r.root, "crates", "a", "src", "odd\nname.rs");
    writeFileSync(odd, "// one\n");
    writeFileSync(join(r.root, "crates", "a", "src", "plain.rs"), "// plain\n");
    stamp(r);
    expect(check(r)).toBe("fresh");
    writeFileSync(odd, "// two\n");
    expect(() => check(r)).toThrow(/FIN_NODE_ALLOW_STALE/);
  });

  test("build's capture is taken before the build: an edit made while it builds leaves the binary stale", async () => {
    const r = repo();
    const { capturePending, commitPending, PENDING } = await import("../scripts/sources-stamp.mjs");
    capturePending(r.bin, (await import("../scripts/sources-stamp.mjs")).sourcesNow(r.root, r.git));
    expect(existsSync(r.bin + PENDING)).toBe(true);
    // The edit lands while napi builds.
    writeFileSync(join(r.root, "crates", "a", "src", "lib.rs"), "pub fn a() { let _ = 1; }\n");
    commitPending(r.bin);
    expect(existsSync(r.bin + PENDING)).toBe(false);
    expect(() => check(r)).toThrow(/FIN_NODE_ALLOW_STALE/);
  });

  test("commit without a capture writes no stamp", async () => {
    const r = repo();
    const { commitPending } = await import("../scripts/sources-stamp.mjs");
    expect(commitPending(r.bin)).toBeNull();
    expect(existsSync(r.bin + SOURCES_STAMP)).toBe(false);
  });
});
