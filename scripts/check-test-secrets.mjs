// Test servers keep their secrets in files (5B Decision 4; 6F Task 25, media spec §31.1). A
// finisherd in `FIN_SECRETS=auto` stores its data key and identity in the OS keychain (Windows'
// Credential Manager, the macOS Keychain, the Secret Service) under the service `finisher`, and
// nothing removes them with a run's folders: on a Windows host hundreds of test servers filled the
// user's store until no entry could be added. So every file of test tooling that starts finisherd
// (spawns its `main.ts`, `serverCommand`, or imports `serve` from it) must pin `FIN_SECRETS` to
// `file`, unless it is only ever started by a launcher that does (`STARTED_BY`); and the vitest
// suites, which start servers in their own processes, are pinned by `vitest.config.ts`. Each
// finding is `TEST_SECRETS <path>: <what>`.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

/** Entry scripts started only by another launcher, which pins `FIN_SECRETS` for them. */
export const STARTED_BY = {
  "scripts/e2e/plugin-code-server.mjs": "scripts/e2e/lib.mjs",
  "scripts/e2e/subagents-server.mjs": "scripts/e2e/lib.mjs",
};

/** The vitest config whose `env` pins the suites (and every server they start in-process). */
export const VITEST_CONFIG = "vitest.config.ts";

/** Whether `path` (repo-relative, "/") is test tooling to check: not the server itself, not a vitest file (the config pins those), not docs. */
export function checked(path) {
  if (!/\.(?:mjs|cjs|js|ts|rs)$/.test(path)) return false;
  if (path.startsWith("apps/finisherd/src/") || path.startsWith("docs/")) return false;
  if (/\.test\.(?:mjs|cjs|js|ts)$/.test(path) || /(?:^|\/)(?:apps|packages)\/[^/]+\/test\//.test(path)) return false;
  if (path === "scripts/check-test-secrets.mjs") return false;
  return true;
}

/** `text` without `//` and `/* … *\/` comments (a `//` inside a string literal is kept). */
function uncommented(text) {
  return text.replace(/\/\*[\s\S]*?\*\/|("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\.|[^`\\])*`)|\/\/[^\n]*/g, (m, str) => str ?? "");
}

/**
 * Whether `text` starts finisherd: a process started or a module imported (`spawn`, `execFile`,
 * `Command::new`, `import`) beside finisherd's `main.ts` (as a path, joined or not; a source
 * location such as `main.ts:7` is not one), `serverCommand`, or `serve` imported from it.
 */
export function launches(text) {
  const t = uncommented(text);
  if (!/\b(?:spawn(?:Sync)?|execFile(?:Sync)?|fork)\s*\(|\bCommand::new\b|\bimport\s*\(|^\s*import\b/m.test(t)) return false;
  return (
    /finisherd["'/\\, ]+src["'/\\, ]+main\.ts(?!:\d)/.test(t) ||
    /\bserverCommand\s*\(/.test(t) ||
    /\bsrc\(\s*["']main\.ts["']\s*\)/.test(t) ||
    /["'](?:\.\.\/)+src\/main\.ts["']/.test(t)
  );
}

/** Whether `text` pins `FIN_SECRETS` to `file` (`FIN_SECRETS: "file"`, `= "file"`, `.env("FIN_SECRETS", "file")`); `??=` does not pin. */
export function pins(text) {
  return /FIN_SECRETS["']?\s*(?::|=(?!=)|,)\s*["']file["']/.test(uncommented(text));
}

/** The findings over `paths` (repo-relative) of the checkout at `root`. */
export function check(root, paths = [...walk(root)]) {
  const read = (p) => {
    try {
      return readFileSync(join(root, p), "utf8");
    } catch {
      return "";
    }
  };
  const out = [];
  if (!pins(read(VITEST_CONFIG))) out.push(`TEST_SECRETS ${VITEST_CONFIG}: the vitest suites' env does not pin FIN_SECRETS=file`);
  for (const path of paths.filter(checked)) {
    const text = read(path);
    if (!launches(text) || pins(text)) continue;
    const by = STARTED_BY[path];
    if (by !== undefined && pins(read(by))) continue;
    out.push(`TEST_SECRETS ${path}: starts finisherd without FIN_SECRETS=file (its data key would stay in the OS keychain)`);
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(check(rootArg()));
