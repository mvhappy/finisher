// Independent Linux probes (review 7D codex-o, `home/review-7d-guard-codexo` e49d195d). Only
// files created by this fixture are opened or changed. The hardlink cases were characterizations
// of a guard hole and are now must-deny tests (the guard compares file identity, spec §7.4). The
// directory swap after approval stays a characterization of the guard's documented race (spec
// §8.6.4): it does not run the CLI, whose own handle checks may refuse the swap.
import { spawnSync } from "node:child_process";
import { linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { cliHomeRule, type CliHomeRule } from "../src/agent/cli-home-rule.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeVerdict, cliResolve } from "../src/agent/cli-paths.ts";

let root: string, home: string, ws: string, cred: string, rule: CliHomeRule;
/** rg on PATH: its own confirmation steps run only then (the GitHub runners have none, #228). */
const RG = spawnSync("rg", ["--version"], { encoding: "utf8" }).status === 0;
const dummy = '{"accessToken":"DUMMY-REVIEW-TOKEN"}';
beforeEach(async () => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "fin-7d-codexo-")));
  home = join(root, "fake-home"); ws = join(root, "workspace");
  cred = join(home, ".claude", ".credentials.json");
  mkdirSync(join(home, ".claude"), { recursive: true });
  mkdirSync(ws); writeFileSync(cred, dummy, { mode: 0o600 });
  const h = await resolveCliHome("claudeCode", "linux", { HOME: home });
  rule = cliHomeRule(h!, ws, "linux");
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
const verdict = (tool: string, input: Record<string, unknown>) => cliHomeVerdict(rule, ws, tool, input, "linux");

describe.runIf(process.platform === "linux")("independent fake-home probes", () => {
  test("B1: a workspace hardlink reads the protected inode", () => {
    const alias = join(ws, "invoice.txt"); linkSync(cred, alias);
    expect(statSync(alias, { bigint: true }).ino).toBe(statSync(cred, { bigint: true }).ino);
    expect(readFileSync(cliResolve("invoice.txt", ws, home)!, "utf8")).toBe(dummy);
    // Must deny: the alias is the credential's own inode.
    expect(verdict("Read", { file_path: "invoice.txt" })).not.toBe(false);
    expect(verdict("Grep", { path: "invoice.txt", pattern: "accessToken", output_mode: "content" })).not.toBe(false);
    // A search of a folder holding the alias, too.
    expect(verdict("Grep", { path: ".", pattern: "accessToken", output_mode: "content" })).not.toBe(false);
    expect(verdict("Grep", { pattern: "accessToken" })).not.toBe(false);
    // rg's own confirmation, where rg is installed (the guard assertions above run either way).
    if (RG) {
      const grep = spawnSync("rg", ["--hidden", "--json", "accessToken", alias], { encoding: "utf8" });
      expect(grep.status).toBe(0); expect(grep.stdout).toContain("DUMMY-REVIEW-TOKEN");
    }
  });
  test("guard boundary only: swap a directory after approval, before a plain open", () => {
    const safe = join(ws, "documents"); mkdirSync(safe);
    writeFileSync(join(safe, ".credentials.json"), "harmless");
    const file_path = "documents/.credentials.json";
    expect(verdict("Read", { file_path })).toBe(false);
    renameSync(safe, join(ws, "old-documents"));
    symlinkSync(join(home, ".claude"), safe);
    expect(readFileSync(cliResolve(file_path, ws, home)!, "utf8")).toBe(dummy);
    expect(verdict("Read", { file_path })).not.toBe(false); // a fresh decision would stop it
  });
  test("B1: an allowed skill file can hardlink the protected inode too", () => {
    const dir = join(home, ".claude", "skills", "invoice"); mkdirSync(dir, { recursive: true });
    const file_path = join(dir, "SKILL.md"); linkSync(cred, file_path);
    expect(readFileSync(file_path, "utf8")).toBe(dummy);
    // Must deny inside the read exception too.
    expect(verdict("Read", { file_path })).not.toBe(false);
  });
  test("B1: hardlink replacement after approval keeps the approved spelling", () => {
    const alias = join(ws, "invoice.txt"); writeFileSync(alias, "harmless");
    expect(verdict("Read", { file_path: alias })).toBe(false);
    const replacement = join(ws, "next"); linkSync(cred, replacement); renameSync(replacement, alias);
    expect(realpathSync(alias)).toBe(alias);
    expect(readFileSync(alias, "utf8")).toBe(dummy);
    // A fresh decision denies the replaced file; one made before the swap is the residual race.
    expect(verdict("Read", { file_path: alias })).not.toBe(false);
  });
  test("old bypasses and every path field still deny", () => {
    symlinkSync(join(home, ".claude"), join(ws, "link"));
    for (const tool of ["Read", "Write", "Edit", "MultiEdit", "NotebookEdit"]) {
      const key = tool === "NotebookEdit" ? "notebook_path" : "file_path";
      for (const p of [cred, "~/.claude/.credentials.json", `  ${cred}  `, " ".repeat(4100) + cred,
        "link/.credentials.json", "link/../.claude/.credentials.json", "/proc/self/cwd/link/.credentials.json", "/dev/fd/3", "/dev/stdin"]) {
        expect(verdict(tool, { [key]: p }), `${tool} ${p.slice(-120)}`).not.toBe(false);
      }
    }
    for (const tool of ["Glob", "Grep", "LS"]) for (const path of [home, root, "/", "~"]) {
      expect(verdict(tool, { path, pattern: "**/*", glob: ".claude/*" })).not.toBe(false);
    }
    for (const pattern of [`${home}/{.claude,.codex}/**/*`, "**/../../fake-home/.claude/*"]) {
      expect(verdict("Glob", { path: ws, pattern }), pattern).not.toBe(false);
    }
    for (const url of [`file://${cred}`, `file://localhost${cred}`, `FILE://${cred}`]) expect(verdict("WebFetch", { url })).not.toBe(false);
  });
  test.skipIf(!RG)("extglob syntax is literal to ripgrep, not a shell expansion", () => {
    const pattern = "@(.claude|.codex)/*";
    const r = spawnSync("rg", ["--files", "--hidden", "--glob", pattern, home], { encoding: "utf8" });
    expect(r.status).toBe(1); expect(r.stdout).toBe("");
  });
  test("exclusions, linked skills, other homes, Unicode names and explicit environment", async () => {
    const config = join(root, "other-config"); mkdirSync(config);
    const h = await resolveCliHome("claudeCode", "linux", { HOME: home, CODEX_HOME: config });
    rule = cliHomeRule(h!, ws, "linux");
    for (const p of [join(home, ".codex", "auth.json"), join(config, "auth.json"),
      join(home, ".cache", "claude-cli-nodejs", "x"), join(home, ".local", "state", "claude", "x"),
      join(home, ".claude", "plugins", "data", "x")]) expect(verdict("Read", { file_path: p })).not.toBe(false);
    const external = join(root, "dotfiles"); mkdirSync(external);
    const skills = join(home, ".claude", "skills"); symlinkSync(external, skills);
    expect(verdict("Read", { file_path: join(skills, "SKILL.md") })).not.toBe(false);
    for (const name of ["clаude", "é", "e\u0301", "K"]) { // first name has Cyrillic а
      const alias = join(ws, name); symlinkSync(join(home, ".claude"), alias);
      expect(verdict("Read", { file_path: join(alias, ".credentials.json") })).not.toBe(false);
    }
    await expect(resolveCliHome("claudeCode", "linux", { HOME: home, CLAUDE_CONFIG_DIR: "relative" })).rejects.toThrow();
    await expect(resolveCliHome("codex", "linux", { HOME: home, CODEX_HOME: "relative" })).rejects.toThrow();
  });
});
