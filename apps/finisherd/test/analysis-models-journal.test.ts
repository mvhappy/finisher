// `model.fetch` in the diagnostics journal (8C Task 21, Decision 26): recorded by fin-node's model
// store for each fetch (a download, a request for a placed model, a failure), the model named by
// its table name for a bundled plugin and keyed-hashed otherwise, never its URL. Against a loopback
// HTTPS server with a per-run certificate that only a test-hooks build of fin-node may reach.
import { createHash } from "node:crypto";
import { chmodSync, lstatSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { createServer, type Server } from "node:https";
import type { AddressInfo } from "node:net";
import { hostname, tmpdir } from "node:os";
import { join } from "node:path";
import type { Envelope, ExportPage, ModelRef } from "@finisher/core-types";
import { generateIdentityKey, Journal, ModelStore, selfSignedCert } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, expect, test } from "vitest";

const HOST = "models.test";
let server: Server;
let port = 0;
let ca = "";
const bodies = new Map<string, Buffer>();

beforeAll(async () => {
  const id = generateIdentityKey();
  ca = selfSignedCert(id.pem, [HOST], 1);
  server = createServer({ key: id.pem, cert: ca }, (req, res) => {
    const body = bodies.get(req.url ?? "");
    if (body === undefined) return void res.writeHead(404, { "content-length": 0 }).end();
    res.writeHead(200, { "content-length": body.length });
    // `slow-*` bodies trickle (16 KiB every 10 ms), so a fetch can be cancelled mid-body.
    if (!(req.url ?? "").startsWith("/slow-")) return void res.end(body);
    let at = 0;
    const next = () => {
      if (at >= body.length) return void res.end();
      res.write(body.subarray(at, at + 16384));
      at += 16384;
      setTimeout(next, 10);
    };
    next();
  });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", () => r()));
  port = (server.address() as AddressInfo).port;
});
afterAll(() => new Promise<void>((r) => server.close(() => r())));

let dir: string | undefined;
let journal: Journal | undefined;
/** Placed models are read-only (0444 in 0555 folders): writable again so the folder can go. */
function unprotect(p: string): void {
  if (!lstatSync(p, { throwIfNoEntry: false })?.isDirectory()) return;
  chmodSync(p, 0o755);
  for (const n of readdirSync(p)) unprotect(join(p, n));
}
afterEach(async () => {
  await journal?.close();
  journal = undefined;
  if (dir !== undefined) {
    unprotect(dir);
    rmSync(dir, { recursive: true, force: true });
  }
  dir = undefined;
});

function model(id: string, size: number, found = true): ModelRef {
  const body = Buffer.alloc(size, id.charCodeAt(0));
  if (found) bodies.set(`/${id}.onnx`, body);
  return { id, url: `https://${HOST}:${port}/${id}.onnx`, sha256: createHash("sha256").update(body).digest("hex"), bytes: size, license: "MIT", attribution: id, provenance: "upstream", purpose: "test" } as ModelRef;
}

const fetches = async (j: Journal): Promise<Array<Record<string, unknown>>> => {
  const page = JSON.parse(await j.export(JSON.stringify({ kinds: ["model.fetch"] }), null, 1000)) as ExportPage;
  return page.lines.map((l: Envelope) => l.payload as Record<string, unknown>);
};

test("model_fetches_are_recorded_without_urls", async () => {
  dir = mkdtempSync(join(tmpdir(), "fin-model-journal-"));
  journal = Journal.open(dir, JSON.stringify({ diagnostics: "on" }), hostname());
  const store = ModelStore.open(join(dir, "plugins", "models"), { serverData: dir, testHooks: { resolve: [[HOST, "127.0.0.1"]], caPem: ca, backoffMs: [1, 1, 1] } });
  const vad = model("silero-vad", 40_000);
  const spec = ModelStore.specOf(vad, "@finisher/speech", "bundled");
  expect((await store.fetch(spec)).state).toBe("ready");
  // Asked for again while placed: `cached`.
  expect((await store.fetch(spec)).state).toBe("ready");
  // A registry plugin declaring a bundled model's id is hashed, and a missing file fails with its code.
  const other = ModelStore.specOf(model("silero-vad", 41_000), "@acme/speech", "registry");
  expect((await store.fetch(other)).state).toBe("ready");
  const gone = ModelStore.specOf(model("whisper-large-v3-turbo", 5, false), "@finisher/speech", "bundled");
  expect((await store.fetch(gone)).state).toBe("failed");
  const all = await fetches(journal);
  expect(all).toHaveLength(4);
  expect(all[0]).toMatchObject({ model: { name: "silero-vad" }, bytesLog2: 16, outcome: "ok", resumed: false });
  expect(all[1]).toMatchObject({ model: { name: "silero-vad" }, outcome: "cached", resumed: false });
  expect(all[2]?.model).toHaveProperty("hashed");
  expect(all[3]).toMatchObject({ model: { name: "whisper-large-v3-turbo" }, outcome: "failed", code: "MODEL_DOWNLOAD_FAILED" });
  const text = JSON.stringify(all);
  for (const leak of ["models.test", "https", ".onnx", "acme"]) expect(text).not.toContain(leak);
});

test("a cancelled fetch is recorded cancelled, not failed (8C Task 29 re-check O3)", async () => {
  dir = mkdtempSync(join(tmpdir(), "fin-model-journal-"));
  journal = Journal.open(dir, JSON.stringify({ diagnostics: "on" }), hostname());
  const store = ModelStore.open(join(dir, "plugins", "models"), { serverData: dir, testHooks: { resolve: [[HOST, "127.0.0.1"]], caPem: ca, backoffMs: [1, 1, 1] } });
  const spec = ModelStore.specOf(model("slow-vad", 2_000_000), "@finisher/speech", "bundled");
  let received = 0;
  store.onEvent((e) => void (received = Math.max(received, e.received)));
  const done = store.fetch(spec);
  const end = Date.now() + 20_000;
  while (received < 100_000 && Date.now() < end) await new Promise((r) => setTimeout(r, 10));
  expect(store.cancel(spec.sha256)).toBe(true);
  expect((await done).state).toBe("failed");
  const all = await fetches(journal);
  expect(all).toHaveLength(1);
  expect(all[0]).toMatchObject({ outcome: "cancelled" });
});

test("nothing_is_recorded_while_off", async () => {
  dir = mkdtempSync(join(tmpdir(), "fin-model-journal-"));
  journal = Journal.open(dir, JSON.stringify({ diagnostics: "off" }), hostname());
  const store = ModelStore.open(join(dir, "plugins", "models"), { serverData: dir, testHooks: { resolve: [[HOST, "127.0.0.1"]], caPem: ca, backoffMs: [1] } });
  const spec = ModelStore.specOf(model("silero-vad", 1000), "@finisher/speech", "bundled");
  expect((await store.fetch(spec)).state).toBe("ready");
  expect(await fetches(journal)).toEqual([]);
});
