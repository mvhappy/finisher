import { test } from "node:test";
import assert from "node:assert/strict";
import { appendFileSync, chmodSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { assemble } from "./bundle-native-plugins.mjs";
import { checkArtifact } from "./check-bundled-native.mjs";

const P = "linux-x64";
const manifest = {
  manifestVersion: 1,
  id: "@finisher/speech",
  version: "0.1.0",
  kind: "code",
  platforms: ["darwin-arm64", "linux-x64"],
  runtime: { type: "native", exec: { "darwin-arm64": "bin/darwin-arm64/fin-analyze", "linux-x64": "bin/linux-x64/fin-analyze" } },
};

/** A repository root with two bundled packages and an assembled folder for `P`. */
function repo() {
  const root = fixtureRoot({
    "resources/plugins/bundled/speech/finisher-plugin.json": JSON.stringify(manifest, null, 2),
    "resources/plugins/bundled/speech/cards/a.md": "card\n",
    "resources/plugins/bundled/pack/finisher-plugin.json": JSON.stringify({ id: "@finisher/pack", version: "1.0.0", kind: "content" }),
    "exec/fin-analyze": "#!/bin/sh\nexit 0\n",
  });
  const out = join(root, "assembled");
  assemble({ bundled: join(root, "resources/plugins/bundled"), out, exec: join(root, "exec/fin-analyze"), platform: P });
  return { root, out };
}
const gate = (root, args, env = {}) => {
  const saved = process.env.FIN_BUNDLED_NATIVE_DIR;
  delete process.env.FIN_BUNDLED_NATIVE_DIR;
  Object.assign(process.env, env);
  try {
    return runGate("./check-bundled-native.mjs", ["--root", root, "--platform", P, ...args]);
  } finally {
    delete process.env.FIN_BUNDLED_NATIVE_DIR;
    if (saved !== undefined) process.env.FIN_BUNDLED_NATIVE_DIR = saved;
  }
};

test("release_build_refuses_without_native_dir", () => {
  const { root } = repo();
  const r = gate(root, []);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /BUNDLED_NATIVE: no assembled folder: set FIN_BUNDLED_NATIVE_DIR/);
  assert.match(gate(root, ["--native-dir", join(root, "nowhere")]).out, /is not a folder/);
});

test("an assembled folder passes, by flag or by FIN_BUNDLED_NATIVE_DIR", () => {
  const { root, out } = repo();
  assert.equal(gate(root, ["--native-dir", out]).code, 0, gate(root, ["--native-dir", out]).out);
  const r = gate(root, [], { FIN_BUNDLED_NATIVE_DIR: out });
  assert.equal(r.code, 0, r.out);
});

test("a changed, extra or missing file, an unnarrowed manifest or a missing executable fails", () => {
  const cases = [
    [(out) => appendFileSync(join(out, "speech/cards/a.md"), "x"), /cards\/a.md differs/],
    [(out) => writeFileSync(join(out, "speech/cards/b.md"), "x"), /cards\/b.md is not part of the package/],
    [(out) => (mkdirSync(join(out, "speech/dist")), writeFileSync(join(out, "speech/dist/x.js"), "x")), /dist\/x.js is not part of the package/],
    [(out) => rmSync(join(out, "speech/cards/a.md")), /cards\/a.md is missing/],
    [(out) => writeFileSync(join(out, "speech/finisher-plugin.json"), JSON.stringify(manifest, null, 2)), /is not the repository's narrowed to linux-x64/],
    [(out) => rmSync(join(out, "speech/bin/linux-x64/fin-analyze")), /no executable at bin\/linux-x64\/fin-analyze/],
    [(out) => rmSync(join(out, "pack"), { recursive: true }), /pack: missing/],
    [(out) => (mkdirSync(join(out, "other")), writeFileSync(join(out, "other/finisher-plugin.json"), "{}")), /other: not a package of the repository/],
  ];
  if (process.platform !== "win32") cases.push([(out) => chmodSync(join(out, "speech/bin/linux-x64/fin-analyze"), 0o644), /is not executable/]);
  for (const [spoil, why] of cases) {
    const { root, out } = repo();
    spoil(out);
    const r = gate(root, ["--native-dir", out]);
    assert.equal(r.code, 1, `${why}: ${r.out}`);
    assert.match(r.out, why);
  }
});

test("a fin-node artifact must carry the verified marker", () => {
  const { root } = repo();
  const dir = join(root, "bin");
  mkdirSync(dir);
  const art = (name, text) => (writeFileSync(join(dir, name), Buffer.concat([Buffer.from([0, 1, 2]), Buffer.from(text), Buffer.from([0])])), join(dir, name));
  assert.equal(gate(root, ["--artifact", art("ok.node", "finisher-bundled-executables=verified")]).code, 0);
  const dev = gate(root, ["--artifact", art("dev.node", "finisher-bundled-executables=unverified")]);
  assert.equal(dev.code, 1);
  assert.match(dev.out, /built without FIN_BUNDLED_NATIVE_DIR/);
  assert.match(gate(root, ["--artifact", art("none.node", "nothing here")]).out, /carries no bundled-executables marker/);
  assert.match(gate(root, ["--artifact", join(dir, "absent.node")]).out, /does not exist/);
  assert.deepEqual(checkArtifact(Buffer.from("finisher-bundled-executables=verified"), "x"), []);
});
