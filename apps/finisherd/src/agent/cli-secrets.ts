// The CLI homes' secret-bearing files (review 7D codexo-6 B1; spec §7.4 point 3e): what the guard's
// identity inventory must cover, and how it covers it. fin-node-free.
//
// **Why an inverse rule.** The 2.1.321 bundle (326 MB, minified) builds its write paths at run time
// (`.claude${yW()}.json`, `<target>.tmp.<8 hex>`, `remote/` stores in a remote container, daemon
// sessions under `daemon/auth/`), so its credential and token writes **cannot be enumerated
// reliably** by reading it. The inventory therefore treats **every regular file at a CLI home's top
// level** as an identity, except a documented allow-list (`TOP_LEVEL_ALLOWED`), and walks whole the
// folders whose files are all secrets (`SECRET_FOLDERS`). HOME's own top level is the user's, so
// there only names starting `.claude` count (case and Unicode folded as the platform does). The
// table below is the known set, each name cited in the bundle; a test (codexo-6, `table:`) holds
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
  { home: "config", form: ".credentials.json", example: ".credentials.json", holds: "the OAuth sign-in (secure-storage fallback)", cite: "SB 284873760-284874100; C/Ie.write 284889600-284890700" },
  { home: "config", form: ".credentials.json.tmp.<8 hex>", example: ".credentials.json.tmp.abcdef12", holds: "its staging copy (the full token until renamed)", cite: "$P 283571750-283572060; ht 283577443-283577620" },
  { home: "config", form: ".storage-write (lock)", example: ".storage-write", holds: "the secure-storage write lock (no token; listed as a form)", cite: "Kjt oc(Re(a,\".storage-write\")) 284889432 vicinity" },
  { home: "config", form: ".claude.json (with CLAUDE_CONFIG_DIR)", example: ".claude.json", holds: "global state: oauthAccount, MCP servers", cite: "hjr 283319400-283320300" },
  { home: "config", form: ".claude.json.tmp.<pid>.<hex>", example: ".claude.json.tmp.123.abcdef", holds: "its staging copy", cite: "atomic writer 284233476" },
  { home: "config", form: ".config.json (legacy state)", example: ".config.json", holds: "legacy global state", cite: "Q_ 283319500" },
  { home: "config", form: ".config.json.tmp.<pid>.<hex>", example: ".config.json.tmp.123.abcdef", holds: "its staging copy", cite: "Gi 286449908; atomic writer 284233476" },
  { home: "config", form: "hfi-auth.json", example: "hfi-auth.json", holds: "HFI auth", cite: "st 304798650-304799050; secret paths 321050933" },
  { home: "config", form: "daemon/auth/*.json", example: "daemon/auth/session.json", holds: "daemon session auth", cite: "ir 304813200-304814000; secret paths 321050904" },
  { home: "config", form: "remote/{.oauth_token,.api_key,.session_ingress_token}", example: "remote/.oauth_token", holds: "remote credential store", cite: "285038750-285039500; v set 299419782" },
  { home: "config", form: ".session_ingress_token", example: ".session_ingress_token", holds: "session ingress token (config entry)", cite: "299009200-299009700" },
  { home: "home", form: ".claude.json", example: ".claude.json", holds: "global state on the default home", cite: "hjr 283319400-283320300" },
  { home: "home", form: ".claude.json.tmp.<pid>.<hex>", example: ".claude.json.tmp.123.abcdef", holds: "its staging copy", cite: "atomic writer 284233476" },
  { home: "home", form: ".claude.json.backup", example: ".claude.json.backup", holds: "its backup", cite: "name list 156367608" },
  { home: "home", form: ".claude-custom-oauth.json (and staging)", example: ".claude-custom-oauth.json", holds: "global state in custom-OAuth mode", cite: "yW 283177450-283177930; hjr" },
  { home: "anthropic", form: "credentials/<profile>.json", example: "credentials/default.json", holds: "Console profile credentials", cite: "x 286181047; _Ue default" },
  { home: "anthropic", form: "credentials/federation/<hash>.json", example: "credentials/federation/0123456789abcdef.json", holds: "federation cache", cite: "ASt 286217101; ge 288409000" },
  { home: "codex", form: "auth.json", example: "auth.json", holds: "Codex sign-in", cite: "secret paths 321050933 ([\".codex\",\"auth.json\"]); 7E Task 0" },
  { home: "codex", form: ".credentials.json, mcp-auth.json, .env, config.toml", example: "mcp-auth.json", holds: "Codex MCP credentials, environment, bearer tokens in config", cite: "review 7D codexo-2 G1 (Codex 0.167.0 layout)" },
];

/**
 * Top-level files of a CLI home that are **not** identities (path-guarded only; spec §8.6.4
 * trade-off 10): the user's own settings and instructions, which dotfile tools commonly hardlink or
 * link into a dotfiles folder; protecting their identity would refuse that folder for no secret.
 */
export const TOP_LEVEL_ALLOWED: readonly string[] = ["settings.json", "settings.local.json", "CLAUDE.md", "AGENTS.md", "keybindings.json"];

/** Folders under a Claude config dir whose every file is a secret, walked whole. */
export const SECRET_FOLDERS: readonly (readonly string[])[] = [["daemon", "auth"], ["remote"]];
