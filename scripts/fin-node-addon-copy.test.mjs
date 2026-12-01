// packages/fin-node/scripts/addon-copy.mjs: the names and the skip decision build-test.mjs's
// addon copy uses in place of `napi build`'s hashing copy.
import { test } from "node:test";
import assert from "node:assert/strict";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { addonNames, cargoBuild, hostTriple, needsCopy, publish, sameFile, stampIfCurrent, stampOf, sweepTemps, tempPath, writeStamp } from "../packages/fin-node/scripts/addon-copy.mjs";

test("hostTriple reads rustc -vV's host line", () => {
  const out = "rustc 1.90.0 (abc 2025-01-01)\nbinary: rustc\nhost: x86_64-unknown-linux-gnu\nrelease: 1.90.0\n";
  assert.equal(hostTriple(out), "x86_64-unknown-linux-gnu");
  assert.equal(hostTriple("host: aarch64-pc-windows-msvc\r\nrelease: 1\r\n"), "aarch64-pc-windows-msvc");
  assert.equal(hostTriple("rustc 1.90.0\n"), null);
  assert.equal(hostTriple("host: \n"), null);
});

test("addonNames gives napi's --platform output name and the cdylib's file name", () => {
  const cases = {
    "x86_64-unknown-linux-gnu": ["libfin_node.so", "fin-node.linux-x64-gnu.node"],
    "aarch64-unknown-linux-gnu": ["libfin_node.so", "fin-node.linux-arm64-gnu.node"],
    "x86_64-apple-darwin": ["libfin_node.dylib", "fin-node.darwin-x64.node"],
    "aarch64-apple-darwin": ["libfin_node.dylib", "fin-node.darwin-arm64.node"],
    "x86_64-pc-windows-msvc": ["fin_node.dll", "fin-node.win32-x64-msvc.node"],
    "aarch64-pc-windows-msvc": ["fin_node.dll", "fin-node.win32-arm64-msvc.node"],
  };
  for (const [triple, [lib, out]] of Object.entries(cases)) assert.deepEqual(addonNames(triple), { lib, out }, triple);
  assert.equal(addonNames("x86_64-unknown-linux-gnu", "other").out, "other.linux-x64-gnu.node");
});

test("addonNames leaves every other host to napi", () => {
  for (const triple of ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "x86_64-pc-windows-gnu", "x86_64-unknown-freebsd", "riscv64gc-unknown-linux-gnu", "toString", "__proto__", ""]) {
    assert.equal(addonNames(triple), null, triple);
  }
});

test("cargoBuild matches napi 3.10.9's cargo args and env", () => {
  const m = "../../crates/fin-node/Cargo.toml";
  const t = "x86_64-unknown-linux-gnu";
  assert.deepEqual(cargoBuild(t, m, "test-hooks", {}), {
    command: "cargo",
    args: ["build", "--features", "test-hooks", "--target", t, "--release", "--manifest-path", m],
    envs: {},
  });
  assert.deepEqual(cargoBuild(t, m, "test-hooks", { RUSTFLAGS: "" }).envs, {});
  assert.deepEqual(cargoBuild(t, m, "test-hooks", { RUSTFLAGS: "-Cx" , CARGO_BUILD_RUSTFLAGS: "-Cy" }).envs, { RUSTFLAGS: "-Cx" });
  assert.deepEqual(cargoBuild(t, m, "test-hooks", { CARGO_BUILD_RUSTFLAGS: "-Cy" }).envs, { RUSTFLAGS: "-Cy" });
  assert.equal(cargoBuild(t, m, "test-hooks", { CARGO: "/opt/cargo" }).command, "/opt/cargo");
});

test("needsCopy skips only when the stamp matches the source and the output", () => {
  const src = "/t/x86_64-unknown-linux-gnu/release/libfin_node.so";
  const s = { size: 100, mtimeMs: 1000.5, dev: 7, ino: 11, ctimeMs: 1000.75 };
  const d = { size: 100, mtimeMs: 2000.25, ino: 22, ctimeMs: 2000.5 };
  const stamp = stampOf(src, s, d);
  assert.equal(needsCopy(stamp, src, s, d), false);
  assert.equal(needsCopy(JSON.parse(JSON.stringify(stamp)), src, s, d), false, "survives the JSON round trip");
  assert.equal(needsCopy(null, src, s, d), true, "no stamp");
  assert.equal(needsCopy("x", src, s, d), true, "garbage stamp");
  assert.equal(needsCopy(stamp, src, s, null), true, "no output");
  assert.equal(needsCopy(stamp, "/other/libfin_node.so", s, d), true, "another target dir");
  assert.equal(needsCopy(stamp, src, { ...s, size: 101 }, d), true, "source size");
  assert.equal(needsCopy(stamp, src, { ...s, mtimeMs: 1001 }, d), true, "source rebuilt");
  assert.equal(needsCopy(stamp, src, s, { ...d, mtimeMs: 3000 }), true, "output rewritten (napi fallback)");
  assert.equal(needsCopy(stamp, src, s, { ...d, size: 5 }), true, "output size");
});

test("needsCopy copies a rebuilt source with the same size and mtime (restored times, cargo clean)", () => {
  const src = "/t/x86_64-unknown-linux-gnu/release/libfin_node.so";
  const s = { size: 100, mtimeMs: 1000.5, dev: 7, ino: 11, ctimeMs: 1000.75 };
  const d = { size: 100, mtimeMs: 2000.25, ino: 22, ctimeMs: 2000.5 };
  const stamp = stampOf(src, s, d);
  assert.equal(needsCopy(stamp, src, { ...s, ino: 12 }, d), true, "relinked: a new inode");
  assert.equal(needsCopy(stamp, src, { ...s, dev: 8 }, d), true, "another device");
  assert.equal(needsCopy(stamp, src, { ...s, ctimeMs: 5000 }, d), true, "times restored: ctime moved");
  // An old stamp (size and mtime only) never matches.
  const { dev, ino, ctimeMs, destIno, ...old } = stamp;
  assert.equal(needsCopy(old, src, s, d), true, "pre-inode stamp");
});

test("needsCopy recopies an output rewritten in place with the same inode, size and mtime (its ctime moved)", () => {
  const src = "/t/x86_64-unknown-linux-gnu/release/libfin_node.so";
  const s = { size: 100, mtimeMs: 1000.5, dev: 7, ino: 11, ctimeMs: 1000.75 };
  const d = { size: 100, mtimeMs: 2000.25, ino: 22, ctimeMs: 2000.5 };
  const stamp = stampOf(src, s, d);
  assert.equal(stamp.destCtimeMs, 2000.5);
  assert.equal(needsCopy(stamp, src, s, { ...d, ctimeMs: 2600 }), true, "rewritten in place");
  // A stamp from before destCtimeMs never matches.
  const { destCtimeMs, ...old } = stamp;
  assert.equal(needsCopy(old, src, s, d), true, "pre-destCtimeMs stamp");
});

test("needsCopy recopies when the output is not the file the stamp's copy left (another run replaced it)", () => {
  const src = "/t/x86_64-unknown-linux-gnu/release/libfin_node.so";
  const s = { size: 100, mtimeMs: 1000.5, dev: 7, ino: 11, ctimeMs: 1000.75 };
  const d = { size: 100, mtimeMs: 2000.25, ino: 22, ctimeMs: 2000.5 };
  assert.equal(needsCopy(stampOf(src, s, d), src, s, { ...d, ino: 23 }), true);
});

test("tempPath is beside the output, ignored by .gitignore's pattern, and unique per process and call", () => {
  const dest = join("pkg", "test", "native", "fin-node.linux-x64-gnu.node");
  const a = tempPath(dest, 42, "abc");
  assert.equal(dirname(a), dirname(dest));
  assert.equal(basename(a), ".fin-node.linux-x64-gnu.node.42-abc.tmp");
  assert.match(basename(tempPath(join("o", "fin-workers"))), /^\.fin-workers\.\d+-[0-9a-f]{12}\.tmp$/);
  assert.notEqual(tempPath(dest), tempPath(dest));
  assert.notEqual(tempPath(dest, 1, "r"), tempPath(dest, 2, "r"));
});

test("sweepTemps removes only stale temp files tempPath names for the given outputs", () => {
  const dir = mkdtempSync(join(tmpdir(), "addon-copy-"));
  try {
    const old = (Date.now() - 2 * 60 * 60 * 1000) / 1000;
    const hex = "0123456789ab";
    const stale = [`.fin-node.linux-x64-gnu.node.1-${hex}.tmp`, `..fin-node.stamp.3-${hex}.tmp`, `.fin-workers.2-${hex}.tmp`];
    const kept = [
      `.fin-workers.4-${"c".repeat(12)}.fresh`,
      `.fin-node.linux-x64-gnu.node.1-a.tmp`, // not 12 hex
      `.fin-node.linux-x64-gnu.node.x-${hex}.tmp`, // no pid
      `.fin-node.linux-x64-gnu.node.1-${"G".repeat(12)}.tmp`,
      `.fin-node.other.1-${hex}.tmp`, // another output
      `.fin-workers.user.2-${hex}.tmp`,
      `.fin-workersX2-${hex}.tmp`,
      `.other.1-${hex}.tmp`,
      "fin-node.linux-x64-gnu.node",
      ".fin-node.stamp",
    ];
    const fresh = `.fin-workers.9-${hex}.tmp`;
    for (const f of [...stale, ...kept, fresh]) writeFileSync(join(dir, f), "");
    for (const f of [...stale, ...kept]) utimesSync(join(dir, f), old, old);
    mkdirSync(join(dir, "sub"));
    const removed = sweepTemps(dir, ["fin-node.linux-x64-gnu.node", ".fin-node.stamp", "fin-workers"]).map((p) => basename(p)).sort();
    assert.deepEqual(removed, [...stale].sort());
    assert.deepEqual(readdirSync(dir).sort(), [...kept, fresh, "sub"].sort());
    assert.deepEqual(sweepTemps(join(dir, "missing"), ["fin-node"]), []);
    // Every name tempPath makes is one sweepTemps matches.
    const made = basename(tempPath(join(dir, "fin-workers")));
    writeFileSync(join(dir, made), "");
    utimesSync(join(dir, made), old, old);
    assert.deepEqual(sweepTemps(dir, ["fin-workers"]).map((p) => basename(p)), [made]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

function scratch() {
  const dir = mkdtempSync(join(tmpdir(), "addon-copy-"));
  return { dir, done: () => rmSync(dir, { recursive: true, force: true }) };
}

function tempsIn(dir) {
  return readdirSync(dir).filter((f) => f.endsWith(".tmp"));
}

test("sameFile compares size, then bytes", () => {
  const { dir, done } = scratch();
  try {
    const big = Buffer.alloc(3 * 1024 * 1024 + 17, 7);
    const flipped = Buffer.from(big);
    flipped[flipped.length - 1] = 8;
    writeFileSync(join(dir, "a"), big);
    writeFileSync(join(dir, "b"), big);
    writeFileSync(join(dir, "c"), flipped);
    writeFileSync(join(dir, "d"), big.subarray(1));
    assert.equal(sameFile(join(dir, "a"), join(dir, "b")), true);
    assert.equal(sameFile(join(dir, "a"), join(dir, "c")), false, "last byte differs");
    assert.equal(sameFile(join(dir, "a"), join(dir, "d")), false, "size differs");
    // Either side may be an open handle, read from its start whatever its position.
    const fd = openSync(join(dir, "b"), "r");
    try {
      assert.equal(sameFile(join(dir, "a"), fd), true, "handle");
      assert.equal(sameFile(join(dir, "a"), fd), true, "handle, again");
      assert.equal(sameFile(join(dir, "c"), fd), false, "handle, bytes differ");
      assert.equal(sameFile(fd, join(dir, "d")), false, "handle, size differs");
    } finally {
      closeSync(fd);
    }
  } finally {
    done();
  }
});

test("publish renames its own copy into place and returns the output's stat to stamp", () => {
  const { dir, done } = scratch();
  try {
    writeFileSync(join(dir, "src"), "new");
    writeFileSync(join(dir, "out"), "old");
    const st = publish(join(dir, "src"), join(dir, "out"));
    assert.equal(readFileSync(join(dir, "out"), "utf8"), "new");
    assert.equal(st.ino, statSync(join(dir, "out")).ino);
    assert.deepEqual(tempsIn(dir), []);
  } finally {
    done();
  }
});

test("publish returns null (no stamp) when another run's rename replaced its copy", () => {
  const { dir, done } = scratch();
  try {
    writeFileSync(join(dir, "src"), "mine");
    writeFileSync(join(dir, "other"), "theirs");
    const rename = (from, to) => {
      renameSync(from, to);
      renameSync(join(dir, "other"), to); // run B lands right after
    };
    assert.equal(publish(join(dir, "src"), join(dir, "out"), { rename }), null);
    assert.equal(readFileSync(join(dir, "out"), "utf8"), "theirs");
    assert.deepEqual(tempsIn(dir), []);
  } finally {
    done();
  }
});

test("publish on Windows: a loaded, identical addon is kept and stamped; a different one fails clearly", () => {
  const { dir, done } = scratch();
  try {
    writeFileSync(join(dir, "src"), "same");
    writeFileSync(join(dir, "out"), "same");
    for (const code of ["EPERM", "EBUSY", "EACCES"]) {
      let compared = 0;
      const rename = () => {
        throw Object.assign(new Error(code), { code });
      };
      // The temp copy (the bytes this run would publish), not src, against the open output.
      const same = (a, b) => (compared++, assert.notEqual(a, join(dir, "src"), code), assert.equal(typeof b, "number", code), sameFile(a, b));
      const st = publish(join(dir, "src"), join(dir, "out"), { rename, same, platform: "win32" });
      assert.equal(st.ino, statSync(join(dir, "out")).ino, code);
      assert.equal(stampIfCurrent(join(dir, "stamp"), { code }, join(dir, "out"), st), true, code);
      assert.deepEqual(JSON.parse(readFileSync(join(dir, "stamp"), "utf8")), { code });
      assert.equal(compared, 1, code);
      assert.deepEqual(tempsIn(dir), [], code);
    }
    writeFileSync(join(dir, "src"), "newer");
    const rename = () => {
      throw Object.assign(new Error("EBUSY"), { code: "EBUSY" });
    };
    assert.throws(() => publish(join(dir, "src"), join(dir, "out"), { rename, platform: "win32" }), /in use by a running test.*stop it and re-run/);
    assert.equal(readFileSync(join(dir, "out"), "utf8"), "same");
    assert.deepEqual(tempsIn(dir), []);
    // Other errors, and the same codes elsewhere, are not a loaded addon.
    const enoent = () => {
      throw Object.assign(new Error("ENOENT"), { code: "ENOENT" });
    };
    assert.throws(() => publish(join(dir, "src"), join(dir, "out"), { rename: enoent, platform: "win32" }), /ENOENT/);
    assert.throws(() => publish(join(dir, "src"), join(dir, "out"), { rename, platform: "linux" }), /^Error: EBUSY$/);
    assert.deepEqual(tempsIn(dir), []);
  } finally {
    done();
  }
});

// Windows itself refuses the replace this simulates while `publish` holds the output open (EPERM, #228).
test("publish on Windows: an output another run replaces after the compare is not stamped", { skip: process.platform === "win32" && "the simulated replace needs POSIX rename" }, () => {
  const { dir, done } = scratch();
  try {
    writeFileSync(join(dir, "src"), "same");
    writeFileSync(join(dir, "out"), "same");
    writeFileSync(join(dir, "other"), "same"); // another run's copy: the same bytes, a new file
    const compared = statSync(join(dir, "out"));
    const rename = () => {
      throw Object.assign(new Error("EBUSY"), { code: "EBUSY" });
    };
    const same = (a, b) => {
      const r = sameFile(a, b);
      renameSync(join(dir, "other"), join(dir, "out")); // run B lands between the compare and the stamp
      return r;
    };
    const st = publish(join(dir, "src"), join(dir, "out"), { rename, same, platform: "win32" });
    assert.equal(st.ino, compared.ino, "the identity is the file compared, from its handle");
    assert.notEqual(statSync(join(dir, "out")).ino, compared.ino);
    assert.equal(stampIfCurrent(join(dir, "stamp"), { a: 1 }, join(dir, "out"), st), false);
    assert.equal(existsSync(join(dir, "stamp")), false);
    assert.deepEqual(tempsIn(dir), []);
  } finally {
    done();
  }
});

test("stampIfCurrent writes the stamp only while the output's path names the published file", () => {
  const { dir, done } = scratch();
  try {
    const out = join(dir, "out");
    const path = join(dir, "stamp");
    writeFileSync(out, "x");
    const st = statSync(out);
    for (const k of ["ino", "size", "mtimeMs", "ctimeMs"]) {
      // Not `+ 1`: Windows' file ids pass 2^53, where adding one leaves the same double (#228).
      const stat = (p) => ({ ...statSync(p), [k]: st[k] === 1 ? 2 : 1 });
      assert.equal(stampIfCurrent(path, { k }, out, st, { stat }), false, k);
      assert.equal(existsSync(path), false, k);
    }
    const gone = () => {
      throw Object.assign(new Error("ENOENT"), { code: "ENOENT" });
    };
    assert.equal(stampIfCurrent(path, { a: 1 }, out, st, { stat: gone }), false, "output removed");
    assert.equal(existsSync(path), false);
    assert.equal(stampIfCurrent(path, { a: 1 }, out, st), true);
    assert.deepEqual(JSON.parse(readFileSync(path, "utf8")), { a: 1 });
    assert.deepEqual(tempsIn(dir), []);
  } finally {
    done();
  }
});

test("writeStamp writes through a temp file it always removes", () => {
  const { dir, done } = scratch();
  try {
    const path = join(dir, ".fin-node.stamp");
    writeStamp(path, { a: 1 });
    assert.deepEqual(JSON.parse(readFileSync(path, "utf8")), { a: 1 });
    const rename = () => {
      throw new Error("rename failed");
    };
    assert.throws(() => writeStamp(path, { a: 2 }, { rename }), /rename failed/);
    assert.deepEqual(JSON.parse(readFileSync(path, "utf8")), { a: 1 });
    assert.deepEqual(tempsIn(dir), []);
    assert.equal(existsSync(path), true);
  } finally {
    done();
  }
});
