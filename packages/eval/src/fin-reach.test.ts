// The plan's check that a CLI session's `PATH` finds the configured `fin` (#831).
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, afterEach, describe, expect, it } from "vitest";
import { finReach, setLoginPathRead } from "./fin-reach.ts";
import { serverEnv } from "./server.ts";

const posix = process.platform !== "win32";
const ZSH = ["/bin/zsh", "/usr/bin/zsh", "/usr/local/bin/zsh", "/opt/homebrew/bin/zsh"].find((p) => existsSync(p));

const roots: string[] = [];
afterAll(() => {
  for (const r of roots) rmSync(r, { recursive: true, force: true });
});
let restore: (() => void) | undefined;
afterEach(() => {
  restore?.();
  restore = undefined;
});

const rootDir = (): string => {
  const r = realpathSync(mkdtempSync(join(tmpdir(), "fin-reach-")));
  roots.push(r);
  return r;
};

/** A directory holding an executable `fin`. */
function finDir(root: string, name: string): string {
  const dir = join(root, name);
  mkdirSync(dir, { recursive: true });
  const fin = join(dir, posix ? "fin" : "fin.exe");
  writeFileSync(fin, "#!/bin/sh\n");
  chmodSync(fin, 0o755);
  return dir;
}

/** The server's environment on a bare `PATH`, `fin`'s directory prepended (`serverEnv`). */
const bare = (fin: string, more: Record<string, string> = {}) => serverEnv(fin, {}, { PATH: "/usr/bin:/bin", ...more });

describe("fin on the sessions' PATH (#831)", () => {
  it.skipIf(!posix)("fin_reached: the configured fin is the one the session's PATH finds", async () => {
    const root = rootDir();
    const fin = join(finDir(root, "target"), "fin");
    restore = setLoginPathRead(async () => join(root, "empty"));
    expect(await finReach(fin, bare(fin))).toBeUndefined();
  });

  it.skipIf(!posix)("fin_shadowed_refused: another fin earlier on the login PATH is refused", async () => {
    const root = rootDir();
    const fin = join(finDir(root, "target"), "fin");
    const other = finDir(root, "other");
    restore = setLoginPathRead(async () => other);
    const r = await finReach(fin, bare(fin));
    expect(r).toMatch(/^EVAL_NO_FIN: /);
    expect(r).toContain(join(other, "fin"));
  });

  it.skipIf(!posix)("fin_missing_refused: a configured fin that is not an executable file is refused", async () => {
    const root = rootDir();
    restore = setLoginPathRead(async () => join(root, "empty"));
    const fin = join(root, "nowhere", "fin");
    expect(await finReach(fin, bare(fin))).toMatch(/^EVAL_NO_FIN: /);
  });

  it.skipIf(!posix)("login_read_gets_server_env: the login PATH is read with the server's environment, fin's directory leading it", async () => {
    const root = rootDir();
    const fin = join(finDir(root, "target"), "fin");
    const parents: Array<Readonly<Record<string, string | undefined>>> = [];
    restore = setLoginPathRead(async (p) => {
      parents.push(p);
      return undefined;
    });
    expect(await finReach(fin, bare(fin, { SHELL: "/bin/sh" }))).toBeUndefined();
    expect(parents).toHaveLength(1);
    expect(parents[0]!.PATH).toBe([join(root, "target"), "/usr/bin", "/bin"].join(delimiter));
    expect(parents[0]!.SHELL).toBe("/bin/sh");
  });

  // finisherd's reader unrefs its shell, pipe and timer (a daemon keeps its loop alive). The eval
  // CLI has nothing else alive while it waits, so Node must not exit before the answer: in a
  // process of its own, with no other handle, the check still prints its result.
  it.skipIf(!posix)("cli_stays_alive_for_the_login_read: finReach settles in a process with no other handle", () => {
    const root = rootDir();
    const fin = join(finDir(root, "target"), "fin");
    const here = dirname(fileURLToPath(import.meta.url));
    const code = [
      `const { finReach } = await import(${JSON.stringify(join(here, "fin-reach.ts"))});`,
      `const { serverEnv } = await import(${JSON.stringify(join(here, "server.ts"))});`,
      `const r = await finReach(${JSON.stringify(fin)}, serverEnv(${JSON.stringify(fin)}, {}, { PATH: "/usr/bin:/bin", SHELL: "/bin/sh", HOME: ${JSON.stringify(root)} }));`,
      `console.log("settled", r === undefined ? "reached" : "refused");`,
    ].join("\n");
    const out = spawnSync(process.execPath, ["--input-type=module", "-e", code], { encoding: "utf8", timeout: 30_000 });
    expect(out.stderr).not.toMatch(/unsettled top-level await/);
    expect(out.stdout).toContain("settled reached");
    // It printed and then exited by itself: no handle left open (a hang ends in ETIMEDOUT).
    expect(out.error).toBeUndefined();
    expect(out.status).toBe(0);
  }, 40_000);

  // finisherd's own reader (no stand-in): zsh's interactive login shell reads `.zshrc`, a plain
  // login shell does not. A fin only `.zshrc` puts on PATH shadows the build in every session, so
  // a check on `-lc` alone would pass where the sessions run the wrong fin.
  it.skipIf(!posix || ZSH === undefined)("interactive_rc_fin_refused: a fin on the PATH only an interactive rc sets is refused", async () => {
    const root = rootDir();
    const fin = join(finDir(root, "target"), "fin");
    const other = finDir(root, "rc-bin");
    const zdot = join(root, "zdot");
    mkdirSync(zdot);
    const env = bare(fin, { SHELL: ZSH!, HOME: root, ZDOTDIR: zdot });
    // Without the rc entry the build is what the sessions find.
    expect(await finReach(fin, env)).toBeUndefined();
    writeFileSync(join(zdot, ".zshrc"), `export PATH='${other}':"$PATH"\n`);
    const r = await finReach(fin, env);
    expect(r).toMatch(/^EVAL_NO_FIN: /);
    expect(r).toContain(join(other, "fin"));
  }, 60_000);
});
