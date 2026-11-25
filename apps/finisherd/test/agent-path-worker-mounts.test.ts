// What a stuck path worker thread makes the others avoid (#530 review; `path-worker-serve.ts`):
// a place at or under a stuck one (`under`), and the mount a stuck place lies on (`mountOf`), on
// every OS's spelling, so the Windows rules run on any host.
import { posix, win32 } from "node:path";
import { describe, expect, test } from "vitest";
import { mountOf, under } from "../src/agent/path-worker-serve.ts";

const linux = { platform: "linux" as const, path: posix };
const windows = { platform: "win32" as const, path: win32 };

describe("under", () => {
  test("whole segments only: /mnt/ab is not under /mnt/a", () => {
    expect(under("/mnt/a", "/mnt/a", linux)).toBe(true);
    expect(under("/mnt/a/x", "/mnt/a", linux)).toBe(true);
    expect(under("/mnt/ab", "/mnt/a", linux)).toBe(false);
    expect(under("/mnt", "/mnt/a", linux)).toBe(false);
  });

  test("a place with a trailing separator, and the root", () => {
    expect(under("/mnt/a/x", "/mnt/a/", linux)).toBe(true);
    expect(under("/mnt/ab", "/mnt/a/", linux)).toBe(false);
    expect(under("/anything", "/", linux)).toBe(true);
    expect(under("C:\\x", "C:\\", windows)).toBe(true);
    expect(under("D:\\x", "C:\\", windows)).toBe(false);
  });

  test("as the platform folds names: Windows by case, Linux exactly", () => {
    expect(under("c:\\Data\\X", "C:\\data", windows)).toBe(true);
    expect(under("/MNT/a", "/mnt/a", linux)).toBe(false);
  });
});

describe("mountOf", () => {
  test("Windows: the drive, or the UNC share", () => {
    expect(mountOf("Z:\\archive\\report.txt", "win32", undefined)).toBe("Z:\\");
    expect(mountOf("\\\\nas\\media\\clips\\a.mov", "win32", undefined)).toBe("\\\\nas\\media\\");
  });

  test("elsewhere: the longest mount point holding it", () => {
    const mounts = ["/", "/mnt", "/mnt/nas", "/mnt/nas2"];
    expect(mountOf("/mnt/nas/clips/a.mov", "linux", mounts)).toBe("/mnt/nas");
    expect(mountOf("/mnt/nas2", "linux", mounts)).toBe("/mnt/nas2");
    expect(mountOf("/mnt/other/a", "darwin", mounts)).toBe("/mnt");
  });

  test("on the root file system, or with no table, the place itself", () => {
    expect(mountOf("/home/u/ws/a.txt", "linux", ["/", "/mnt"])).toBe("/home/u/ws/a.txt");
    expect(mountOf("/Volumes/x/a", "darwin", undefined)).toBe("/Volumes/x/a");
  });
});
