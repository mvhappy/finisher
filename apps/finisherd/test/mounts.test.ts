// What a stuck call makes others avoid (#530 review; #218: `mounts.ts`, shared by the agent path worker and the media limiter):
// a place at or under a stuck one (`under`), and the mount a stuck place lies on (`mountOf`), on
// every OS's spelling, so the Windows rules run on any host.
import { posix, win32 } from "node:path";
import { describe, expect, test } from "vitest";
import { mountOf, under, winForm } from "../src/mounts.ts";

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
  test("Windows: a UNC share or another drive than the system's: its root; on the system drive, the place itself", () => {
    expect(mountOf("Z:\\archive\\report.txt", "win32", undefined, "C:")).toBe("Z:\\");
    expect(mountOf("\\\\nas\\media\\clips\\a.mov", "win32", undefined, "C:")).toBe("\\\\nas\\media\\");
    // A junction under the workspace on C: leading to a dead share: never the whole C:.
    expect(mountOf("C:\\ws\\link\\f.txt", "win32", undefined, "C:")).toBe("C:\\ws\\link\\f.txt");
    expect(mountOf("c:\\ws\\f.txt", "win32", undefined, "C:")).toBe("c:\\ws\\f.txt");
    expect(mountOf("D:\\data\\f.txt", "win32", undefined, "D:")).toBe("D:\\data\\f.txt");
  });

  test("Windows: verbatim forms and either slash are read in their plain form", () => {
    expect(mountOf("\\\\?\\UNC\\nas\\media\\a.mov", "win32", undefined, "C:")).toBe("\\\\nas\\media\\");
    expect(mountOf("\\\\?\\Z:\\a.txt", "win32", undefined, "C:")).toBe("Z:\\");
    expect(mountOf("\\\\?\\C:\\ws\\a.txt", "win32", undefined, "C:")).toBe("C:\\ws\\a.txt");
    expect(mountOf("//nas/media/a.mov", "win32", undefined, "C:")).toBe("\\\\nas\\media\\");
    expect(winForm("\\\\?\\UNC\\nas\\x")).toBe("\\\\nas\\x");
    expect(under("\\\\?\\UNC\\nas\\media\\a", "\\\\nas\\media\\", windows)).toBe(true);
    expect(under("Z:/archive/a", "Z:\\", windows)).toBe(true);
  });

  test("darwin: a realistic table; the root's data volume never stands for a mount (folds to /)", () => {
    const mounts = ["/", "/dev", "/System/Volumes/VM", "/System/Volumes/Preboot", "/System/Volumes/Update", "/System/Volumes/xarts", "/System/Volumes/iSCPreboot", "/System/Volumes/Hardware", "/System/Volumes/Data", "/System/Volumes/Data/home", "/Volumes/NAS", "/Volumes/Backup"];
    expect(mountOf("/Volumes/NAS/clips/a.mov", "darwin", mounts)).toBe("/Volumes/NAS");
    expect(mountOf("/volumes/nas/clips/a.mov", "darwin", mounts)).toBe("/Volumes/NAS");
    expect(mountOf("/System/Volumes/Data/Volumes/NAS/a", "darwin", mounts)).toBe("/Volumes/NAS");
    // On the system volume (its data volume's firmlinks included): the place itself.
    expect(mountOf("/Users/u/ws/a.txt", "darwin", mounts)).toBe("/Users/u/ws/a.txt");
    expect(mountOf("/System/Volumes/Data/Users/u/a.txt", "darwin", mounts)).toBe("/System/Volumes/Data/Users/u/a.txt");
    expect(mountOf("/System/Volumes/Preboot/x", "darwin", mounts)).toBe("/System/Volumes/Preboot");
  });

  test("Linux: the longest mount point holding it, nested and bind mounts included", () => {
    const mounts = ["/", "/boot", "/home", "/mnt", "/mnt/nas", "/mnt/nas2", "/mnt/nas/archive", "/srv/bind"];
    expect(mountOf("/mnt/nas/clips/a.mov", "linux", mounts)).toBe("/mnt/nas");
    expect(mountOf("/mnt/nas/archive/2025/a.mov", "linux", mounts)).toBe("/mnt/nas/archive");
    expect(mountOf("/mnt/nas2", "linux", mounts)).toBe("/mnt/nas2");
    expect(mountOf("/mnt/nas2x/a", "linux", mounts)).toBe("/mnt");
    expect(mountOf("/srv/bind/a", "linux", mounts)).toBe("/srv/bind");
    expect(mountOf("/home/u/a", "linux", mounts)).toBe("/home");
  });

  test("on the root file system, or with no table, the place itself", () => {
    expect(mountOf("/home/u/ws/a.txt", "linux", ["/", "/mnt"])).toBe("/home/u/ws/a.txt");
    expect(mountOf("/Volumes/x/a", "darwin", undefined)).toBe("/Volumes/x/a");
  });
});
