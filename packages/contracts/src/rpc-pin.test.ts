// Pin for #230 Task 3 (lives only inside this change): the tags, rules and streams of the four
// split groups (media, device, review, models) must not change while they move into
// `rpc/<feature>.ts`. `UPDATE_PIN=1` writes `rpc-pin.json` from the unchanged base.
import { readFileSync, writeFileSync } from "node:fs";
import { expect, test } from "vitest";
import { FinRpcs, RPC_SCOPES, STREAM_RPCS } from "./index.ts";

const FIXTURE = new URL("./rpc-pin.json", import.meta.url);

const show = (v: unknown): unknown =>
  typeof v === "function" ? `fn:${v.toString()}` : Array.isArray(v) ? v.map(show) : v !== null && typeof v === "object" ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, x]) => [k, show(x)])) : v;

const snapshot = (tags: ReadonlyArray<string>) => {
  const sorted = [...tags].sort();
  const all = new Set(FinRpcs.requests.keys());
  return {
    tags: sorted.filter((t) => all.has(t)),
    rules: Object.fromEntries(sorted.map((t) => [t, show((RPC_SCOPES as Record<string, unknown>)[t])])),
    streams: sorted.filter((t) => STREAM_RPCS.includes(t)),
  };
};

test("moved_tags_rules_and_streams_pin", async () => {
  if (process.env.UPDATE_PIN === "1") {
    const groups = await Promise.all(["./media-rpcs.ts", "./device-rpcs.ts", "./review-rpcs.ts", "./analysis-models.ts"].map((p) => import(p)));
    const tags = groups.flatMap((g) => Object.entries(g).filter(([k]) => k.endsWith("_RPCS")).flatMap(([, v]) => (v as ReadonlyArray<{ _tag: string }>).map((r) => r._tag)));
    writeFileSync(FIXTURE, `${JSON.stringify(snapshot(tags), null, 2)}\n`);
  }
  const pin = JSON.parse(readFileSync(FIXTURE, "utf8")) as ReturnType<typeof snapshot>;
  expect(pin.tags.length).toBeGreaterThan(50);
  expect(snapshot(pin.tags)).toEqual(pin);
});
