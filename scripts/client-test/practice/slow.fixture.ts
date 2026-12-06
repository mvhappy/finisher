import { expect, it } from "vitest";

it("takes longer than the slow threshold", async () => {
  // wall-clock: the fixture is a slow test on purpose
  await new Promise((done) => setTimeout(done, 350));
  expect(1 + 1).toBe(2);
});

it("returns at once", () => {
  expect(2 + 2).toBe(4);
});
