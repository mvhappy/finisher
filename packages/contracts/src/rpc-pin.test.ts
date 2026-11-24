// Pin for #230 Task 4b (lives only inside this change): the tags, rules and streams of the
// `project`, `snapshot`, `tx`, `ops`, `patches`, `asset`, `fonts` and `eval` RPCs must not change while they move into
// `rpc/<feature>.ts`. `UPDATE_PIN=1` writes `rpc-pin.json` from the unchanged base.
import { readFileSync, writeFileSync } from "node:fs";
import { expect, test } from "vitest";
import { FinRpcs, INLINE_RPCS, RPC_SCOPES, STREAM_RPCS } from "./index.ts";

const FIXTURE = new URL("./rpc-pin.json", import.meta.url);
const PREFIXES = ["project", "snapshot", "tx", "ops", "patches", "asset", "fonts", "eval"];

const show = (v: unknown): unknown =>
  typeof v === "function" ? `fn:${v.toString()}`.replace(/__vite_ssr_import_\d+__/g, "__vite_ssr_import__") : Array.isArray(v) ? v.map(show) : v !== null && typeof v === "object" ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : 1)).map(([k, x]) => [k, show(x)])) : v;

const snapshot = (tags: ReadonlyArray<string>) => {
  const sorted = [...tags].sort();
  const all = new Set(FinRpcs.requests.keys());
  return {
    tags: sorted.filter((t) => all.has(t)),
    rules: Object.fromEntries(sorted.map((t) => [t, show((RPC_SCOPES as Record<string, unknown>)[t])])),
    streams: sorted.filter((t) => STREAM_RPCS.includes(t)),
  };
};

const pin = (): ReturnType<typeof snapshot> => {
  if (process.env.UPDATE_PIN === "1") {
    const tags = INLINE_RPCS.map((r) => r._tag as string).filter((t) => PREFIXES.includes(t.split(".")[0]!));
    writeFileSync(FIXTURE, `${JSON.stringify(snapshot(tags), null, 2)}\n`);
  }
  // Vite numbers a module's imports by position: the alias, not the code, differs after a move.
  return JSON.parse(readFileSync(FIXTURE, "utf8").replace(/__vite_ssr_import_\d+__/g, "__vite_ssr_import__")) as ReturnType<typeof snapshot>;
};

test("moved_tags_rules_and_streams_pin", () => {
  const p = pin();
  expect(p.tags.length).toBe(25);
  expect(snapshot(p.tags)).toEqual(p);
});

test("moved_tags_come_from_the_feature_module", async () => {
  const modules = await Promise.all(["./rpc/project.ts", "./rpc/media.ts"].map((m) => import(m).catch(() => ({ RPCS: [] }))));
  const moved = new Set(modules.flatMap((m) => (m.RPCS as ReadonlyArray<{ _tag: string }>).map((r) => r._tag)));
  expect(pin().tags.filter((t) => !moved.has(t))).toEqual([]);
});
