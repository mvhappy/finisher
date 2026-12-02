// The media checks' verdict store (`media/verdict-store.ts`): a key with no file is remembered as
// a miss (a look asks four sized template keys per template, #238 review O2) until a verdict is
// stored under it; a restart reads the files again.
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, expect, test, vi } from "vitest";
import { makeVerdictStore } from "../src/media/verdict-store.ts";

/** What a store's file write waits for first: a test that races a read against it sets it (#994). */
let writeHeld: Promise<void> = Promise.resolve();
vi.mock("node:fs/promises", async (orig) => {
  const m = await orig<typeof import("node:fs/promises")>();
  const writeFile = (async (...a: Parameters<typeof m.writeFile>) => {
    await writeHeld;
    return m.writeFile(...a);
  }) as typeof m.writeFile;
  return { ...m, default: { ...m, writeFile }, writeFile };
});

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

test("a miss read while a store of its key runs is not remembered (#238 review F4)", async () => {
  const dir = join(work, "race");
  const store = makeVerdictStore<string>(dir, 100_000, undefined, "test");
  // The lookup's read starts before the store's write lands, and ends (ENOENT) after the store began:
  // the store's write waits for that read to end, which a loaded thread pool may otherwise delay
  // past the write (#994).
  const looked = store.lookup("k");
  writeHeld = looked.then(() => undefined);
  const stored = store.store("k", "pass");
  expect(await looked).toBeUndefined();
  await stored;
  writeHeld = Promise.resolve();
  // Past the memory's bound (4096 verdicts) the key is read from its file again, not taken for a miss.
  for (let i = 0; i < 4100; i++) await store.store(`other-${i}`, "x");
  expect(await store.lookup("k")).toBe("pass");
}, 60_000);
