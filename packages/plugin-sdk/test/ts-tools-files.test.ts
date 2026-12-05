// The `ts-tools` example's file commands (plan 8L Task 9, review round 2 of #942) bundled and run
// as a `plugin.file` job over real stdio: an empty SRT file imports as an empty transaction.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { blake3Hex, rootEnvName } from "../src/index.ts";
import { bundle } from "../tools/bundle.mjs";
import { FakeHost } from "./fake-host.ts";

const example = join(import.meta.dirname, "..", "..", "..", "examples", "plugins", "ts-tools");
const project = { id: "p1", name: "Talk", rate: "30", schemaVersion: 1, assets: {}, timelines: [{ id: "tl1", name: "Main", rate: "30", resolution: { width: 1920, height: 1080 }, tracks: [] }] };

let tmp: string;
let plugin: string;
const hosts: FakeHost[] = [];

beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-ts-tools-files-")));
  plugin = join(tmp, "pkg", "plugin.mjs");
  // Its own copy, so this file never races `sdk.test.ts` writing the example's `dist/`.
  bundle({ entry: join(example, "src", "plugin.ts"), outfile: plugin, aliases: { "@finisher/plugin-sdk": join(import.meta.dirname, "..", "src", "index.ts") } });
});

afterEach(() => {
  for (const h of hosts.splice(0)) h.kill();
});

afterAll(() => rmSync(tmp, { recursive: true, force: true }));

/** Runs `import-srt` on `text` as `in/talk.srt` and answers its outcome. */
async function importSrt(text: string) {
  const root = join(tmp, `job-${hosts.length}-${Date.now()}`);
  const dirs = { in: join(root, "in"), out: join(root, "out"), tmp: join(root, "tmp") };
  for (const d of Object.values(dirs)) mkdirSync(d, { recursive: true });
  writeFileSync(join(dirs.in, "talk.srt"), text);
  const h = new FakeHost([plugin], { [rootEnvName("in")!]: dirs.in, [rootEnvName("out")!]: dirs.out, [rootEnvName("tmp")!]: dirs.tmp });
  hosts.push(h);
  h.calls["project.snapshot"] = () => ({ bytesB64: Buffer.from(JSON.stringify(project)).toString("base64"), page: 0, pages: 1, rev: 3 });
  h.calls["log"] = () => ({});
  const run = {
    command: "import-srt",
    direction: "import",
    args: {},
    input: { name: "talk.srt", mediaType: "application/x-subrip", bytes: Buffer.byteLength(text), blake3: blake3Hex(Buffer.from(text)) },
    snapshot: { project: "p1", branch: "main", rev: 3, held: "h1" },
  };
  const extra = {
    hostApi: "1.6.0",
    plugin: { id: "@example/ts-tools", version: "0.1.0" },
    grants: [],
    handles: { in: { kind: "dir", access: "read" }, out: { kind: "dir", access: "readWrite" }, tmp: { kind: "dir", access: "readWrite" } },
    locale: "en",
    limits: { timeoutS: 600, messageBytes: 1 << 20, pageBytes: 768_000 },
    features: [],
  };
  h.start({ id: "j1", kind: "plugin.file", kindVersion: 1, attempt: 1, params: run, extra } as never, 5000, [
    { name: "in/", handle: "in", path: "", mode: "read" },
    { name: "out/", handle: "out", path: "", mode: "write" },
  ]);
  const end = (await h.outcome("j1")) as unknown as { t: string; value?: { direction: string; tx: { ops: unknown[] } }; error?: unknown };
  expect(await h.exited).toBe(0);
  expect(h.problems).toEqual([]);
  return end;
}

describe("ts-tools import-srt", () => {
  test("an empty file imports as an empty transaction", async () => {
    for (const text of ["", "﻿\r\n\r\n"]) {
      const end = await importSrt(text);
      expect(end.error).toBeUndefined();
      expect(end.t).toBe("result");
      expect(end.value?.direction).toBe("import");
      expect(end.value?.tx.ops).toEqual([]);
    }
  });
});
