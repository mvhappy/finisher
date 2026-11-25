// The media checks' verdict store (`media/verdict-store.ts`): a key with no file is remembered as
// a miss (a look asks four sized template keys per template, #238 review O2) until a verdict is
// stored under it; a restart reads the files again.
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { makeVerdictStore } from "../src/media/verdict-store.ts";

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-verdicts-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const fileOf = (dir: string, key: string) => join(dir, `${createHash("sha256").update(key).digest("hex")}.json`);

test("a miss is remembered until a verdict is stored under its key", async () => {
  const dir = join(work, "v");
  const store = makeVerdictStore<string>(dir, 100, undefined, "test");
  expect(await store.lookup("k")).toBeUndefined();
  // A file no store of this process wrote is not read again for a remembered miss.
  mkdirSync(dir, { recursive: true });
  writeFileSync(fileOf(dir, "k"), JSON.stringify({ key: "k", verdict: "behind" }));
  expect(await store.lookup("k")).toBeUndefined();
  await store.store("k", "pass");
  expect(await store.lookup("k")).toBe("pass");
  // Another run reads the files.
  const again = makeVerdictStore<string>(dir, 100, undefined, "test");
  expect(await again.lookup("k")).toBe("pass");
  expect(await again.lookup("other")).toBeUndefined();
  await again.store("other", "refused");
  expect(await again.lookup("other")).toBe("refused");
});
