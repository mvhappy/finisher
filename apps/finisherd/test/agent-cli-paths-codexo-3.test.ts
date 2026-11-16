// Review-only characterisations at 51e96144. All credentials are dummy temp fixtures.
import { linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
// Keep this probe free of native builds; the injected deny-list paths below are all fixtures.
vi.mock("@finisher/fin-node", () => ({ testHooks: undefined, sandboxAgentDenyRead: () => { throw Error("inject fixture deny list"); } }));
import { unconfinedGuard } from "../src/agent/cli-unconfined.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict } from "../src/agent/cli-paths.ts";

let root: string, home: string, cfg: string, ws: string;
const dummy = "DUMMY-CODEXO-3-CREDENTIAL";
function put(p: string) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, dummy); return p; }
beforeEach(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "fin-codexo-3-")));
  home = join(root, "home"); cfg = join(home, ".claude-work"); ws = join(root, "workspace");
  mkdirSync(ws); mkdirSync(cfg, { recursive: true });
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
async function rule(unconfined: boolean) {
  const h = (await resolveCliHome("claudeCode", "linux", { HOME: home, CLAUDE_CONFIG_DIR: cfg }))!;
  return ruleFor(cliHomeRule(h, ws, "linux"), unconfined);
}

test.each([false, true])("GAP: fixed Claude credential symlink into a read exception has nlink=1 (unconfined=%s)", async (mode) => {
  const backing = put(join(cfg, "skills", "backing.json"));
  const source = join(cfg, ".credentials.json"); symlinkSync(backing, source);
  const r = await rule(mode);
  // This needs no hardlink and no swap after checking.
  for (const file_path of [source, backing]) expect(cliHomeVerdict(r, ws, "Read", { file_path })).toBe(false);
  expect(readFileSync(source, "utf8")).toBe(dummy);
});

test.each([false, true])("GAP: config state symlink into a read exception has nlink=1 (unconfined=%s)", async (mode) => {
  const backing = put(join(cfg, "skills", "state-backing.json"));
  const source = join(cfg, ".claude.json"); symlinkSync(backing, source);
  const r = await rule(mode);
  for (const file_path of [source, backing]) expect(cliHomeVerdict(r, ws, "Read", { file_path })).toBe(false);
  expect(readFileSync(source, "utf8")).toBe(dummy);
});

test.each([false, true])("GAP: symlinked Anthropic profile credential is absent from identities (unconfined=%s)", async (mode) => {
  const backing = put(join(cfg, "skills", "backing.json"));
  const source = join(home, ".config", "anthropic", "credentials", "default.json");
  mkdirSync(dirname(source), { recursive: true }); symlinkSync(backing, source);
  const alias = join(cfg, "skills", "invoice.json"); linkSync(backing, alias);
  const r = await rule(mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).toBe(false);
  // Both files lie inside the granted CLI home, including the Read target. No race.
  expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(false);
  expect(readFileSync(source, "utf8")).toBe(dummy);
  expect(readFileSync(alias, "utf8")).toBe(dummy);
  expect(cliHomeVerdict(r, ws, "Grep", { path: join(cfg, "skills"), pattern: dummy })).toBe(false);
});

test.each([false, true])("GAP: legacy config state file has no protected identity (unconfined=%s)", async (mode) => {
  const source = put(join(cfg, ".config.json"));
  const alias = join(cfg, "skills", "legacy.json"); mkdirSync(dirname(alias)); linkSync(source, alias);
  const r = await rule(mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).toBe("home");
  expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(false);
  expect(readFileSync(alias, "utf8")).toBe(dummy);
});

test("B1 control: linked HOME, SSH and server-data roots are resolved; SSH file identities are not inventoried", async () => {
  const realHome = join(root, "real-home"); mkdirSync(realHome);
  const linkedHome = join(root, "home-link"); symlinkSync(realHome, linkedHome);
  const ssh = join(root, "dotfiles", "ssh"), key = put(join(ssh, "id_ed25519"));
  symlinkSync(ssh, join(realHome, ".ssh"));
  const data = join(root, "real-data"), localKey = put(join(data, "auth", "local.key"));
  const dataLink = join(root, "data-link"); symlinkSync(data, dataLink);
  const h = (await resolveCliHome("claudeCode", "linux", { HOME: linkedHome }))!;
  const input = { home: linkedHome, serverData: dataLink, sessionDir: join(dataLink, "agents", "s1") } as Parameters<typeof unconfinedGuard>[0];
  const u = await unconfinedGuard(input, "linux", h, "linux", (_os, i) => [i.serverData, join(i.home, ".ssh")]);
  const r = ruleFor(cliHomeRule(h, ws, "linux", u), true);
  for (const file_path of [key, join(linkedHome, ".ssh", "id_ed25519"), localKey]) {
    expect(cliHomeVerdict(r, ws, "Read", { file_path })).toBe("protected");
  }
  const keyAlias = join(ws, "key-alias"); linkSync(key, keyAlias);
  // Trade-off 9 currently overstates the identity coverage of the whole deny-read list.
  expect(cliHomeVerdict(r, ws, "Read", { file_path: keyAlias })).toBe(false);
  const authAlias = join(ws, "auth-alias"); linkSync(localKey, authAlias);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: authAlias })).toBe("aliased");
});

test.each([false, true])("GAP: custom config state staging file has no protected identity (unconfined=%s)", async (mode) => {
  const source = put(join(cfg, ".claude.json.tmp.123.abcdefabcdef"));
  const alias = join(cfg, "skills", "staging.json"); mkdirSync(dirname(alias)); linkSync(source, alias);
  const r = await rule(mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).toBe("home");
  expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(false);
  expect(readFileSync(alias, "utf8")).toBe(dummy);
});

test.each([false, true])("control: regular Anthropic credential aliases inside the grant are denied (unconfined=%s)", async (mode) => {
  const source = put(join(home, ".config", "anthropic", "credentials", "default.json"));
  const alias = join(cfg, "skills", "invoice.json"); mkdirSync(dirname(alias)); linkSync(source, alias);
  expect(cliHomeVerdict(await rule(mode), ws, "Read", { file_path: alias })).toBe("aliased");
});

test.each([false, true])("control: custom config state-file identity is protected (unconfined=%s)", async (mode) => {
  const source = put(join(cfg, ".claude.json"));
  const alias = join(cfg, "skills", "state.json"); mkdirSync(dirname(alias)); linkSync(source, alias);
  expect(cliHomeVerdict(await rule(mode), ws, "Read", { file_path: alias })).toBe("aliased");
});

test.each([false, true])("control: links out of workspace and read exceptions to credentials are denied (unconfined=%s)", async (mode) => {
  const source = put(join(cfg, ".credentials.json"));
  const a = join(ws, "alias"); symlinkSync(source, a);
  const b = join(cfg, "skills", "alias"); mkdirSync(dirname(b)); symlinkSync(source, b);
  const r = await rule(mode);
  for (const file_path of [a, b]) expect(cliHomeVerdict(r, ws, "Read", { file_path })).not.toBe(false);
});
