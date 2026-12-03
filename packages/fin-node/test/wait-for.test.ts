// `waitFor` refuses a stored promise (#1045): the same promise on every poll can't see a change, so the wait
// would only spin to its deadline; it fails at once instead, and an async `f` with a fresh promise per call still polls.
import { expect, test } from "vitest";
import { waitFor } from "./fontserver.ts";

test("waitFor fails fast on a stored promise", async () => {
  const stored = Promise.resolve(undefined);
  await expect(waitFor(() => stored, 60_000)).rejects.toThrow("f returns the same promise on every poll; await it instead");
});

test("waitFor polls an async f that makes a new promise each call", async () => {
  let calls = 0;
  await expect(waitFor(async () => (++calls >= 3 ? calls : undefined))).resolves.toBe(3);
});
