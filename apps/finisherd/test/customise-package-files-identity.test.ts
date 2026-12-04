// A package file's identity (`customise/package-files.ts`) is `dev:ino` read as bigints: a volume
// that reports no file id (inode 0) refuses, since two files there could not be told apart.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const noId = vi.hoisted(() => ({ on: false }));
vi.mock("node:fs", async (importOriginal) => {
  const fs = await importOriginal<typeof import("node:fs")>();
  const blank = <T extends object>(st: T): T => (noId.on ? Object.assign(Object.create(Object.getPrototypeOf(st) as object) as T, st, { ino: typeof (st as { ino: unknown }).ino === "bigint" ? 0n : 0 }) : st);
  return { ...fs, lstatSync: ((...a: Parameters<typeof fs.lstatSync>) => blank(fs.lstatSync(...a) as object)) as typeof fs.lstatSync, fstatSync: ((...a: Parameters<typeof fs.fstatSync>) => blank(fs.fstatSync(...a) as object)) as typeof fs.fstatSync };
});

const { readPackageFile } = await import("../src/customise/package-files.ts");

let tmp: string;
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-package-id-"));
  mkdirSync(join(tmp, "templates"));
  writeFileSync(join(tmp, "templates", "reel.json"), "{}");
});
afterEach(() => {
  noId.on = false;
  rmSync(tmp, { recursive: true, force: true });
});

test("a file with an identity is read", () => {
  expect(readPackageFile(tmp, "templates/reel.json").toString()).toBe("{}");
});

test("a volume with no file id refuses: two files could not be told apart", () => {
  noId.on = true;
  expect(() => readPackageFile(tmp, "templates/reel.json")).toThrow(/no file identity/);
});
