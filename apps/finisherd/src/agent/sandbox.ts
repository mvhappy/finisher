// The session sandbox (spec §8; plan 7C Task 11): the only way the agent runtime starts a
// provider CLI or anything else for a session (a gate, `scripts/check-agent-spawn.mjs`, keeps
// `child_process` out of `agent/` but here and our own `fin`). Opening it makes the session's
// directories (`session-dirs.ts`), resolves the CLI's own home (`cli-home.ts`, plan 7D Task 19),
// builds the session environment of §8.5 (`sandbox-env.ts`) and decides how processes start,
// from the one status source (`sandbox/status.ts`, Decision 23):
// - **launcher**, where the `agent` profile is enforced, or Landlock is disabled (F2: the
//   launcher then runs the program unconfined but still strips the socket variables): each
//   process starts as `fin-sandbox-exec --policy-fd 3 -- <argv>`, its typed `AgentInput` on
//   descriptor 3 (never argv or the environment), and `fin` inside reaches the server over the
//   agent listener on Linux (`tcp:127.0.0.1:<port>`, Decision 13), `fin.sock` on macOS, the
//   pipe on Windows;
// - **direct**, where the profile is not ready on this OS (Decision 5): the process starts
//   with the session environment and no sandbox, and the persistent warning says so;
// - **refused** where the mechanism is unavailable: `SANDBOX_UNAVAILABLE`, nothing starts.
// **The CLI's own home** (spec §8.6.3): only the process spawned with `SpawnOptions.cliHome` (the
// CLI itself) gets `finisherd`'s `HOME`, `SHELL` and home variable and, under the launcher, the
// grant on the home (`AgentInput.cliHome`); every other process keeps `HOME` = `tmp/home` and
// the home denied. Where the grant cannot be written the CLI runs without it, with
// `SANDBOX_DISABLED` (`details: {reason: "cliHomeNotGranted", cliHome: "notGranted", question}`):
// on Windows (owner question O10) the whole sandbox opens `direct`; for Claude Code on
// `~/.claude.json` off Windows (O5) only the CLI process starts `direct` (`cliUnconfined`), and
// every other process, Finisher's shell among them, stays under the launcher with the home
// denied (review 7D-1 S1). The status stays the mechanism's. The sandbox carries the instance's `cliHome` rule
// (`SessionSandbox.cliHome`, `permissions.ts`), its roots resolved once here.
// Every process starts in a process group of its own and the whole group is killed when its
// leader exits or the scope closes (session end, or the instance replaced). On Linux and
// macOS the launcher stays the program's parent (plan 7C Decision 3 as amended): it forwards
// signals, passes the program's exit through and, when the program exits, is hung up or loses
// its parent, kills every descendant, one that left the group (`setsid`, `setpgid`) included:
// on Linux as a subreaper (and with the session's cgroup where one is delegated), on macOS by
// the session's Seatbelt mark, which every descendant inherits. So a kill with `SIGKILL` of a
// process under either launcher hangs it up (`SIGHUP`, which it never forwards) and falls back
// to `SIGKILL` on its group after `REAP_GRACE_MS`; a `SIGKILL` would end the launcher before it
// reaps. Without the launcher (direct mode, where the profile is not ready on this OS, and the
// O5 CLI process) a process that leaves its group outlives both; so every sandbox's environment
// carries a marker of its own (`FIN_SANDBOX_SCOPE`, random per opened sandbox, never per session),
// which every process it starts inherits, Codex's own commands too (`shell_environment_policy.set`
// is the sandbox's `env`), and on Linux and macOS the scope's close, after the group kills, kills
// by pid every process still carrying it, on Linux in finisherd's own pid namespace only
// (`sandbox/marked-sweep.ts`, issues #478 and #527: macOS reads each environment structurally
// through fin-node; the marker is no secret and grants nothing, see there). **Residual:** a
// process that drops its environment (`env -i`, an `execve` with a new one) is
// missed; a pid recycled in the instant between the synchronous re-check and the kill could be
// hit (Node has no pidfd). A `finisherd` killed with `SIGKILL` never closes the scope: the
// marker is recorded in the session directory before the first process (`scope-marker.ts`, issue
// #526) and the next start sweeps it. Unconfined anyway. Windows closes it with the launcher's
// job object (Task 9).
// What the launcher itself reports, a failure to apply the policy (its line written back on
// descriptor 3 before exit 78; a program's own exit 78 writes none), goes to `onViolation`
// (`sandbox.violation`, spec §8.8). A seccomp kill (`SIGSYS`, plan Task 4) is not attributed:
// the exit status of a process the filter killed is the same as one that sent itself `SIGSYS`,
// so an agent could forge it.
// **Windows outside the container** (O10: every CLI session; any session while the `agent` profile
// is not ready there): each process starts as `fin-sandbox-exec --restricted -- <argv>`, a
// restricted copy of `finisherd`'s token with the logon SID deny-only, in a kill-on-close job
// (owner decision 2026-11-28, #189 option B): the tree runs as the user, the CLI's home and the
// user's files as before, but cannot open the per-start keys `rotateKeys` grants through the
// logon SID alone, nor `finisherd`'s or `fin`'s hardened process objects (spec 7 §25.4 for what
// it leaves).
// On Windows the launcher's AppContainer reaches only what the ACL broker granted (plan 7C
// Task 10): the agent table (`sandboxAgentGrants`: the masks follow the policy) is granted
// before the first process starts (re-granting an entry the broker already holds is a no-op),
// a process's `extraRead` granted to the session's capability under the session's owner, the
// session's own entries revoked when its last open scope closes (a replaced instance's scope
// may close after its successor opened: `SessionGrants` counts them, so the old one never
// revokes the new one's grants), and the project's container SID is allowed on the pipe
// (`allowPipe`).
// A **host sandbox** (`openHostSandbox`, plan 7D Task 3b) starts a CLI without a session, for
// detection and the capability probe, under the same mode rules: a throwaway directory, no
// project, no credential; the CLI's home for detection only (its spawn is the CLI's), never for
// the probe. Non-spawning parts live in `sandbox-input.ts`.
import { randomBytes } from "node:crypto";
import { mkdir, realpath, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { PassThrough, type Readable } from "node:stream";
import type { FinError, Harness, Session } from "@finisher/contracts";
import type { AgentInput } from "@finisher/core-types";
import { sandboxAgentGrants, sandboxContainerSid, sandboxProjectContainer, sandboxToolchainBase } from "@finisher/fin-node";
import { Effect, type Scope } from "effect";
import { finError, toFinError } from "../errors.ts";
import { grantTable, sessionOwner } from "../sandbox/broker.ts";
import { resolveSandboxExecPath } from "../sandbox/exec.ts";
import { killAll, startProcess } from "../sandbox/launch.ts";
import { SCOPE_ENV, sweepMarked } from "../sandbox/marked-sweep.ts";
import { forgetMarker, MAX_MARKERS, recordMarker, sweepDone } from "./scope-marker.ts";
import { currentSandboxStatus, profileWarning, type SandboxWarning } from "../sandbox/status.ts";
import { type CliHome, cliEnv, cliHomeRule, ownHome, resolveCliHome, type Unconfinable } from "./cli-home.ts";
import { cliHomeParent } from "./cli-home-choice.ts";
import { fullyQualified } from "./platform-path.ts";
import { denyRootsOf, unconfinedGuard } from "./cli-unconfined.ts";
import { acquireCliTmp, removeCliTmp } from "./cli-tmp.ts";
import { overlapRefusal, serverWideGiven, serverWideRoots } from "./cli-overlap.ts";
import { pathWorker } from "./path-worker.ts";
import { hostEnv as guardFs } from "./cli-paths.ts";
import { assertSessionEnv, assertSpawnEnv, hostEnv, sessionEnv } from "./sandbox-env.ts";
import { spawnEnv } from "./spawn-env.ts";
import { withUserToolchains } from "./sandbox-toolchain.ts";
import {
  canonical,
  checkInput,
  ownFile,
  directServer,
  grantsOf,
  LAUNCHER_UNAVAILABLE,
  launcherServer,
  type SandboxedChild,
  type SandboxMode,
  sandboxMode,
  type SessionSandbox,
  type SessionSandboxDeps,
  type SandboxViolation,
  within,
} from "./sandbox-input.ts";
import { ensureHostDirs, ensureHostProject, ensureSessionDirs, newHostId, removeHostDirs } from "./session-dirs.ts";

export { assertSessionEnv, sessionEnv } from "./sandbox-env.ts";
export {
  type ChildExit,
  LAUNCHER_UNAVAILABLE,
  REAP_GRACE_MS,
  type SandboxedChild,
  type SandboxMode,
  sandboxMode,
  type SandboxViolation,
  SessionGrants,
  type SessionSandbox,
  type SessionSandboxDeps,
  type SpawnOptions,
  unconfinedOf,
} from "./sandbox-input.ts";

/** What opening a sandbox prepared: its environment, working roots and profile input. */
interface Prepared {
  readonly env: Record<string, string>;
  readonly workspace: string;
  /** A session's workspace as configured, unresolved (`SessionSandbox.workspaceGiven`, #374); a host sandbox's has none. */
  readonly workspaceGiven?: string;
  /** `workspace/shared/` resolved (`SessionSandbox.shared`); a host sandbox's has none. */
  readonly shared?: string;
  /** Where a process may start (at any depth). */
  readonly roots: readonly string[];
  readonly input: AgentInput;
  /** Under the launcher, after the input's check and before the grants (Windows: the pipe). */
  readonly beforeGrant?: () => void;
}

/** One sandbox: `prepare` makes its directories and input; `cleanup` runs when it is gone. */
interface BoxSpec {
  readonly id: string;
  readonly harness: Harness;
  /** A host sandbox (no session): its environment is checked as `hostEnv`'s. */
  readonly host: boolean;
  /** Its CLI process runs on the CLI's own home (a session's, detection's; never the probe's). */
  readonly cliHome: boolean;
  readonly prepare: (mode: SandboxMode, os: string) => Promise<Prepared>;
  readonly cleanup?: () => Promise<void>;
}

/**
 * Opens `s`'s sandbox in the current scope (spec §8.5, §8.6): its directories, the CLI's home
 * (resolved, never touched), the environment and the profile input, checked by `fin-sandbox`
 * now so a bad input fails here rather than at each process. Closing the scope kills every
 * process it started (their whole groups).
 */
export function openSessionSandbox(s: Session, harness: Harness, deps: SessionSandboxDeps): Effect.Effect<SessionSandbox, FinError, Scope.Scope> {
  const platform = deps.platform ?? process.platform;
  return openBox(
    {
      id: s.id,
      harness,
      host: false,
      cliHome: true,
      prepare: async (mode, os) => {
        const dir = deps.projectDirOf(s.projectId);
        if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "the session's project is not open on this server", { projectId: s.projectId });
        const projectDir = await canonical(dir);
        await mkdir(join(projectDir, "workspace", s.id), { recursive: true, mode: 0o700 });
        await mkdir(join(projectDir, "workspace", "shared"), { recursive: true, mode: 0o700 });
        // Links resolved (a `workspace/` the user put on another disk), as `spawn` resolves a cwd.
        const workspace = await canonical(join(projectDir, "workspace", s.id));
        const shared = await canonical(join(projectDir, "workspace", "shared"));
        const dirs = await ensureSessionDirs(join(deps.serverData, "agents"), s.id, { platform });
        const server = mode === "launcher" ? await launcherServer(deps, platform) : await directServer(deps, harness, platform);
        const own = sessionEnv({ session: { id: s.id, harness }, server: server.env, projectDir, dirs, platform, ...(deps.parent === undefined ? {} : { parent: deps.parent }) });
        const libraries = await Promise.all((await (deps.libraryRoots?.(s.projectId) ?? Promise.resolve([]))).map(canonical));
        const given: AgentInput = {
          sessionId: s.id,
          mode: s.mode,
          harness,
          projectDir,
          workspaceDir: workspace,
          sharedDir: shared,
          libraryRoots: libraries,
          sessionDir: dirs.dir,
          toolchains: [...sandboxToolchainBase(), await canonical(deps.finPath)],
          serverData: deps.serverData,
          home: await canonical(ownHome(platform, deps.parent ?? process.env)),
          ...(server.fin === undefined ? {} : { fin: server.fin }),
        };
        // The user's login `PATH` and the toolchain reads it adds (owner answer O11).
        const { env, input } = await withUserToolchains(own, given, deps, platform);
        // The project's container reaches `fin` over the pipe (spec §8.11): its SID is allowed
        // there, whatever the grant table names.
        const beforeGrant = () => {
          if (platform !== "win32" || deps.acl?.active !== true || deps.allowPipe === undefined) return;
          const sid = (deps.containerSid ?? sandboxContainerSid)(sandboxProjectContainer(projectDir));
          if (sid === null) throw finError("SANDBOX_UNAVAILABLE", "no SID for the project's container", { profile: "agent", os, need: "the project's container SID" });
          deps.allowPipe(sid);
        };
        return { env, workspace, workspaceGiven: join(dir, "workspace", s.id), shared, roots: [workspace, shared], input, beforeGrant };
      },
    },
    deps,
  );
}

/**
 * Opens a host sandbox in the current scope (plan 7D Task 3b, Decisions 8 and 22): a CLI started
 * without a session, for `detect` (its version, its sign-in status) or `probe` (its flags and
 * first lines). Its directory `agents/host-<ulid>/` is the CLI's temporary directory and the
 * throwaway `HOME` (`tmp/home`, never the server's) of every process but detection's CLI; its
 * workspace is `workspace/host-<ulid>/` of the server's one host project folder outside server
 * data (`ensureHostProject`: `fin-sandbox`'s `agent` input needs a project folder, and that one
 * holds nothing). No project, no credential, no `fin` endpoint. The CLI's home follows the
 * purpose alone, never an option (plan 7D Task 19): `detect` has it (`auth status --json` runs
 * on the user's own home: its spawn sets `SpawnOptions.cliHome`, which grants the home to that
 * process), `probe` never (Decision 8: the probe runs unsigned, on the throwaway home). The same
 * mode rules as a session's; closing the scope kills every process it started, then removes the
 * directory and workspace.
 */
export function openHostSandbox(purpose: "detect" | "probe", harness: Harness, deps: SessionSandboxDeps): Effect.Effect<SessionSandbox, FinError, Scope.Scope> {
  const platform = deps.platform ?? process.platform;
  const agents = join(deps.serverData, "agents");
  return Effect.suspend(() => {
    // Chosen first (per run): whatever the open made before a failure is removed by `cleanup`.
    const id = newHostId();
    let workspace: string | undefined;
    return openBox(
      {
        id,
        harness,
        host: true,
        cliHome: purpose === "detect",
        prepare: async () => {
          const { dirs } = await ensureHostDirs(agents, { platform, id });
          const project = await ensureHostProject(deps.hostRoot ?? tmpdir(), deps.serverData, { platform });
          workspace = join(project, "workspace", id);
          await mkdir(join(project, "workspace"), { mode: 0o700 }).catch((e: NodeJS.ErrnoException) => {
            if (e.code !== "EEXIST") throw e;
          });
          await mkdir(workspace, { mode: 0o700 });
          const own = hostEnv({ harness, dirs, platform, ...(deps.parent === undefined ? {} : { parent: deps.parent }) });
          const given: AgentInput = {
            sessionId: id,
            mode: "plan",
            harness,
            projectDir: project,
            workspaceDir: workspace,
            libraryRoots: [],
            sessionDir: dirs.dir,
            toolchains: sandboxToolchainBase(),
            serverData: deps.serverData,
            home: await canonical(ownHome(platform, deps.parent ?? process.env)),
          };
          // The CLI detection runs may itself be a script of the user's toolchain (owner answer O11).
          const { env, input } = await withUserToolchains(own, given, deps, platform);
          assertSessionEnv(env, { id, harness }, { host: true, expect: env, platform });
          return { env, workspace, roots: [workspace], input };
        },
        cleanup: async () => {
          if (workspace !== undefined) await rm(workspace, { recursive: true, force: true, maxRetries: 3 }).catch(() => 0);
          await removeHostDirs(agents, id).catch(() => 0);
          await removeCliTmp(deps.serverData, id).catch(() => 0);
        },
      },
      deps,
    );
  });
}

/**
 * The child's output kept from its spawn on, until the caller reads it. Node drains a child's
 * stdout and stderr that nobody listens to at its exit (`child_process` `flushStdio`), and a
 * caller's first listener comes after its own async steps: a CLI that exits at once (Claude
 * Code on an unknown `--resume`) could be gone by then, its lines with it (the lost transcript
 * read as an exit, on a loaded server). Piped here, in the spawn's own turn, nothing is lost.
 * While the child runs the pipe's backpressure holds it; once it has exited the rest is taken
 * in whole, so a child nobody reads still reaches its end and its pipe closes. What is left is
 * bounded only where nothing else can still write to the pipe: off Windows the group is killed
 * at the leader's exit (`startProcess`), and a Windows launcher start runs in a job killed with
 * the launcher. A Windows direct start kills the child alone: a grandchild that inherited its
 * stdout or stderr keeps the pipe open and is forwarded without backpressure, unbounded
 * (TODO(7E Task 15): kill the tree there, or cap the forward after exit). Each side's early
 * close tears the other down (by hand, not `pipeline`: its premature-close error would reach
 * readers with no error listener).
 */
function keepOutput(child: SandboxedChild): SandboxedChild {
  const keep = (from: Readable) => {
    const to = new PassThrough();
    from.on("error", (e) => to.destroy(e));
    from.once("close", () => {
      if (!from.readableEnded) to.destroy();
    });
    to.once("close", () => from.destroy());
    void child.exited.then(() => {
      if (from.readableEnded || to.destroyed) return;
      from.unpipe(to);
      from.on("data", (b: Buffer) => void to.write(b));
      from.once("end", () => to.end());
      from.resume();
    });
    return from.pipe(to);
  };
  return { ...child, stdout: keep(child.stdout), stderr: keep(child.stderr) };
}

/** The sandbox of `b` in the current scope: the mode, the grants, `spawn` and the kill at close. */
function openBox(b: BoxSpec, deps: SessionSandboxDeps): Effect.Effect<SessionSandbox, FinError, Scope.Scope> {
  const platform = deps.platform ?? process.platform;
  const children = new Set<SandboxedChild>();
  // Set once the scope closes: a spawn still in flight is killed as it arrives.
  const closed = { v: false };
  // Windows: the broker's grants are made under the sandbox's owner (revoked at scope close).
  const acl = platform === "win32" && deps.acl?.active === true ? deps.acl : undefined;
  const scopes = acl === undefined ? undefined : (deps.sessionGrants ?? grantsOf(acl));
  // Set once this scope counts in `scopes` (it then leaves at close, or when the open fails).
  let entered: string | undefined;
  const leave = async () => {
    const owner = entered;
    if (owner === undefined || acl === undefined || scopes === undefined) return;
    entered = undefined;
    // A revoke that fails stays in the broker's log; the next start's sweep completes it.
    await scopes.leave(owner, () => acl.revoke(owner));
  };
  const grant = async (input: AgentInput, extraRead?: readonly string[]) => {
    if (acl === undefined) return;
    const table = (deps.agentGrants ?? sandboxAgentGrants)(input, extraRead);
    await grantTable(acl, table, { owner: sessionOwner(b.id), ...(deps.containerSid === undefined ? {} : { containerSid: deps.containerSid }) });
  };
  const gone = async () => {
    await leave();
    await b.cleanup?.();
  };
  const parent = deps.parent ?? process.env;
  // This sandbox's marker (module docs): its own, so a successor's processes are never swept.
  const marker = randomBytes(16).toString("hex");
  // Set once a process may start without the launcher: the close then sweeps the marker.
  const unlaunched = { v: false };
  // Claude Code's CLI temporary directory, held until the box closes (review 3: `cli-tmp.ts`).
  const tmpHold: { v: (() => Promise<void>) | undefined } = { v: undefined };
  // Where the marker is recorded for crash recovery (`scope-marker.ts`), once it is.
  let recorded: string | undefined;
  const forget = () => {
    if (recorded !== undefined) forgetMarker(recorded, marker);
    recorded = undefined;
  };
  const open = Effect.tryPromise({
    try: async (): Promise<SessionSandbox> => {
      const status = (deps.status ?? currentSandboxStatus)();
      const first = sandboxMode(status.agent, status.os);
      if (typeof first !== "string") throw first;
      // The CLI's home, each root resolved once (`realpath` only, never anything under it).
      // The chosen home (#874: the setting, `finisherd`'s variable, the login shell's, the default).
      const homeEnv = b.cliHome ? await cliHomeParent(b.harness, deps.serverData, platform, parent) : parent;
      const home: CliHome | undefined = b.cliHome ? await resolveCliHome(b.harness, platform, homeEnv) : undefined;
      // Where the CLI's home cannot be granted to the CLI alone (module docs): on Windows (O10)
      // the session runs `direct`; under O5 only the CLI process does (`cliDirect`).
      const unconfinable = first === "launcher" && home?.unconfinable !== undefined ? home.unconfinable : undefined;
      const mode: SandboxMode = unconfinable === "O10" ? "direct" : first;
      const cliDirect = unconfinable === "O5";
      const p = await b.prepare(mode, status.os);
      const { workspace, input: prepared } = p;
      // Claude Code's CLI temporary directory, outside server data (#189, `cli-tmp.ts`): refused
      // where it would lie in a folder the session is denied reading; the profile grants it.
      const held = b.harness === "claudeCode" ? await acquireCliTmp(deps.serverData, b.id, await denyRootsOf(prepared, status.os, platform, deps.agentDenyEntries)) : undefined;
      tmpHold.v = held?.release;
      const cliTmp = held?.dir;
      const base: AgentInput = cliTmp === undefined ? prepared : { ...prepared, cliTmp };
      const env = { ...p.env, [SCOPE_ENV]: marker };
      unlaunched.v = mode === "direct" || cliDirect;
      // Before any process: a crash then leaves the marker for the next start's sweep (issue #526).
      if (unlaunched.v && (process.platform === "linux" || process.platform === "darwin")) {
        const evicted = recordMarker(base.sessionDir, marker);
        recorded = base.sessionDir;
        if (evicted > 0) deps.log?.(`sandbox: ${b.id} held ${MAX_MARKERS} sandbox markers; the oldest was dropped unswept`);
      }
      if (mode === "launcher") {
        checkInput(base, status.os);
        p.beforeGrant?.();
        // Before any process: what the container may reach (a failure, here or later in the
        // open, revokes what was granted unless another open scope of the session uses it:
        // `leave` below).
        if (scopes !== undefined) {
          entered = sessionOwner(b.id);
          await scopes.enter(entered);
        }
        await grant(base);
      }
      // Windows outside the container (O10, or the profile not ready): every process through the
      // launcher's restricted token (#189 option B, module docs).
      const restricted = process.platform === "win32" && platform === "win32";
      const launcher = mode === "launcher" || restricted ? (deps.launcher ?? resolveSandboxExecPath)() : "";
      // A profile that confines nothing anyway keeps its own warning (it says more).
      const warning = unconfinable !== undefined && status.agent.kind === "enforced" ? cliHomeWarning(status.os, unconfinable) : profileWarning("agent", status.os, status.agent);
      // Refused besides while the session is unconfined (O5, direct, Windows): the profile's own
      // deny-read list, resolved, less the session's own folders (`cli-unconfined.ts`).
      const built = home === undefined ? undefined : cliHomeRule(home, workspace, platform, await unconfinedGuard(base, status.os, home, platform, deps.agentDenyEntries, cliTmp));
      // No inventory source may lie where a session can write (reviews 7D codexo-12 C, codexo-13):
      // this session's own roots and the server-wide ones (`cli-overlap.ts`), at the start (a clear
      // refusal) and at every check (`CliHomeRule.writable`). A host sandbox runs no agent: no check.
      // The server-wide roots are read afresh (the known projects, their sessions): review 7D codexo-14.
      // As given: the guard spells them in its path worker (`path-job.ts`, #288), off the event loop.
      const writableNow = () =>
        built === undefined || home === undefined
          ? []
          : [...p.roots, join(base.sessionDir, "tmp"), join(base.sessionDir, "provider"), ...built.write, ...serverWideRoots(deps.serverData, home, deps.projectDirs?.() ?? [], guardFs(platform), deps.sessionRoots?.())];
      // The start's check off the event loop, bounded (#530): the inventories and the session folders' listing run in the path worker.
      if (built !== undefined && home !== undefined && !b.host) {
        const given = [...p.roots, join(base.sessionDir, "tmp"), join(base.sessionDir, "provider"), ...built.write, ...serverWideGiven(deps.serverData, home)];
        const skipped = (folders: readonly string[]) => deps.log?.(`sandbox: ${b.id}: the CLI-home overlap check left out ${folders.length} folder(s) on a mount that does not answer: ${folders.join(", ")}`);
        const refused = await overlapRefusal(built, given, deps.projectDirs?.() ?? [], deps.sessionRoots?.(), b.harness, platform, undefined, undefined, skipped);
        if (refused !== undefined) throw refused;
      }
      const rule = built === undefined || b.host ? built : { ...built, writableNow };
      // The guard's path worker loads now, before the session's first file tool (#288).
      if (rule !== undefined) void pathWorker().prewarm();
      return {
        env,
        status: status.agent,
        mode,
        ...(cliDirect ? { cliUnconfined: unconfinable } : {}),
        ...(warning === undefined ? {} : { warning }),
        workspace,
        ...(p.workspaceGiven === undefined ? {} : { workspaceGiven: p.workspaceGiven }),
        ...(p.shared === undefined ? {} : { shared: p.shared }),
        ...(cliTmp === undefined ? {} : { cliTmp }),
        ...(rule === undefined ? {} : { cliHome: rule }),
        spawn: (argv, opts) =>
          Effect.tryPromise({
            try: async () => {
              if (argv.length === 0) throw finError("USAGE", "nothing to start", { sessionId: b.id });
              const cwd = await canonical(opts.cwd);
              if (!p.roots.some((r) => within(cwd, r))) {
                throw finError("USAGE", "a session's process starts in its workspace", { sessionId: b.id, reason: "cwdOutsideWorkspace" });
              }
              if (opts.cliHome === true && home === undefined) {
                throw finError("USAGE", "this sandbox runs no CLI on its own home", { sessionId: b.id, reason: "noCliHome" });
              }
              // The process's own names, over the sandbox's and held to its contract, before anything starts.
              const s = { id: b.id, harness: b.harness };
              if (opts.env !== undefined) assertSpawnEnv(opts.env, s, platform);
              // The CLI process: `finisherd`'s own home names over the session's (`cliEnv`).
              const cliOwn = opts.cliHome === true ? cliEnv(b.harness, platform, homeEnv) : undefined;
              // #831: a Codex process that can run a turn gets its `CODEX_HOME` from Finisher, never
              // Codex's own fallback (the account database, Windows' Profile folder): the session's
              // CLI process the chosen home, the default one included, once it is a fully qualified
              // folder that resolves (Codex refuses a missing one; the guard refuses it unset).
              if (opts.codexHome === "chosen" && (b.harness !== "codex" || cliOwn === undefined)) throw finError("USAGE", "only a Codex CLI process runs on its chosen Codex home", { sessionId: b.id, reason: "codexHome" });
              // Any Codex CLI process's home (the session's, detection's account read) is passed
              // canonical (the OS realpath): the string Codex and the guard resolve it to, and the
              // folder the grant names, so Codex never walks a link the sandbox did not grant
              // (macOS Seatbelt checks the link itself). An explicit one that does not resolve is
              // refused, naming it; the default only when it is a folder.
              const explicit = cliOwn !== undefined && b.harness === "codex" ? cliOwn.CODEX_HOME : undefined;
              const chosen = explicit ?? (opts.codexHome === "chosen" && cliOwn !== undefined && home !== undefined ? home.dir : undefined);
              const chosenReal = chosen === undefined || !fullyQualified(chosen, platform) ? undefined : await realpath(chosen).then((r) => stat(r).then((st) => (st.isDirectory() ? r : undefined)), () => undefined);
              if (explicit !== undefined && chosenReal === undefined) {
                throw finError(
                  "PROVIDER_UNAVAILABLE",
                  `the Codex home ${explicit} (agents.codex.home, or CODEX_HOME) is not a fully qualified path to a folder Finisher can resolve, so Codex cannot be started on it`,
                  { harness: "codex", reason: "codeModeHostHome" },
                  "set agents.codex.home (or CODEX_HOME) to the full path of an existing folder, then try again",
                );
              }
              const cli = cliOwn === undefined || chosenReal === undefined ? cliOwn : { ...cliOwn, CODEX_HOME: chosenReal };
              // A host sandbox's Codex (the probe): its throwaway home's `.codex` (`spawn-env.ts`).
              const childEnv = await spawnEnv(env, b, { platform, ...(opts.env === undefined ? {} : { add: opts.env }), ...(cli === undefined ? {} : { cli }), throwaway: opts.codexHome === "throwaway" });
              let input = base;
              // The CLI process without a grant it can have (O5) starts `direct`, it alone.
              const launched = mode === "launcher" && !(cli !== undefined && cliDirect);
              // Its grant on the home, under the launcher only, never on Windows (O10).
              if (cli !== undefined && home !== undefined && launched && platform !== "win32") {
                input = { ...input, cliHome: [...home.grant] };
                checkInput(input, status.os);
              }
              // The program, resolved: the launcher starts it, and only it (and the `helper` it starts,
              // #831) may be granted inside its harness's own denied home (Codex's standalone install, #874).
              if (launched && platform !== "win32" && isAbsolute(argv[0]!)) input = { ...input, program: await canonical(argv[0]!) };
              if (input.program !== undefined && opts.helper !== undefined) input = { ...input, helper: await canonical(opts.helper) };
              // Windows has no `packageManifest` (O10): its ACL broker grants by name, inherited by a folder's
              // subtree, so a confined Windows process is never granted one (Codex review of 3bd3cfb15);
              // Codex sessions run `direct` there until O10, so none is refused today.
              if (opts.packageManifest !== undefined && launched && platform === "win32") {
                throw finError("SANDBOX_UNAVAILABLE", "the agent sandbox cannot grant Codex's package manifest on Windows as one file", { profile: "agent", os: "windows", need: "a one-file grant of the package manifest (owner question O10)" });
              }
              // The manifest at its own path, a regular file there: a link is never followed to grant its target (#831).
              const manifest = opts.packageManifest === undefined ? undefined : await ownFile(opts.packageManifest);
              if (input.program !== undefined && manifest !== undefined) input = { ...input, packageManifest: manifest };
              if (opts.extraRead !== undefined && opts.extraRead.length > 0) {
                const extra = await Promise.all(opts.extraRead.map(canonical));
                input = { ...input, toolchains: [...input.toolchains!, ...extra] };
                if (launched) {
                  checkInput(input, status.os);
                  // The session's own (revoked with it), never static toolchain grants.
                  await grant(input, extra);
                }
              }
              if (closed.v) throw finError("SESSION_INTERRUPTED", "the session's sandbox is closed", { sessionId: b.id });
              // Any process of the session not in the container (per spawn, #189 review).
              const run = !launched && restricted ? [launcher, "--restricted", "--", ...argv] : argv;
              // Nothing is awaited from here to the exec.
              opts.beforeExec?.(childEnv);
              const child = await startProcess(launched ? { launcher, request: { profile: "agent", input } } : undefined, run, cwd, childEnv, platform, (exit, launcherFailed) => {
                if (launcherFailed && exit.code === LAUNCHER_UNAVAILABLE) deps.onViolation?.({ sessionId: b.id, op: "apply", profile: "agent", rootKind: "none" });
              });
              const kept = keepOutput(child);
              children.add(kept);
              void kept.exited.then(() => children.delete(kept));
              if (closed.v) {
                kept.kill("SIGKILL");
                throw finError("SESSION_INTERRUPTED", "the session's sandbox closed while the process started", { sessionId: b.id });
              }
              return kept;
            },
            catch: toFinError,
          }),
      };
    },
    catch: toFinError,
  });
  const opened = open.pipe(Effect.tapError(() => Effect.promise(async () => (forget(), await tmpHold.v?.(), await gone()))));
  return Effect.acquireRelease(opened, () =>
    Effect.promise(async () => {
      closed.v = true;
      await killAll(children, deps.killGraceMs ?? 5_000);
      // No process of the box is left: its CLI temporary directory goes with its last holder.
      await tmpHold.v?.();
      // What left its group without the launcher (module docs), on this host (`platform` may be
      // a test's): Linux and macOS.
      if (unlaunched.v && (process.platform === "linux" || process.platform === "darwin")) {
        const swept = await (deps.markedSweep ?? sweepMarked)(marker).catch(() => ({ outcome: "failed" as const, killed: [] }));
        // A sweep that skipped or ran out says so; one that found nothing, or swept all, is quiet.
        // A fixed word, never an error's text (review r4 O2: nothing it carries reaches the log).
        if (swept.outcome !== "none" && swept.outcome !== "swept") deps.log?.(`sandbox: the marked sweep of ${b.id} at close: ${swept.outcome} (${swept.killed.length} killed)`);
        // One that did not finish stays recorded: the next start sweeps it again.
        if (sweepDone(swept.outcome)) forget();
      } else forget();
      await gone();
    }),
  );
}

/** The warning of a sandbox opened `direct` because the CLI's home cannot be granted (module docs). */
function cliHomeWarning(os: string, q: Unconfinable): SandboxWarning {
  const base = profileWarning("agent", os, { kind: "disabled", reason: "profileNotReady" })!;
  // Neither text presumes the owner's answer (review 7D-1 nit).
  const [message, fix] =
    q === "O10"
      ? [
          "the agent sandbox is off for CLI sessions on Windows: the CLI's own home cannot be granted to the CLI alone yet",
          "This stays so until owner question O10 is answered (spec §8.6.5).",
        ]
      : [
          "Claude Code itself runs outside the agent sandbox on its default home (~/.claude with ~/.claude.json); Finisher's shell stays in it",
          "This stays so until owner question O5 is answered (spec §8.6.5). A home named by CLAUDE_CONFIG_DIR is granted to the CLI instead.",
        ];
  return { ...base, message, details: { ...base.details, reason: "cliHomeNotGranted", cliHome: "notGranted", question: q }, fix };
}

/** The runtime's view of session sandboxes (one per server; `wiring.ts` builds it). */
export interface SessionSandboxes {
  /** Refuses a CLI harness's start where the `agent` profile is unavailable. */
  check(harness: Harness): void;
  /** The sandbox to open for `s`, or `undefined` for the built-in agent (spec §8.9). */
  open(s: Session, onViolation: (v: SandboxViolation) => void): Effect.Effect<SessionSandbox, FinError, Scope.Scope> | undefined;
}

/** Session sandboxes over `deps` (each violation is also given to `deps.onViolation`: the audit). */
export function sessionSandboxes(deps: SessionSandboxDeps): SessionSandboxes {
  return {
    check(harness) {
      if (harness === "builtin") return;
      const status = (deps.status ?? currentSandboxStatus)();
      const mode = sandboxMode(status.agent, status.os);
      if (typeof mode !== "string") throw mode;
    },
    open(s, onViolation) {
      if (s.harness === "builtin") return undefined;
      return openSessionSandbox(s, s.harness, {
        ...deps,
        onViolation: (v) => {
          deps.onViolation?.(v);
          onViolation(v);
        },
      });
    },
  };
}
