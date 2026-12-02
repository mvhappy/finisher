import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { assemble, checkBundleNames, narrow, platformOf } from "./bundle-native-plugins.mjs";

const P = "linux-x64";
const nativeManifest = {
  manifestVersion: 1,
  id: "@finisher/speech",
  version: "0.1.0",
  kind: "code",
  platforms: ["darwin-arm64", "linux-x64", "win32-x64"],
  runtime: { type: "native", exec: { "darwin-arm64": "bin/darwin-arm64/fin-analyze", "linux-x64": "bin/linux-x64/fin-analyze", "win32-x64": "bin/win32-x64/fin-analyze.exe" } },
};
export const fixtureRepo = (manifest = nativeManifest) =>
  fixtureRoot({
    "bundled/speech/finisher-plugin.json": JSON.stringify(manifest, null, 2),
    "bundled/speech/cards/a.md": "card\n",
    "bundled/pack/finisher-plugin.json": JSON.stringify({ id: "@finisher/pack", version: "1.0.0", kind: "content" }),
    "bundled/pack/styles/x.json": "{}",
    "exec/fin-analyze": "#!/bin/sh\nexit 0\n",
  });

test("platform names follow the manifests'", () => {
  assert.equal(platformOf("linux", "x64"), "linux-x64");
  assert.equal(platformOf("darwin", "arm64"), "darwin-arm64");
  assert.equal(platformOf("win32", "x64"), "win32-x64");
  assert.equal(platformOf("aix", "ppc64"), undefined);
});

test("assembles every package, the native one narrowed with its executable", () => {
  const root = fixtureRepo();
  const out = join(root, "assembled");
  assert.deepEqual(assemble({ bundled: join(root, "bundled"), out, exec: join(root, "exec/fin-analyze"), platform: P }), ["pack", "speech"]);
  const m = JSON.parse(readFileSync(join(out, "speech/finisher-plugin.json"), "utf8"));
  assert.deepEqual([m.platforms, m.runtime], [[P], { type: "native", exec: { [P]: "bin/linux-x64/fin-analyze" } }]);
  assert.equal(readFileSync(join(out, "speech/bin/linux-x64/fin-analyze"), "utf8"), "#!/bin/sh\nexit 0\n");
  if (process.platform !== "win32") assert.notEqual(statSync(join(out, "speech/bin/linux-x64/fin-analyze")).mode & 0o100, 0);
  assert.equal(readFileSync(join(out, "speech/cards/a.md"), "utf8"), "card\n");
  assert.equal(readFileSync(join(out, "pack/finisher-plugin.json"), "utf8"), readFileSync(join(root, "bundled/pack/finisher-plugin.json"), "utf8"));
  assert.equal(existsSync(join(out, "pack/bin")), false);
});

test("refuses a folder that is not empty, a missing executable and an unlisted platform", () => {
  const root = fixtureRepo();
  const bundled = join(root, "bundled");
  const exec = join(root, "exec/fin-analyze");
  assert.throws(() => assemble({ bundled, out: join(root, "bundled"), exec, platform: P }), /not empty/);
  assert.throws(() => assemble({ bundled, out: join(root, "a"), exec: join(root, "nope"), platform: P }), /no fin-analyze/);
  assert.throws(() => assemble({ bundled, out: join(root, "b"), exec, platform: "linux-arm64" }), /does not list linux-arm64/);
  assert.throws(() => narrow({ ...nativeManifest, runtime: { type: "native", exec: { [P]: "bin/linux-x64/other" } } }, "darwin-arm64"), /does not list/);
});

test("a native package names fin-analyze only", () => {
  const root = fixtureRepo({ ...nativeManifest, runtime: { type: "native", exec: { ...nativeManifest.runtime.exec, [P]: "bin/linux-x64/other" } } });
  assert.throws(() => assemble({ bundled: join(root, "bundled"), out: join(root, "o"), exec: join(root, "exec/fin-analyze"), platform: P }), /is fin-analyze/);
});

// 8J Task 10: the assembly refuses a bundle in which two prompts share a local name.
const promptPack = (id, names) => ({
  [`bundled/${id}/finisher-plugin.json`]: JSON.stringify({ id: `@finisher/${id}`, version: "1.0.0", kind: "content", contributes: { prompts: names.map((n) => `prompts/${n}.json`) } }),
  ...Object.fromEntries(names.map((n) => [`bundled/${id}/prompts/${n}.json`, JSON.stringify({ name: n })])),
});

test("the assembly refuses a prompt name that two bundled packs share, or a pack and the host", () => {
  const out = (root) => join(root, "out");
  const twice = fixtureRoot({ ...promptPack("one", ["outro"]), ...promptPack("two", ["outro"]), "host/make-shorts.json": "{}" });
  assert.throws(() => assemble({ bundled: join(twice, "bundled"), out: out(twice), platform: P, hostPrompts: join(twice, "host") }), /outro.*@finisher\/one:outro.*@finisher\/two:outro/s);
  assert.equal(existsSync(out(twice)), false, "nothing is copied before the check");
  const onHost = fixtureRoot({ ...promptPack("one", ["make-shorts"]), "host/make-shorts.json": "{}" });
  assert.throws(() => assemble({ bundled: join(onHost, "bundled"), out: out(onHost), platform: P, hostPrompts: join(onHost, "host") }), /make-shorts/);
  const fine = fixtureRoot({ ...promptPack("one", ["outro"]), ...promptPack("two", ["intro"]), "host/make-shorts.json": "{}" });
  assert.deepEqual(assemble({ bundled: join(fine, "bundled"), out: out(fine), platform: P, hostPrompts: join(fine, "host") }), ["one", "two"]);
});

// 8J Task 9: and two roles (the host's files under `agent/roles`, a pack's `contributes.roles`).
const rolePack = (id, names) => ({
  [`bundled/${id}/finisher-plugin.json`]: JSON.stringify({ id: `@finisher/${id}`, version: "1.0.0", kind: "content", contributes: { roles: names.map((n) => `roles/${n}.json`) } }),
  ...Object.fromEntries(names.map((n) => [`bundled/${id}/roles/${n}.json`, JSON.stringify({ name: n })])),
});

test("the assembly refuses a role name that two bundled packs share, or a pack and the host", () => {
  const out = (root) => join(root, "out");
  const opts = (root) => ({ bundled: join(root, "bundled"), out: out(root), platform: P, hostPrompts: join(root, "none"), hostRoles: join(root, "roles") });
  const twice = fixtureRoot({ ...rolePack("one", ["scout"]), ...rolePack("two", ["scout"]), "roles/editor.json": "{}" });
  assert.throws(() => assemble(opts(twice)), /role scout .*@finisher\/one:scout.*@finisher\/two:scout/s);
  assert.equal(existsSync(out(twice)), false, "nothing is copied before the check");
  const onHost = fixtureRoot({ ...rolePack("one", ["editor"]), "roles/editor.json": "{}" });
  assert.throws(() => assemble(opts(onHost)), /role editor .*host:editor.*@finisher\/one:editor/s);
  // A role and a prompt may share a name: each kind has its own names.
  const kinds = fixtureRoot({ ...rolePack("one", ["scout"]), ...promptPack("two", ["scout"]), "roles/editor.json": "{}" });
  assert.deepEqual(assemble(opts(kinds)), ["one", "two"]);
});

test("the assembly refuses a listed path the package validator refuses, a non-string entry and a missing file", () => {
  const out = (root) => join(root, "out");
  const opts = (root) => ({ bundled: join(root, "bundled"), out: out(root), platform: P, hostPrompts: join(root, "none"), hostRoles: join(root, "none") });
  const listing = (roles, files = {}) =>
    fixtureRoot({ "bundled/one/finisher-plugin.json": JSON.stringify({ id: "@finisher/one", version: "1.0.0", kind: "content", contributes: { roles } }), "bundled/one/scout.json": JSON.stringify({ name: "scout" }), "bundled/one/nested/x.json": "{}", ...files });
  // `nested/../scout.json` names a file inside the pack once joined, but install validation refuses the path itself.
  for (const bad of ["nested/../scout.json", "./scout.json", "/scout.json", "nested//scout.json", "nested\\scout.json", "C:/scout.json"]) {
    const root = listing([bad]);
    assert.throws(() => assemble(opts(root)), /is not a package path/, bad);
    assert.equal(existsSync(out(root)), false, bad);
  }
  assert.throws(() => assemble(opts(listing([7]))), /is not a package path/);
  assert.throws(() => assemble(opts(listing(["missing.json"]))), /one: missing\.json cannot be read/);
  assert.deepEqual(assemble(opts(listing(["scout.json"]))), ["one"]);
});

// 8J Task 11: and two skills (the host's topic files under `agent/skills`, a pack's `contributes.skills`).
const skillFile = (slug) => `---\nslug: ${slug}\ntitle: T\nsummary: S\nversion: 1\n---\n\nText.\n`;
const skillPack = (id, slugs) => ({
  [`bundled/${id}/finisher-plugin.json`]: JSON.stringify({ id: `@finisher/${id}`, version: "1.0.0", kind: "content", contributes: { skills: slugs.map((n) => `skills/${n}.md`) } }),
  ...Object.fromEntries(slugs.map((n) => [`bundled/${id}/skills/${n}.md`, skillFile(n)])),
});

test("the assembly refuses a skill slug that two bundled packs share, or a pack and a host topic", () => {
  const out = (root) => join(root, "out");
  const opts = (root) => ({ bundled: join(root, "bundled"), out: out(root), platform: P, hostPrompts: join(root, "none"), hostRoles: join(root, "none"), hostTopics: join(root, "topics") });
  const twice = fixtureRoot({ ...skillPack("one", ["app-notes"]), ...skillPack("two", ["app-notes"]), "topics/timeline-basics.md": skillFile("timeline-basics") });
  assert.throws(() => assemble(opts(twice)), /skill app-notes .*@finisher\/one:app-notes.*@finisher\/two:app-notes/s);
  assert.equal(existsSync(out(twice)), false, "nothing is copied before the check");
  const onHost = fixtureRoot({ ...skillPack("one", ["timeline-basics"]), "topics/timeline-basics.md": skillFile("timeline-basics") });
  assert.throws(() => assemble(opts(onHost)), /skill timeline-basics .*host:timeline-basics.*@finisher\/one:timeline-basics/s);
  const noSlug = fixtureRoot({ ...skillPack("one", ["x"]), "bundled/one/skills/x.md": "no front matter\n" });
  assert.throws(() => assemble(opts(noSlug)), /one: skills\/x\.md names no skill/);
  const fine = fixtureRoot({ ...skillPack("one", ["app-notes"]), ...skillPack("two", ["more-notes"]), "topics/timeline-basics.md": skillFile("timeline-basics") });
  assert.deepEqual(assemble(opts(fine)), ["one", "two"]);
});

test("the repository's own bundle and the host's prompts, roles and topics share no name", () => {
  assert.doesNotThrow(() => checkBundleNames(join(import.meta.dirname, "..", "resources", "plugins", "bundled")));
});

test("the assembly refuses a symbolic link in a bundled package, before any copy or rewrite", () => {
  const out = (root) => join(root, "out");
  const exec = (root) => join(root, "exec/fin-analyze");
  // A prompt that is a link, even to a file inside its own pack.
  const prompt = fixtureRoot({ ...promptPack("one", ["outro"]), "bundled/one/prompts/real.json": JSON.stringify({ name: "real" }) });
  symlinkSync(join(prompt, "bundled/one/prompts/real.json"), join(prompt, "bundled/one/prompts/link.json"));
  assert.throws(() => assemble({ bundled: join(prompt, "bundled"), out: out(prompt), platform: P, hostPrompts: join(prompt, "none") }), /one\/prompts\/link\.json is a symbolic link/);
  assert.equal(existsSync(out(prompt)), false);
  // A native pack's manifest that is a link: refused, and the file it points at stays as it was.
  const native = fixtureRepo();
  const real = join(native, "elsewhere.json");
  const text = JSON.stringify(nativeManifest, null, 2);
  writeFileSync(real, text);
  rmSync(join(native, "bundled/speech/finisher-plugin.json"));
  symlinkSync(real, join(native, "bundled/speech/finisher-plugin.json"));
  assert.throws(() => assemble({ bundled: join(native, "bundled"), out: out(native), exec: exec(native), platform: P }), /speech\/finisher-plugin\.json is a symbolic link/);
  assert.equal(readFileSync(real, "utf8"), text);
  assert.equal(existsSync(out(native)), false);
  // A pack folder that is a link.
  const folder = fixtureRoot({ ...promptPack("one", ["outro"]) });
  symlinkSync(join(folder, "bundled/one"), join(folder, "bundled/two"));
  assert.throws(() => assemble({ bundled: join(folder, "bundled"), out: out(folder), platform: P, hostPrompts: join(folder, "none") }), /two is a symbolic link/);
});

test("a linked bundle root is resolved, not refused: clean packs assemble, a linked pack inside still fails", () => {
  const real = fixtureRoot({ ...promptPack("one", ["outro"]) });
  const holder = fixtureRoot({});
  const root = join(holder, "bundled-link");
  symlinkSync(join(real, "bundled"), root);
  assert.deepEqual(assemble({ bundled: root, out: join(holder, "out"), platform: P, hostPrompts: join(holder, "none") }), ["one"]);
  assert.equal(readFileSync(join(holder, "out/one/prompts/outro.json"), "utf8"), JSON.stringify({ name: "outro" }));
  const bad = fixtureRoot({ ...promptPack("one", ["outro"]) });
  symlinkSync(join(bad, "bundled/one"), join(bad, "bundled/two"));
  const badRoot = join(holder, "bad-link");
  symlinkSync(join(bad, "bundled"), badRoot);
  assert.throws(() => assemble({ bundled: badRoot, out: join(holder, "out2"), platform: P, hostPrompts: join(holder, "none") }), /two is a symbolic link/);
});
