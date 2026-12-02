// What every session is opened with (plan 7A Decision 13; 7G Task 8, OD7): the built-in
// environment (`builtin/environment.ts`: the role prompt, the `fin` map, the workspace and the
// allow-listed environment) for every harness that runs `fin` (built-in, Claude Code, Codex: the
// CLIs receive `system` as their appended system prompt or developer instructions), and the role
// prompt alone for the scripted `fake`, which runs no `fin`. The role prompt is the role's text
// and its topic block (`guide.ts`), the same for every harness.
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { childEnv } from "../env.ts";
import { finError } from "../errors.ts";
import { builtinEnvironment } from "./builtin/environment.ts";
import { rolePromptOf, type Topic } from "./guide.ts";
import { BUNDLED_DEFAULT_ROLE } from "../plugins/bundled-packs.ts";
import { RoleCatalogue } from "./definitions/roles.ts";
import type { Role } from "./roles.ts";
import type { OpenEnvironment, SessionEnvironment } from "./runtime-deps.ts";

export interface SessionEnvironmentDeps {
  /** The role catalogue, or the host's role files alone. */
  readonly roles: RoleCatalogue | ReadonlyMap<string, Role>;
  /** The topics, or what builds them at use (bundled and the enabled packs', `definitions/skills.ts`). */
  readonly topics: ReadonlyMap<string, Topic> | (() => ReadonlyMap<string, Topic>);
  readonly finPath: string;
  readonly server: string;
  readonly projectDirOf: (projectId: string) => string | undefined;
}

export function sessionEnvironment(d: SessionEnvironmentDeps): SessionEnvironment {
  const roles = RoleCatalogue.of(d.roles);
  // The session's role by the id it recorded (8J Task 9): a pack's prompt, never the bundled role of its local name.
  const rolePrompt = (s: Pick<Session, "id" | "role">) => rolePromptOf(roles.ofSession(s).role ?? roles.resolve(BUNDLED_DEFAULT_ROLE), typeof d.topics === "function" ? d.topics() : d.topics);
  const builtin = builtinEnvironment({ finPath: d.finPath, server: d.server, projectDirOf: d.projectDirOf, rolePrompt });
  return {
    async prepare(s: Session): Promise<OpenEnvironment> {
      if (s.harness !== "fake") return builtin.prepare(s);
      // The fake runs no `fin`: the role prompt alone, the same workspace and environment.
      const dir = d.projectDirOf(s.projectId);
      if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "the session's project is not open on this server", { projectId: s.projectId });
      const cwd = join(dir, "workspace", s.id);
      await mkdir(cwd, { recursive: true, mode: 0o700 });
      return { system: rolePrompt(s), cwd, env: childEnv({ FIN_SERVER: d.server, FIN_SESSION: s.id, FIN_PROJECT_DIR: dir }) };
    },
  };
}
