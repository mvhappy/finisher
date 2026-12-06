// Each later test passes only if the first test's double, global or environment value outlived it.
import { expect, it, vi } from "vitest";

const clock = { now: () => 1 };

it("replaces a method and stubs a global and an environment value", () => {
  vi.spyOn(clock, "now").mockReturnValue(2);
  vi.stubGlobal("finPracticeGlobal", "stubbed");
  vi.stubEnv("FIN_PRACTICE_ENV", "stubbed");
  expect(clock.now()).toBe(2);
});

it("still has the replaced method", () => {
  expect(clock.now()).toBe(2);
});

it("still has the stubbed global", () => {
  expect(Reflect.get(globalThis, "finPracticeGlobal")).toBe("stubbed");
});

it("still has the stubbed environment value", () => {
  expect(process.env.FIN_PRACTICE_ENV).toBe("stubbed");
});
