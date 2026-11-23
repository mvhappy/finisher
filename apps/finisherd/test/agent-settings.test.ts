// The CLIs' auto-mode settings (plan 7D/7E auto modes, AM-0: AM-1 and AM-18):
// `agents.claudeCode.autoMode`, `agents.codex.guardian` and `agents.claudeCode.bashSandbox`,
// each a boolean defaulting to `true`, read per use; a non-boolean is a reported problem and
// reads as the default. The settings objects keep only an explicit `false` (the existing
// `{enabled: true}` reads stay as they are).
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { claudeAutoMode, claudeBashSandbox, codexGuardian, readAgentSettings } from "../src/agent/settings.ts";

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-settings-"));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

const write = (agents: unknown) => writeFileSync(join(dir, "settings.json"), JSON.stringify({ agents }));
const read = () => readAgentSettings(dir);

describe("auto-mode settings", () => {
  test("auto_mode_defaults_true: no file, no section, no key", () => {
    expect(claudeAutoMode(read().settings.claudeCode)).toBe(true);
    write({});
    expect(claudeAutoMode(read().settings.claudeCode)).toBe(true);
    write({ claudeCode: { enabled: true } });
    expect(claudeAutoMode(read().settings.claudeCode)).toBe(true);
    expect(read().settings.claudeCode).toEqual({ enabled: true });
    write({ claudeCode: { autoMode: false } });
    expect(claudeAutoMode(read().settings.claudeCode)).toBe(false);
    expect(read().error).toBeUndefined();
    write({ claudeCode: { autoMode: true } });
    expect(claudeAutoMode(read().settings.claudeCode)).toBe(true);
  });

  test("guardian_defaults_true: no file, no section, no key", () => {
    expect(codexGuardian(read().settings.codex)).toBe(true);
    write({ codex: { enabled: true } });
    expect(codexGuardian(read().settings.codex)).toBe(true);
    expect(read().settings.codex).toEqual({ enabled: true });
    write({ codex: { guardian: false } });
    expect(codexGuardian(read().settings.codex)).toBe(false);
    expect(read().error).toBeUndefined();
  });

  test("bash_sandbox_defaults_true: no file, no section, no key", () => {
    expect(claudeBashSandbox(read().settings.claudeCode)).toBe(true);
    write({ claudeCode: {} });
    expect(claudeBashSandbox(read().settings.claudeCode)).toBe(true);
    write({ claudeCode: { bashSandbox: false } });
    expect(claudeBashSandbox(read().settings.claudeCode)).toBe(false);
    expect(read().error).toBeUndefined();
  });

  // Owner decision (2026-11-18, review S3): an unusable mode key fails safe, as `enabled` does.
  for (const bad of ["false", "off", 0, null] as const) {
    test(`bad_auto_mode_reads_manual (${JSON.stringify(bad)}): one warning naming the key and that it takes a boolean`, () => {
      write({ claudeCode: { autoMode: bad } });
      const r = read();
      expect(claudeAutoMode(r.settings.claudeCode)).toBe(false);
      expect(r.settings.claudeCode.enabled).toBe(true);
      expect(r.error).toMatch(/agents\.claudeCode\.autoMode must be a boolean \(true or false\).*manual mode/);
      expect(r.error!.match(/autoMode/g)).toHaveLength(1);
    });

    test(`bad_guardian_reads_manual (${JSON.stringify(bad)}): one warning naming the key and that it takes a boolean`, () => {
      write({ codex: { guardian: bad } });
      const r = read();
      expect(codexGuardian(r.settings.codex)).toBe(false);
      expect(r.settings.codex.enabled).toBe(true);
      expect(r.error).toMatch(/agents\.codex\.guardian must be a boolean \(true or false\).*manual mode/);
      expect(r.error!.match(/guardian/g)).toHaveLength(1);
    });

    test(`bad_bash_sandbox_reads_on (${JSON.stringify(bad)}): the safe default, reported`, () => {
      write({ claudeCode: { bashSandbox: bad } });
      const r = read();
      expect(claudeBashSandbox(r.settings.claudeCode)).toBe(true);
      expect(claudeAutoMode(r.settings.claudeCode)).toBe(true);
      expect(r.error).toContain("agents.claudeCode.bashSandbox must be a boolean (true or false)");
    });
  }
});
