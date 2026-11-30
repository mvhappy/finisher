// Server data as the disk spells it (#870): a contained Windows worker's fin-shm compares a
// file's final path with the path it was handed exactly, so finisherd builds every worker path
// from the native real path of server data, taken once at start.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { canonicalServerData } from "../src/config.ts";

const made: string[] = [];
afterEach(() => {
  for (const d of made.splice(0)) rmSync(d, { recursive: true, force: true });
});

function scratch(): string {
  const d = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-sd-")));
  made.push(d);
  return d;
}

describe("canonicalServerData", () => {
  it("is unchanged off Windows (names there are case-sensitive)", () => {
    const real = () => {
      throw new Error("not resolved off Windows");
    };
    expect(canonicalServerData("/srv/Data", "linux", real)).toBe("/srv/Data");
    expect(canonicalServerData("/Users/u/Data", "darwin", real)).toBe("/Users/u/Data");
  });

  it("is the resolver's answer on Windows", () => {
    const seen: string[] = [];
    const got = canonicalServerData("c:\\users\\u\\finisher", "win32", (p) => (seen.push(p), "C:\\Users\\u\\Finisher"));
    expect(got).toBe("C:\\Users\\u\\Finisher");
    expect(seen).toEqual(["c:\\users\\u\\finisher"]);
  });

  it.runIf(process.platform !== "win32")("resolves a link with the native real path (the resolver Windows uses)", () => {
    const root = scratch();
    mkdirSync(join(root, "Data"));
    symlinkSync(join(root, "Data"), join(root, "via"));
    expect(canonicalServerData(join(root, "via"), "win32")).toBe(join(root, "Data"));
  });

  it.runIf(process.platform === "win32")("spells each component and the drive letter as the disk does", () => {
    const root = scratch();
    mkdirSync(join(root, "Server Data"));
    const typed = join(root, "server data");
    const lower = typed.slice(0, 1).toLowerCase() + typed.slice(1);
    expect(canonicalServerData(lower)).toBe(join(root, "Server Data"));
  });
});
