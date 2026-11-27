import { test } from "node:test";
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { loaderUsers, violations } from "./check-runtime-libs.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

/** A fake metadata document where `app` depends on nothing (no loader crates). */
function noLoaders(root) {
  const meta = join(root, "meta.json");
  writeFileSync(meta, JSON.stringify({ workspace_members: ["app"], packages: [{ id: "app", name: "app", version: "0.0.0" }], resolve: { nodes: [{ id: "app", deps: [] }] } }));
  return meta;
}

test("an unlisted dlopen is one failure", () => {
  const root = fixtureRoot({
      "third_party/runtime.json": JSON.stringify({ libraries: [{ name: "libva.so.2", provider: "driver", license: "MIT", note: "" }] }),
      "crates/x/src/lib.rs": 'fn a() { unsafe { dlopen(c"libfoo.so".as_ptr(), 0) }; }\nfn b() { unsafe { libloading::Library::new("libva.so.2") }; }\n',
  });
  const r = runGate("./check-runtime-libs.mjs", ["--root", root, "--metadata", noLoaders(root)]);
  assert.equal(r.code, 1);
  assert.equal(r.out.trim().split("\n").length, 1, r.out);
  assert.match(r.out, /RUNTIME_LIB_UNLISTED: crates\/x\/src\/lib\.rs:1: loads "libfoo\.so"/);
});

test("listed names, comments and other files pass; a non-literal name and LoadLibraryW are checked", () => {
  const names = ["d3dcompiler_47.dll"];
  assert.deepEqual(violations("a.rs", '// dlopen("libfoo.so")\n/* LoadLibraryW("x.dll") */\nlet s = "dlopen(";\n', names), []);
  assert.deepEqual(violations("a.ts", 'process.dlopen(module, "d3dcompiler_47.dll");\n', names), []);
  assert.equal(violations("a.ts", 'process.dlopen(mod, "evil.node");\n', names).length, 1);
  assert.equal(violations("a.rs", "LoadLibraryW(w!(\"evil.dll\"));\n", names).length, 1);
  assert.match(violations("a.rs", "Library::new(path)\n", names)[0], /not a string literal/);
});

test("an empty list with no loads passes", () => {
  const root = fixtureRoot({ "third_party/runtime.json": '{"libraries":[]}', "src/a.ts": "export const x = 1;\n" });
  const r = runGate("./check-runtime-libs.mjs", ["--root", root, "--metadata", noLoaders(root)]);
  assert.equal(r.code, 0, r.out);
});

test("aliased libloading imports and Library::open are checked", () => {
  const src = 'use libloading::{Library as Lib, Symbol};\nfn a() { unsafe { Lib::new("x.so") }; }\nfn b() { let l = libloading::os::unix::Library::open(Some("y.so"), 0); }\n';
  const out = violations("a.rs", src, ["y.so"]);
  assert.equal(out.length, 1, out.join("\n"));
  assert.match(out[0], /a\.rs:2: loads "x\.so"/);
});

test("a shipped crate that depends on a loader crate must be listed", () => {
  const id = (n) => `${n}@1`;
  const doc = {
    workspace_members: [id("app")],
    packages: ["app", "napi-sys", "libloading", "dev-tool"].map((n) => ({ id: id(n), name: n, version: "1.0.0" })),
    resolve: {
      nodes: [
        { id: id("app"), deps: [{ pkg: id("napi-sys"), dep_kinds: [{ kind: null }] }, { pkg: id("dev-tool"), dep_kinds: [{ kind: "dev" }] }] },
        { id: id("napi-sys"), deps: [{ pkg: id("libloading"), dep_kinds: [{ kind: null }] }] },
        { id: id("dev-tool"), deps: [{ pkg: id("libloading"), dep_kinds: [{ kind: null }] }] },
        { id: id("libloading"), deps: [] },
      ],
    },
  };
  assert.deepEqual(loaderUsers(doc, []).map((v) => v.split(" ")[1]), ["napi-sys"]);
  assert.deepEqual(loaderUsers(doc, ["napi-sys"]), []);
});

test("ort_init_from_only_in_sdk_and_analyze: ONNX Runtime is loaded by path through the SDK's onnx module or fin-analyze only (8C Task 1)", () => {
  const src = "fn a(lib: &str) { ort::init_from(lib).unwrap().commit(); }\n";
  assert.deepEqual(violations("crates/fin-plugin-sdk/src/onnx.rs", src, []), []);
  assert.deepEqual(violations("crates/fin-analyze/src/onnx_sessions.rs", src, []), []);
  const out = violations("crates/fin-node/src/models/mod.rs", src, []);
  assert.equal(out.length, 1, out.join("\n"));
  assert.match(out[0], /RUNTIME_LIB_ORT: crates\/fin-node\/src\/models\/mod\.rs:1: loads ONNX Runtime/);
  assert.equal(violations("crates/fin-plugin-sdk/src/lib.rs", "use ort::init_from as go;\nfn a(l: &str) { go(l); }\n", []).length, 1);
  assert.deepEqual(violations("crates/x/src/lib.rs", "// ort::init_from(lib)\nlet s = \"init_from(\";\n", []), []);
});

test("ort_path_load_only_in_sdk_onnx: the SDK's onnx module may map the library the context names by path, nowhere else (8C Task 11)", () => {
  const src = "fn a(p: &Path) { unsafe { Library::open(Some(p), 2) }; unsafe { Library::load_with_flags(p, 8) }; }\n";
  assert.deepEqual(violations("crates/fin-plugin-sdk/src/onnx/library.rs", src, []), []);
  for (const where of ["crates/fin-analyze/src/main.rs", "crates/fin-plugin-sdk/src/roots.rs", "crates/fin-plugin-sdk/src/onnx.rs", "crates/fin-plugin-sdk/src/onnx/mod.rs"]) {
    const out = violations(where, src, []);
    assert.equal(out.length, 2, `${where}: ${out.join("\n")}`);
    assert.ok(out.every((o) => o.startsWith("RUNTIME_LIB_UNLISTED")), out.join("\n"));
  }
  // A literal name is still checked against the list there.
  assert.match(violations("crates/fin-plugin-sdk/src/onnx/library.rs", 'fn a() { Library::new("libfoo.so"); }\n', []).join("\n"), /libfoo\.so/);
});
