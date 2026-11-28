// The plan's check that a CLI session's `PATH` finds the configured `fin` (#831).
import { chmodSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { describe, expect, it } from "vitest";
import { finReach, sessionPath } from "./fin-reach.ts";

const posix = process.platform !== "win32";

/** A directory holding an executable `fin`. */
function finDir(root: string, name: string): string {
  const dir = join(root, name);
  mkdirSync(dir, { recursive: true });
  const fin = join(dir, posix ? "fin" : "fin.exe");
  writeFileSync(fin, "#!/bin/sh\n");
  chmodSync(fin, 0o755);
  return dir;
}

describe("fin on the sessions' PATH (#831)", () => {
  it("session_path_login_first: the login PATH, then the server's own entries it lacks", () => {
    expect(sessionPath(["/a", "/b"].join(delimiter), ["/t", "/b"].join(delimiter))).toBe(["/a", "/b", "/t"].join(delimiter));
    expect(sessionPath(undefined, "/t")).toBe("/t");
  });

  it.skipIf(!posix)("fin_reached: the configured fin is the one the session's PATH finds", () => {
    const root = mkdtempSync(join(tmpdir(), "fin-reach-"));
    const target = finDir(root, "target");
    expect(finReach(join(target, "fin"), { login: join(root, "empty"), path: "" })).toBeUndefined();
  });

  it.skipIf(!posix)("fin_shadowed_refused: another fin earlier on the login PATH is refused", () => {
    const root = mkdtempSync(join(tmpdir(), "fin-reach-"));
    const target = finDir(root, "target");
    const other = finDir(root, "other");
    const r = finReach(join(target, "fin"), { login: other, path: "" });
    expect(r).toMatch(/^EVAL_NO_FIN: /);
    expect(r).toContain(join(other, "fin"));
  });

  it.skipIf(!posix)("fin_missing_refused: a configured fin that is not an executable file is refused", () => {
    const root = mkdtempSync(join(tmpdir(), "fin-reach-"));
    const r = finReach(join(root, "nowhere", "fin"), { login: join(root, "empty"), path: "" });
    expect(r).toMatch(/^EVAL_NO_FIN: /);
  });
});
