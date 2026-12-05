import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { diskWarning, shmRoom } from "./land-tmpfs.mjs";
import { removeTree, VITEST_SHM_FLOOR_MIB, vitestTmpdir } from "./land-vitest.mjs";

const TMPFS = 0x01021994;
const shm = (freeMiB, type = TMPFS) => () => ({ type, bavail: BigInt(freeMiB) * 256n, bsize: 4096n });
const ok = () => {};
const denied = () => {
  throw Object.assign(new Error("EACCES"), { code: "EACCES" });
};

test("shmRoom: only a Linux tmpfs at /dev/shm counts; its writability and free MiB", () => {
  assert.deepEqual(shmRoom({ platform: "linux", statfs: shm(3000), writable: ok }), { writable: true, freeMiB: 3000 });
  assert.deepEqual(shmRoom({ platform: "linux", statfs: shm(3000), writable: denied }), { writable: false });
  assert.equal(shmRoom({ platform: "linux", statfs: shm(3000, 0xef53), writable: ok }), null, "not a tmpfs");
  assert.equal(shmRoom({ platform: "linux", statfs: denied, writable: ok }), null, "no /dev/shm");
  assert.equal(shmRoom({ platform: "darwin", statfs: shm(3000), writable: ok }), null);
});

test("diskWarning names the step, the room and the floor's owner", () => {
  assert.match(diskWarning("land-x", { writable: true, freeMiB: 10 }, 512, "the x runner"), /^land-x: WARNING: \/dev\/shm has 10 MiB free, under the x runner's 512 MiB: the tests' temp dirs go to the disk/);
  assert.match(diskWarning("land-x", { writable: false }, 512, "the x runner"), /^land-x: WARNING: \/dev\/shm is not writable: /);
});

test("vitestTmpdir: a new .tmp dir on /dev/shm with room; FIN_TEST_TMPDIR, then TMPDIR, win; else the disk, said", () => {
  const made = [];
  const mkdtemp = (prefix) => (made.push(prefix), `${prefix}AbC123`);
  const at = (o) => vitestTmpdir({ env: {}, platform: "linux", statfs: shm(4096), writable: ok, mkdtemp, ...o });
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
  const full = at({ mkdtemp: () => { throw Object.assign(new Error("no space"), { code: "ENOSPC" }); } });
  assert.deepEqual([full.dir, full.made], [null, false]);
  assert.match(full.note, /cannot make a temp dir in \/dev\/shm \(ENOSPC\): the tests' temp dirs go to the disk/);
});

test("removeTree: read-only subdirs go too; a symlinked dir outside and its mode stay", () => {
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

test("land-vitest run: vitest gets the step's TMPDIR, which is gone when it ends", () => {
  const base = mkdtempSync(join(tmpdir(), "land-tmpfs-run-"));
  try {
    const seen = join(base, "seen");
    const fake = join(base, "fake.sh");
    // A vitest that notes its TMPDIR and leaves a read-only fixture dir in it.
    writeFileSync(fake, `echo "$TMPDIR" > "${seen}"; mkdir -p "$TMPDIR/fx/ro" && chmod 555 "$TMPDIR/fx/ro"; exit 0\n`);
    const env = { ...process.env, LAND_VITEST_CMD: `sh ${fake}` };
    delete env.TMPDIR;
    delete env.FIN_TEST_TMPDIR;
    const r = spawnSync(process.execPath, [join(import.meta.dirname, "land-vitest.mjs"), "run", join(base, "report.json")], { env, encoding: "utf8" });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const used = readFileSync(seen, "utf8").trim();
    const room = shmRoom();
    if (room?.writable && room.freeMiB >= VITEST_SHM_FLOOR_MIB) {
      assert.match(used, /^\/dev\/shm\/\.tmp[A-Za-z0-9]{6}$/);
      assert.equal(existsSync(used), false, "removed when vitest ended");
      assert.match(r.stdout, /land-vitest: the tests' temp dirs are in \/dev\/shm\/\.tmp/);
    } else {
      assert.equal(used, "", "no /dev/shm to use here: the env's TMPDIR (none) stays");
    }
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});
