// Temporary pin (#230): SAMPLE_PAYLOADS must not change while it is split by feature.
// `UPDATE_PIN=1` rewrites the fixture from the current file.
import { readFileSync, writeFileSync } from "node:fs";
import { expect, test } from "vitest";
import { SAMPLE_PAYLOADS } from "./support/payloads.ts";

const FIXTURE = new URL("./fixtures/sample-payloads-pin.json", import.meta.url);

const sorted = (v: unknown): unknown =>
  Array.isArray(v)
    ? v.map(sorted)
    : v !== null && typeof v === "object"
      ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, sorted((v as Record<string, unknown>)[k])]))
      : v;

test("sample_payloads_pin", () => {
  const now = JSON.stringify(sorted(SAMPLE_PAYLOADS), null, 2) + "\n";
  if (process.env.UPDATE_PIN === "1") writeFileSync(FIXTURE, now);
  expect(now).toBe(readFileSync(FIXTURE, "utf8"));
});
