// `treeHashOf` (`plugins/host/tree-hash.ts`, #980 review) against the plugin store's own tree hash
// (`fin_registry::package::tree_hash`, the native test hook): the same hash on a tree with nested
// folders, an executable, names that sort differently by UTF-16 and by UTF-8, and an empty folder;
// no hash for a tree with a symbolic link, a missing root, or after any byte or mode changes.
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { testHooks } from "@finisher/fin-node";
import { afterEach, beforeEach, expect, test } from "vitest";
import { treeHashOf, treeOf } from "../src/plugins/host/tree-hash.ts";

let root: string;
beforeEach(() => {
  root = join(realpathSync(mkdtempSync(join(tmpdir(), "plugins-tree-hash-"))), "pkg");
  mkdirSync(join(root, "lib", "deep"), { recursive: true });
  mkdirSync(join(root, "empty"));
  writeFileSync(join(root, "finisher-plugin.json"), '{"id":"@x/p"}');
  writeFileSync(join(root, "lib", "index.js"), "export {};\n");
  writeFileSync(join(root, "lib", "deep", "a.txt"), "a");
  // U+FF5A sorts before U+1F600 by UTF-16 units but after it by UTF-8 bytes.
  writeFileSync(join(root, "lib", "\u{ff5a}.txt"), "z");
  writeFileSync(join(root, "lib", "\u{1f600}.txt"), "e");
  writeFileSync(join(root, "run.sh"), "#!/bin/sh\n");
  chmodSync(join(root, "run.sh"), 0o755);
});
afterEach(() => rmSync(join(root, ".."), { recursive: true, force: true }));

const native = () => testHooks!.treeHash(root);

test("tree_hash_matches_the_store: the native hash, and it follows every byte and mode", async () => {
  expect(await treeHashOf(root)).toBe(native());
  const before = await treeHashOf(root);
  writeFileSync(join(root, "lib", "deep", "a.txt"), "b");
  expect(await treeHashOf(root)).toBe(native());
  expect(await treeHashOf(root)).not.toBe(before);
  chmodSync(join(root, "lib", "index.js"), 0o755);
  expect(await treeHashOf(root)).toBe(native());
});

test("tree_hash_refuses_a_symlink_or_a_missing_root", async () => {
  symlinkSync("index.js", join(root, "lib", "link.js"));
  expect(await treeHashOf(root)).toBeUndefined();
  expect(await treeHashOf(join(root, "nope"))).toBeUndefined();
});

test("tree_keeps_the_hashed_bytes_of_one_file: the kept file's bytes are the ones the hash covers", async () => {
  const t = await treeOf(root, "finisher-plugin.json");
  expect(t?.hash).toBe(native());
  expect(t?.kept?.toString("utf8")).toBe('{"id":"@x/p"}');
  expect((await treeOf(root, "lib/index.js"))?.kept?.toString("utf8")).toBe("export {};\n");
  expect((await treeOf(root, "missing.json"))?.kept).toBeUndefined();
});
