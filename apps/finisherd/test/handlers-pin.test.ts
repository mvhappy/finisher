// Pin for #230 Task 6 (lives only inside this change): while the handlers move out of
// `handlers.ts` into feature modules over one `HandlerCtx`, every `FinRpcs` tag must answer an
// unauthenticated call on a real server as it did on the unchanged base: the public RPCs
// (`server.hello`, `auth.prove`) through their handlers, the rest refused by the chain. A tag
// that lost its handler, or a public one wired to another, shows here. `UPDATE_PIN=1` writes
// `fixtures/handlers-pin.json` from the base. The behaviour suites of the guarded handlers are the
// feature tests and `chain.test.ts`.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { STREAM_RPCS } from "@finisher/contracts";
import { afterAll, beforeAll, expect, test } from "vitest";
import { RPC_TAGS } from "../src/handlers.ts";
import { NdjsonClient, type RunningServer, startServer } from "./support/ndjson-client.ts";
import { type FinRpcTag, SAMPLE_PAYLOADS } from "./support/payloads.ts";

const FIXTURE = new URL("./fixtures/handlers-pin.json", import.meta.url);

let tmp: string;
let server: RunningServer;

beforeAll(async () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-pin-"));
  server = await startServer(join(tmp, "sd"));
});

afterAll(async () => {
  await server?.stop();
  rmSync(tmp, { recursive: true, force: true });
});

/** A call's outcome: `ok`, or its error code and the reason in its details, if any. */
const outcomeOf = (r: { ok: true } | { ok: false; error: { code: string; details?: unknown } }): string => {
  if (r.ok) return "ok";
  const reason = (r.error.details as { reason?: unknown } | undefined)?.reason;
  return typeof reason === "string" ? `${r.error.code}:${reason}` : r.error.code;
};

test("every_tag_answers_as_on_the_base", async () => {
  const outcomes: Record<string, string> = {};
  // One connection per tag: a public RPC may change the connection's state (a hello, a failed prove).
  for (const tag of RPC_TAGS) {
    const c = await NdjsonClient.connect(server.info.socket);
    try {
      const payload = SAMPLE_PAYLOADS[tag as FinRpcTag];
      const r = STREAM_RPCS.includes(tag) ? await c.stream(tag, payload, () => undefined).done : await c.call(tag, payload);
      outcomes[tag] = outcomeOf(r as never);
    } finally {
      await c.close().catch(() => undefined);
    }
  }
  if (process.env.UPDATE_PIN === "1") writeFileSync(FIXTURE, `${JSON.stringify(outcomes, null, 2)}\n`);
  const pin = JSON.parse(readFileSync(FIXTURE, "utf8")) as Record<string, string>;
  expect(Object.keys(pin).length).toBeGreaterThan(150);
  expect(outcomes).toEqual(pin);
}, 120_000);
