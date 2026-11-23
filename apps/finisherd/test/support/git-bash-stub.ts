// A stand-in Git Bash for tests that detect or start Claude Code on Windows (#486): detection
// refuses a session there unless `CLAUDE_CODE_GIT_BASH_PATH` names an existing `bash.exe`, or
// a Git for Windows install is on `PATH` (`src/agent/claude/git-bash.ts`). Tests that point
// `PATH` at a fake CLI alone find neither, so they name this file. It is never run: the fake
// CLI's own `Bash` tool finds a real one itself (`fin-agent-fakes`, #487).
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { GIT_BASH_ENV } from "../../src/agent/claude/git-bash.ts";

let stub: string | undefined;

/** On Windows, `{CLAUDE_CODE_GIT_BASH_PATH: <a bash.exe stub>}`; elsewhere `{}`. */
export function gitBashEnv(): Record<string, string> {
  if (process.platform !== "win32") return {};
  if (stub === undefined) {
    const dir = join(mkdtempSync(join(tmpdir(), "fin-git-bash-")), "bin");
    mkdirSync(dir);
    stub = join(dir, "bash.exe");
    writeFileSync(stub, "");
  }
  return { [GIT_BASH_ENV]: stub };
}
