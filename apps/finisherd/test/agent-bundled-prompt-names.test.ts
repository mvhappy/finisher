// The shipped bundle's prompt names (8J Task 10; plugins-first-class §4.4 step 5): the host's
// bundled prompts and every prompt a bundled pack under `resources/plugins/bundled` contributes
// share no local name. This is the build-time half of `checkBundleNames` (the server's start and
// the list keep their own guards): a duplicate fails CI before it ships.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, test } from "vitest";
import { bundledPackContent } from "../src/agent/definitions/bundled-content.ts";
import { bundledPacks, refuseBundledLinks } from "../src/agent/definitions/bundled-files.ts";
import { checkBundleNames } from "../src/agent/definitions/prompts.ts";
import { BUNDLED_ROLES } from "../src/agent/roles.ts";
import { loadBundled } from "../src/agent/saved-prompts.ts";

/** The repository's bundle, whatever `FIN_BUNDLED_PLUGINS_DIR` says. */
const REPO_BUNDLE = fileURLToPath(new URL("../../../resources/plugins/bundled", import.meta.url));

const host = () => loadBundled(BUNDLED_ROLES).keys();
const prompt = (name: string) => ({ name, title: name, role: "editor", mode: "draft", template: "Do it", params: [] });

let tmp: string | undefined;
afterEach(() => {
  if (tmp !== undefined) rmSync(tmp, { recursive: true, force: true });
  tmp = undefined;
});

/** A bundled root with one pack per entry of `packs` (`id` to its prompts). */
function root(packs: Record<string, readonly string[]>): string {
  tmp = mkdtempSync(join(tmpdir(), "fin-bp-"));
  for (const [id, names] of Object.entries(packs)) {
    const dir = join(tmp, id.replace(/\W+/g, "-"));
    mkdirSync(join(dir, "prompts"), { recursive: true });
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ id, contributes: { prompts: names.map((n) => `prompts/${n}.json`) } }));
    for (const n of names) writeFileSync(join(dir, "prompts", `${n}.json`), JSON.stringify(prompt(n)));
  }
  return tmp;
}

describe("the shipped bundle's prompt names", () => {
  test("shipped_bundle_prompt_names_are_unique: the host's files and every bundled pack tracked in the repo", () => {
    // The tracked manifests are what discovery must find, none missed and none invented.
    const tracked = execFileSync("git", ["ls-files", "--", "resources/plugins/bundled/*/finisher-plugin.json"], { cwd: fileURLToPath(new URL("../../..", import.meta.url)), encoding: "utf8" })
      .split("\n")
      .filter((l) => l !== "")
      .map((l) => l.split("/")[3])
      .sort();
    expect(tracked.length).toBeGreaterThan(0);
    expect(bundledPacks(REPO_BUNDLE)).toEqual(tracked);
    expect(() => checkBundleNames(host(), bundledPackContent(REPO_BUNDLE))).not.toThrow();
  });

  test("the repository's bundle holds no symbolic link: none tracked, none on disk", () => {
    const repo = fileURLToPath(new URL("../../..", import.meta.url));
    const modes = execFileSync("git", ["ls-files", "-s", "--", "resources/plugins/bundled"], { cwd: repo, encoding: "utf8" }).split("\n").filter((l) => l !== "");
    expect(modes.length).toBeGreaterThan(0);
    expect(modes.filter((l) => l.startsWith("120000"))).toEqual([]);
    expect(() => refuseBundledLinks(REPO_BUNDLE)).not.toThrow();
  });

  test("a bundled pack that repeats a name fails the build: against the host's, or against another bundled pack's", () => {
    const [own] = [...host()];
    expect(() => checkBundleNames(host(), bundledPackContent(root({ "@a/one": [own!] })))).toThrow(new RegExp(own!));
    expect(() => checkBundleNames(host(), bundledPackContent(root({ "@a/one": ["outro"], "@a/two": ["outro"] })))).toThrow(/outro.*@a\/one:outro.*@a\/two:outro/s);
    expect(() => checkBundleNames(host(), bundledPackContent(root({ "@a/one": ["outro"], "@a/two": ["intro"] })))).not.toThrow();
  });

  test("a bundled pack's prompt that does not parse is a build error naming the file", () => {
    const dir = root({ "@a/one": ["outro"] });
    writeFileSync(join(dir, "-a-one", "prompts", "outro.json"), JSON.stringify({ name: "outro" }));
    expect(() => bundledPackContent(dir)).toThrow(/-a-one.*outro\.json/s);
  });

  test("a manifest that is not JSON is a build error naming the manifest file", () => {
    const dir = root({ "@a/one": ["outro"] });
    writeFileSync(join(dir, "-a-one", "finisher-plugin.json"), "{ not json");
    expect(() => bundledPackContent(dir)).toThrow(/-a-one.*finisher-plugin\.json.*not valid JSON/s);
  });

  test("a link out of the pack is refused, for the manifest and for a prompt file; so is a path that climbs out", () => {
    const outside = mkdtempSync(join(tmpdir(), "fin-bp-out-"));
    try {
      writeFileSync(join(outside, "prompt.json"), JSON.stringify(prompt("stolen")));
      writeFileSync(join(outside, "manifest.json"), JSON.stringify({ id: "@a/one", contributes: { prompts: ["prompts/outro.json"] } }));
      const linked = (dir: string, from: string, to: string) => {
        rmSync(join(dir, from), { force: true });
        try {
          symlinkSync(to, join(dir, from));
        } catch (e) {
          if (process.platform === "win32" && (e as NodeJS.ErrnoException).code === "EPERM") return false;
          throw e;
        }
        return true;
      };
      const a = root({ "@a/one": ["outro"] });
      if (linked(join(a, "-a-one"), "prompts/outro.json", join(outside, "prompt.json"))) expect(() => bundledPackContent(a)).toThrow(/-a-one\/prompts\/outro\.json is a symbolic link/);
      rmSync(a, { recursive: true, force: true });
      const b = root({ "@a/one": ["outro"] });
      if (linked(join(b, "-a-one"), "finisher-plugin.json", join(outside, "manifest.json"))) expect(() => bundledPackContent(b)).toThrow(/-a-one\/finisher-plugin\.json is a symbolic link/);
      // A prompt path that climbs out is refused before any join: install validation refuses it as a package path.
      const c = root({ "@a/one": ["outro"] });
      writeFileSync(join(c, "-a-one", "finisher-plugin.json"), JSON.stringify({ id: "@a/one", contributes: { prompts: ["../../../../etc/hosts"] } }));
      expect(() => bundledPackContent(c)).toThrow(/"\.\.\/\.\.\/\.\.\/\.\.\/etc\/hosts" is not a package path/);
    } finally {
      rmSync(outside, { recursive: true, force: true });
    }
  });

  test("a symbolic link anywhere in a bundled pack is refused, even one that points inside it", () => {
    const link = (target: string, at: string) => {
      try {
        symlinkSync(target, at);
        return true;
      } catch (e) {
        if (process.platform === "win32" && (e as NodeJS.ErrnoException).code === "EPERM") return false;
        throw e;
      }
    };
    const a = root({ "@a/one": ["outro"] });
    if (link(join(a, "-a-one", "prompts", "outro.json"), join(a, "-a-one", "prompts", "again.json"))) {
      expect(() => bundledPackContent(a)).toThrow(/-a-one\/prompts\/again\.json is a symbolic link/);
    }
    const b = root({ "@a/one": ["outro"] });
    writeFileSync(join(b, "-a-one", "real.json"), JSON.stringify({ id: "@a/one", contributes: { prompts: ["prompts/outro.json"] } }));
    rmSync(join(b, "-a-one", "finisher-plugin.json"));
    if (link(join(b, "-a-one", "real.json"), join(b, "-a-one", "finisher-plugin.json"))) {
      expect(() => bundledPackContent(b)).toThrow(/-a-one\/finisher-plugin\.json is a symbolic link/);
    }
    const c = root({ "@a/one": ["outro"] });
    if (link(join(c, "-a-one"), join(c, "linked-pack"))) expect(() => bundledPackContent(c)).toThrow(/linked-pack is a symbolic link/);
  });

  test("a linked bundle root is resolved, not refused: its clean packs read, a linked pack inside still fails", () => {
    const real = root({ "@a/one": ["outro"] });
    const holder = mkdtempSync(join(tmpdir(), "fin-bp-root-"));
    try {
      try {
        symlinkSync(real, join(holder, "bundle"));
      } catch (e) {
        if (process.platform === "win32" && (e as NodeJS.ErrnoException).code === "EPERM") return;
        throw e;
      }
      expect(bundledPacks(join(holder, "bundle"))).toEqual(["-a-one"]);
      expect(bundledPackContent(join(holder, "bundle")).prompts().map((p) => p.id)).toEqual(["@a/one:outro"]);
      symlinkSync(join(real, "-a-one"), join(real, "linked-pack"));
      expect(() => bundledPackContent(join(holder, "bundle"))).toThrow(/linked-pack is a symbolic link/);
    } finally {
      rmSync(holder, { recursive: true, force: true });
    }
  });
});
