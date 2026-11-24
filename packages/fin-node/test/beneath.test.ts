// `createBeneath` / `mkdirBeneath`'s `expect` (#620 review): a root identity that is not two
// unsigned 64-bit integers is the promise's rejection (`INVALID_REQUEST`), never a synchronous
// throw from the call, and nothing is made.
import { existsSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";

import { createBeneath, mkdirBeneath } from "../index.js";

let root: string;
beforeEach(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "fin-beneath-")));
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

test("a bad root identity rejects the promise", async () => {
  for (const expect_ of [{ dev: -1n, ino: 0n }, { dev: 0n, ino: 2n ** 64n }]) {
    let made: Promise<unknown> | undefined;
    expect(() => (made = mkdirBeneath(root, join(root, "d"), expect_))).not.toThrow();
    await expect(made).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    let created: Promise<unknown> | undefined;
    expect(() => (created = createBeneath(root, join(root, "f"), Buffer.from("x"), expect_))).not.toThrow();
    await expect(created).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  }
  expect(existsSync(join(root, "d")) || existsSync(join(root, "f"))).toBe(false);
});
