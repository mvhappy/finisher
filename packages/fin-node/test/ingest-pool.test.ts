// The remote-ingest chunk's one-call-at-a-time rule under a one-thread libuv pool (plan
// 2026-11-28-remote-ingest Task 2, re-review 3 item 5): a second push while the first holds the
// only pool thread is refused on the JS thread at once, with no pool task, so it never waits for
// the first. UV_THREADPOOL_SIZE is read once per process: the check runs in a child.
import { spawnSync } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { afterEach, beforeEach, expect, test } from "vitest";

const url = (file: string) => JSON.stringify(pathToFileURL(join(import.meta.dirname, "..", file)).href);

let dir: string;
beforeEach(() => {
  dir = realpathSync(mkdtempSync(join(tmpdir(), "fin-ingest-pool-")));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

test("a busy push is refused at once with the only pool thread held", () => {
  const script = `
    const { blake3Hex, ingestOpen, ingestWrite } = await import(${url("index.js")});
    const { native } = await import(${url("native.js")});
    const ingestPushGateForTest = (closed) => native.ingestPushGateForTest(closed);
    const bytes = Buffer.alloc(2 << 20);
    bytes.write("000000186674797069736f6d0000020069736f6d69736f32", "hex");
    await ingestOpen(process.env.INGEST_DIR, "pool1", bytes.length);
    const w = await ingestWrite("pool1", 0, bytes.length, "blake3:" + blake3Hex(bytes));
    ingestPushGateForTest(true);
    const started = Date.now();
    const first = w.push(bytes.subarray(0, 1 << 20));
    let code;
    try {
      await w.push(bytes.subarray(1 << 20));
    } catch (e) {
      code = e.code;
    }
    const ms = Date.now() - started;
    ingestPushGateForTest(false);
    await first;
    await w.push(bytes.subarray(1 << 20));
    console.log(JSON.stringify({ code, ms, end: await w.end() }));
  `;
  const r = spawnSync(process.execPath, ["--input-type=module", "-e", script], {
    encoding: "utf8",
    env: { ...process.env, UV_THREADPOOL_SIZE: "1", INGEST_DIR: dir },
    timeout: 60_000,
  });
  expect(r.status, r.stderr).toBe(0);
  const out = JSON.parse(r.stdout.trim());
  expect(out.code).toBe("INGEST_BUSY");
  // The gate holds the first push up to 10 s: a refusal that needed the pool would wait for it.
  expect(out.ms).toBeLessThan(5_000);
  expect(out.end).toBe(2 << 20);
});
