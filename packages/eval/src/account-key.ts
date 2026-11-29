// One account key for every eval server (#831; owner decision 2026-11-28).
//
// finisherd reports a signed-in CLI's account as an 8-hex hash keyed by its server data folder's
// own random key (`<server-data>/auth/account.key`, `apps/finisherd/src/agent/cli/account.ts`
// `accountKey`). Eval servers are made fresh (a preflight server per plan, one per run), so on
// their own keys the hash `run.json` records would match nothing. The eval ledger keeps one key
// instead, and every eval server's data folder is seeded with it before the server starts: the
// same account then has the same hash in every plan and run of this ledger, and the preflight
// server's hash is the run server's own. The file is finisherd's format (base64url of 32 bytes
// and a newline, owner-only); `account-key.test.ts` pins that finisherd reads it as its key.
//
// Limits, accepted (the key only salts an 8-hex account hash):
// - Owner-only is POSIX's mode 0600. On Windows the file and the `auth/` folder this creates
//   inherit `archive/evals`' and the server data's access; finisherd's own `makePrivateDir` is
//   not applied to an `auth/` that exists before it starts (it only checks it).
// - A run whose server folder predates this keeps its own key, so its live server's hash can
//   differ from the ledger-keyed hash its plan recorded.
import { randomBytes } from "node:crypto";
import { chmodSync, closeSync, existsSync, linkSync, mkdirSync, openSync, readFileSync, rmSync, writeSync } from "node:fs";
import { join } from "node:path";

/** finisherd's `ACCOUNT_KEY_FILE`, under `authDir` (`<server-data>/auth`). */
const FILE = "account.key";
const KEY_TEXT = /^[A-Za-z0-9_-]{43}\n$/;

/** Writes `text` to `path` (owner-only) unless one is there; whoever links first wins. */
function writeOnce(path: string, text: string): void {
  const tmp = `${path}.${process.pid}.${randomBytes(6).toString("hex")}.tmp`;
  const fd = openSync(tmp, "wx", 0o600);
  try {
    writeSync(fd, text);
  } finally {
    closeSync(fd);
  }
  try {
    linkSync(tmp, path);
  } catch (e) {
    if ((e as { code?: unknown }).code !== "EEXIST") throw e;
  } finally {
    rmSync(tmp, { force: true });
  }
}

/** The ledger's account key, as its file's text: made once in `ledgerDir`, then read. */
export function evalAccountKey(ledgerDir: string): string {
  const path = join(ledgerDir, FILE);
  mkdirSync(ledgerDir, { recursive: true });
  if (!existsSync(path)) writeOnce(path, `${randomBytes(32).toString("base64url")}\n`);
  const text = readFileSync(path, "utf8");
  if (!KEY_TEXT.test(text)) throw new Error(`${path} is not an account key (base64url of 32 bytes): remove it and plan again`);
  return text;
}

/** Seeds `serverData`'s account key with `key` (`evalAccountKey`) unless it has one (a resumed run's). */
export function seedAccountKey(serverData: string, key: string): void {
  const dir = join(serverData, "auth");
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  if (process.platform !== "win32") chmodSync(dir, 0o700);
  if (!existsSync(join(dir, FILE))) writeOnce(join(dir, FILE), key);
}
