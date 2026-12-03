// The test waits refuse a stored promise (#1045): `until(() => p)` with the same `p` on every poll can't see a
// change, so it would only spin to its deadline; each helper fails on the second poll with the guard's error (not the
// deadline's), and an async `f` that makes a fresh promise per call still polls as before.
import { expect, test } from "vitest";
import { eventually } from "./support/analysis-stage-rig.ts";
import { until as codexUntil } from "./support/codex-session.ts";
import { until } from "./support/jobs.ts";

const helpers = [
  ["jobs until", (f: () => Promise<number | undefined>) => until(f, 60_000)],
  ["analysis-stage-rig eventually", (f: () => Promise<number | undefined>) => eventually(f, 60_000)],
  ["codex-session until", (f: () => Promise<number | undefined>) => codexUntil(f, 60_000)],
] as const;

test.each(helpers)("%s fails on the second poll of a stored promise", async (_name, wait) => {
  const stored = Promise.resolve(undefined);
  let calls = 0;
  const f = () => (++calls <= 2 ? stored : Promise.resolve(calls));
  await expect(wait(f)).rejects.toThrow("f returns the same promise on every poll; await it instead");
  expect(calls).toBe(2);
});

test.each(helpers)("%s polls an async f that makes a new promise each call", async (_name, wait) => {
  let calls = 0;
  await expect(wait(async () => (++calls >= 3 ? calls : undefined))).resolves.toBe(3);
});
