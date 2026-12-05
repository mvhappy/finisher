// `@example/ts-ui`: fixture UI plugin using `@finisher/plugin-sdk`'s `definePlugin({ commands, surfaces })`
// (plan 8K Tasks 8 and 13).
import { definePlugin } from "@finisher/plugin-sdk";

definePlugin({
  commands: {
    inspect: async () => ({ kind: "data", value: { summary: "ok" } }),
    crop: async () => ({ kind: "tx", ops: [] }),
  },
  surfaces: {
    takes: (call) => {
      const count = typeof call.context["selection.count"] === "number" ? call.context["selection.count"] : 0;
      const ids = Array.isArray(call.context["selection.ids"]) ? call.context["selection.ids"].map(String) : [];
      return {
        rows: [{ title: `${count} selected (${ids.join(",")})` }],
        contextKeys: Object.keys(call.context).sort(),
      };
    },
    "selection-status": (call) => {
      const count = typeof call.context["selection.count"] === "number" ? call.context["selection.count"] : 0;
      return { summary: `${count} items` };
    },
  },
});
