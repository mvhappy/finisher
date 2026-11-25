// #511: `pluginRedactPaths`, the hook payload a plugin reads: every string outside the project is
// its file name; keys come back sorted; numbers keep their value; a text that is not JSON is
// INVALID_REQUEST.
import { expect, test } from "vitest";
import { pluginRedactPaths } from "../index.js";

test("plugin_redact_paths_round_trip", () => {
  const out = pluginRedactPaths(JSON.stringify({ z: "/Users/x/a.mov", a: [0.1, 1e21, 9007199254740991, "../up/b.mov", "in/c.mov"], m: { k: "https://h/p/q.png" } }));
  expect(out).toBe(JSON.stringify({ a: [0.1, 1e21, 9007199254740991, "b.mov", "in/c.mov"], m: { k: "q.png" }, z: "a.mov" }));
  expect(JSON.parse(out).a[0]).toBe(0.1);
  expect(() => pluginRedactPaths("{nope")).toThrow(expect.objectContaining({ code: "INVALID_REQUEST" }));
});

test("plugin_redact_paths_in_text (#545): a path inside text, under a known root with spaces or by shape, is its file name", () => {
  const roots = ["/Users/My Name"];
  const out = JSON.parse(pluginRedactPaths(JSON.stringify({ text: "import /Users/My Name/a.mov, then /opt/m/c.mov and/or /cut" }), roots));
  expect(out).toEqual({ text: "import a.mov, then c.mov and/or /cut" });
  // Without roots only the shape scan runs: the space ends the path.
  expect(JSON.parse(pluginRedactPaths(JSON.stringify({ text: "import /Users/My Name/a.mov" }))).text).toBe("import My Name/a.mov");
});
