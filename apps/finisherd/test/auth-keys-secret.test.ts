// The secrets Windows protects from the agent CLI tree (#189 option B) are entries of the one
// shared list of what an agent may not read, `fin_sandbox::profile::agent_deny_read` (the list the
// Linux and macOS agent profiles enforce): every key `rotateKeys` grants through the logon SID
// alone lies under a path that list denies on Windows, so the two cannot drift apart. What the
// list holds beyond them (the rest of server data, the home's sensitive paths) Windows cannot keep
// from the tree, which runs as the user (spec 7 §25.4).
import { win32 } from "node:path";
import { sandboxAgentDenyEntriesAsWrittenForTest } from "@finisher/fin-node";
import { expect, test } from "vitest";
import { KEY_FILES } from "../src/auth/keys.ts";

/** The keys `rotateKeys` protects on Windows (`writeKeyFile(…, secret: true)`). */
const PROTECTED = [KEY_FILES.local, KEY_FILES.console] as const;

test("the_keys_windows_protects_are_on_the_agent_deny_list", () => {
  const serverData = "C:\\Users\\u\\AppData\\Local\\Finisher";
  const input = {
    sessionId: "01S0000000000000000000000D",
    mode: "draft",
    harness: "claudeCode",
    projectDir: "C:\\Users\\u\\film",
    workspaceDir: win32.join(serverData, "agents", "w"),
    sessionDir: win32.join(serverData, "agents", "s"),
    serverData,
    home: "C:\\Users\\u",
    libraryRoots: [],
    toolchains: [],
  } as const;
  // The Windows list as written: on a POSIX host its paths name nothing, so the runtime call
  // (`sandboxAgentDenyRead`, this host's OS only) refuses them; the test seam lists them.
  const denied = sandboxAgentDenyEntriesAsWrittenForTest!("windows", input as never).map((e) => e.path.toLowerCase());
  const under = (p: string) => denied.some((d) => p.toLowerCase() === d || p.toLowerCase().startsWith(d.endsWith("\\") ? d : `${d}\\`));
  for (const name of PROTECTED) {
    // `authDir`'s layout, spelled for Windows.
    const key = win32.join(serverData, "auth", name);
    expect(under(key), `${key} is not on agent_deny_read's Windows list: ${JSON.stringify(denied)}`).toBe(true);
  }
});
