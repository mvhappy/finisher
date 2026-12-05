import { expect, it } from "vitest";

it("runs a logic test with no page and none of the server's test environment", () => {
  expect(typeof document).toBe("undefined");
  expect(process.env.FIN_NODE_BINARY_DIR).toBeUndefined();
});
