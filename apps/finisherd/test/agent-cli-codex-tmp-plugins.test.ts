// Codex's plugin marketplace clone under `~/.codex/.tmp/plugins/` (owner decision #793,
// `cli-secrets.ts` `CODEX_SUBFOLDERS[".tmp"].sub`): guarded by path alone, as Codex's `plugins/` and
// `cache/` are, through a nested subfolder entry; the rest of `.tmp/` is still walked for identity,
// and the clone's `.git` `config` stays an identity as every plugin clone's does. Before #793 every
// file-tool decision listed the whole clone (~7,900 entries, up to 0.65 s under load).
// All files and links are dummy fixtures under a temporary fake home; never invokes a CLI.
import { linkSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, sep } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { type CliHomeRule, cliHomeRule, credentialScanDirs, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { inventory } from "../src/agent/cli-inventory.ts";

let root: string, home: string, codex: string, tmp: string, plugins: string, ws: string;
const put = (p: string, v = "x") => (mkdirSync(dirname(p), { recursive: true }), writeFileSync(p, v), p);
const under = (p: string, dir: string) => p === dir || p.startsWith(dir + sep);
beforeEach(() => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codex-tmp-")));
  home = join(root, "home");
  codex = join(home, ".codex");
  tmp = join(codex, ".tmp");
  plugins = join(tmp, "plugins");
  ws = join(root, "workspace");
  mkdirSync(ws, { recursive: true });
  put(join(codex, "auth.json"));
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

async function rule(mode: boolean): Promise<CliHomeRule> {
  const h = (await resolveCliHome("codex", process.platform, { HOME: home, USERPROFILE: home }))!;
  return ruleFor(cliHomeRule(h, ws, process.platform), mode);
}
/** This host's file system, recording each listing. */
function listing(): { env: PathEnv; listed: string[] } {
  const native = hostEnv();
  const listed: string[] = [];
  return { env: { ...native, readdir: (p) => (listed.push(p), native.readdir(p)) }, listed };
}
const idOf = (p: string) => hostEnv().fileId(p)!.key;

for (const mode of [false, true]) {
  test(`a file in .tmp/plugins/ is refused by path, not identity-scanned (${mode})`, async () => {
    const file = put(join(plugins, "plugins", "some-plugin", "README.md"));
    const alias = join(ws, "alias");
    linkSync(file, alias);
    const r = await rule(mode);
    expect(inventory(r, hostEnv()).ids.has(idOf(file))).toBe(false);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: file })).toBe("home");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(false);
  });

  test(`the rest of .tmp/ is still walked for identity (${mode})`, async () => {
    mkdirSync(plugins, { recursive: true });
    const nested = put(join(tmp, "other", "token"));
    const deeper = put(join(tmp, "other", "a", "b", "token"));
    const files = [nested, deeper, put(join(tmp, "plugins.sha")), put(join(tmp, "plugins.sync.lock")), put(join(tmp, "loose-token"))];
    const r = await rule(mode);
    const inv = inventory(r, hostEnv());
    expect(inv.incomplete).toEqual([]);
    for (const f of files) expect(inv.ids.has(idOf(f)), f).toBe(true);
    const alias = join(ws, "alias");
    linkSync(nested, alias);
    // Confined, identities are judged only inside the home (`identityWithin`).
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(mode ? "aliased" : false);
  });

  test(`the clone's .git config stays an identity (${mode})`, async () => {
    const config = put(join(plugins, ".git", "config"), "[remote \"origin\"]\n\turl = https://user:DUMMY@example.invalid/x.git\n");
    const sub = put(join(plugins, ".git", "modules", "vendored", "config"));
    put(join(plugins, ".git", "objects", "ab", "cdef"));
    const alias = join(ws, "alias");
    linkSync(config, alias);
    const r = await rule(mode);
    const inv = inventory(r, hostEnv());
    expect(inv.incomplete).toEqual([]);
    expect(inv.ids.has(idOf(config))).toBe(true);
    expect(inv.ids.has(idOf(sub))).toBe(true);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(mode ? "aliased" : false);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: config })).toBe("home");
  });

  test(`a decision does not list a large .tmp/plugins/ clone (${mode})`, async () => {
    for (let d = 0; d < 40; d++) for (let i = 0; i < 50; i++) put(join(plugins, "plugins", `p${d}`, "skills", `f${i}.md`));
    put(join(plugins, ".git", "config"));
    const plain = put(join(ws, "plain"));
    const r = await rule(mode);
    const { env, listed } = listing();
    expect(cliHomeVerdict(r, ws, "Read", { file_path: plain }, env)).toBe(false);
    // The inventory ran and listed `.tmp/` itself, but nothing in the clone but its git metadata.
    expect(listed).toContain(tmp);
    expect(listed.filter((p) => under(p, plugins) && !under(p, join(plugins, ".git")))).toEqual([]);
  });
}

// The nesting is general (`ScanDir.nested`): a write never grows a walked folder, and a nested
// path-only folder is not walked, so a write may land there (as in a top-level path-only one).
test("a write may land in a nested path-only folder, not elsewhere in its walked parent", () => {
  const listed = join(root, "listed");
  mkdirSync(join(listed, ".tmp", "plugins"), { recursive: true });
  mkdirSync(join(listed, ".tmp", "other"), { recursive: true });
  const r: CliHomeRule = {
    home,
    roots: [],
    prefixes: [],
    read: [],
    write: [],
    credentials: [],
    credentialDirs: [{ dir: listed, top: true, pathOnly: [], nested: { ".tmp": { pathOnly: ["plugins"] } } }],
  };
  const write = (p: string) => cliHomeVerdict(r, ws, "Write", { file_path: join(listed, ...p.split("/")) });
  expect(write(".tmp/plugins/new")).toBe(false);
  expect(write(".tmp/plugins/a/b/new")).toBe(false);
  expect(write(".tmp/new")).toBe("home");
  expect(write(".tmp/other/new")).toBe("home");
  expect(write("new")).toBe("home");
});

// Two claims of one folder (`credentialScanDirs` `merged`): a nested entry both make holds; one
// whose other claim walks the parent whole (a Claude listing of the Codex home) does not.
test("two claims of the Codex home merge its nested entry, fail-closed", () => {
  const at = (parent: NodeJS.ProcessEnv) => credentialScanDirs(home, process.platform, parent, ws).find((d) => d.dir === codex)!;
  expect(at({ CODEX_HOME: codex }).nested).toEqual({ ".tmp": { pathOnly: ["plugins"] } });
  const claude = at({ CLAUDE_SECURESTORAGE_CONFIG_DIR: codex });
  expect(claude.nested).toBeUndefined();
  expect(claude.pathOnly).not.toContain(".tmp");
});

// Review of #793. A folder aliased elsewhere is refused at its own path through its identity
// (`cli-identity.ts` `rebase`); unconfined only, since confined the OS refuses what lies outside.
for (const kind of [".tmp", ".tmp/plugins"] as const) test(`${kind} linked elsewhere: its contents are refused there, read and write`, async () => {
  const elsewhere = join(root, "elsewhere");
  const contents = kind === ".tmp" ? join(elsewhere, "plugins") : elsewhere;
  put(join(contents, "skills", "README.md"));
  mkdirSync(kind === ".tmp" ? codex : tmp, { recursive: true });
  symlinkSync(elsewhere, kind === ".tmp" ? tmp : plugins);
  const r = await rule(true);
  expect(inventory(r, hostEnv()).incomplete).toEqual([]);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: join(contents, "skills", "README.md") })).not.toBe(false);
  expect(cliHomeVerdict(r, ws, "Write", { file_path: join(contents, "new") })).not.toBe(false);
  expect(cliHomeVerdict(r, ws, "Write", { file_path: join(plugins, "new") })).toBe("home");
});

for (const mode of [false, true]) {
  test(`a write into .tmp/plugins/ is refused by the home rule (${mode})`, async () => {
    mkdirSync(plugins, { recursive: true });
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Write", { file_path: join(plugins, "new") })).toBe("home");
    expect(cliHomeVerdict(r, ws, "Write", { file_path: join(plugins, "a", "b", "new") })).toBe("home");
  });

  test(`only .tmp/plugins/ is path-only: a deeper plugins/ is walked (${mode})`, async () => {
    mkdirSync(plugins, { recursive: true });
    const deep = put(join(tmp, "x", "plugins", "f"));
    expect(inventory(await rule(mode), hostEnv()).ids.has(idOf(deep))).toBe(true);
  });

  // A file where a clone's folder is expected is what the listing met: an identity. It never makes
  // the inventory incomplete (a path through a file no walk can take is not a per-process path).
  for (const at of [".tmp/plugins", "plugins", "plugins/marketplaces", "plugins/cache"]) test(`a file at Codex ${at} stays an identity, the inventory complete (${mode})`, async () => {
    const file = put(join(codex, ...at.split("/")));
    const r = await rule(mode);
    const inv = inventory(r, hostEnv());
    expect(inv.incomplete).toEqual([]);
    if (!at.startsWith("plugins/")) expect(inv.ids.has(idOf(file))).toBe(true);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: put(join(ws, "plain")) })).toBe(false);
  });
}

// Classification folds case as the platform does; the clone's `.git` is found by the folder's own
// entry, so on a case-sensitive volume a folded `PLUGINS/` keeps its `config` an identity. Linux
// folds nothing: there `.TMP/PLUGINS/` is no nested entry and is walked whole.
for (const platform of ["linux", "darwin", "win32"] as const) test(`nested classification folds under ${platform} policy, the .git identity follows the real entry`, async () => {
  const upper = join(codex, ".TMP", "PLUGINS");
  const file = put(join(upper, "skills", "README.md"));
  const config = put(join(upper, ".git", "config"));
  const r = await rule(true);
  const inv = inventory(r, { ...hostEnv(), platform });
  expect(inv.incomplete).toEqual([]);
  expect(inv.ids.has(idOf(file))).toBe(platform === "linux");
  expect(inv.ids.has(idOf(config))).toBe(true);
});
