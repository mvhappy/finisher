// Path rules past the lift cap (#289 F1, `path-rules.ts` module docs "The cap"): a request past
// `MAX_TARGETS` targets is still spelled and matched path by path, so it meets only the rules its
// paths meet, but nothing about it is lifted; past `TARGETS_HARD_MAX` it fails closed.
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { PathEnv } from "../src/agent/cli-paths.ts";
import { MAX_TARGETS, TARGETS_HARD_MAX } from "../src/agent/path-rules.ts";
import { providerPermissions, type ProviderRequest } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { virtualFs } from "./support/virtual-fs.ts";

let root: string;
let proj: string;
let ws: string;
let home: string;

beforeAll(() => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "agent-path-rules-cap-")));
  proj = join(root, "proj");
  ws = join(proj, "workspace", "S1");
  home = join(root, "home");
  for (const d of [join(ws, "out"), join(home, ".ssh")]) mkdirSync(d, { recursive: true });
});
afterAll(() => rmSync(root, { recursive: true, force: true }));

const session = { id: "S1", projectId: "P1", mode: "draft", role: "editor", harness: "codex" } as unknown as Session;
const rule = (id: string, effect: Rule["effect"], command: string): Rule => ({ id, effect, command, layer: "user", source: "test", createdAt: 0 });
/** Rules, the allows among `remembered` proven remembered in P1. */
const source = (rules: Rule[], remembered: readonly string[] = []): RuleSource => {
  const allows = remembered.map((command, i): Rule => ({ id: `rem${i}`, effect: "allow", command, layer: "local", source: "approval:A", createdAt: 0 }));
  return { layers: () => ({ rules: [...rules, ...allows], projects: new Map(), lifts: { remembered: new Map(allows.map((a) => [a, { projectId: "P1" }])), projectIds: ["P1"] } }) };
};
const explain = (rules: RuleSource, req: ProviderRequest, o: { platform?: PathEnv; dir?: string; home?: string } = {}) =>
  Effect.runPromise(providerPermissions({ rules, dirOf: () => o.dir ?? proj, home: o.home ?? home, ...(o.platform === undefined ? {} : { platform: o.platform }) }).explain(session, req));

/** The workspace's `out/p<i>.txt` for each of `n` targets. */
const files = (dir: string, n: number) => Array.from({ length: n }, (_, i) => join(dir, "out", `p${i}.txt`));
const patch = (paths: readonly string[]): ProviderRequest => ({ tool: "apply_patch", input: { changes: paths.map((path) => ({ path, kind: { type: "add" }, diff: "" })) } });
const ssh = () => rule("ssh", "deny", "tool:Write(~/.ssh/**)");

describe("path rules are matched past MAX_TARGETS (#289 F1)", () => {
  test("a 17-file apply_patch in the workspace is not denied by deny tool:Write(~/.ssh/**)", async () => {
    expect(MAX_TARGETS).toBe(16);
    expect(await explain(source([ssh()]), patch(files(ws, 17)))).toMatchObject({ decision: "allow", reason: "sandbox" });
  });

  test("a 17-file apply_patch whose 17th path is under ~/.ssh is denied", async () => {
    const key = join(home, ".ssh", "id_ed25519");
    expect(await explain(source([ssh()]), patch([...files(ws, 16), key]))).toMatchObject({ decision: "deny", reason: "rule", rule: "ssh", command: `tool:apply_patch(${key})` });
  });

  test("past the cap nothing is lifted: a remembered allow of every target does not apply", async () => {
    const ask = rule("out", "ask", `tool:Write(${ws}/out/*)`);
    const named = (n: number) => files(ws, n).map((p) => `tool:apply_patch(${p})`);
    // At the cap each target's remembered allow lifts the path rule's ask.
    expect(await explain(source([ask], named(16)), patch(files(ws, 16)))).toMatchObject({ decision: "allow", reason: "sandbox" });
    // Past it the ask stands, and its card offers no remember.
    expect(await explain(source([ask], named(17)), patch(files(ws, 17)))).toMatchObject({ decision: "ask", reason: "rule", rule: "out", command: `tool:apply_patch(${join(ws, "out", "p0.txt")})`, remember: false });
    // An unrelated path rule still does not ask.
    expect(await explain(source([rule("ssh-ask", "ask", "tool:Write(~/.ssh/**)")], named(17)), patch(files(ws, 17)))).toMatchObject({ decision: "allow", reason: "sandbox" });
  });

  test("at TARGETS_HARD_MAX targets the paths are matched; one past it fails closed", async () => {
    expect(TARGETS_HARD_MAX).toBe(1024);
    // A virtual file system answers at once: the bound, not the probes' wait, decides here.
    const vws = "/v/proj/workspace/S1";
    const env = virtualFs("linux", { [`${vws}/out`]: "dir", "/v/home/.ssh": "dir" });
    const o = { platform: env, dir: "/v/proj", home: "/v/home" };
    expect(await explain(source([ssh()]), patch(files(vws, TARGETS_HARD_MAX)), o)).toMatchObject({ decision: "allow", reason: "sandbox" });
    const past = await explain(source([ssh()]), patch(files(vws, TARGETS_HARD_MAX + 1)), o);
    expect(past).toMatchObject({ decision: "deny", reason: "rule", rule: "ssh" });
    expect(past.command?.startsWith("tool:apply_patch(")).toBe(true);
    expect(past.command).not.toBe(`tool:apply_patch(${join(vws, "out", "p0.txt")})`);
  });
});
