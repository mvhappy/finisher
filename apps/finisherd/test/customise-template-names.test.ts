// An installed pack's format template names (`templateNames`, `customise/local-packs.ts`): each
// listed file is a package path read inside the pack's folder through no link, the folders on the
// way included, as the panel files are (`plugins/ui/panel/assets.ts`). A linked `templates/`, or a
// path that leaves the package, is refused, never read.
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Manifest } from "@finisher/core-types";
import { afterEach, beforeEach, expect, test } from "vitest";
import { templateNames } from "../src/customise/local-packs.ts";

let tmp: string;
let pack: string;
let outside: string;
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-template-names-"));
  pack = join(tmp, "pack");
  outside = join(tmp, "outside");
  mkdirSync(pack);
  mkdirSync(outside);
  writeFileSync(join(outside, "reel.json"), JSON.stringify({ name: "planted" }));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

/** A folder link (a junction on Windows, which needs no privilege). */
const linkDir = (target: string, path: string) => symlinkSync(target, path, process.platform === "win32" ? "junction" : "dir");
const listing = (...files: string[]) => ({ contributes: { formatTemplates: files } }) as unknown as Manifest;

test("a template file in the package is read for its name", () => {
  mkdirSync(join(pack, "templates"));
  writeFileSync(join(pack, "templates", "reel.json"), JSON.stringify({ name: "reel" }));
  expect(templateNames(pack, listing("templates/reel.json"))).toEqual(["reel"]);
});

test("a linked folder on the way is refused, not read", () => {
  linkDir(outside, join(pack, "templates"));
  expect(() => templateNames(pack, listing("templates/reel.json"))).toThrow(/link/);
});

test("a linked pack folder is refused, not read", () => {
  const linked = join(tmp, "linked");
  linkDir(outside, linked);
  expect(() => templateNames(linked, listing("reel.json"))).toThrow(/link/);
});

test.skipIf(process.platform === "win32")("a linked template file is refused, not read", () => {
  mkdirSync(join(pack, "templates"));
  symlinkSync(join(outside, "reel.json"), join(pack, "templates", "reel.json"));
  expect(() => templateNames(pack, listing("templates/reel.json"))).toThrow(/link/);
});

test("a path spelled otherwise than its folder lists it is refused, not read", () => {
  // On a case-insensitive volume `Templates/Reel.json` opens `templates/reel.json`; it is refused
  // there as everywhere: each component must be spelled as listed.
  mkdirSync(join(pack, "templates"));
  writeFileSync(join(pack, "templates", "reel.json"), JSON.stringify({ name: "reel" }));
  expect(() => templateNames(pack, listing("Templates/Reel.json"))).toThrow(/no entry/);
});

test("a path that is not a package path is refused, not read", () => {
  for (const bad of ["../outside/reel.json", "/etc/passwd", "templates/../../outside/reel.json", "a\\b.json", ""]) {
    expect(() => templateNames(pack, listing(bad)), bad).toThrow(/package path/);
  }
});
