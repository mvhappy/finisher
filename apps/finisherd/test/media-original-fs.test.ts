// The shared limiter for file-system calls on originals (#218, readiness audit NODE-10): a hung
// original (a FIFO, whose `open` holds a libuv pool thread until a writer comes, as a dead mount's
// call would) costs at most the budget's threads, so other file, crypto and zlib work still runs;
// its caller fails `MEDIA_BUSY {reason: "stalled"}` at the deadline; later calls under the same
// mount fail at once, calls on other mounts run; and the mount answers again once the call returns.
import { execFileSync } from "node:child_process";
import { pbkdf2 } from "node:crypto";
import { closeSync, constants, mkdirSync, mkdtempSync, openSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { type FileHandle, open, readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { promisify } from "node:util";
import { gzip } from "node:zlib";
import type { FinError } from "@finisher/contracts";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { budgetFor, OriginalFs } from "../src/media/original-fs.ts";

const fifoOk = process.platform !== "win32";
let work: string;
const fifos: string[] = [];

beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-orig-fs-")));
});
afterAll(() => {
  for (const f of fifos) release(f);
  rmSync(work, { recursive: true, force: true });
});

/** A FIFO in a folder `clips/` of its own mount (each top folder a mount, as the test's table says). */
function fifoIn(mount: string): string {
  mkdirSync(join(work, mount, "clips"), { recursive: true });
  const p = join(work, mount, "clips", "hung.mov");
  execFileSync("mkfifo", [p]);
  fifos.push(p);
  return p;
}

/** Lets a reader blocked in `open` on `fifo` return (a writer opens it); nothing when none waits. */
function release(fifo: string): void {
  try {
    closeSync(openSync(fifo, constants.O_WRONLY | constants.O_NONBLOCK));
  } catch {
    // ENXIO: no reader waits; ENOENT: already removed.
  }
}

const mountsOf = (...names: string[]) => () => names.map((n) => join(work, n));
const openHung = (p: string) => open(p, "r");
const closeLate = (h: FileHandle) => h.close();

async function failed(p: Promise<unknown>): Promise<FinError> {
  try {
    await p;
  } catch (e) {
    return e as FinError;
  }
  throw new Error("it answered");
}

async function until(f: () => boolean, ms = 5_000): Promise<void> {
  const end = Date.now() + ms;
  while (!f()) {
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 10));
  }
}

describe.skipIf(!fifoOk)("a hung original", () => {
  test("fails at its deadline, then fast under its mount, runs elsewhere, and recovers when it returns", async () => {
    const fs = new OriginalFs({ budget: 2, mounts: mountsOf("a", "b") });
    const hung = fifoIn("a");
    const sibling = join(work, "a", "clips", "other.mov");
    const elsewhere = join(work, "b", "fine.mov");
    writeFileSync(sibling, "x");
    mkdirSync(join(work, "b"), { recursive: true });
    writeFileSync(elsewhere, "y");

    // (b) The caller fails at the deadline, not when the mount answers.
    const t0 = Date.now();
    const e = await failed(fs.call(hung, () => openHung(hung), { deadlineMs: 200, discard: closeLate }));
    expect(Date.now() - t0).toBeLessThan(2_000);
    expect(e.code).toBe("MEDIA_BUSY");
    // The folder holding it is stuck (`placeOf`), not the whole mount.
    expect(e.details).toMatchObject({ reason: "stalled", path: hung, mount: join(work, "a", "clips") });
    // Its thread is still taken: it keeps its place in the budget. It is marked stuck once it has
    // run a whole deadline from its own start, which under load can be a few ms after the caller's
    // deadline (counted from the ask) fired.
    expect(fs.running).toBe(1);
    await until(() => fs.stuck().length > 0);
    expect(fs.stuck()).toEqual([{ mount: join(work, "a", "clips"), calls: 1 }]);

    // (c) A later call under the same mount fails at once, never reaching the file system.
    let reached = false;
    const t1 = Date.now();
    const fast = await failed(fs.call(sibling, async () => ((reached = true), "x")));
    expect(Date.now() - t1).toBeLessThan(100);
    expect(fast.code).toBe("MEDIA_BUSY");
    expect(fast.details).toMatchObject({ reason: "stalled", mount: join(work, "a", "clips") });
    expect(reached).toBe(false);
    // A call on another mount runs as before.
    expect((await fs.stat(elsewhere)).size).toBe(1);

    // (d) Once the hung call returns, the mount answers again; its late handle is closed.
    release(hung);
    await until(() => fs.stuck().length === 0);
    expect(fs.running).toBe(0);
    expect(await fs.call(sibling, () => readFile(sibling, "utf8"))).toBe("x");
  });

  test("a queued call under a mount that becomes stuck fails at once", async () => {
    const fs = new OriginalFs({ budget: 1, mounts: mountsOf("q") });
    const hung = fifoIn("q");
    const first = failed(fs.call(hung, () => openHung(hung), { deadlineMs: 150, discard: closeLate }));
    const queued = failed(fs.call(join(work, "q", "clips", "next.mov"), async () => "never", { deadlineMs: 5_000 }));
    const t0 = Date.now();
    expect((await first).details).toMatchObject({ reason: "stalled" });
    const q = await queued;
    expect(Date.now() - t0).toBeLessThan(1_000);
    expect(q.details).toMatchObject({ reason: "stalled", mount: join(work, "q", "clips") });
    release(hung);
    await until(() => fs.running === 0);
  });

  test("(a) other file, crypto and zlib work keeps running while every place in the budget is stuck", async () => {
    const names = ["m0", "m1", "m2", "m3", "m4", "m5"];
    const fs = new OriginalFs({ budget: 2, mounts: mountsOf(...names) });
    const hung = names.map(fifoIn);
    const ours = join(work, "server-file");
    writeFileSync(ours, "server data");
    // Six hung opens on six mounts, more than libuv's default pool of four.
    const calls = hung.map((p) => failed(fs.call(p, () => openHung(p), { deadlineMs: 1_500, discard: closeLate })));
    await until(() => fs.running === 2);
    // Two threads are taken; the pool's others still serve.
    const t0 = Date.now();
    const [key, text, packed] = await Promise.all([
      promisify(pbkdf2)("pw", "salt", 1_000, 32, "sha256"),
      readFile(ours, "utf8"),
      promisify(gzip)(Buffer.alloc(1 << 16)),
    ]);
    expect(Date.now() - t0).toBeLessThan(1_000);
    expect(key.length).toBe(32);
    expect(text).toBe("server data");
    expect(packed.length).toBeGreaterThan(0);
    expect(fs.running).toBe(2);
    // The two that ran are stalled; the four that waited fail busy at their deadline.
    const answers = await Promise.all(calls);
    expect(answers.map((e) => (e.details as { reason: string }).reason).sort()).toEqual(["busy", "busy", "busy", "busy", "stalled", "stalled"]);
    expect(answers.every((e) => e.code === "MEDIA_BUSY")).toBe(true);
    for (const p of hung) release(p);
    await until(() => fs.running === 0 && fs.stuck().length === 0);
  });
});

describe.skipIf(!fifoOk)("a project folder linked onto a dead share", () => {
  test("marks the folder holding the file (the root file system's lane), not each file; other folders run", async () => {
    const share = join(work, "share");
    const home = join(work, "home");
    mkdirSync(join(share, "proj"), { recursive: true });
    mkdirSync(home, { recursive: true });
    symlinkSync(join(share, "proj"), join(home, "proj"));
    // The share is a mount; the project folder links onto it from the root file system.
    const fs = new OriginalFs({ budget: 8, deadlines: { meta: 150 }, mounts: () => ["/", share] });
    const fifo = join(share, "proj", "hung.mov");
    execFileSync("mkfifo", [fifo]);
    fifos.push(fifo);
    const viaLink = join(home, "proj", "hung.mov");
    const e = await failed(fs.call(viaLink, () => open(viaLink, "r"), { discard: closeLate }));
    expect(e.details).toMatchObject({ reason: "stalled", mount: join(home, "proj") });
    expect(fs.stuck()).toEqual([{ mount: join(home, "proj"), calls: 1 }]);
    // A sibling through the same link is refused at once; a file in another folder runs.
    let reached = false;
    expect((await failed(fs.call(join(home, "proj", "b.mov"), async () => ((reached = true), 1)))).details).toMatchObject({ reason: "stalled", waitedMs: 0 });
    expect(reached).toBe(false);
    writeFileSync(join(home, "ok.txt"), "ok");
    expect(await fs.call(join(home, "ok.txt"), () => readFile(join(home, "ok.txt"), "utf8"))).toBe("ok");
    release(fifo);
    await until(() => fs.running === 0);
  });
});

describe("the limiter's lanes", () => {
  const never = <T>(): Promise<T> => new Promise<T>(() => undefined);

  test("a dead mount with more calls than the budget never stops a call on another mount", async () => {
    const fs = new OriginalFs({ budget: 8, deadlines: { meta: 200 }, mounts: () => ["/", "/mnt/nas"], platform: "linux" });
    expect(fs.perMount).toBe(4);
    const hung = Array.from({ length: 10 }, (_, i) => failed(fs.call(`/mnt/nas/clips/clip${i}.mov`, never)));
    // Four places on the dead share, the rest of its calls waiting: a local file runs at once.
    expect(fs.lane("/mnt/nas/x").running).toBe(4);
    await expect(fs.call("/home/u/local.png", async () => "ok")).resolves.toBe("ok");
    const answers = await Promise.all(hung);
    expect(answers.every((e) => e.code === "MEDIA_BUSY")).toBe(true);
    // Once its four are stuck, the share's calls fail at once (its folder stuck; any other folder
    // of it busy, its lane all stuck); others still run.
    expect((await failed(fs.call("/mnt/nas/clips/later.mov", async () => 1))).details).toMatchObject({ reason: "stalled", waitedMs: 0 });
    expect((await failed(fs.call("/mnt/nas/other/x.mov", async () => 1))).details).toMatchObject({ reason: "busy", waitedMs: 0 });
    await expect(fs.call("/home/u/local.png", async () => "still")).resolves.toBe("still");
    expect(fs.running).toBe(4);
  });

  test("calls over several originals (mark: false) share a small lane of their own", async () => {
    const fs = new OriginalFs({ budget: 8, deadlines: { batch: 100 }, mounts: () => ["/"], platform: "linux" });
    expect(fs.anonymous).toBe(2);
    const retries = Array.from({ length: 8 }, (_, i) => failed(fs.call(`the render facts of timeline t${i}`, never, { kind: "batch", mark: false })));
    expect(fs.lane("", { mark: false }).running).toBe(2);
    await expect(fs.call("/home/u/other.png", async () => "ok")).resolves.toBe("ok");
    const answers = await Promise.all(retries);
    expect(answers.every((e) => e.code === "MEDIA_BUSY" && !("path" in (e.details as object)))).toBe(true);
    // Both anonymous places stuck: the next is refused at once; named calls keep the rest of the budget.
    expect((await failed(fs.call("the inputs of job j9", async () => 1, { kind: "batch", mark: false }))).details).toMatchObject({ reason: "busy", waitedMs: 0 });
    await expect(fs.call("/home/u/other.png", async () => "still")).resolves.toBe("still");
    expect(fs.stuck()).toEqual([]);
  });

  test("one deadline from the ask: a call's wait and run share it, and a long wait marks nothing", async () => {
    const fs = new OriginalFs({ budget: 1, deadlines: { meta: 200 }, mounts: () => ["/mnt/a"], platform: "linux" });
    const slow = (ms: number) => () => new Promise<string>((r) => setTimeout(() => r("done"), ms));
    const first = fs.call("/mnt/a/1", slow(150));
    const t0 = Date.now();
    // Waits ~150 ms for the place, then runs 150 ms: refused at 200 ms from its ask, not 350.
    const second = await failed(fs.call("/mnt/a/2", slow(150)));
    expect(Date.now() - t0).toBeLessThan(300);
    expect(second.details).toMatchObject({ reason: "stalled", waitedMs: 200 });
    expect(await first).toBe("done");
    // It answered within a deadline of its start: the mount was never taken as stuck.
    await until(() => fs.running === 0);
    expect(fs.stuck()).toEqual([]);
  });
});

describe("the limiter's bounds", () => {
  test("its budget is half of libuv's pool, at least one", () => {
    expect(budgetFor({ UV_THREADPOOL_SIZE: "16" })).toBe(8);
    expect(budgetFor({})).toBe(2);
    expect(budgetFor({ UV_THREADPOOL_SIZE: "1" })).toBe(1);
    expect(budgetFor({ UV_THREADPOOL_SIZE: "x" })).toBe(2);
  });

  test("a call that fails or answers in time frees its place and marks nothing", async () => {
    const fs = new OriginalFs({ budget: 1, mounts: () => [] });
    await expect(fs.call("/x/a", async () => 1)).resolves.toBe(1);
    await expect(fs.call("/x/b", () => Promise.reject(new Error("ENOENT")))).rejects.toThrow("ENOENT");
    await expect(fs.call("/x/c", () => {
      throw new Error("sync");
    })).rejects.toThrow("sync");
    expect(fs.running).toBe(0);
    expect(fs.stuck()).toEqual([]);
  });

  test("a stuck place is taken as its mount by the agent path worker's rule (mounts.ts, #530; its cases: mounts.test.ts)", () => {
    const linux = new OriginalFs({ platform: "linux", mounts: () => ["/", "/mnt/nas", "/mnt/nas/deep"] });
    expect(linux.mountOf("/mnt/nas/deep/a.mov")).toBe("/mnt/nas/deep");
    // Never the root file system: the path itself is kept; nor a table that cannot be read.
    expect(linux.mountOf("/home/u/a.mov")).toBe("/home/u/a.mov");
    const unreadable = new OriginalFs({ platform: "linux", mounts: () => {
      throw new Error("EACCES");
    } });
    expect(unreadable.mountOf("/mnt/nas/a.mov")).toBe("/mnt/nas/a.mov");
    const win = new OriginalFs({ platform: "win32", systemDrive: "C:" });
    expect(win.mountOf("\\\\?\\UNC\\nas\\media\\clips\\a.mov")).toBe("\\\\nas\\media\\");
    expect(win.mountOf("D:\\clips\\a.mov")).toBe("D:\\");
    expect(win.mountOf("C:\\Users\\u\\a.mov")).toBe("C:\\Users\\u\\a.mov");
  });

  test("while every place is held by a stuck call, a call is refused busy at once, and so are the calls waiting", async () => {
    const fs = new OriginalFs({ budget: 1, deadlines: { meta: 80 }, mounts: () => ["/mnt/a"] });
    let answer!: () => void;
    const first = failed(fs.call("/mnt/a/x", () => new Promise<void>((r) => (answer = r))));
    const waiting = failed(fs.call("/mnt/b/y", async () => "never", { deadlineMs: 5_000 }));
    const t0 = Date.now();
    expect((await first).details).toMatchObject({ reason: "stalled", waitedMs: 80 });
    expect((await waiting).details).toMatchObject({ reason: "busy", path: "/mnt/b/y" });
    expect(Date.now() - t0).toBeLessThan(1_000);
    const t1 = Date.now();
    expect((await failed(fs.call("/mnt/c/z", async () => 1))).details).toMatchObject({ reason: "busy", waitedMs: 0 });
    expect(Date.now() - t1).toBeLessThan(50);
    answer();
    await until(() => fs.running === 0);
    await expect(fs.call("/mnt/c/z", async () => 1)).resolves.toBe(1);
  });

  test("a call over several originals (mark: false) takes a place and a deadline, marks no mount and names no path", async () => {
    const lines: string[] = [];
    const fs = new OriginalFs({ budget: 2, deadlines: { batch: 60 }, mounts: () => ["/mnt/a"], log: (m) => lines.push(m) });
    let answer!: (v: string) => void;
    const e = await failed(fs.call("the inputs of job j1", () => new Promise<string>((r) => (answer = r)), { kind: "batch", mark: false }));
    expect(e.code).toBe("MEDIA_BUSY");
    expect(e.details).toEqual({ reason: "stalled", waitedMs: 60 });
    expect(fs.stuck()).toEqual([]);
    expect(fs.running).toBe(1);
    // Other calls run meanwhile, and the label reaches the log only.
    await expect(fs.call("/mnt/a/x", async () => "ok")).resolves.toBe("ok");
    expect(lines.join("\n")).toContain("the inputs of job j1 did not answer in 60 ms");
    answer("late");
    await until(() => fs.running === 0);
    expect(lines.at(-1)).toContain("the inputs of job j1 answered after its deadline");
  });

  test("a place stuck and answering again go to the server log, path and place included", async () => {
    const lines: string[] = [];
    const fs = new OriginalFs({ budget: 1, deadlines: { meta: 50 }, mounts: () => ["/mnt/nas"], log: (m) => lines.push(m), platform: "linux" });
    let answer!: () => void;
    const e = await failed(fs.call("/mnt/nas/clips/a.mov", () => new Promise<void>((r) => (answer = r))));
    expect(e.details).toMatchObject({ path: "/mnt/nas/clips/a.mov", mount: "/mnt/nas/clips" });
    expect(lines.join("\n")).toContain(`"/mnt/nas/clips/a.mov" did not answer in 50 ms; "/mnt/nas/clips" is stuck`);
    answer();
    await until(() => fs.stuck().length === 0);
    expect(lines.at(-1)).toContain(`"/mnt/nas/clips" answers again`);
  });
});

describe("where a stuck call's place is (#218 review)", () => {
  const never = <T>(): Promise<T> => new Promise<T>(() => undefined);
  const stuckOn = async (fs: OriginalFs, path: string) => {
    void fs.call(path, never).catch(() => undefined);
    await until(() => fs.stuck().length > 0 || fs.lane(path).stuck > 0);
  };

  test("a call on a mount point is that mount's (its lane and its place), never its parent's", async () => {
    const fs = new OriginalFs({ budget: 8, deadlines: { meta: 80 }, mounts: () => ["/", "/mnt/nas", "/mnt/usb"], platform: "linux", home: "/home/u" });
    expect(fs.lane("/mnt/nas").key).toBe("/mnt/nas");
    expect(fs.placeOf("/mnt/nas")).toBe("/mnt/nas");
    expect(fs.placeOf("/mnt/nas/")).toBe("/mnt/nas");
    await stuckOn(fs, "/mnt/nas");
    expect(fs.stuck()).toEqual([{ mount: "/mnt/nas", calls: 1 }]);
    await expect(fs.call("/mnt/usb/a.mov", async () => "ok")).resolves.toBe("ok");
    expect((await failed(fs.call("/mnt/nas/clips/a.mov", async () => 1))).details).toMatchObject({ reason: "stalled", mount: "/mnt/nas" });
    const mac = new OriginalFs({ platform: "darwin", mounts: () => ["/", "/Volumes/NAS", "/Volumes/USB"], home: "/Users/u" });
    expect(mac.placeOf("/Volumes/NAS")).toBe("/Volumes/NAS");
  });

  test("one lane per Windows drive or share whatever its case; a firmlinked darwin top-level folder is too broad to mark (#218 review)", () => {
    const win = new OriginalFs({ platform: "win32", systemDrive: "C:", home: "C:\\Users\\u" });
    expect(win.lane("D:\\a\\b.mov").key).toBe(win.lane("d:\\x\\y.mov").key);
    expect(win.lane("\\\\SRV\\Share\\a.mov").key).toBe(win.lane("\\\\srv\\share\\b.mov").key);
    const mac = new OriginalFs({ platform: "darwin", mounts: () => ["/", "/System/Volumes/Data", "/Volumes/NAS"], home: "/Users/u" });
    // `/System/Volumes/Data/opt` folds to the top-level `/opt`: only the file itself is marked.
    expect(mac.placeOf("/System/Volumes/Data/opt/f.mov")).toBe("/System/Volumes/Data/opt/f.mov");
    expect(mac.placeOf("/System/Volumes/Data/opt/clips/f.mov")).toBe("/System/Volumes/Data/opt/clips");
  });

  test("on any mount a link marks the folder holding the file, not the mount (Linux /home, a Windows data drive)", async () => {
    // Fedora's /home is a mount of its own; ~/proj/media links onto a dead share.
    const fs = new OriginalFs({ budget: 8, deadlines: { meta: 80 }, mounts: () => ["/", "/home", "/mnt/nas"], platform: "linux", home: "/home/u" });
    await stuckOn(fs, "/home/u/proj/media/a.mov");
    expect(fs.stuck()).toEqual([{ mount: "/home/u/proj/media", calls: 1 }]);
    await expect(fs.call("/home/u/other/b.mov", async () => "ok")).resolves.toBe("ok");
    // A junction on D:\ (not the system drive) onto a dead share.
    const w = new OriginalFs({ budget: 8, deadlines: { meta: 80 }, platform: "win32", systemDrive: "C:", home: "C:\\Users\\u" });
    await stuckOn(w, "D:\\Media\\proj\\linked\\a.mov");
    expect(w.stuck()).toEqual([{ mount: "D:\\Media\\proj\\linked", calls: 1 }]);
    await expect(w.call("D:\\Media\\other\\b.mov", async () => "ok")).resolves.toBe("ok");
    // A call on a share's root is that share's.
    expect(w.placeOf("\\\\nas\\media")).toBe(w.lane("\\\\nas\\media\\x.mov").key);
  });

  test("never a folder too broad for one file: a root, a top-level folder, a mount point, the home or above", async () => {
    const fs = new OriginalFs({ budget: 8, deadlines: { meta: 80 }, mounts: () => ["/", "/mnt/nas"], platform: "linux", home: "/home/u" });
    expect(fs.placeOf("/home/u/clip.mov")).toBe("/home/u/clip.mov");
    expect(fs.placeOf("/home/u/Videos/b.mov")).toBe("/home/u/Videos");
    expect(fs.placeOf("/a.mov")).toBe("/a.mov");
    expect(fs.placeOf("/data/a.mov")).toBe("/data/a.mov");
    expect(fs.placeOf("/mnt/nas/a.mov")).toBe("/mnt/nas/a.mov");
    // A file directly in the home is stuck alone: the rest of the home runs.
    await stuckOn(fs, "/home/u/clip.mov");
    await expect(fs.call("/home/u/Videos/b.mov", async () => "ok")).resolves.toBe("ok");
    // A call on the root itself marks nothing (every path is under it); its lane's cap bounds it.
    const root = new OriginalFs({ budget: 8, deadlines: { meta: 80 }, mounts: () => ["/"], platform: "linux", home: "/home/u" });
    await stuckOn(root, "/");
    expect(root.stuck()).toEqual([]);
    await expect(root.call("/home/u/a.mov", async () => "ok")).resolves.toBe("ok");
  });
});
