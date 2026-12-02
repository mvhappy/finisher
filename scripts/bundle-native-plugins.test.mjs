import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { assemble, checkPromptNames, narrow, platformOf } from "./bundle-native-plugins.mjs";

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

test("the repository's own bundle and the host's prompts share no name", () => {
  assert.doesNotThrow(() => checkPromptNames(join(import.meta.dirname, "..", "resources", "plugins", "bundled")));
});
