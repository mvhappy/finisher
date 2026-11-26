// The CLI homes' secret-bearing files (review 7D codexo-6 B1; spec §7.4 point 3e): what the guard's
// identity inventory must cover, and how it covers it. fin-node-free.
//
// **Why an inverse rule.** The 2.1.321 bundle (326 MB, minified) builds its write paths at run time
// (`.claude${yW()}.json`, `<target>.tmp.<8 hex>`, `remote/` stores in a remote container, daemon
// sessions under `daemon/auth/`), so its credential and token writes **cannot be enumerated
// reliably** by reading it. The inventory therefore treats **every regular file at a CLI home's top
// level** as an identity, except a documented allow-list (`TOP_LEVEL_ALLOWED`), and walks whole
// **every subfolder** of a CLI home but those classified path-only (`CLAUDE_SUBFOLDERS`,
// `CODEX_SUBFOLDERS`; review 7D codexo-7), each under its own budget. An entry may classify its own
// subfolders the same way (`sub`, a nested entry; owner decision #793: Codex's `.tmp/plugins/`):
// that subfolder is then listed at its top and walked but for its nested path-only folders. HOME's
// own top level is the user's, so there only names starting `.claude` count (case and Unicode
// folded as the platform does). The table below is the known set, each name cited in the bundle; a test (codexo-6, `table:`) holds
// every entry to identity coverage in both modes, so a rule change that drops one fails.

/** Where a name lives: Claude's config dir (`~/.claude` or `CLAUDE_CONFIG_DIR`), HOME, the Anthropic store, Codex's home. */
export type SecretHome = "config" | "home" | "anthropic" | "codex";

export interface SecretName {
  readonly home: SecretHome;
  /** The name or form, and an example path (relative to `home`) the test creates. */
  readonly form: string;
  readonly example: string;
  /** What it holds, and where the bundle writes or names it (byte offsets in 2.1.321 unless said). */
  readonly holds: string;
  readonly cite: string;
}

/** The known secret-bearing files, with their staging, temp and lock forms (all covered by the top-level rule or a secret folder). */
export const CLI_SECRET_NAMES: readonly SecretName[] = [
  { home: "config", form: ".credentials.json", example: ".credentials.json", holds: "the OAuth sign-in (secure-storage fallback)", cite: "SB 284873760-284874100; C/Ie.write 284889600-284890700" }, // GUARD-STAT-ONLY (a name the guard refuses or stats, never opened)
  { home: "config", form: ".credentials.json.tmp.<8 hex>", example: ".credentials.json.tmp.abcdef12", holds: "its staging copy (the full token until renamed)", cite: "$P 283571750-283572060; ht 283577443-283577620" }, // GUARD-STAT-ONLY (a name the guard refuses or stats, never opened)
  { home: "config", form: ".storage-write (lock)", example: ".storage-write", holds: "the secure-storage write lock (no token; listed as a form)", cite: "Kjt oc(Re(a,\".storage-write\")) 284889432 vicinity" },
  { home: "config", form: ".claude.json (with CLAUDE_CONFIG_DIR)", example: ".claude.json", holds: "global state: oauthAccount, MCP servers", cite: "hjr 283319400-283320300" },
  { home: "config", form: ".claude.json.tmp.<pid>.<hex>", example: ".claude.json.tmp.123.abcdef", holds: "its staging copy", cite: "atomic writer 284233476" },
  { home: "config", form: ".config.json (legacy state)", example: ".config.json", holds: "legacy global state", cite: "Q_ 283319500" },
  { home: "config", form: ".config.json.tmp.<pid>.<hex>", example: ".config.json.tmp.123.abcdef", holds: "its staging copy", cite: "Gi 286449908; atomic writer 284233476" },
  { home: "config", form: "hfi-auth.json", example: "hfi-auth.json", holds: "HFI auth", cite: "st 304798650-304799050; secret paths 321050933" }, // GUARD-STAT-ONLY (a name the guard refuses or stats, never opened)
  { home: "config", form: "daemon/auth/*.json", example: "daemon/auth/session.json", holds: "daemon session auth", cite: "ir 304813200-304814000; secret paths 321050904" },
  { home: "config", form: "remote/{.oauth_token,.api_key,.session_ingress_token}", example: "remote/.oauth_token", holds: "remote credential store", cite: "285038750-285039500; v set 299419782" },
  { home: "config", form: ".session_ingress_token", example: ".session_ingress_token", holds: "session ingress token (config entry)", cite: "299009200-299009700" },
  { home: "config", form: "ide/<port>.lock", example: "ide/12345.lock", holds: "IDE discovery with `authToken` (X-Claude-Code-Ide-Authorization)", cite: "zTr 290538119; ilo/Kjn 296736900-296738100; ws-ide 327652850-327653350" },
  { home: "home", form: ".claude.json", example: ".claude.json", holds: "global state on the default home", cite: "hjr 283319400-283320300" },
  { home: "home", form: ".claude.json.tmp.<pid>.<hex>", example: ".claude.json.tmp.123.abcdef", holds: "its staging copy", cite: "atomic writer 284233476" },
  { home: "home", form: ".claude.json.backup", example: ".claude.json.backup", holds: "its backup", cite: "name list 156367608" },
  { home: "home", form: ".claude-custom-oauth.json (and staging)", example: ".claude-custom-oauth.json", holds: "global state in custom-OAuth mode", cite: "yW 283177450-283177930; hjr" },
  { home: "anthropic", form: "credentials/<profile>.json", example: "credentials/default.json", holds: "Console profile credentials", cite: "x 286181047; _Ue default" },
  { home: "anthropic", form: "credentials/federation/<hash>.json", example: "credentials/federation/0123456789abcdef.json", holds: "federation cache", cite: "ASt 286217101; ge 288409000" },
  { home: "codex", form: "auth.json", example: "auth.json", holds: "Codex sign-in", cite: "secret paths 321050933 ([\".codex\",\"auth.json\"]); 7E Task 0" }, // GUARD-STAT-ONLY (a name the guard refuses or stats, never opened)
  { home: "codex", form: ".credentials.json, mcp-auth.json, .env, config.toml", example: "mcp-auth.json", holds: "Codex MCP credentials, environment, bearer tokens in config", cite: "review 7D codexo-2 G1 (Codex 0.167.0 layout)" }, // GUARD-STAT-ONLY (a name the guard refuses or stats, never opened)
];

/**
 * Top-level files of a CLI home that are **not** identities (path-guarded only; spec §8.6.4
 * trade-off 10): the user's own settings and instructions, which dotfile tools commonly hardlink or
 * link into a dotfiles folder; protecting their identity would refuse that folder for no secret.
 */
export const TOP_LEVEL_ALLOWED: readonly string[] = ["settings.json", "settings.local.json", "CLAUDE.md", "AGENTS.md", "keybindings.json"];

/** How a CLI home's subfolder is covered (review 7D codexo-7): its files walked whole for identity, or guarded by path only. */
export interface Subfolder {
  readonly walk: "whole" | "path";
  /** Why: what it holds, and for `path` why that is no CLI credential (or why walking it would refuse ordinary homes). */
  readonly why: string;
  readonly cite: string;
  /**
   * Only on a `whole` entry: its own subfolders, classified the same way (a nested entry, owner
   * decision #793). The folder is then listed at its top (every regular file an identity) and every
   * subfolder walked whole but those marked `path` here; absent, it is walked whole.
   */
  readonly sub?: Readonly<Record<string, Subfolder>>;
}

const T = "transcripts or session data (the conversation, not a CLI credential; path-protected, a residual like any secret typed into a chat); large in a heavy home";
const U = "the user's own extensions or content (path-protected; plugin data is a named residual, trade-off 10); can be large";
/**
 * Every subfolder 2.1.321 creates under a Claude config dir, from its own path constructors
 * (`<fn>(Be(),"<name>")`, `[".claude","<name>"]` lists and `~/.claude/<name>` strings) and its own
 * list of the config dir's entries (`hc`, the host-config snapshot's exclusions, 299009300); read only.
 * A top-level listing of a config dir walks **every subfolder not marked `path`**, each whole under
 * its own budget, so a folder a newer CLI adds is walked until classified (fail-closed by default).
 */
export const CLAUDE_SUBFOLDERS: Readonly<Record<string, Subfolder>> = {
  ide: { walk: "whole", why: "IDE discovery `<port>.lock` files hold `authToken` (X-Claude-Code-Ide-Authorization)", cite: "zTr 290538119; ilo/Kjn 296736900-296738100; ws-ide 327652850" },
  daemon: { walk: "whole", why: "daemon state with `daemon/auth/*.json` session auth", cite: "ir 304813200; secret paths 321050904; sandbox list 290630209" },
  remote: { walk: "whole", why: "remote credential store (`.oauth_token`, `.api_key`, `.session_ingress_token`)", cite: "285038750-285039500; 299419782" },
  backups: { walk: "whole", why: "backups of the global state file (`oauthAccount`)", cite: "Ki 286461994" },
  sessions: { walk: "whole", why: "session pipes with peer and child tokens", cite: "xwe/Rra 286255126" },
  "session-env": { walk: "whole", why: "per-session environment written by hooks (may hold tokens); one small folder per session", cite: "E 292658290" },
  "seed-admin": { walk: "whole", why: "created 0700; contents not classified from the bundle (default: walked)", cite: "290630105" },
  "remote-control": { walk: "whole", why: "fork seeds; not classified (default: walked)", cite: "ur 304816041" },
  ccr: { walk: "whole", why: "remote session CA bundle and token hand-over paths; not classified (default: walked)", cite: "314437283" },
  state: { walk: "whole", why: "CLI state; not classified (default: walked)", cite: "290633341" },
  cache: { walk: "whole", why: "gateway model cache; not classified (default: walked)", cite: "mm 286776413" },
  "mcp-discovery-cache": { walk: "whole", why: "MCP discovery results near credential classification; not classified (default: walked)", cite: "O 304350129" },
  projects: { walk: "path", why: T, cite: "S/i(Be(),\"projects\")" },
  "file-history": { walk: "path", why: T, cite: "XY(Be(),\"file-history\")" },
  todos: { walk: "path", why: T, cite: "~/.claude/todos" },
  "shell-snapshots": { walk: "path", why: "shell functions and aliases re-sourced per command (the user's shell, not a CLI credential); one per session", cite: "h(Be(),\"shell-snapshots\")" },
  debug: { walk: "path", why: "debug logs; " + T, cite: "Be(),\"debug\"" },
  statsig: { walk: "path", why: "feature-flag cache; no persisted token established (review 7D codexo-7)", cite: "~/.claude/statsig" },
  plans: { walk: "path", why: T, cite: "Be(),\"plans\"" },
  history: { walk: "path", why: T, cite: "~/.claude/history" },
  jobs: { walk: "path", why: "job transcripts (`parent-transcript.jsonl`); " + T, cite: "sdn 287231250" },
  tasks: { walk: "path", why: T, cite: "Be(),\"tasks\"" },
  teams: { walk: "path", why: T, cite: "Be(),\"teams\"" },
  telemetry: { walk: "path", why: "queued telemetry events; " + T, cite: "co 287272159" },
  traces: { walk: "path", why: "trace files; " + T, cite: "fr 304816381" },
  "startup-perf": { walk: "path", why: "timing files; " + T, cite: "fr 304816381" },
  "usage-data": { walk: "path", why: T, cite: "Be(),\"usage-data\"" },
  "dump-prompts": { walk: "path", why: "prompt dumps; " + T, cite: "x 301967206" },
  feedback: { walk: "path", why: "feedback drafts; " + T, cite: "lr 304816041" },
  "feedback-bundles": { walk: "path", why: "feedback zips; " + T, cite: "304816041" },
  shares: { walk: "path", why: "shared transcript zips; " + T, cite: "Jt 304810915" },
  uploads: { walk: "path", why: "files the user uploaded; " + U, cite: "v0t 290825867" },
  results: { walk: "path", why: T, cite: "~/.claude/results" },
  plugins: { walk: "path", why: U, cite: "_(Be(),\"plugins\")" },
  cowork_plugins: { walk: "path", why: U, cite: "Be(),\"cowork_plugins\"" },
  skills: { walk: "path", why: U + "; a read exception", cite: "se(Be(),\"skills\")" },
  commands: { walk: "path", why: U, cite: "Be(),\"commands\"" },
  agents: { walk: "path", why: U, cite: "~/.claude/agents" },
  rules: { walk: "path", why: U, cite: "Be(),\"rules\"" },
  hooks: { walk: "path", why: U, cite: "~/.claude/hooks" },
  "output-styles": { walk: "path", why: U, cite: "~/.claude/output-styles" },
  themes: { walk: "path", why: U, cite: "Be(),\"themes\"" },
  workflows: { walk: "path", why: U, cite: "Be(),\"workflows\"" },
  routines: { walk: "path", why: U, cite: "~/.claude/routines" },
  "agent-memory": { walk: "path", why: "agent memory notes; " + T, cite: "Be(),\"agent-memory\"" },
  "agent-memory-local": { walk: "path", why: "agent memory notes; " + T, cite: "~/.claude/agent-memory-local" },
  memory: { walk: "path", why: "memory notes; " + T, cite: "Be(),\"memory\"" },
  worktrees: { walk: "path", why: "git worktrees (whole repositories); walking them would refuse ordinary homes", cite: "gBe 283023818" },
  local: { walk: "path", why: "a local CLI install (node_modules); walking it would refuse ordinary homes", cite: "So(ut(Be(),\"local\")) 290630028" },
  "dev-mods": { walk: "path", why: U, cite: "tJ 289001411" },
  chrome: { walk: "path", why: "the Chrome native-host wrapper scripts (no token)", cite: "MM 292134296" },
  logs: { walk: "path", why: "logs; " + T, cite: "host-config exclusion set hc 299009300" },
  "image-cache": { walk: "path", why: "pasted images; " + T, cite: "hc 299009300" },
  "paste-cache": { walk: "path", why: "pasted text; " + T, cite: "hc 299009300" },
  "file-transfers": { walk: "path", why: "files moved for the user; " + U, cite: "hc 299009300" },
  "mcp-skill-archives": { walk: "path", why: "archived skills; " + U, cite: "hc 299009300; on 284394838" },
  downloads: { walk: "path", why: "downloaded files; " + U, cite: "hc 299009300" },
  "storage-v2": { walk: "whole", why: "the storage backend; not classified, likely secure storage (default: walked)", cite: "hc 299009300" },
  "bridge-spawn": { walk: "whole", why: "bridge spawn state; not classified (default: walked)", cite: "hc 299009300" },
  "local-settings": { walk: "whole", why: "settings state; not classified (default: walked)", cite: "hc 299009300" },
  "project-settings": { walk: "whole", why: "settings state; not classified (default: walked)", cite: "hc 299009300" },
  systemd: { walk: "whole", why: "service units; not classified (default: walked)", cite: "hc 299009300" },
  "api-dumps": { walk: "whole", why: "API request dumps may carry request headers; a debug feature, can be large when on — flagged for the owner", cite: "hc 299009300" },
  scratch: { walk: "whole", why: "scratch; not classified (default: walked) — flagged for the owner if large", cite: "hc 299009300" },
  ".git": { walk: "path", why: "the user's own version control of the config dir: refused by path at any depth like every `.git` in a CLI home (review 7D codexo-8), its `config` an identity; its object store is not walked (would refuse ordinary homes; aliases of history objects a residual)", cite: "not a CLI folder" },
};

/**
 * Every subfolder Codex 0.167.0 creates under its home, from the pinned binary's strings (read
 * only; `.cache/codex/0.167.0/linux-x64/codex`). Its top-level files are identities (`auth.json`
 * 260864889, the SQLite stores 260744491, `history.jsonl`, `models_cache.json`); unknown subfolders
 * are walked whole until classified.
 */
export const CODEX_SUBFOLDERS: Readonly<Record<string, Subfolder>> = {
  shell_snapshots: { walk: "whole", why: "the binary checks for \"a brokered credential outside exported environment\" in snapshots: they can hold credentials; one per session — flagged for the owner", cite: "263387162" },
  tmp: { walk: "whole", why: "scratch; not classified (default: walked)", cite: "strings \"tmp\"" },
  ".tmp": {
    walk: "whole",
    why: "scratch; not classified (default: walked), but for its `plugins/`: its files (`plugins.sha`, `plugins.sync.lock`) and other subfolders stay identities",
    cite: "strings \".tmp\"",
    sub: {
      plugins: {
        walk: "path",
        why: "the plugin marketplace sync: a git clone (~7,900 entries) every unconfined decision listed, past the path worker's 1 s bound under load; " + U + "; its `.git` `config` stays an identity like every plugin clone's",
        cite: "the plugin marketplace clone observed beside `.tmp/plugins.sha` and `.tmp/plugins.sync.lock`; owner decision #793 (2026-11-26)",
      },
    },
  },
  sessions: { walk: "path", why: "rollouts; " + T, cite: "strings \"sessions\"" },
  archived_sessions: { walk: "path", why: "archived rollouts; " + T, cite: "259941024" },
  log: { walk: "path", why: "logs; " + T, cite: "strings \"log\"" },
  memories: { walk: "path", why: "memory notes; " + T, cite: "260744491 vicinity" },
  skills: { walk: "path", why: U, cite: "strings \"skills\"" },
  rules: { walk: "path", why: U, cite: "strings \"rules\"" },
  plugins: { walk: "path", why: U, cite: "strings \"plugins\"" },
  prompts: { walk: "path", why: U, cite: "strings \"prompts\"" },
  themes: { walk: "path", why: U, cite: "strings \"themes\"" },
  worktrees: { walk: "path", why: "git worktrees; walking them would refuse ordinary homes", cite: "strings \"worktrees\"" },
  cache: { walk: "path", why: "model and plugin caches; can be large", cite: "strings \"cache\"" },
  ".git": { walk: "path", why: "the user's own version control: refused by path like every `.git` in a CLI home, its `config` an identity; objects not walked", cite: "not a CLI folder" },
};

/** The subfolders a top-level listing leaves to path protection (everything else is walked, whole or as `sub` says). */
export const pathOnly = (table: Readonly<Record<string, Subfolder>>): readonly string[] => Object.entries(table).filter(([, v]) => v.walk === "path").map(([k]) => k);

/**
 * Credential files refused **by name anywhere under a CLI home**, read exceptions and path-only
 * folders included (review 7D codexo-8 B1's class): every `.git` (a repository's `config` keeps the
 * remote URL a plugin was cloned with, userinfo and all: 2.1.321 `yVs` 298106385 clones the given URL,
 * `gws(…,{keepGit:!0})` 291063580 keeps `.git`), and the files that conventionally hold a token or a
 * key — git and netrc credentials, package-registry configs (a plugin cache's `node_modules` may carry
 * an `.npmrc`), `.env`, and PEM or key files. Plugin settings marked sensitive go to secure storage
 * (`pluginSecrets`, 288903388), not into the cache.
 */
export const GIT_DIR = ".git";
export const CREDENTIAL_FILE_NAMES: readonly string[] = [".git-credentials", ".netrc", "_netrc", ".npmrc", ".pypirc", ".yarnrc.yml", ".env"];
export const CREDENTIAL_FILE_SUFFIXES: readonly string[] = [".pem", ".key"];

/** How credential names compare: case and Unicode form folded on every OS (a `.GIT` or `KEY.PEM` refused on Linux too: refusing costs nothing). */
export const byName = (x: string): string => x.normalize("NFC").toLowerCase();

/** Whether a path component (folded by `byName`) names a refused folder or credential file. */
export function credentialComponent(folded: string, last: boolean): boolean {
  if (folded === GIT_DIR) return true;
  if (!last) return false;
  return CREDENTIAL_FILE_NAMES.includes(folded) || CREDENTIAL_FILE_SUFFIXES.some((x) => folded.endsWith(x));
}
