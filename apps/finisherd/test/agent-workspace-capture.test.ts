// The workspace captured at sandbox open (#374, `session-workspace.ts`): the path rules, the CLI-home
// guard and the unconfined write check judge against the real path the CLI was spawned in, plus
// the configured spelling, never a per-request realpath of `<project>/workspace/<session>`. A
// retargeted or removed link does not move the CLI, so it moves none of the decisions either; a
// request with no captured workspace (no sandbox) keeps the per-request resolution.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict } from "../src/agent/cli-paths.ts";
import { requestContext } from "../src/agent/engine-harness.ts";
import { type ProviderPermissions, providerPermissions, type ProviderRequest } from "../src/agent/permissions.ts";
import { ProviderRequests, type RequestEvent } from "../src/agent/provider-requests.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import type { Live } from "../src/agent/runtime-live.ts";
import type { SessionWorkspace } from "../src/agent/session-workspace.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

const rule = (id: string, effect: Rule["effect"], command: string): Rule => ({ id, effect, command, layer: "local", source: "test", createdAt: 0 });
const source = (rules: Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });
const session = (mode: Session["mode"] = "draft") => ({ id: "S1", projectId: "P1", mode, role: "editor", provider: "openrouter", harness: "claudeCode" }) as unknown as Session;

let root: string, proj: string, link: string, oldWs: string, newWs: string, home: string;
/** The workspace the sandbox captured, while the link still named `oldWs`. */
let captured: SessionWorkspace;

beforeEach(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "agent-ws-capture-")));
  proj = join(root, "proj");
  oldWs = join(root, "old");
  newWs = join(root, "new");
  home = join(root, "home");
  for (const d of [join(proj, "workspace"), join(oldWs, "secret"), join(newWs, "secret"), join(root, "other"), home]) mkdirSync(d, { recursive: true });
  for (const f of [join(oldWs, "secret", "a.txt"), join(newWs, "secret", "a.txt"), join(oldWs, "notes.txt"), join(root, "other", "o.txt")]) writeFileSync(f, "x");
  link = join(proj, "workspace", "S1");
  symlinkSync(oldWs, link, DIR_LINK);
  captured = { real: realpathSync(link), given: link };
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

/** The user retargets `<project>/workspace/S1` mid-session; the CLI still works in `oldWs`. */
const retarget = (to: string | undefined) => {
  unlinkSync(link);
  if (to !== undefined) symlinkSync(to, link, DIR_LINK);
};

const explain = (rules: Rule[], req: ProviderRequest, mode: Session["mode"] = "draft") => Effect.runPromise(providerPermissions({ rules: source(rules), dirOf: () => proj, home }).explain(session(mode), req));

describe.skipIf(process.platform === "win32")("#374: the workspace captured at sandbox open", () => {
  test("a workspace link retargeted mid-session: a relative deny rule still meets the old target's absolute path", async () => {
    retarget(newWs);
    const rules = [rule("rel", "deny", "tool:Read(secret/*)")];
    for (const file_path of [join(oldWs, "secret", "a.txt"), "secret/a.txt", join(link, "secret", "a.txt")]) {
      expect((await explain(rules, { tool: "Read", input: { file_path }, workspace: captured })).decision, file_path).toBe("deny");
    }
    // Beside the folder stays allowed; so does the new target, which the CLI does not work in.
    expect((await explain(rules, { tool: "Read", input: { file_path: join(oldWs, "notes.txt") }, workspace: captured })).decision).toBe("allow");
    expect((await explain(rules, { tool: "Read", input: { file_path: join(newWs, "secret", "a.txt") }, workspace: captured })).decision).toBe("allow");
  });

  test("a workspace link retargeted mid-session: a request spelled through the configured path is outside (unconfined)", async () => {
    retarget(newWs);
    const write = (file_path: string) => explain([], { tool: "Write", input: { file_path, content: "x" }, unconfined: true, workspace: captured });
    // Through the link it now resolves into `newWs`, not where the CLI works: denied (fail closed).
    expect(await write(join(link, "n.txt"))).toMatchObject({ decision: "deny", reason: "unconfined" });
    // Inside the captured real path, by its absolute path or relative: allowed.
    for (const file_path of [join(oldWs, "n.txt"), "n.txt"]) expect((await write(file_path)).decision, file_path).toBe("allow");
    expect((await write(join(newWs, "n.txt"))).decision).toBe("deny");
  });

  test("the guard judges against the captured workspace, not a retargeted link", async () => {
    const cfg = join(home, ".claude");
    mkdirSync(cfg, { recursive: true });
    writeFileSync(join(cfg, "notes.txt"), "DUMMY-374");
    const h = (await resolveCliHome("claudeCode", process.platform, { HOME: home, USERPROFILE: home }))!;
    const r = ruleFor(cliHomeRule(h, oldWs), true);
    // The link now leads into the CLI's home; the CLI still works in `oldWs`.
    retarget(cfg);
    for (const mode of [false, true]) {
      const g = ruleFor(cliHomeRule(h, oldWs), mode);
      expect(cliHomeVerdict(g, captured, "Read", { file_path: "notes.txt" }), `confined=${!mode}`).toBe(false);
      expect(cliHomeVerdict(g, captured, "Grep", { pattern: "x" }), `confined=${!mode}`).toBe(false);
      // A request spelled through the link is judged where it resolves: the home.
      expect(cliHomeVerdict(g, captured, "Read", { file_path: join(link, "notes.txt") })).toBe("home");
    }
    // Through the permissions, as the runtime asks.
    expect(await explain([], { tool: "Read", input: { file_path: "notes.txt" }, cliHome: r, workspace: captured })).toMatchObject({ decision: "allow" });
    // With no captured workspace the guard still resolves the spelling per request (the fallback).
    expect(cliHomeVerdict(r, link, "Read", { file_path: "notes.txt" })).toBe("home");
  });

  test("a removed link no longer makes a folder-less search rule unplaced", async () => {
    retarget(undefined);
    const rules = [rule("f", "deny", "tool:Read(password*)")];
    const grep = (path: string, workspace?: SessionWorkspace) => explain(rules, { tool: "Grep", input: { pattern: "x", path }, ...(workspace === undefined ? {} : { workspace }) });
    // Captured: the search outside the workspace is placed, and outside; inside still meets the rule.
    expect((await grep(join(root, "other"), captured)).decision).toBe("allow");
    for (const path of [oldWs, "secret", join(oldWs, "secret")]) expect((await grep(path, captured)).decision, path).toBe("deny");
    // Without a capture the workspace does not resolve, so the search is unplaced: it meets the rule (fail closed).
    expect((await grep(join(root, "other"))).decision).toBe("deny");
  });

  test("a request without a captured workspace still resolves it per request", async () => {
    retarget(newWs);
    const rules = [rule("rel", "deny", "tool:Read(secret/*)")];
    const read = (file_path: string) => explain(rules, { tool: "Read", input: { file_path } });
    // The spelling resolves to `newWs` now: the relative rule names its folder, the old one no longer.
    expect((await read(join(newWs, "secret", "a.txt"))).decision).toBe("deny");
    expect((await read("secret/a.txt")).decision).toBe("deny");
    expect((await read(join(oldWs, "secret", "a.txt"))).decision).toBe("allow");
    // The unconfined write check follows it too.
    const write = (file_path: string) => explain([], { tool: "Write", input: { file_path, content: "x" }, unconfined: true });
    expect((await write(join(newWs, "n.txt"))).decision).toBe("allow");
    expect((await write(join(oldWs, "n.txt"))).decision).toBe("deny");
  });
});

describe("#374: the captured workspace reaches the request", () => {
  const ws: SessionWorkspace = { real: "/r/ws", given: "/p/workspace/S1" };
  const event = { type: "request", id: "req_1", kind: "approval", tool: "Read", input: { file_path: "a" } } as unknown as RequestEvent;

  test("requestContext carries the session sandbox's captured workspace", () => {
    const live = (sandbox: unknown) => ({ provider: { respond: () => Effect.succeed(undefined) }, sandbox, calls: new Map() }) as unknown as Live;
    const box = { mode: "launcher", status: { kind: "enforced" }, workspace: ws.real, workspaceGiven: ws.given };
    expect(requestContext(live(box), session(), "R1", event, async () => {}, () => {}).workspace).toEqual(ws);
    // No sandbox (the built-in agent): nothing captured, the per-request fallback.
    expect(requestContext(live(undefined), session(), "R1", event, async () => {}, () => {}).workspace).toBeUndefined();
  });

  test("ProviderRequests passes it to the permissions", async () => {
    const seen: ProviderRequest[] = [];
    const permissions: ProviderPermissions = {
      explain: (_s, req) => (seen.push(req), Effect.succeed({ decision: "deny", reason: "rule", rule: "x", layer: "local", command: "tool:Read" })),
      decideProviderRequest: () => Effect.succeed("deny"),
    };
    const requests = new ProviderRequests({ permissions, approvals: () => undefined, key: Buffer.alloc(32), consume: () => {} });
    const ctx = { session: session(), runId: "R1", node: async () => {}, respond: async () => null, log: () => {}, workspace: ws };
    await requests.handle(ctx, event);
    expect(seen.map((r) => r.workspace)).toEqual([ws]);
  });
});
