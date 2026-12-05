import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { diskWarning, shmRoom } from "./land-tmpfs.mjs";
import { removeTree, VITEST_SHM_FLOOR_MIB, vitestTmpdir } from "./land-vitest.mjs";

// POSIX modes, symlinks and an sh fake: not on Windows (where /dev/shm is never used anyway).
const POSIX = process.platform === "win32" && "POSIX modes and sh";
const TMPFS = 0x01021994;
const shm = (freeMiB, { type = TMPFS, sizeMiB = 8192 } = {}) => () => ({ type, bavail: BigInt(freeMiB) * 256n, blocks: BigInt(sizeMiB) * 256n, bsize: 4096n });
const mounts = (opts) => () => `tmpfs /dev/shm tmpfs ${opts} 0 0\nproc /proc proc rw 0 0\n`;
const ok = () => {};
const denied = () => {
  throw Object.assign(new Error("EACCES"), { code: "EACCES" });
};

test("shmRoom: only a Linux tmpfs at /dev/shm counts; its writability, free and size MiB, noexec", () => {
  const rw = mounts("rw,nosuid,nodev");
  assert.deepEqual(shmRoom({ platform: "linux", statfs: shm(3000), writable: ok, mounts: rw }), { writable: true, freeMiB: 3000, sizeMiB: 8192, noexec: false });
  assert.equal(shmRoom({ platform: "linux", statfs: shm(3000), writable: ok, mounts: mounts("rw,nosuid,nodev,noexec") }).noexec, true);
  assert.equal(shmRoom({ platform: "linux", statfs: shm(3000), writable: ok, mounts: denied }).noexec, false, "no /proc/mounts: not known noexec");
  assert.deepEqual(shmRoom({ platform: "linux", statfs: shm(3000), writable: denied }), { writable: false });
  assert.equal(shmRoom({ platform: "linux", statfs: shm(3000, { type: 0xef53 }), writable: ok }), null, "not a tmpfs");
  assert.equal(shmRoom({ platform: "linux", statfs: denied, writable: ok }), null, "no /dev/shm");
  assert.equal(shmRoom({ platform: "darwin", statfs: shm(3000), writable: ok }), null);
});

test("diskWarning names the step, the room, the floor's owner and the likely cause", () => {
  const room = { writable: true, freeMiB: 10, sizeMiB: 8192, noexec: false };
  assert.match(diskWarning("land-x", room, 512, "the x runner"), /^land-x: WARNING: \/dev\/shm has 10 MiB free, under the x runner's 512 MiB: the tests' temp dirs go to the disk.*\(stale \.tmp\* dirs in \/dev\/shm are the usual cause\)$/);
  assert.match(diskWarning("land-x", { ...room, freeMiB: 400, sizeMiB: 400 }, 512, "the x runner"), /\(\/dev\/shm itself is 400 MiB\)$/);
  assert.match(diskWarning("land-x", { ...room, noexec: true }, 512, "the x runner"), /^land-x: WARNING: \/dev\/shm is mounted noexec: /);
  assert.match(diskWarning("land-x", { writable: false }, 512, "the x runner"), /^land-x: WARNING: \/dev\/shm is not writable: /);
});

test("vitestTmpdir: a new .tmp dir on /dev/shm with room; FIN_TEST_TMPDIR, then TMPDIR, win; else the disk, said", () => {
  const made = [];
  const mkdtemp = (prefix) => (made.push(prefix), `${prefix}AbC123`);
  const at = (o) => vitestTmpdir({ env: {}, platform: "linux", statfs: shm(4096), writable: ok, mounts: mounts("rw"), mkdtemp, ...o });
  const room = at({});
  assert.deepEqual([room.dir, room.made, made], ["/dev/shm/.tmpAbC123", true, ["/dev/shm/.tmp"]]);
  assert.match(room.note, /temp dirs are in \/dev\/shm\/\.tmpAbC123 \(tmpfs, 4096 MiB free\), removed when vitest ends/);
  assert.deepEqual(at({ env: { FIN_TEST_TMPDIR: "/tmp", TMPDIR: "/x" } }), { dir: "/tmp", made: false, note: "land-vitest: the tests' temp dirs are in FIN_TEST_TMPDIR (/tmp)" });
  assert.deepEqual(at({ env: { TMPDIR: "/x" } }), { dir: null, made: false, note: null }, "the caller's TMPDIR stays");
  assert.deepEqual(at({ platform: "darwin" }), { dir: null, made: false, note: null });
  const low = at({ statfs: shm(VITEST_SHM_FLOOR_MIB - 1) });
  assert.equal(low.dir, null);
  assert.match(low.note, new RegExp(`has ${VITEST_SHM_FLOOR_MIB - 1} MiB free, under the vitest step's ${VITEST_SHM_FLOOR_MIB} MiB`));
  assert.equal(at({ statfs: shm(VITEST_SHM_FLOOR_MIB) }).made, true, "the floor itself is enough");
  assert.match(at({ writable: denied }).note, /\/dev\/shm is not writable/);
  const noexec = at({ mounts: mounts("rw,noexec") });
  assert.deepEqual([noexec.dir, noexec.made], [null, false]);
  assert.match(noexec.note, /\/dev\/shm is mounted noexec/, "tests run scripts they write in their temp dir");
  const full = at({ mkdtemp: () => { throw Object.assign(new Error("no space"), { code: "ENOSPC" }); } });
  assert.deepEqual([full.dir, full.made], [null, false]);
  assert.match(full.note, /cannot make a temp dir in \/dev\/shm \(ENOSPC\): the tests' temp dirs go to the disk/);
});

test("removeTree: read-only subdirs go too; a symlinked dir outside and its mode stay", { skip: POSIX }, () => {
  const base = mkdtempSync(join(tmpdir(), "land-tmpfs-"));
  try {
    const out = join(base, "outside");
    mkdirSync(out);
    writeFileSync(join(out, "keep"), "x");
    chmodSync(out, 0o555);
    const dir = join(base, ".tmpAAAAAA");
    mkdirSync(join(dir, "models", "m"), { recursive: true });
    writeFileSync(join(dir, "models", "m", "w"), "x");
    chmodSync(join(dir, "models", "m"), 0o555);
    symlinkSync(out, join(dir, "link"));
    assert.equal(removeTree(dir), null);
    assert.equal(existsSync(dir), false);
    assert.equal(existsSync(join(out, "keep")), true);
    assert.equal(statSync(out).mode & 0o777, 0o555);
    assert.equal(removeTree(join(base, "gone")), null, "a dir already gone is fine");
  } finally {
    chmodSync(join(base, "outside"), 0o755);
    rmSync(base, { recursive: true, force: true });
  }
});

/** Runs `land-vitest.mjs run` with an sh fake for vitest that notes its TMPDIR and leaves a read-only fixture there. */
function runFake(env) {
  const base = mkdtempSync(join(tmpdir(), "land-tmpfs-run-"));
  const seen = join(base, "seen");
  const fake = join(base, "fake.sh");
  writeFileSync(fake, `echo "$TMPDIR" > "${seen}"\n[ -z "$TMPDIR" ] || { mkdir -p "$TMPDIR/fx/ro" && echo x > "$TMPDIR/fx/ro/f" && chmod 555 "$TMPDIR/fx/ro"; }\n`);
  const r = spawnSync(process.execPath, [join(import.meta.dirname, "land-vitest.mjs"), "run", join(base, "report.json")], {
    env: { ...env, LAND_VITEST_CMD: env.LAND_VITEST_CMD ?? `sh ${fake}` },
    encoding: "utf8",
  });
  return { r, base, used: existsSync(seen) ? readFileSync(seen, "utf8").trim() : null };
}
const bare = () => {
  const env = { ...process.env };
  delete env.TMPDIR;
  delete env.FIN_TEST_TMPDIR;
  return env;
};
const room = shmRoom();
const NO_SHM = (room === null || !room.writable || room.noexec || room.freeMiB < VITEST_SHM_FLOOR_MIB) && "no /dev/shm with room on this host";

test("land-vitest run: vitest gets the step's own /dev/shm TMPDIR, gone (read-only fixtures too) when it ends", { skip: POSIX || NO_SHM }, () => {
  const { r, base, used } = runFake(bare());
  try {
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(used, /^\/dev\/shm\/\.tmp[A-Za-z0-9]{6}$/);
    assert.match(r.stdout, new RegExp(`land-vitest: the tests' temp dirs are in ${used.replace(/\./g, "\\.")} `));
    assert.equal(existsSync(used), false, "removed when vitest ended");
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("land-vitest run: a FIN_TEST_TMPDIR is used and left in place", { skip: POSIX }, () => {
  const keep = mkdtempSync(join(tmpdir(), "land-tmpfs-keep-"));
  const { r, base, used } = runFake({ ...bare(), FIN_TEST_TMPDIR: keep });
  try {
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.equal(used, keep);
    assert.equal(existsSync(join(keep, "fx", "ro", "f")), true, "not this step's to remove");
  } finally {
    chmodSync(join(keep, "fx", "ro"), 0o755);
    rmSync(keep, { recursive: true, force: true });
    rmSync(base, { recursive: true, force: true });
  }
});

test("land-vitest run: a vitest that cannot start exits 127 and its temp dir is removed", { skip: POSIX || NO_SHM }, () => {
  const { r, base } = runFake({ ...bare(), LAND_VITEST_CMD: "" });
  try {
    assert.equal(r.status, 127, r.stdout + r.stderr);
    assert.match(r.stdout, /land-vitest: cannot start /);
    const dir = /temp dirs are in (\/dev\/shm\/\.tmp[A-Za-z0-9]{6})/.exec(r.stdout)?.[1];
    assert.ok(dir, r.stdout);
    assert.equal(existsSync(dir), false);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});
