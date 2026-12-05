// Setup of the DOM project (client.vitest.config.ts): each test starts on an empty page and on the
// real clock (fake timers one test turned on are off for the next), and a console warning or
// error during a test fails that test, naming the message (React's `act` and key warnings arrive
// this way). A test whose point is the message expects it:
// `vi.spyOn(console, "error").mockImplementation(() => {})`, then asserts on the spy.
import { format } from "node:util";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";

// React reports a state update outside `act` only where a test says it is one; the testing
// library says so only when the runner's hooks are globals, which they are not here.
Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);

const real = { error: console.error, warn: console.warn };
let heard: string[] = [];
const listen = {
  error: (...args: unknown[]) => void heard.push(`console.error: ${format(...args)}`),
  warn: (...args: unknown[]) => void heard.push(`console.warn: ${format(...args)}`),
};

beforeEach(() => {
  heard = [];
  Object.assign(console, listen);
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  Object.assign(console, real);
  if (heard.length > 0) throw new Error(`a DOM test's output is quiet, and this one wrote:\n${heard.join("\n")}`);
});
