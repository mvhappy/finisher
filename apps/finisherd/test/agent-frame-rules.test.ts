// The frame reader under the read path-rule family (#570; spec agent §7.4): each PNG a `fin`
// result names is decided as a `workspace_read` of its path before the reader opens it, so
// `deny tool:Read(*.png)` (or any read-family deny covering it) withholds it, a `${workspace}`
// deny covers the session's own workspace, an unresolved rule folder holds it (fail closed),
// and an ask withholds it too (a frame raises no card). `fin` calls themselves stay under the
// command rules: the path rules never decide them.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";
import type { Rule, Session } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { ruledFrameReader } from "../src/agent/builtin/frame-rules.ts";
import { attachImages, IMAGE_LIMITS, materialise } from "../src/agent/builtin/tool-images.ts";
import type { ModelMessage } from "../src/agent/builtin/request.ts";
import { ruledWorkspaceTools } from "../src/agent/builtin/workspace-rules.ts";
import { type ProviderPermissions, providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import type { ToolCall } from "../src/agent/runtime-deps.ts";
import { holdProbeClock } from "./support/probe-clock.ts";

holdProbeClock();

const rule = (id: string, effect: Rule["effect"], command: string): Rule => ({ id, effect, command, layer: "local", source: "test", createdAt: 0 });
const source = (rules: () => Rule[]): RuleSource => ({ layers: () => ({ rules: rules(), projects: new Map() }) });
const session = (id: string) => ({ id, projectId: "P1", mode: "draft", role: "editor", harness: "builtin", status: "running" }) as unknown as Session;
const S1 = session("S1");
/** A session whose workspace folder does not exist. */
const S9 = session("S9");

function png(w: number, h: number): Buffer {
  const chunk = (type: string, data: Buffer) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(td));
    return Buffer.concat([len, td, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  const raw = Buffer.alloc((w + 1) * h, 0x80);
  for (let y = 0; y < h; y++) raw[y * (w + 1)] = 0;
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

let dir: string;
let rules: Rule[];

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "frame-rules-"));
  for (const d of ["workspace/S1/look", "workspace/shared/look"]) mkdirSync(join(dir, d), { recursive: true });
  rules = [];
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

const put = (rel: string) => {
  writeFileSync(join(dir, rel), png(8, 4));
  return join(dir, rel);
};
const dirOf = (p: string) => (p === "P1" ? dir : undefined);
const look = (...files: string[]) => ({ ok: true, output: { exit: 0, stdout: { stills: files.map((file, i) => ({ at: `${i + 1}/1`, file, width: 8, height: 4 })) }, stderrTail: "" } });

/** The reader as `wiring.ts` builds it: the session's rules decide each frame first. */
function reader(sessions: Session[] = [S1, S9], rulesOf: RuleSource = source(() => rules)) {
  const permissions = providerPermissions({ rules: rulesOf, dirOf });
  // The constructor the server wires (`wiring.ts`), so the rules cannot be left out there unseen.
  return ruledFrameReader(dirOf, { permissions, session: (id) => sessions.find((s) => s.id === id) });
}
const ctx = (s: Session) => ({ projectId: s.projectId, sessionId: s.id });

describe("the frame reader in the read path-rule family", () => {
  test("deny tool:Read(*.png) withholds a frame the fin result names, naming the rule", async () => {
    rules = [rule("pngs", "deny", "tool:Read(*.png)")];
    const file = put("workspace/S1/look/a.png");
    const att = await attachImages(ctx(S1), "c1", look(file), reader());
    expect(att!.refs).toEqual([]);
    expect(att!.label).toContain("Frame 1 at 1/1: ");
    expect(att!.label).toMatch(/not shown \(withheld by Finisher's rule pngs \(local layer\)/);
    // Its own name is a read-family spelling too.
    rules = [rule("ws", "deny", "tool:workspace_read(*.png)")];
    expect((await attachImages(ctx(S1), "c1", look(file), reader()))!.refs).toEqual([]);
  });

  test("an allow-all still attaches it", async () => {
    rules = [rule("all", "allow", "tool:*")];
    const file = put("workspace/S1/look/a.png");
    const att = await attachImages(ctx(S1), "c1", look(file), reader());
    expect(att!.refs).toMatchObject([{ n: 1, file: "workspace/S1/look/a.png", width: 8, height: 4 }]);
    rules = [];
    expect((await attachImages(ctx(S1), "c1", look(file), reader()))!.refs).toHaveLength(1);
  });

  test("a deny on another extension, or a write rule, does not affect it", async () => {
    rules = [rule("keys", "deny", "tool:Read(*.key)"), rule("pngWrites", "deny", "tool:Write(*.png)")];
    const file = put("workspace/shared/look/a.png");
    expect((await attachImages(ctx(S1), "c1", look(file), reader()))!.refs).toMatchObject([{ file: "workspace/shared/look/a.png" }]);
  });

  test("a portable ${workspace} deny of the png withholds it in the session's own workspace", async () => {
    rules = [rule("wsLook", "deny", "tool:Read(${workspace}/look/*.png)")];
    const own = put("workspace/S1/look/a.png");
    const shared = put("workspace/shared/look/b.png");
    const att = await attachImages(ctx(S1), "c1", look(own, shared), reader());
    // The own workspace's frame is withheld; shared/ is no `${workspace}` path.
    expect(att!.refs).toMatchObject([{ n: 2, file: "workspace/shared/look/b.png" }]);
    expect(att!.label).toMatch(/Frame 1 at 1\/1: .*not shown \(withheld by Finisher's rule wsLook/);
  });

  test("an unresolved rule folder holds the frame (fail closed), its reason late, no host path", async () => {
    // S9's workspace does not exist: its `${workspace}` deny holds the read family, late.
    rules = [rule("wsLook", "deny", "tool:Read(${workspace}/look/*.png)")];
    const shared = put("workspace/shared/look/b.png");
    const att = await attachImages(ctx(S9), "c1", look(shared), reader());
    expect(att!.refs).toEqual([]);
    expect(att!.label).toMatch(/not shown \(withheld: the folder of rule wsLook did not resolve in time/);
    // The label names only the path fin printed: nothing the rules resolved.
    expect(att!.label.replace(shared, "")).not.toContain(dir);
  });

  test("an ask withholds it: a frame raises no card, the label names the rule", async () => {
    rules = [rule("askPng", "ask", "tool:Read(*.png)")];
    const file = put("workspace/S1/look/a.png");
    const att = await attachImages(ctx(S1), "c1", look(file), reader());
    expect(att!.refs).toEqual([]);
    expect(att!.label).toMatch(/not shown \(Finisher's rule askPng \(local layer\) asks a person before this file is read, and a frame raises no card/);
  });

  test("rules that cannot be read, or an unknown session, withhold it (fail closed)", async () => {
    const file = put("workspace/S1/look/a.png");
    const broken: RuleSource = {
      layers: () => {
        throw new Error("rules file corrupt at /secret/place");
      },
    };
    const att = await attachImages(ctx(S1), "c1", look(file), reader([S1], broken));
    expect(att!.refs).toEqual([]);
    expect(att!.label).toContain("not shown (withheld: Finisher could not read its rules");
    expect(att!.label).not.toContain("/secret/place");
    const unknown = await attachImages(ctx(S1), "c1", look(file), reader([]));
    expect(unknown!.refs).toEqual([]);
  });

  test("a deny added after the frame was attached withholds it from the next request", async () => {
    const file = put("workspace/S1/look/a.png");
    const r = reader();
    const att = (await attachImages(ctx(S1), "c1", look(file), r))!;
    expect(att.refs).toHaveLength(1);
    const messages: ModelMessage[] = [{ role: "tool", toolCallId: "c1", content: "{}", images: att } as ModelMessage];
    const before = await materialise(ctx(S1), messages, r, IMAGE_LIMITS);
    expect((before[0] as { shown?: Array<{ type: string }> }).shown!.map((p) => p.type)).toEqual(["image", "text"]);
    rules = [rule("pngs", "deny", "tool:Read(*.png)")];
    const after = await materialise(ctx(S1), messages, r, IMAGE_LIMITS);
    const shown = (after[0] as { shown?: Array<{ type: string; text?: string }> }).shown!;
    expect(shown.map((p) => p.type)).toEqual(["text"]);
    expect(shown[0]!.text).toContain("Frame 1: not shown (withheld by Finisher's rule pngs (local layer)");
  });
});

describe("fin calls taking workspace paths stay under the command rules", () => {
  test("the path rules never decide a fin call, even one naming a png a deny covers", async () => {
    rules = [rule("pngs", "deny", "tool:Read(*.png)")];
    const explained: string[] = [];
    const permissions = providerPermissions({ rules: source(() => rules), dirOf });
    const spy: Pick<ProviderPermissions, "explain"> = { explain: (s, req) => (explained.push(req.tool), permissions.explain(s, req)) };
    const ran: string[] = [];
    const exec = ruledWorkspaceTools(
      { run: async (call) => (ran.push(call.tool), { ok: true, output: { exit: 0 } }) },
      { permissions: spy, approvals: () => undefined, session: (id) => (id === "S1" ? S1 : undefined), key: Buffer.alloc(32), consume: () => {}, withdraw: () => {}, status: () => "expired" },
    );
    const call = (tool: string, input: unknown): ToolCall => ({ sessionId: "S1", projectId: "P1", runId: "R1", callId: "01J", providerId: "c1", tool, input, cwd: join(dir, "workspace", "S1"), env: {} });
    const fin = await exec.run(call("fin", { argv: ["look", "--out", "workspace/S1/look/a.png", "workspace/S1/look/a.png"] }), new AbortController().signal);
    expect(fin).toMatchObject({ ok: true });
    expect(explained).toEqual([]);
    // The same png through workspace_read is the family's: denied.
    put("workspace/S1/look/a.png");
    const read = await exec.run(call("workspace_read", { path: "look/a.png" }), new AbortController().signal);
    expect(read).toMatchObject({ ok: false, output: { error: { code: "RULE_DENIED", details: { rule: "pngs" } } } });
    expect(explained).toEqual(["workspace_read"]);
    expect(ran).toEqual(["fin"]);
  });
});
