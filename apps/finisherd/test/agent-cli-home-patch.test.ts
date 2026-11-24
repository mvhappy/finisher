// Codex's `apply_patch` meets the CLI-home guard (#479, plan 7E Task 11; spec §7.4): every path
// of a `fileChange` item, each change's `path` and each `move_path`, is judged as a write, so a
// patch request Finisher is asked about never writes the Codex home (`~/.codex/rules`), confined
// or not, in every mode and whatever an allow rule says. (A patch Codex's own guardian approves
// never reaches Finisher: spec 7 §8.6.4 trade-off 11, accepted.)
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeVerdict } from "../src/agent/cli-paths.ts";
import { CLI_HOME_TOOLS, providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";

const HOST = process.platform;
const WIN = HOST === "win32";
const homeVar = (home: string): NodeJS.ProcessEnv => (WIN ? { USERPROFILE: home } : { HOME: home });
const update = (path: string, move?: string) => ({ path, kind: { type: "update", ...(move === undefined ? {} : { move_path: move }) }, diff: "" });
const patch = (...changes: unknown[]) => ({ changes });

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-cli-home-patch-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

async function world() {
  const home = join(tmp, "home");
  const codex = join(home, ".codex");
  const project = join(tmp, "P");
  const ws = join(project, "workspace", "S1");
  mkdirSync(join(codex, "rules"), { recursive: true });
  mkdirSync(ws, { recursive: true });
  writeFileSync(join(codex, "auth.json"), "{}");
  writeFileSync(join(ws, "a.txt"), "a");
  symlinkSync(codex, join(ws, "into-home"), WIN ? "junction" : undefined);
  const rule = cliHomeRule((await resolveCliHome("codex", HOST, homeVar(home)))!, ws, HOST);
  return { codex, project, ws, rule };
}

describe("apply_patch and the Codex home (#479)", () => {
  test("apply_patch is a guarded CLI-home tool", () => {
    expect(CLI_HOME_TOOLS.has("apply_patch")).toBe(true);
  });

  test("every path and move_path of a patch is judged as a write, confined and unconfined", async () => {
    const { codex, ws, rule } = await world();
    for (const unconfined of [false, true]) {
      const r = ruleFor(rule, unconfined);
      const v = (input: unknown) => cliHomeVerdict(r, ws, "apply_patch", input, HOST);
      // Inside the workspace, relative or absolute: allowed.
      expect(v(patch(update("a.txt"), update(join(ws, "b.txt")))), `${unconfined}`).toBe(false);
      // Into the home: by its path, by a relative climb, through a workspace link, by a move.
      for (const input of [
        patch(update(join(codex, "rules", "default.rules"))),
        patch(update("a.txt"), update(join(codex, "rules", "x.rules"))),
        patch(update(join("..", "..", "..", "home", ".codex", "rules", "default.rules"))),
        patch(update(join("into-home", "rules", "default.rules"))),
        patch(update("a.txt", join(codex, "rules", "default.rules"))),
        patch(update(join(codex, "auth.json"))),
      ]) {
        expect(v(input), `${unconfined} ${JSON.stringify(input)}`).not.toBe(false);
      }
      // No changes, a path that is not a string, or one Codex writes under another name than
      // `spell` would judge (review #479 B1: Codex trims nothing and expands no `~`): denied.
      for (const input of [
        {},
        patch(),
        patch({ kind: { type: "add" } }),
        patch(update("a.txt", 7 as unknown as string)),
        patch(update("a.txt\uFEFF")),
        patch(update(" a.txt")),
        patch(update("a.txt", "b.txt ")),
        patch(update("~/x")),
        patch(update("a.txt", "~")),
      ]) {
        expect(v(input), `${unconfined} ${JSON.stringify(input)}`).toBe("unresolvable");
      }
    }
  });

  test("an allow-everything rule does not lift a patch into the home, in any mode", async () => {
    const { codex, project, ws, rule } = await world();
    const allowAll: Rule = { id: "r1", effect: "allow", command: "tool:*", layer: "local", source: "test", createdAt: 0 };
    const source: RuleSource = { layers: () => ({ rules: [allowAll], projects: new Map() }) };
    const perms = providerPermissions({ rules: source, dirOf: () => project, platform: HOST });
    const session = (mode: Session["mode"]) => ({ id: "S1", projectId: "P1", mode, role: "editor", provider: "codex" }) as unknown as Session;
    for (const mode of ["plan", "draft", "auto"] as const) {
      for (const unconfined of [false, true]) {
        const decide = (input: unknown) => Effect.runPromise(perms.explain(session(mode), { tool: "apply_patch", input, cliHome: rule, ...(unconfined ? { unconfined } : {}) }));
        expect(await decide(patch(update(join(codex, "rules", "default.rules")))), `${mode} ${unconfined}`).toMatchObject({ decision: "deny", reason: "cliHome", layer: "managed" });
        expect(await decide(patch(update(join(ws, "a.txt"), join(codex, "rules", "default.rules")))), `${mode} ${unconfined}`).toMatchObject({ decision: "deny", reason: "cliHome" });
        expect((await decide(patch(update(join(ws, "a.txt"))))).reason, `${mode} ${unconfined}`).not.toBe("cliHome");
        // A trailing U+FEFF names another file than the one `trim()` would judge (review #479 B1).
        expect(await decide(patch(update(`${join(ws, "a.txt")}\uFEFF`))), `${mode} ${unconfined}`).toMatchObject({ decision: "deny" });
      }
    }
  });
});
