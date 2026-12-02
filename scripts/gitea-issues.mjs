// Reads and comments on this repository's issues through the `gt` CLI, which finds the forge and
// the repository from the checkout's remote and authenticates with the account (or GITEA_TOKEN) the
// machine has set up: no host name, owner or token is kept in the tree. Used by
// check-flaky-quarantine.mjs and land-quarantine.mjs; both treat an unreachable forge as "no
// answer", never as a failure: `gt` missing, no account (exit 4), a timeout or any HTTP error but 404.
import { execFile } from "node:child_process";

const TIMEOUT_MS = 15_000;

/** Runs `gt` with `args` (stdin `input`) in `cwd`: `{ code, stdout, stderr }`; code is null when it
 * could not run at all (not installed, timed out). */
export function runGt(args, { cwd, input, env = process.env } = {}) {
  return new Promise((resolve) => {
    const child = execFile("gt", [...args, "--no-input"], { cwd, env, encoding: "utf8", timeout: TIMEOUT_MS, maxBuffer: 1 << 24 }, (error, stdout, stderr) => {
      const code = error ? (typeof error.code === "number" ? error.code : null) : 0;
      resolve({ code, stdout, stderr: error && code === null ? `${error.message}\n${stderr}` : stderr });
    });
    child.stdin.on("error", () => {}); // gt may exit without reading its input: EPIPE is its exit code's business
    child.stdin.end(input ?? "");
  });
}

/** Why `gt` gave no answer, as a category and an HTTP status only: its raw stderr may hold a URL or an
 * account and never goes into a check's log. */
export function failure(r) {
  if (r.code === null) return "gt did not run (not installed, or timed out)";
  const http = /\bHTTP (\d{3})\b/.exec(r.stderr ?? "");
  if (http) return `gt exited ${r.code} (HTTP ${http[1]})`;
  return r.code === 4 ? "gt exited 4 (no account set up)" : `gt exited ${r.code}`;
}

/** Issue `n`: `{ state, title }`, `{ missing: true }` for a 404, or `{ offline: <why> }` when the forge gave no answer. */
export async function getIssue(n, opts = {}) {
  const r = await runGt(["api", `repos/{owner}/{repo}/issues/${n}`], opts);
  if (r.code === 0) {
    try {
      const { state, title } = JSON.parse(r.stdout);
      if (typeof state === "string" && typeof title === "string") return { state, title };
    } catch {
      /* falls through */
    }
    return { offline: `unreadable answer for #${n}` };
  }
  if (r.code === 1 && /HTTP 404\b/.test(r.stderr)) return { missing: true };
  return { offline: `${failure(r)} for #${n}` };
}

/** Adds `body` as a comment on issue `n`: `{ ok: true }` or `{ error }`. */
export async function addComment(n, body, opts = {}) {
  const r = await runGt(["issue", "comment", String(n), "--body-file", "-"], { ...opts, input: body });
  return r.code === 0 ? { ok: true } : { error: failure(r) };
}
