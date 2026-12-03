// Types of `sandbox.js` (re-exported by `index.d.ts`).
import type { AclGrant, AgentInput, HookInput, SandboxMechanism, SandboxStatus } from "@finisher/core-types";

export type { AclGrant, SandboxMechanism, SandboxStatus };
// The agent-process check's reads (`peer.d.ts`, Task AM-Q6 of the auto-modes plan).
export { type ProcessFacts, processEnvironment, processIds, processInfo, processStartTime, unixPeerPid } from "./peer.js";

/**
 * Every sandbox profile's status on this host (`fin_sandbox::status::all`): `enforced`,
 * `disabled {reason}` (F2: runs unconfined, with warnings) or `unavailable {need}` (the start
 * is refused). Synchronous and cheap (one Landlock version query on Linux).
 */
export declare function sandboxStatus(): SandboxStatus;

/**
 * The launcher `fin-sandbox-exec[.exe]` in `dir` (default: beside the loaded fin-node binary,
 * where `scripts/copy-workers.mjs` puts it with `fin-workers`). Plan 7C Task 5.
 */
export declare function sandboxExecPath(dir?: string): string;

/** The session's git configuration (`<session>/git/config`, named by `GIT_CONFIG_GLOBAL`). Plan 7C Task 11. */
export declare function sandboxSessionGitConfig(): string;

/**
 * This OS's base toolchain read list: links resolved, missing and nested entries dropped
 * (Linux, macOS); on Windows `%SystemRoot%` and `%ProgramFiles%` expanded and missing entries
 * dropped (plan 7C Task 11; Task 10 review B1).
 */
export declare function sandboxToolchainBase(): string[];
/**
 * The read roots the user's own toolchains add to a session input (owner answer O11, spec 7
 * §8.6.5): the home list (`data/linux/toolchain-home.txt`) and the login `PATH` entries `path`,
 * links resolved, an entry named `bin` with its install root, missing ones dropped, never the
 * home, the project or a denied path (`fin_sandbox::profile::user_toolchains`). Empty off Linux.
 */
export declare function sandboxUserToolchains(input: AgentInput, path: readonly string[]): string[];
/** One entry of a path's own extended ACL, as read. */
export interface PathAclEntry {
  /** `ACL_EXTENDED_ALLOW` 1, `ACL_EXTENDED_DENY` 2; anything else as read. */
  readonly tag: number;
  /** The principal's UUID (upper case), `null` when the entry names none. */
  readonly qualifier: string | null;
  /** The entry's whole `acl_permset_mask_t`: 1<<2 write/add a file, 1<<4 delete, 1<<5 append/add a folder, 1<<6 delete a child, 1<<12 write the ACL, 1<<13 change the owner, … */
  readonly perms: number;
}

/** A path's own node and its extended ACL, read from one open descriptor. */
export interface PathAclRead {
  readonly dev: number;
  readonly ino: number;
  readonly entries: PathAclEntry[];
}

/**
 * The node `path` names itself (a link's own) and its extended ACL, both from one descriptor
 * (`O_EVTONLY|O_SYMLINK`, `fstat`, `acl_get_fd_np`): no entries only when it has none; throws
 * when it cannot be opened or its ACL read. macOS only: throws elsewhere.
 */
export declare function pathAcl(path: string): PathAclRead;

/**
 * Every mount point of this host (macOS: `getfsstat(MNT_NOWAIT)`'s `f_mntonname`), for the
 * CLI-home guard's search check (review 7D codexo-16 A1). Throws where the table cannot be read,
 * and on any OS but macOS (finisherd reads Linux's table itself; Windows needs none).
 */
export declare function mountPoints(): string[];
/** The `agent` profile's deny-read list for a session input on this host's `os` ("linux"/"macos"/"windows", or Node's "darwin"/"win32"), before a CLI's own home is lifted. Throws (`InvalidArg`) for another OS, a path this host cannot name (relative, another OS's) or a deny that cannot be resolved (owner 2026-11-15, #874). */
export declare function sandboxAgentDenyRead(os: string, input: AgentInput): string[];

/** The kind of entry a deny path comes from (`fin_sandbox::profile::DenySource`). */
export type DenySource = "serverData" | "sensitive" | "cliHome" | "secretFile" | "claudeProject";

/** `sandboxAgentDenyRead` with each path's kind of entry, each `(path, source)` once: the unconfined guard leaves the CLI-home rule only `cliHome` entries (#874). Throws as that does. */
export declare function sandboxAgentDenyEntries(os: string, input: AgentInput): { path: string; source: DenySource }[];

/** @internal `test-hooks` builds only: another OS's deny entries as written, nothing checked against this host nor resolved (a stubbed Windows on a POSIX host). */
export declare const sandboxAgentDenyEntriesAsWrittenForTest: typeof sandboxAgentDenyEntries | undefined;

/** `null` when `fin-sandbox` builds an `agent` policy from `input`, else why not. Plan 7C Task 11. */
export declare function sandboxAgentCheck(input: AgentInput): string | null;

/**
 * `null` when a `@dev` plugin folder can be a confined plugin's package next to `serverData`,
 * else why not (sp8b Task 16, decision G).
 */
export declare function sandboxPluginPackageCheck(dir: string, serverData: string): string | null;

/** `null` when `fin-sandbox` builds a `hook` policy from `input`, else why not. 7F plan Task 3. */
export declare function sandboxHookCheck(input: HookInput): string | null;

/**
 * One ACE the broker holds (plan 7C Task 10): `sid` gets `mask` on `path` (`inherit`: the
 * subtree inherits it) for `owner` (`session:<id>`, `job:<id>`, `call:<id>`, or `static`:
 * granted once and kept). The broker's argument, not a stored model.
 */
export interface AclBrokerGrant {
  readonly path: string;
  readonly sid: string;
  readonly mask: number;
  readonly inherit: boolean;
  readonly owner: string;
}

/**
 * Grants through the server's ACL broker: logged to `<serverData>/run/acl-broker.wal` and
 * fsynced, applied (Windows: the DACL; elsewhere nothing), marked done. A protected root is
 * refused first (`PATH_NOT_ALLOWED {reason: aclProtected}`), a missing path is `NOT_FOUND`,
 * a pair another owner holds `INVALID_OP {reason: aclOwned}`.
 */
export declare function aclGrant(serverData: string, grant: AclBrokerGrant): Promise<void>;

/** Revokes `owner`'s grants (only those on `path` when given); how many. */
export declare function aclRevoke(serverData: string, owner: string, path?: string): Promise<number>;

/**
 * Revokes every grant whose owner is not in `liveOwners` (`static` always is); how many. The
 * first call of a server opens the broker, completing what a crash left. A revoke that fails
 * stays pending for the next sweep; once every other one is done the call rejects with one
 * `IO_ERROR` naming them.
 */
export declare function aclSweep(serverData: string, liveOwners: Iterable<string>): Promise<number>;

/**
 * The ACEs an `agent` launch needs on Windows (`fin_sandbox::windows::grants::agent`; pure).
 * `extraRead` (each also in `input.toolchains`): read by the session's capability under the
 * session's owner, not static toolchain grants.
 */
export declare function sandboxAgentGrants(input: AgentInput, extraRead?: readonly string[]): AclGrant[];

/** The ACEs a `hook` launch needs on Windows (`fin_sandbox::windows::grants::hook`; pure). */
export declare function sandboxHookGrants(input: HookInput): AclGrant[];

/**
 * The ACE of a job visiting a warm worker for its attempt (plan 7C Decision 19; pure): its
 * directory in `<workerDir>/jobs/` to the worker's capability. `INVALID_ARGS` elsewhere.
 */
export declare function sandboxVisitGrant(workerDir: string, jobDir: string): AclGrant;

/** The AppContainer name of a project's agents and hooks (`finisher-p-<hash>`; pure). */
export declare function sandboxProjectContainer(projectDir: string): string;

/** The SID of the AppContainer `name` on Windows; `null` elsewhere. */
export declare function sandboxContainerSid(name: string): string | null;

/**
 * Gives the key file `path` the DACL of a per-start secret: on Windows granted through this
 * process's logon SID alone, so the restricted agent CLI tree cannot open it (#189 option B); a
 * no-op elsewhere. Call it on the empty file, then write the key through a descriptor opened before.
 */
export declare function sandboxProtectSecret(path: string): void;

/**
 * Covers server data's secret set (`auth/`, `secrets/`, the journal, the trace store, the files
 * directly in server data) against the restricted agent CLI tree on Windows (#189 option (d)); a
 * no-op elsewhere. Idempotent; run at every start once `auth/` exists.
 */
export declare function sandboxProtectServerData(serverData: string): void;

/** Closes this process, its token and its threads to the user SID on Windows (#189 option B); a no-op elsewhere. */
export declare function sandboxHardenProcess(): void;

/** @internal Test builds only: deletes a suite's AppContainer profile (a no-op off Windows). */
export declare function sandboxContainerDeleteForTest(name: string): void;

/** @internal Test builds only: the broker's live grants. */
export declare function aclGrantsForTest(serverData: string): AclBrokerGrant[];
