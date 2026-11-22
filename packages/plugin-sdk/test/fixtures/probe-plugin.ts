// A test plugin built with the SDK (bundled by the tests with tools/bundle.mjs): each command
// exercises one path of the runtime.
import { readFileSync } from "node:fs";
import { definePlugin, PluginError } from "../../src/index.ts";

const never = new Promise<never>(() => {});

definePlugin({
  commands: {
    echo: (args, host) => ({ data: { args, run: host.run, context: host.context, pid: process.pid } }),
    features: (_args, host) => ({ data: { log: host.hasFeature("call:log"), frames: host.hasFeature("call:media.frames") } }),
    snapshot: async (_args, host) => ({ data: await host.snapshot() }),
    view: async (args, host) => ({ data: await host.view(args) }),
    fetch: async (args, host) => {
      const res = await host.fetch({ method: "GET", url: args.url }, args.grant === undefined ? {} : { grant: args.grant });
      return { data: { status: res.status, headers: res.headers, redirect: res.redirectNotFollowed, text: Buffer.from(res.body).toString("utf8") } };
    },
    log: (args, host) => {
      host.log("warn", args.msg);
      return undefined;
    },
    ops: () => ({ tx: [{ op: "marker.remove", marker: "mk1" }] }),
    // Files by handle (plugin protocol 1.0): writes `text` under `tmp`, reads it back, lists.
    files: (args, host) => {
      const w = host.open("tmp", "sub/note.txt", "write");
      w.write(0, Buffer.from(args.text));
      w.close();
      const r = host.open("tmp", "sub/note.txt");
      const text = Buffer.from(r.readAll()).toString("utf8");
      r.close();
      return { data: { text, list: host.list("tmp", "sub"), pkg: host.list("pkg").map((e) => e.name), files: host.files } };
    },
    open: (args, host) => {
      host.open(args.handle, args.path, args.mode).close();
      return undefined;
    },
    "fail-plugin": () => {
      throw new PluginError("PROBE_FAILED", "the probe failed", { at: 1 }, "try again");
    },
    "fail-like": () => {
      throw { code: "PROBE_LIKE", message: "like a plugin error", details: { b: 2 } };
    },
    "fail-generic": () => {
      throw new TypeError("boom");
    },
    "fail-enoent": () => ({ data: readFileSync("/definitely/not/here/x", "utf8") }),
    "read-outside": (args) => ({ data: readFileSync(args.path, "utf8") }),
    "wait-cancel": async (_args, host) => {
      await new Promise((resolve) => host.signal.addEventListener("abort", resolve));
      return { data: { aborted: host.signal.aborted, reason: (host.signal.reason as { code?: string }).code } };
    },
    // Awaits a call the host never answers: the cancel fails it.
    "wait-call": async (_args, host) => ({ data: await host.view() }),
    "ignore-cancel": () => never,
    big: () => ({ data: "x".repeat(1 << 20) }),
    "bad-result": () => 42 as never,
    bigint: () => ({ data: { n: 10n } }),
    cycle: () => {
      const a: { self?: unknown } = {};
      a.self = a;
      return { data: a };
    },
    "big-error": () => {
      throw new Error("x".repeat(2 << 20));
    },
    "big-code": () => {
      throw new PluginError("X".repeat(2 << 20), "m");
    },
    "bigint-details": () => {
      throw new PluginError("PROBE_ODD", "odd details", { n: 1n });
    },
    "view-huge": async (_args, host) => ({ data: await host.view({ range: "x".repeat(2 << 20) } as never) }),
  },
});
