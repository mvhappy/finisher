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

const listing = (...files: string[]) => ({ contributes: { formatTemplates: files } }) as unknown as Manifest;

test("a template file in the package is read for its name", () => {
  mkdirSync(join(pack, "templates"));
  writeFileSync(join(pack, "templates", "reel.json"), JSON.stringify({ name: "reel" }));
  expect(templateNames(pack, listing("templates/reel.json"))).toEqual(["reel"]);
});

test("a linked folder on the way is refused, not read", () => {
  symlinkSync(outside, join(pack, "templates"), "dir");
  expect(() => templateNames(pack, listing("templates/reel.json"))).toThrow(/link/);
});

test("a linked pack folder is refused, not read", () => {
  const linked = join(tmp, "linked");
  symlinkSync(outside, linked, "dir");
  expect(() => templateNames(linked, listing("reel.json"))).toThrow(/link/);
});

test("a path that is not a package path is refused, not read", () => {
  for (const bad of ["../outside/reel.json", "/etc/passwd", "templates/../../outside/reel.json", "a\\b.json", ""]) {
    expect(() => templateNames(pack, listing(bad)), bad).toThrow(/package path/);
  }
});
