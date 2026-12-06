import { expect, it } from "vitest";

it.only("is the one test left on while debugging", () => {
  expect(1 + 1).toBe(2);
});

it("is switched off by the test above", () => {
  expect(2 + 2).toBe(4);
});
