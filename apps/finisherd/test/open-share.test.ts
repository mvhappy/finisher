// One open per folder at a time, each answering its own expectation (`open-share.ts`; review of #318).
import { expect, test } from "vitest";
import { OpenShare } from "../src/open-share.ts";

type P = { engine: { projectId: string } };
const project = (projectId: string): P => ({ engine: { projectId } });
const changed = (dir: string, projectId: string) => Object.assign(new Error(`${dir} no longer holds ${projectId}`), { projectId });

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((a, b) => ((resolve = a), (reject = b)));
  return { promise, resolve, reject };
}

test("open_share_joins_an_open_of_the_same_expectation", async () => {
  const share = new OpenShare<P>();
  let starts = 0;
  const gate = deferred<P>();
  const start = () => ((starts += 1), gate.promise);
  const a = share.run("/d", "A", start, changed, start);
  const b = share.run("/d", "A", start, changed, start);
  gate.resolve(project("A"));
  expect(await a).toEqual(project("A"));
  expect(await b).toEqual(project("A"));
  expect(starts).toBe(1);
});

test("open_share_another_expectations_refusal_never_reaches_this_caller", async () => {
  const share = new OpenShare<P>();
  const first = deferred<P>();
  // The first caller expects A; the folder now holds B, so its open is refused with A's id.
  const forA = share.run("/d", "A", () => first.promise, changed, () => first.promise);
  const openB = () => Promise.resolve(project("B"));
  const forB = share.run("/d", "B", openB, changed, () => share.run("/d", "B", openB, changed, openB));
  first.reject(changed("/d", "A"));
  await expect(forA).rejects.toMatchObject({ projectId: "A" });
  expect(await forB).toEqual(project("B"));
});

test("open_share_a_joiner_checks_its_own_expectation_on_success", async () => {
  const share = new OpenShare<P>();
  const first = deferred<P>();
  const any = share.run("/d", undefined, () => first.promise, changed, () => first.promise);
  const never = () => Promise.reject(new Error("not started"));
  const forA = share.run("/d", "A", never, changed, never);
  first.resolve(project("B"));
  expect(await any).toEqual(project("B"));
  await expect(forA).rejects.toMatchObject({ projectId: "A" });
});
