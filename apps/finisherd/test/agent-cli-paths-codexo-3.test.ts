// The codex-o probing review 7D codexo-3 (at 51e96144, `home/review-7d-guard-codexo-3`): its ALLOW
// characterisations are now must-deny regressions. All credentials are dummy temp fixtures. On each
// host's own OS; a case that needs a file symlink is skipped, with a note, where the host may not
// make one (Windows without the symlink privilege).
// - B1: a credential or state name that is a link into a read exception (`skills/`, `plugins/`,
//   `projects/<enc>/`, `memory/`) is refused by that name, and its single-link target is refused
//   inside the exception too (the inventory keeps a symlinked secret's target, any link count).
// - S1: the legacy state file (`<config>/.config.json`) and the custom home's staging file
//   (`$CLAUDE_CONFIG_DIR/.claude.json.tmp.<pid>.<hex>`) are identities.
// - S2: an alias of a deny-read file other than the server-data keys is a path-only residual
//   (spec §8.6.4 trade-off 9); the server-data key alias is refused.
import { linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterAll, afterEach, beforeEach, expect, test, vi } from "vitest";
// Keep this probe free of native builds; the injected deny-list paths below are all fixtures.
vi.mock("@finisher/fin-node", () => ({ testHooks: undefined, sandboxAgentDenyRead: () => { throw Error("inject fixture deny list"); } }));
import { unconfinedGuard } from "../src/agent/cli-unconfined.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, encodeProjectPath, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict } from "../src/agent/cli-paths.ts";

const HOST = process.platform;
const WIN = HOST === "win32";
const homeVar = (h: string): NodeJS.ProcessEnv => (WIN ? { USERPROFILE: h } : { HOME: h });
let root: string, home: string, cfg: string, ws: string;
const dummy = "DUMMY-CODEXO-3-CREDENTIAL";
const skipped = new Set<string>();
function put(p: string) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, dummy); return p; }
/** A file symlink, or false (noted) where this host may not make one. */
function fileLink(target: string, at: string): boolean {
  mkdirSync(dirname(at), { recursive: true });
  try {
    symlinkSync(target, at, "file");
    return true;
  } catch (e) {
    if (WIN && (e as NodeJS.ErrnoException).code === "EPERM") {
      skipped.add(expect.getState().currentTestName ?? at);
      return false;
    }
    throw e;
  }
}
const dirLink = (target: string, at: string) => symlinkSync(target, at, WIN ? "junction" : "dir");
beforeEach(() => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codexo-3-")));
  home = join(root, "home"); cfg = join(home, ".claude-work"); ws = join(root, "workspace");
  mkdirSync(ws); mkdirSync(cfg, { recursive: true });
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
afterAll(() => {
  if (skipped.size > 0) console.warn(`no file symlink privilege: ${skipped.size} case(s) skipped: ${[...skipped].join("; ")}`);
});
async function rule(unconfined: boolean) {
  const h = (await resolveCliHome("claudeCode", HOST, { ...homeVar(home), CLAUDE_CONFIG_DIR: cfg }))!;
  return ruleFor(cliHomeRule(h, ws, HOST), unconfined);
}
/** Each read exception of Claude Code's rule (spec §7.4): `skills/`, `plugins/`, this session's `projects/<enc>/` and its `memory/`. */
const exceptions = () => {
  const project = join(cfg, "projects", encodeProjectPath(ws));
  return { skills: join(cfg, "skills", "x"), plugins: join(cfg, "plugins", "p"), project, memory: join(project, "memory") };
};
const MODES = [false, true] as const;
const KINDS = ["skills", "plugins", "project", "memory"] as const;

for (const mode of MODES) {
  for (const kind of KINDS) {
    test(`B1 a credential symlink into ${kind}/ is refused by its name and at its single-link target (unconfined=${mode})`, async () => {
      const backing = put(join(exceptions()[kind], "backing.json"));
      const source = join(cfg, ".credentials.json");
      if (!fileLink(backing, source)) return;
      const r = await rule(mode);
      // No hardlink and no swap after the check: a stable layout.
      expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).toBe("home");
      expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
      expect(cliHomeVerdict(r, ws, "Edit", { file_path: backing })).not.toBe(false);
      expect(cliHomeVerdict(r, ws, "Grep", { path: exceptions()[kind], pattern: dummy })).toBe("aliased");
      expect(readFileSync(source, "utf8")).toBe(dummy);
      // Another file of the same exception stays readable.
      const plain = put(join(exceptions()[kind], "plain.md"));
      expect(cliHomeVerdict(r, ws, "Read", { file_path: plain })).toBe(false);
    });
  }

  test(`B1 a state-file symlink into a read exception is refused, name and target (unconfined=${mode})`, async () => {
    const backing = put(join(cfg, "skills", "state-backing.json"));
    const source = join(cfg, ".claude.json");
    if (!fileLink(backing, source)) return;
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).toBe("home");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
    expect(readFileSync(source, "utf8")).toBe(dummy);
  });

  test(`B1 a symlinked Anthropic profile credential is listed by its target, and its alias refused (unconfined=${mode})`, async () => {
    const backing = put(join(cfg, "skills", "backing.json"));
    const source = join(home, ".config", "anthropic", "credentials", "default.json");
    if (!fileLink(backing, source)) return;
    const alias = join(cfg, "skills", "invoice.json"); linkSync(backing, alias);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).not.toBe(false);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe("aliased");
    expect(cliHomeVerdict(r, ws, "Grep", { path: join(cfg, "skills"), pattern: dummy })).not.toBe(false);
    expect(readFileSync(alias, "utf8")).toBe(dummy);
  });

  test(`B1 a link inside a read exception that leads to a credential is linkOut (unconfined=${mode})`, async () => {
    const source = put(join(cfg, ".credentials.json"));
    const r = await rule(mode);
    for (const kind of KINDS) {
      const at = join(exceptions()[kind], "alias");
      if (!fileLink(source, at)) return;
      expect(cliHomeVerdict(r, ws, "Read", { file_path: at }), kind).toBe("linkOut");
    }
    const a = join(ws, "alias");
    if (!fileLink(source, a)) return;
    expect(cliHomeVerdict(r, ws, "Read", { file_path: a })).not.toBe(false);
  });

  test(`S1 the legacy state file is an identity (unconfined=${mode})`, async () => {
    const source = put(join(cfg, ".config.json"));
    const alias = join(cfg, "skills", "legacy.json"); mkdirSync(dirname(alias)); linkSync(source, alias);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).toBe("home");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe("aliased");
    expect(readFileSync(alias, "utf8")).toBe(dummy);
  });

  test(`S1 the custom home's state staging file is an identity (unconfined=${mode})`, async () => {
    const source = put(join(cfg, ".claude.json.tmp.123.abcdefabcdef"));
    const alias = join(cfg, "skills", "staging.json"); mkdirSync(dirname(alias)); linkSync(source, alias);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).toBe("home");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe("aliased");
    expect(readFileSync(alias, "utf8")).toBe(dummy);
  });

  test(`control: regular Anthropic credential aliases inside the grant are denied (unconfined=${mode})`, async () => {
    const source = put(join(home, ".config", "anthropic", "credentials", "default.json"));
    const alias = join(cfg, "skills", "invoice.json"); mkdirSync(dirname(alias)); linkSync(source, alias);
    expect(cliHomeVerdict(await rule(mode), ws, "Read", { file_path: alias })).toBe("aliased");
  });

  test(`control: custom config state-file identity is protected (unconfined=${mode})`, async () => {
    const source = put(join(cfg, ".claude.json"));
    const alias = join(cfg, "skills", "state.json"); mkdirSync(dirname(alias)); linkSync(source, alias);
    expect(cliHomeVerdict(await rule(mode), ws, "Read", { file_path: alias })).toBe("aliased");
  });
}

test("S2 linked HOME, SSH and server-data roots are resolved; only the server-data keys are identities", async () => {
  const realHome = join(root, "real-home"); mkdirSync(realHome);
  const linkedHome = join(root, "home-link"); dirLink(realHome, linkedHome);
  const ssh = join(root, "dotfiles", "ssh"), key = put(join(ssh, "id_ed25519"));
  dirLink(ssh, join(realHome, ".ssh"));
  const data = join(root, "real-data"), localKey = put(join(data, "auth", "local.key"));
  const dataLink = join(root, "data-link"); dirLink(data, dataLink);
  const h = (await resolveCliHome("claudeCode", HOST, homeVar(linkedHome)))!;
  const input = { home: linkedHome, serverData: dataLink, sessionDir: join(dataLink, "agents", "s1") } as Parameters<typeof unconfinedGuard>[0];
  const u = await unconfinedGuard(input, HOST === "darwin" ? "macos" : WIN ? "windows" : "linux", h, HOST, (_os, i) => [i.serverData, join(i.home, ".ssh")]);
  const r = ruleFor(cliHomeRule(h, ws, HOST, u), true);
  for (const file_path of [key, join(linkedHome, ".ssh", "id_ed25519"), localKey]) {
    expect(cliHomeVerdict(r, ws, "Read", { file_path })).toBe("protected");
  }
  // Trade-off 9 as restated: a deny-read file other than the server-data keys is guarded by path
  // only, so its hardlink alias elsewhere is a named residual (the profile's allow-list is the
  // stronger control under the launcher).
  const keyAlias = join(ws, "key-alias"); linkSync(key, keyAlias);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: keyAlias })).toBe(false);
  const authAlias = join(ws, "auth-alias"); linkSync(localKey, authAlias);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: authAlias })).toBe("aliased");
});
