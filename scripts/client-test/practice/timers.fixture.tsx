// The second test passes only if the first test's fake timers outlived it.
import { expect, it, vi } from "vitest";

it("turns fake timers on and leaves them on", () => {
  vi.useFakeTimers();
  expect(vi.isFakeTimers()).toBe(true);
});

it("still has the fake timers", () => {
  expect(vi.isFakeTimers()).toBe(true);
});
