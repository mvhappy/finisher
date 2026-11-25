import { test } from "node:test";
import assert from "node:assert/strict";
import { shellArg } from "./run-pnpm.mjs";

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
