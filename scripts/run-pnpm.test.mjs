import { test } from "node:test";
import assert from "node:assert/strict";
import { cmdLine, shellArg } from "./run-pnpm.mjs";

test("a plain argument is left as it is; one with a space or a shell character is quoted (#738)", () => {
  assert.equal(shellArg("--release"), "--release");
  assert.equal(shellArg("C:\\Users\\a b\\Cargo.toml"), '"C:\\Users\\a b\\Cargo.toml"');
  assert.equal(shellArg("x&y"), '"x&y"');
  assert.equal(shellArg(""), '""');
});

test("quotes inside are doubled and backslashes before a quote kept (#738)", () => {
  assert.equal(shellArg('say "hi"'), '"say ""hi"""');
  assert.equal(shellArg('a\\"b'), '"a\\\\""b"');
  // A trailing backslash would otherwise escape the closing quote.
  assert.equal(shellArg("C:\\a b\\"), '"C:\\a b\\\\"');
});

test("a .cmd tool runs as one quoted line through the shell on Windows only (#764)", () => {
  const opts = { cwd: "/w", encoding: "utf8" };
  assert.deepEqual(cmdLine("pnpm", ["pack", "--dry-run"], opts, "linux"), ["pnpm", ["pack", "--dry-run"], opts]);
  assert.deepEqual(cmdLine("pnpm", ["-C", "C:\\a b", "x&y"], opts, "win32"), ['pnpm -C "C:\\a b" "x&y"', [], { ...opts, shell: true }]);
  assert.deepEqual(cmdLine("npm", [], {}, "win32"), ["npm", [], { shell: true }]);
});
