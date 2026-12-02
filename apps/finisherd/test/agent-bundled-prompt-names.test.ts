// The shipped bundle's prompt names (8J Task 10; plugins-first-class §4.4 step 5): the host's
// bundled prompts and every prompt a bundled pack under `resources/plugins/bundled` contributes
// share no local name. This is the build-time half of `checkBundleNames` (the server's start and
// the list keep their own guards): a duplicate fails CI before it ships.
import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { bundledPackContent } from "../src/agent/definitions/bundled-content.ts";
import { checkBundleNames } from "../src/agent/definitions/prompts.ts";
import { BUNDLED_ROLES } from "../src/agent/roles.ts";
import { loadBundled } from "../src/agent/saved-prompts.ts";
import { defaultBundledRoot } from "../src/plugins/bundled.ts";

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
  test("shipped_bundle_prompt_names_are_unique: the host's files and every bundled pack in the repo", () => {
    const shipped = defaultBundledRoot();
    expect(readdirSync(shipped).length).toBeGreaterThan(0);
    expect(() => checkBundleNames(host(), bundledPackContent(shipped))).not.toThrow();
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
});
