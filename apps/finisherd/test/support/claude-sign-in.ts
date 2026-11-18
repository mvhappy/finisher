// What a person's own sign-in (`claude auth login`, plan 7D Decision 23 as Task 19 amended it)
// leaves in Claude Code's home: `.credentials.json` (the Linux file store) and `.claude.json`
// holding the account's profile (`oauthAccount`), which `auth status` names the account from
// (Decision 19; fake-claude reads both as 2.1.321 does). The home is a temporary folder the test
// server's `CLAUDE_CONFIG_DIR` names (`claudeHomeEnv`), never the user's real `~/.claude`.
// Written by the test, never by finisherd.
import { mkdirSync, writeFileSync } from "node:fs";

/** The e-mail a signed-in fake names by default (`fake-claude`'s `account` knob uses its own). */
export const SIGNED_IN_EMAIL = "tester@example.invalid";

/** The test's Claude Code home for server data `serverData`: a sibling folder (never inside server data). */
export const claudeHomeOf = (serverData: string): string => `${serverData}-claude-home`;

/**
 * Signs Claude Code in to `email` in `home` (default `claudeHomeOf(serverData)`) and answers it.
 * This process's `CLAUDE_CONFIG_DIR` names it (the in-process test server's environment, and
 * what a spawned server inherits); a sandbox given its own `parent` takes `claudeHomeEnv`.
 */
export function signInClaude(serverData: string, email: string = SIGNED_IN_EMAIL, home: string = claudeHomeOf(serverData)): string {
  process.env.CLAUDE_CONFIG_DIR = home;
  mkdirSync(home, { recursive: true, mode: 0o700 });
  writeFileSync(`${home}/.credentials.json`, JSON.stringify({ claudeAiOauth: { accessToken: "test-only" } }), { mode: 0o600 });
  writeFileSync(`${home}/.claude.json`, JSON.stringify({ oauthAccount: { emailAddress: email, organizationUuid: `org-of-${email}` } }), { mode: 0o600 });
  return home;
}

/** The environment names that point a server (or a sandbox's `parent`) at `home`. */
export const claudeHomeEnv = (home: string): Record<string, string> => ({ CLAUDE_CONFIG_DIR: home });
