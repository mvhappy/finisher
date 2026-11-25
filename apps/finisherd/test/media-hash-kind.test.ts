// The `media.hash` kind (arch D40, plan arch-schema9 Task 11) on a real job engine and the
// test-hooks `fin-workers library`: the file the host names is hashed whole and handed to
// `settle`; a file whose stat moved after the host read it is refused, and nothing is settled.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { LibraryHashParams, VolumeIdentity } from "@finisher/core-types";
import { blake3Hex, libraryCanonicalRoot } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { type MediaHashHost, mediaHashKind } from "../src/jobs/kinds/media.hash.ts";
import { registerLibraryKinds } from "../src/library/kinds.ts";
import { OWNER, run, testEngine, type TestEngine } from "./support/jobs.ts";

let work: string;
const engines: TestEngine[] = [];
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-media-hash-")));
});
afterEach(async () => {
  for (const t of engines.splice(0)) await t.close();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

async function rig() {
  const settled: Array<{ host: MediaHashHost; hash: string; job: string }> = [];
  const t = await testEngine({
    register: (kinds) => {
      // The `library` family (its kinds need catalogs this test never touches).
      registerLibraryKinds(kinds, { catalogs: { indexer: {}, reader: {} } as never, jobsRoot: "/nonexistent", library: () => undefined, online: () => Effect.succeed(true) });
      kinds.registerKind(
        mediaHashKind({
          settle: (host, hash, job) =>
            Effect.sync(() => {
              settled.push({ host, hash, job });
              // A branch whose record could not be written: its outcome rides the job's result.
              return { [host.branch]: { contentHash: hash }, other: { error: { code: "CONFLICT", message: "m", details: {} } } };
            }),
        }),
      );
    },
  });
  engines.push(t);
  const root = mkdtempSync(join(work, "root-"));
  mkdirSync(join(root, "day 1"));
  const file = join(root, "day 1", "big.bin");
  writeFileSync(file, Buffer.alloc(3 * 1024 * 1024, 7));
  const volume = (JSON.parse(await libraryCanonicalRoot(root, t.serverData)) as { identity: VolumeIdentity }).identity;
  const host = (): MediaHashHost => {
    const s = statSync(file, { bigint: true });
    return { projectId: "p", branch: "main", asset: "a1", fingerprint: `fp2:${"0".repeat(64)}`, rel: ["day 1", "big.bin"], file: { size: Number(s.size), mtimeNs: String(s.mtimeNs), dev: String(s.dev), ino: String(s.ino) } };
  };
  const params: LibraryHashParams = { library: "p", root, hydrate: false, readBps: 64 * 1024 * 1024, volume, items: ["1"] };
  const submit = async (h: MediaHashHost) => t.wait((await run(t.engine.submit(OWNER, { kind: "media.hash", params, project: "p", priority: "background", host: h }))).id, 60_000);
  return { t, file, host, submit, settled };
}

describe("media.hash", () => {
  test("hashes the file the host names, through the library worker", async () => {
    const { file, host, submit, settled } = await rig();
    const v = await submit(host());
    expect(v.state).toBe("succeeded");
    expect(settled).toHaveLength(1);
    expect(settled[0]!.hash).toBe(`blake3:${blake3Hex(readFileSync(file))}`);
    expect(settled[0]!.host.asset).toBe("a1");
    expect(settled[0]!.job).toBe(v.id);
    // Each branch's outcome is the job's result, a refusal to record included (review B2).
    expect(v.result).toEqual({ hash: settled[0]!.hash, settled: { main: { contentHash: settled[0]!.hash }, other: { error: { code: "CONFLICT", message: "m", details: {} } } } });
  }, 90_000);

  test("a file whose stat moved after the host read it is not hashed", async () => {
    const { file, host, submit, settled } = await rig();
    const h = host();
    utimesSync(file, new Date(), new Date(Date.now() + 60_000));
    const v = await submit(h);
    expect(settled).toHaveLength(0);
    expect(v.itemErrors?.[0]?.error.code ?? v.error?.code).toMatch(/FILE_CHANGED|POISON_ITEM/);
  }, 90_000);
});
