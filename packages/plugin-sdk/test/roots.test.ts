// Named handles in the TypeScript SDK (plugin protocol 1.0; arch D46, #312): the grammar, the
// root variables' names and the relative-path rule held to fin-plugin-api's shared vectors, the
// roots read from the environment, and the file API by handle with its refusals.
import { closeSync, linkSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import type { HandleInfo } from "@finisher/core-types";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { openedPathMatches } from "../src/files.ts";
import * as sdk from "../src/index.ts";
import { handleOfEnvName, isHandle, JobFiles, pathRefusal, readRoots, rootEnvName } from "../src/roots.ts";

interface Vectors {
  handles: { valid: Array<{ handle: string; env: string }>; invalid: string[] };
  paths: { valid: string[]; invalid: Array<{ path: string; reason: string }> };
}
const VECTORS = JSON.parse(readFileSync(join(import.meta.dirname, "..", "..", "..", "crates", "fin-plugin-api", "tests", "fixtures", "handle-vectors.json"), "utf8")) as Vectors;

let tmp: string;
beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-sdk-roots-")));
});
afterAll(() => rmSync(tmp, { recursive: true, force: true }));

describe("the shared vectors (fin-plugin-api handles.rs)", () => {
  test("handles and their root variables", () => {
    for (const { handle, env } of VECTORS.handles.valid) {
      expect([handle, isHandle(handle), rootEnvName(handle), handleOfEnvName(env)]).toEqual([handle, true, env, handle]);
    }
    for (const h of VECTORS.handles.invalid) expect([h, isHandle(h), rootEnvName(h)]).toEqual([h, false, undefined]);
  });

  test("the relative-path rule", () => {
    for (const p of VECTORS.paths.valid) expect([p, pathRefusal(p)]).toEqual([p, undefined]);
    for (const { path, reason } of VECTORS.paths.invalid) expect([path, pathRefusal(path)]).toEqual([path, reason]);
    expect(pathRefusal("a".repeat(1024))).toBeUndefined();
    expect(pathRefusal("a".repeat(1025))).toBe("long");
    // 1024 bytes of UTF-8, not 1024 UTF-16 units.
    expect(pathRefusal("é".repeat(513))).toBe("long");
    // A lone surrogate has no UTF-8 (Rust's `str` cannot hold one).
    expect(pathRefusal("a\ud800b")).toBe("control");
  });

  test("a root variable that names no handle is not one", () => {
    for (const n of ["FIN_PLUGIN_ROOT_", "FIN_PLUGIN_ROOT_BOGUS", "FIN_PLUGIN_ROOT_PKG_30", "FIN_PLUGIN_ROOT_MODEL", "FIN_PLUGIN_ROOT_MODEL_", "FIN_PLUGIN_ROOT_MODEL_7", "FIN_PLUGIN_ROOT_MODEL_6f", "FIN_PLUGIN_ROOT_MODEL_41", "FIN_PLUGIN_ROOT_pkg", "FIN_PLUGIN_PROTOCOL"]) {
      expect([n, handleOfEnvName(n)]).toEqual([n, undefined]);
    }
  });
});

test("readRoots takes every root variable once and nothing else", () => {
  const roots = readRoots({ FIN_PLUGIN_ROOT_PKG: "/p", FIN_PLUGIN_ROOT_TMP: "/t", FIN_PLUGIN_ROOT_MODEL_73696C65726F2D766164: "/m", FIN_PLUGIN_ROOT_NOPE: "/x", FIN_PLUGIN_PROTOCOL: "1.0", TMPDIR: "/t", PATH: "/bin" });
  expect(Object.fromEntries(roots)).toEqual({ pkg: "/p", tmp: "/t", "model:silero-vad": "/m" });
});

describe("files by handle", () => {
  const dir: HandleInfo = { kind: "dir", access: "read" };
  const rw: HandleInfo = { kind: "dir", access: "readWrite" };
  let pkg: string;
  let t: string;
  let data: string;
  let input: string;
  beforeAll(() => {
    pkg = join(tmp, "pkg");
    t = join(tmp, "tmp");
    data = join(tmp, "data");
    input = join(tmp, "in");
    for (const d of [pkg, t, data, input]) mkdirSync(d, { recursive: true });
    writeFileSync(join(pkg, "model.bin"), "weights");
    mkdirSync(join(pkg, "sub"));
    writeFileSync(join(input, "a.pcm"), "0123456789");
  });
  const files = (handles: Record<string, HandleInfo> = { pkg: dir, tmp: rw, data: dir }, roots: Record<string, string> = { FIN_PLUGIN_ROOT_PKG: pkg, FIN_PLUGIN_ROOT_TMP: t, FIN_PLUGIN_ROOT_DATA: data }): JobFiles =>
    new JobFiles(readRoots(roots), handles, []);
  const refused = (f: () => unknown, code: string, details: Record<string, unknown>): void => {
    let caught: unknown;
    try {
      f();
    } catch (e) {
      caught = e;
    }
    expect(caught).toMatchObject({ code, details });
    // No root reaches an error.
    expect(JSON.stringify((caught as sdk.PluginError).toJobError())).not.toContain(tmp);
  };

  test("read, write (create and truncate, parents made), readWrite, list and remove", () => {
    const f = files();
    const r = f.open("pkg", "model.bin", "read");
    expect([Buffer.from(r.readAll()).toString(), r.size(), Buffer.from(r.read(2, 3)).toString(), r.read(20, 4).length]).toEqual(["weights", 7, "igh", 0]);
    r.close();
    const w = f.open("tmp", "a/b/c.txt", "write");
    w.write(0, Buffer.from("hello"));
    w.close();
    expect(readFileSync(join(t, "a", "b", "c.txt"), "utf8")).toBe("hello");
    const again = f.open("tmp", "a/b/c.txt", "write");
    again.write(0, Buffer.from("x"));
    again.close();
    expect(readFileSync(join(t, "a", "b", "c.txt"), "utf8")).toBe("x");
    const both = f.open("tmp", "a/b/c.txt", "readWrite");
    both.write(1, Buffer.from("yz"));
    expect(Buffer.from(both.readAll()).toString()).toBe("xyz");
    both.close();
    expect(() => both.read(0, 1)).toThrow(/closed/);
    expect(f.list("tmp")).toEqual([{ name: "a", kind: "dir" }]);
    expect(f.list("pkg", "")).toEqual([
      { name: "model.bin", kind: "file" },
      { name: "sub", kind: "dir" },
    ]);
    f.remove("tmp", "a");
    expect(f.list("tmp")).toEqual([]);
    // What an opened file shows holds no joined path.
    const o = f.open("pkg", "model.bin");
    expect(JSON.stringify(o)).not.toContain(tmp);
    expect(Object.values(o).some((v) => typeof v === "string" && v.includes(tmp))).toBe(false);
    o.close();
  });

  test("a mode the file was not opened for is refused", () => {
    const f = files();
    const r = f.open("pkg", "model.bin", "read");
    refused(() => r.write(0, Buffer.from("x")), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "pkg", access: "readWrite" });
    r.close();
    const w = f.open("tmp", "w.bin", "write");
    refused(() => w.read(0, 1), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "tmp", access: "read" });
    w.close();
  });

  test("a handle the job does not list, or a write under a read-only one, is PLUGIN_PERMISSION_DENIED", () => {
    const f = files({ pkg: dir, tmp: rw });
    refused(() => f.open("data", "x", "read"), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "data" });
    refused(() => f.open("/etc", "passwd", "read"), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "/etc" });
    refused(() => f.list("toString"), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "toString" });
    refused(() => f.open("pkg", "model.bin", "write"), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "pkg", access: "readWrite" });
    refused(() => f.open("pkg", "model.bin", "readWrite"), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "pkg", access: "readWrite" });
    refused(() => f.remove("pkg", "model.bin"), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "pkg", access: "readWrite" });
  });

  test("a listed handle without a usable root is PLUGIN_PROTOCOL handleUnknown or handleRoot", () => {
    refused(() => files({ pkg: dir }, {}).open("pkg", "model.bin", "read"), "PLUGIN_PROTOCOL", { reason: "handleUnknown", handle: "pkg" });
    refused(() => files({ pkg: dir }, { FIN_PLUGIN_ROOT_PKG: "relative/pkg" }).open("pkg", "model.bin", "read"), "PLUGIN_PROTOCOL", { reason: "handleRoot", handle: "pkg" });
    refused(() => files({ pkg: dir }, { FIN_PLUGIN_ROOT_PKG: join(pkg, "model.bin") }).list("pkg"), "PLUGIN_PROTOCOL", { reason: "handleRoot", handle: "pkg" });
    refused(() => files({ pkg: dir }, { FIN_PLUGIN_ROOT_PKG: join(tmp, "missing") }).list("pkg"), "PLUGIN_PROTOCOL", { reason: "handleRoot", handle: "pkg" });
  });

  test("a path the rule refuses is PLUGIN_PROTOCOL {reason: path, why, handle}", () => {
    const f = files();
    for (const { path, reason } of VECTORS.paths.invalid) refused(() => f.open("tmp", path, "write"), "PLUGIN_PROTOCOL", { reason: "path", why: reason, handle: "tmp" });
    refused(() => f.open("pkg", "/etc/passwd", "read"), "PLUGIN_PROTOCOL", { reason: "path", why: "empty", handle: "pkg" });
    refused(() => f.list("pkg", "../.."), "PLUGIN_PROTOCOL", { reason: "path", why: "dot", handle: "pkg" });
    // The root itself is not an entry to remove or a file to open.
    refused(() => f.remove("tmp", ""), "PLUGIN_PROTOCOL", { reason: "path", why: "empty", handle: "tmp" });
    refused(() => f.open("pkg", "", "read"), "PLUGIN_PROTOCOL", { reason: "path", why: "empty", handle: "pkg" });
  });

  test("I/O failures name the handle and path, never the root", () => {
    const f = files();
    refused(() => f.open("pkg", "missing.bin", "read"), "PLUGIN_COMMAND_FAILED", { reason: "io", handle: "pkg", path: "missing.bin", nodeCode: "ENOENT" });
    refused(() => f.open("pkg", "sub", "read"), "PLUGIN_COMMAND_FAILED", { reason: "notRegular", handle: "pkg", path: "sub" });
    refused(() => f.remove("tmp", "never"), "PLUGIN_COMMAND_FAILED", { reason: "io", handle: "tmp", path: "never" });
  });

  // #513: `write` and `readWrite` open with `O_CREAT`, which the OS refuses on a directory
  // (`EISDIR`, Windows included): the same `notRegular` as a read, as the Rust SDK answers.
  test("a directory opened for writing is notRegular", () => {
    const out = join(tmp, "dir-out");
    mkdirSync(join(t, "d"), { recursive: true });
    mkdirSync(join(out, "d"), { recursive: true });
    const f = files({ tmp: rw, out: rw }, { FIN_PLUGIN_ROOT_TMP: t, FIN_PLUGIN_ROOT_OUT: out });
    for (const mode of ["write", "readWrite"] as const) {
      refused(() => f.open("tmp", "d", mode), "PLUGIN_COMMAND_FAILED", { reason: "notRegular", handle: "tmp", path: "d" });
      refused(() => f.open("out", "d", mode), "PLUGIN_PROTOCOL", { reason: "notRegular", handle: "out", path: "d" });
    }
  });

  test.skipIf(process.platform === "win32")("links: followed under pkg/data/tmp, refused under in/out", () => {
    symlinkSync(join(input, "a.pcm"), join(t, "link.pcm"));
    symlinkSync(join(input, "a.pcm"), join(input, "link.pcm"));
    const f = files({ tmp: rw, in: dir }, { FIN_PLUGIN_ROOT_TMP: t, FIN_PLUGIN_ROOT_IN: input });
    const plain = f.open("tmp", "link.pcm");
    expect(plain.size()).toBe(10);
    plain.close();
    refused(() => f.open("in", "link.pcm", "read"), "PLUGIN_PROTOCOL", { reason: "link", handle: "in", path: "link.pcm" });
    expect(f.list("in")).toEqual([
      { name: "a.pcm", kind: "file" },
      { name: "link.pcm", kind: "link" },
    ]);
    rmSync(join(t, "link.pcm"));
    rmSync(join(input, "link.pcm"));
  });

  // The Rust SDK's rules (`fin-shm`): a link at any segment under the root, and an input with
  // more than one link, are `link`; an output the same of the plugin's side.
  test.skipIf(process.platform === "win32")("job files: a linked parent directory or a hard-linked input is refused", () => {
    const out = join(tmp, "out");
    mkdirSync(join(input, "real"), { recursive: true });
    mkdirSync(join(out, "real"), { recursive: true });
    writeFileSync(join(input, "real", "b.pcm"), "0123");
    writeFileSync(join(out, "real", "o.bin"), "0123");
    symlinkSync(join(input, "real"), join(input, "via"));
    symlinkSync(join(out, "real"), join(out, "via"));
    linkSync(join(input, "a.pcm"), join(tmp, "a-twin.pcm"));
    const jf = new JobFiles(readRoots({ FIN_PLUGIN_ROOT_IN: input, FIN_PLUGIN_ROOT_OUT: out }), { in: dir, out: rw }, [
      { name: "in/via/b.pcm", handle: "in", path: "via/b.pcm", mode: "read" },
      { name: "in/real/b.pcm", handle: "in", path: "real/b.pcm", mode: "read" },
      { name: "in/a.pcm", handle: "in", path: "a.pcm", mode: "read" },
      { name: "out/via/o.bin", handle: "out", path: "via/o.bin", mode: "write", bytes: 4 },
    ]);
    try {
      refused(() => jf.jobFile("in/via/b.pcm", "input"), "PLUGIN_PROTOCOL", { file: "in/via/b.pcm", reason: "link" });
      refused(() => jf.jobFile("in/a.pcm", "input"), "PLUGIN_PROTOCOL", { file: "in/a.pcm", reason: "link" });
      refused(() => jf.jobFile("out/via/o.bin", "output"), "PLUGIN_OUTPUT_INVALID", { file: "out/via/o.bin", reason: "link" });
      jf.jobFile("in/real/b.pcm", "input").close();
    } finally {
      rmSync(join(tmp, "a-twin.pcm"));
      for (const l of [join(input, "via"), join(out, "via")]) rmSync(l);
    }
  });

  // #447: under `in` and `out`, a link at any segment under the root is refused by `open`
  // (read, write with its parents made, readWrite), `list` and `remove`, and nothing is read,
  // made or removed through it; the root itself may be a link. Under `tmp` links are followed.
  test.skipIf(process.platform === "win32")("a link at any segment under in/out is refused", () => {
    const at = join(tmp, "parents");
    const [inn, out, tt, awayIn, awayOut] = [join(at, "in"), join(at, "out"), join(at, "tmp"), join(at, "away-in"), join(at, "away-out")] as const;
    for (const d of [inn, out, tt, join(awayIn, "sub"), awayOut, join(out, "tree", "real")]) mkdirSync(d, { recursive: true });
    writeFileSync(join(awayIn, "x.pcm"), "away");
    writeFileSync(join(awayOut, "x.bin"), "away");
    writeFileSync(join(out, "tree", "real", "f.bin"), "f");
    symlinkSync(awayIn, join(inn, "via"));
    symlinkSync(awayOut, join(out, "via"));
    symlinkSync(awayIn, join(tt, "via"));
    // A link inside a removed tree: unlinked, what it points to kept.
    symlinkSync(awayOut, join(out, "tree", "l"));
    // The root itself may be a link (the host's).
    symlinkSync(inn, join(at, "in-root"));
    const f = files({ in: dir, out: rw, tmp: rw }, { FIN_PLUGIN_ROOT_IN: join(at, "in-root"), FIN_PLUGIN_ROOT_OUT: out, FIN_PLUGIN_ROOT_TMP: tt });
    const link = (handle: string, path: string): Record<string, unknown> => ({ reason: "link", handle, path });
    refused(() => f.open("in", "via/x.pcm", "read"), "PLUGIN_PROTOCOL", link("in", "via/x.pcm"));
    refused(() => f.list("in", "via/sub"), "PLUGIN_PROTOCOL", link("in", "via/sub"));
    refused(() => f.list("in", "via"), "PLUGIN_PROTOCOL", link("in", "via"));
    refused(() => f.open("out", "via/new.bin", "write"), "PLUGIN_PROTOCOL", link("out", "via/new.bin"));
    refused(() => f.open("out", "via/deep/new.bin", "write"), "PLUGIN_PROTOCOL", link("out", "via/deep/new.bin"));
    refused(() => f.open("out", "via/x.bin", "readWrite"), "PLUGIN_PROTOCOL", link("out", "via/x.bin"));
    refused(() => f.remove("out", "via/x.bin"), "PLUGIN_PROTOCOL", link("out", "via/x.bin"));
    const followed = f.open("tmp", "via/x.pcm");
    expect(Buffer.from(followed.readAll()).toString()).toBe("away");
    followed.close();
    const made = f.open("out", "made/new.bin", "write");
    made.write(0, Buffer.from("x"));
    made.close();
    expect(f.list("in")).toEqual([{ name: "via", kind: "link" }]);
    f.remove("out", "tree");
    f.remove("out", "via");
    expect(readdirSync(awayOut)).toEqual(["x.bin"]);
    expect(readFileSync(join(awayOut, "x.bin"), "utf8")).toBe("away");
    expect(readFileSync(join(out, "made", "new.bin"), "utf8")).toBe("x");
    expect(readdirSync(out).sort()).toEqual(["made"]);
  });

  // The Linux post-open check: `/proc/self/fd/<fd>` names what was opened, so a parent swapped
  // for a link after the lstat walk is seen; unreadable, the walk stands alone.
  test.skipIf(process.platform !== "linux")("the post-open check compares the opened file with the root's real path", () => {
    const at = join(tmp, "post-open");
    mkdirSync(join(at, "root", "real"), { recursive: true });
    mkdirSync(join(at, "away"), { recursive: true });
    writeFileSync(join(at, "root", "real", "f.bin"), "r");
    writeFileSync(join(at, "away", "f.bin"), "a");
    symlinkSync(join(at, "away"), join(at, "root", "via"));
    const expected = (p: string): string => join(realpathSync(join(at, "root")), ...p.split("/"));
    const real = openSync(join(at, "root", "real", "f.bin"), "r");
    const swapped = openSync(join(at, "root", "via", "f.bin"), "r");
    try {
      expect(openedPathMatches(real, expected("real/f.bin"))).toBe(true);
      expect(openedPathMatches(swapped, expected("via/f.bin"))).toBe(false);
    } finally {
      closeSync(real);
      closeSync(swapped);
    }
    // A descriptor `/proc` cannot name: no verdict, never a failure.
    expect(openedPathMatches(1 << 30, expected("real/f.bin"))).toBeUndefined();
  });

  // A file the post-open check refuses is never truncated: a `write` opens without `O_TRUNC`
  // and truncates only after the checks. The root re-pointed after the job took its real path
  // stands in for a parent swapped between the walk and the open.
  test.skipIf(process.platform !== "linux")("a write the post-open check refuses truncates nothing", () => {
    const at = join(tmp, "repoint");
    for (const d of ["a", "b"]) {
      mkdirSync(join(at, d), { recursive: true });
      writeFileSync(join(at, d, "f.bin"), d.repeat(4));
    }
    symlinkSync(join(at, "a"), join(at, "root"));
    const f = files({ out: rw }, { FIN_PLUGIN_ROOT_OUT: join(at, "root") });
    f.open("out", "f.bin", "read").close();
    rmSync(join(at, "root"));
    symlinkSync(join(at, "b"), join(at, "root"));
    refused(() => f.open("out", "f.bin", "write"), "PLUGIN_PROTOCOL", { reason: "link", handle: "out", path: "f.bin" });
    expect(readFileSync(join(at, "b", "f.bin"), "utf8")).toBe("bbbb");
    // Truncation still happens after the checks pass.
    const g = files({ out: rw }, { FIN_PLUGIN_ROOT_OUT: join(at, "root") });
    const w = g.open("out", "f.bin", "write");
    w.write(0, Buffer.from("x"));
    w.close();
    expect(readFileSync(join(at, "b", "f.bin"), "utf8")).toBe("x");
  });

  test("job files reach the plugin by name and handle and open under the handle's root", () => {
    const jf = new JobFiles(readRoots({ FIN_PLUGIN_ROOT_IN: input }), { in: dir }, [{ name: "in/a.pcm", handle: "in", path: "a.pcm", mode: "read", bytes: 10 }]);
    expect(jf.files).toEqual([{ name: "in/a.pcm", handle: "in", path: "a.pcm", mode: "read", bytes: 10 }]);
    const a = jf.jobFile("in/a.pcm", "input");
    expect(Buffer.from(a.read(3, 4)).toString()).toBe("3456");
    a.close();
    refused(() => new JobFiles(readRoots({}), { in: dir }, jf.files).jobFile("in/a.pcm", "input"), "PLUGIN_PROTOCOL", { reason: "handleUnknown", handle: "in" });
    refused(() => new JobFiles(readRoots({ FIN_PLUGIN_ROOT_IN: input }), {}, jf.files).jobFile("in/a.pcm", "input"), "PLUGIN_PERMISSION_DENIED", { perm: "fs", handle: "in" });
  });
});

// A FIFO under a handle (and as a job file) is refused at once, never opened blocking. Run in
// a child with a timeout: a blocking `openSync` would hang this worker past any vitest timeout.
test.skipIf(process.platform === "win32")("a FIFO is notRegular, refused without blocking", () => {
  const root = join(tmp, "fifos");
  const roots: Record<string, string> = {};
  for (const h of ["pkg", "in", "tmp"]) {
    mkdirSync(join(root, h), { recursive: true });
    expect(spawnSync("mkfifo", [join(root, h, "f")]).status).toBe(0);
    roots[`FIN_PLUGIN_ROOT_${h.toUpperCase()}`] = join(root, h);
  }
  const src = resolve(import.meta.dirname, "..", "src", "roots.ts");
  const script = `
    const { JobFiles, readRoots } = await import(${JSON.stringify(src)});
    const dir = { kind: "dir", access: "read" };
    const f = new JobFiles(readRoots(${JSON.stringify(roots)}), { pkg: dir, in: dir, tmp: { kind: "dir", access: "readWrite" } }, [{ name: "in/f", handle: "in", path: "f", mode: "read" }]);
    const out = [];
    for (const go of [() => f.open("pkg", "f", "read"), () => f.open("in", "f", "read"), () => f.open("tmp", "f", "write"), () => f.open("tmp", "f", "readWrite"), () => f.jobFile("in/f", "input")]) {
      try { go(); out.push("opened"); } catch (e) { out.push({ code: e.code, details: e.details }); }
    }
    process.stdout.write(JSON.stringify(out));`;
  const run = spawnSync(process.execPath, ["--input-type=module", "-e", script], { timeout: 20_000, encoding: "utf8" });
  expect(run.error, "opening a FIFO blocked").toBeUndefined();
  expect(run.stderr).toBe("");
  const notRegular = (code: string, handle: string): unknown => ({ code, details: { reason: "notRegular", handle, path: "f" } });
  expect(JSON.parse(run.stdout)).toEqual([
    notRegular("PLUGIN_COMMAND_FAILED", "pkg"),
    notRegular("PLUGIN_PROTOCOL", "in"),
    notRegular("PLUGIN_COMMAND_FAILED", "tmp"),
    notRegular("PLUGIN_COMMAND_FAILED", "tmp"),
    { code: "PLUGIN_PROTOCOL", details: { file: "in/f", reason: "notRegular" } },
  ]);
});

test("the public surface has no path-taking file type and no joined path", () => {
  const names = Object.keys(sdk);
  for (const gone of ["openGrant", "InputFile", "OutputFile", "JobFiles", "readRoots", "HandleFile", "refuseLink"]) expect(names).not.toContain(gone);
  expect(names).toEqual(expect.arrayContaining(["PLUGIN_PROTOCOL", "rootEnvName", "pathRefusal", "isHandle", "Host"]));
  expect(sdk.PLUGIN_PROTOCOL).toBe("1.0");
});
