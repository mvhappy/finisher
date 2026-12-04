// A test plugin of surfaces only (plan 8K Task 8), bundled by the tests with tools/bundle.mjs and
// started with `defineSurface`: the surfaces of
// `crates/fin-plugin-sdk/tests/fixtures/surface-contract.json`, `takes` (its state from the
// render's context and how many renders this process served) and `fails` (its own error).
import { defineSurface, PluginError } from "../../src/index.ts";

let renders = 0;

defineSurface({
  takes: (call) => {
    renders += 1;
    const n = call.context["selection.count"];
    return { rows: [{ title: `${typeof n === "number" ? n : 0} selected` }], renders };
  },
  fails: () => {
    throw new PluginError("MY_CODE", "the surface broke");
  },
});
