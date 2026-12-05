// Codex's detection, its line in `agent.providers` and the sign-in commands (plan 7E Task 6,
// Decisions 1, 8, 11, 20, 21; Owner Q7(a)).
//
// - **The binary** is the user's own `codex` (#874, owner decision A of 2026-11-29; `locate.ts`):
//   `agents.codex.path`, else the login `PATH`, the server's own, then the usual install folders,
//   trust-checked; a test-hooks build's `FIN_CODEX_BIN` replaces the search (`pin.ts`). Not found
//   is `PROVIDER_UNAVAILABLE {reason: notOnPath}`, one without a usable code-mode host `codeModeHost*` with the repair
//   (`host.ts`, #831). Both are resolved, trust-checked and their identities taken; a launch refuses another file (`checkProbed`).
// - **The version**: `codex --version` must print `codex-cli <x.y.z>` within 10 s (anything else is
//   `PROVIDER_PROTOCOL`). It is reported, and decides nothing.
// - **Drift against the vendored protocol** (`drift.ts`, judge decisions of 2026-11-30): the
//   Codex's own schema, kept per binary identity, diffed with `vendor/codex/<pin>/`. Identical runs
//   silently; only additive changes run with the line's `untestedVersion` warning and a session's
//   `notice {untestedVersion}` once per version per server (`notices.ts`), both naming what was
//   added; an approval or sandbox change, a removal or incompatible change, or no schema is refused
//   `PROVIDER_VERSION {reason: approvalOrSandbox | incompatible | noSchema}` before anything else
//   runs. An additive one whose handshake below (`initialize`, then `account/read`) fails (exits,
//   times out) or does not decode through `rpc.ts` is `PROVIDER_VERSION {reason: "handshake"}`.
// - **Signed in**: a short app-server (`initialize`, `initialized`, `account/read`, then stdin
//   closed) with the launch plan's session-independent `-c` flags and the `--disable`s of a role
//   without commands in manual mode (`launch.ts` `DETECT_CONFIG`, `DETECT_FEATURES`: Decision 6's
//   `off` rows, Codex's shell, its snapshot and the guardian; no `--strict-config`: the user's `config.toml` may
//   hold keys the pin does not know), only through `rpc.ts`, so only `ALLOWED_METHODS`;
//   `account/read` never carries
//   `refreshToken`. `chatgpt` is signed in (the plan type is shown; the e-mail only ever goes into
//   the keyed hash of `cli/account.ts`), `apiKey` is signed in and recorded by its method alone
//   with an `accountUnidentified` warning (Owner Q7(a)), no account is signed out, and `amazonBedrock`
//   and `gcp` are refused `PROVIDER_AUTH {reason: unsupportedAccount}`.
//
// Both run in a host sandbox (`openHostSandbox("detect", "codex")`); the account read runs on the
// user's own Codex home (`~/.codex` or `finisherd`'s `CODEX_HOME`: its spawn sets
// `SpawnOptions.cliHome`, plan 7D Task 19), `--version` on the throwaway `HOME`. **Finisher opens
// nothing in the CLI's home**: only the CLI reads it; the sign-in commands are printed for a
// person, the CLI's own `login` with no variable or directory (Decision 21 as amended).
import { homeOverlapProblem } from "../cli-overlap.ts";
import { realpathSync } from "node:fs";
import type { FinError, ProviderInfo } from "@finisher/contracts";
import { Cause, Effect, Exit } from "effect";
import { safe } from "../../console/safe.ts";
import { finError, toFinError } from "../../errors.ts";
import { chosenHome, cliHomeKey } from "../cli-home-choice.ts";
import type { Capabilities } from "../adapter.ts";
import { accountChanged, accountKey, accountProblem, accountsOf, type AuthStatus } from "../cli/account.ts";
import { openHostSandbox, type SandboxedChild, type SessionSandbox, type SessionSandboxDeps } from "../sandbox.ts";
import { type CodexSettings, codexSettings } from "../settings.ts";
import { APP_SERVER_ENV, appServerArgs, DETECT_CONFIG, DETECT_FEATURES, disabledFeatures, pinnedFeatures } from "./launch.ts";
import { type PinDeps, defaultPinDeps, devCodexBinary } from "./pin.ts";
import { checkProbed, type CliIdentity, type CliSearch, cliIdentity, identityKey, invalidateCliSearch, type Located } from "../cli/locate.ts";
import { binaryDeniedRefusal, codexInstallRead } from "./install.ts";
import { CODEX_SPEC, codexNotInstalled, codexSearch, locateCodex } from "./locate.ts";
import { checkCodeModeHost, checkCodeModeHostVersion, type CodexHost, codeModeHostRefusal } from "./host.ts";
import { forgetChangeableAnswers } from "../../sandbox/kept-answers.ts";
import { resolveLoginEnv, resolveLoginPath } from "../../sandbox/login-path.ts";
import { codexRpc } from "./rpc.ts";
import { SEMVER } from "./version.ts";
import { codexSchemaVerdict, type DeadlineTimer, forgetSchema, invalidateSchemaCache, listed, referenceSchema, runSchema, schemaArgs, schemaDir, schemaFor, schemaKnown, systemTimer } from "./drift.ts";

export { compareCodexVersions } from "./version.ts";
import type { ResultOf } from "./rpc.ts";

/** What `codex --version` prints (Task 0: `codex-cli 0.167.0`; a semver, `version.ts`). */
export const VERSION_LINE = new RegExp(`^codex-cli (${SEMVER})$`);
/** How long `--version` and the account read may each take. */
export const DETECT_TIMEOUT_MS = 10_000;
/** How long an `account/read` answer is reused (a sign-in or out is run by a person in another process). */
export const AUTH_TTL_MS = 30_000;
const OUTPUT_CAP = 64 * 1024;
const HARNESS = "codex";

/** What sessions on Codex can do (spec §4.1; the session tasks may refine it). */
export const CODEX_CAPABILITIES: Capabilities = {
  steer: true,
  rollback: true,
  resume: true,
  reasoning: true,
  images: false,
  parallelTools: false,
  costReported: false,
  exactCapture: true,
  nativeSubagents: false,
};

export interface CodexDetection {
  /** The user's Codex as found (a `PATH` entry, the setting or `FIN_CODEX_BIN`), links not resolved. */
  readonly path: string;
  /** `path` resolved: the file probed, and the one a launch runs (review of 014e68664). */
  readonly real?: string;
  /** `real`'s identity when probed: a launch refuses another (`checkProbed`). */
  readonly identity?: CliIdentity;
  /** Its code-mode host, checked as it is (`host.ts`, #831): a launch refuses another file. */
  readonly host?: CodexHost;
  readonly version: string;
  /** The tested version (the drift reference, `pin.ts`). */
  readonly pinned: string;
  /** Its protocol adds to the pin's (`drift.ts`): it runs, with the `untestedVersion` warning and notice. */
  readonly untested?: true;
  /** What its protocol adds, when `untested`. */
  readonly added?: readonly string[];
  /** `null` when `account/read` gave no usable answer (`problem` says why). */
  readonly signedIn: boolean | null;
  /** `chatgpt`, `apiKey`, `amazonBedrock` or `gcp`. */
  readonly authMethod?: string;
  readonly planType?: string;
  /** The account's keyed hash (`cli/account.ts`): never the e-mail. */
  readonly accountHash?: string;
  readonly warnings?: ProviderInfo["warnings"];
  readonly problem?: FinError;
  /** When `account/read` was asked (epoch ms; absent when it was not asked). */
  readonly readAt?: number;
  /** This call's run asked it (else the answer is the cache's): only a fresh answer is recorded. */
  readonly fresh?: boolean;
}

export interface CodexDetectDeps {
  readonly sandbox: SessionSandboxDeps;
  /** `agents.codex` (default: read from `settings.json` at each call). */
  readonly settings?: () => CodexSettings;
  /** The pin and `FIN_CODEX_BIN` (default: the server's; tests). */
  readonly pin?: PinDeps;
  /** The server's own `PATH` (default: this process's), searched after the login `PATH`. */
  readonly pathEnv?: string;
  /** The login `PATH` and the fallback folders (`codexSearch`; default: neither). */
  readonly search?: CliSearch;
  readonly platform?: NodeJS.Platform;
  readonly isFile?: (p: string) => boolean;
  readonly trust?: (p: string) => string | undefined;
  readonly timeoutMs?: number;
  /** The steps' deadline timer (default: the system's; a test fires it itself, so a slow sandbox open never counts against it). */
  readonly after?: DeadlineTimer;
  /** The Codex's protocol schema bundle, `undefined` when it gives none (default: its own `generate-json-schema`; tests). */
  readonly schema?: (real: string) => Promise<unknown>;
  /** The clock for the account cache (default `Date.now`; tests). */
  readonly now?: () => number;
}

const sync = <A>(f: () => A): Effect.Effect<A, FinError> => Effect.try({ try: f, catch: (e) => e as FinError });
const problemOf = (e: FinError) => ({ code: e.code, message: e.message, ...(e.fix === undefined ? {} : { fix: e.fix }) });
const reinstall = "reinstall Codex (`npm install -g @openai/codex`)";

/** A Codex whose protocol adds to the pin's, and whose handshake failed or did not decode (module docs). */
export const codexDrifted = (version: string, pinned: string, cause: FinError) =>
  finError(
    "PROVIDER_VERSION",
    `Codex ${version} does not answer as ${pinned}, the version this Finisher is tested with, does (${cause.message})`,
    { harness: HARNESS, version, pinned, reason: "handshake" },
    `install Codex ${pinned} (\`npm install -g @openai/codex@${pinned}\`), or a Finisher tested with ${version}`,
  );

/** The line's warning for a Codex whose protocol adds to the tested one's (`added`). */
export const untestedWarning = (version: string, pinned: string, added: readonly string[] = []) => ({
  code: "untestedVersion",
  message: `untested Codex version ${version}, tested with ${pinned}${added.length === 0 ? "" : `: its protocol adds ${listed(added)}`}`,
  details: { harness: HARNESS, version, pinned, added: [...added] },
  fix: `install Codex ${pinned} to run the tested version`,
});

/** The version in `--version`'s output; `PROVIDER_PROTOCOL` when it does not match. */
export function parseCodexVersion(stdout: string): string {
  const m = VERSION_LINE.exec(stdout.trim());
  if (m === null) throw finError("PROVIDER_PROTOCOL", "codex --version did not print a Codex version", { harness: HARNESS, reason: "version" }, reinstall);
  return m[1]!;
}

const timedOut = (step: string, ms: number) => finError("PROVIDER_PROTOCOL", `codex ${step} did not answer within ${Math.round(ms / 1000)} s`, { harness: HARNESS, reason: "timeout", step }, reinstall);

type Deadline = { readonly ms: number; readonly after: DeadlineTimer };

/** `work` against the deadline; on the timeout the child is killed. */
async function within<A>(child: SandboxedChild, { ms, after }: Deadline, step: string, work: Promise<A>): Promise<A> {
  let cancel = () => {};
  const late = new Promise<"timeout">((resolve) => (cancel = after(ms, () => resolve("timeout"))));
  const r = await Promise.race([work, late]);
  cancel();
  if (r === "timeout") {
    child.kill("SIGKILL");
    await child.exited.catch(() => undefined);
    throw timedOut(step, ms);
  }
  return r;
}

/** `codex --version`'s stdout (at most `OUTPUT_CAP`); a non-zero exit is `PROVIDER_PROTOCOL`. */
async function runVersion(child: SandboxedChild, deadline: Deadline): Promise<string> {
  child.stdin.end();
  let stdout = "";
  child.stdout.on("data", (b: Buffer) => {
    if (stdout.length < OUTPUT_CAP) stdout += b.toString("utf8");
  });
  child.stderr.resume();
  const drained = new Promise<void>((resolve) => {
    child.stdout.once("close", resolve);
    child.stdout.once("end", resolve);
  });
  const exit = await within(child, deadline, "--version", Promise.all([child.exited, drained]).then(([e]) => e));
  if (exit.code !== 0) throw finError("PROVIDER_PROTOCOL", "codex --version failed", { harness: HARNESS, reason: "version", exitCode: exit.code }, reinstall);
  return stdout.slice(0, OUTPUT_CAP);
}

type Account = NonNullable<ResultOf<"account/read">["account"]>;

/** `initialize`, `initialized`, `account/read` (no `refreshToken`), then stdin closed and the exit awaited. */
async function readAccount(child: SandboxedChild, deadline: Deadline): Promise<ResultOf<"account/read">> {
  const rpc = codexRpc({ stdin: child.stdin, stdout: child.stdout });
  child.stderr.resume();
  const exchange = Effect.runPromiseExit(
    Effect.gen(function* () {
      yield* rpc.request("initialize", { clientInfo: { name: "finisher", version: "detect" } });
      yield* rpc.notify("initialized");
      const r = yield* rpc.request("account/read", {});
      rpc.end();
      return r;
    }),
  );
  const exit = await within(child, deadline, "account/read", exchange);
  if (Exit.isFailure(exit)) {
    const e = Cause.findErrorOption(exit.cause);
    throw e._tag === "Some" ? e.value : finError("INTERNAL", "the Codex account read failed", { harness: HARNESS });
  }
  // The server exits on its stdin's end; a late one is killed with the sandbox.
  await Promise.race([child.exited.catch(() => undefined), new Promise((r) => setTimeout(r, 2000).unref())]);
  return exit.value;
}

/** The account types 0.167.0 names (`Account`); anything else is `other`. */
const ACCOUNT_TYPES: ReadonlySet<string> = new Set(["chatgpt", "apiKey", "amazonBedrock", "gcp"]);

const unsupported = (authMethod: string) =>
  finError(
    "PROVIDER_AUTH",
    "Codex is signed in with an account type Finisher does not support (only a ChatGPT plan or an OpenAI API key)",
    { harness: HARNESS, reason: "unsupportedAccount", authMethod },
    "sign it in again with the commands `finisherd provider signin codex` prints",
  );

const noLabel = () =>
  finError(
    "PROVIDER_ACCOUNT_CHANGED",
    "Codex is signed in with a ChatGPT account that names no e-mail, so Finisher cannot tell it apart from another",
    { harness: HARNESS, reason: "noAccountLabel" },
    "sign it in again with the commands `finisherd provider signin codex` prints",
  );

/** The unidentified-account warning of an API-key sign-in (Owner Q7(a)). */
const UNIDENTIFIED = {
  code: "accountUnidentified",
  message: "Codex is signed in with an API key, which names no account: Finisher records the method only, so a swap to another key is not seen",
  details: { harness: HARNESS, authMethod: "apiKey" },
  fix: "sign in with a ChatGPT account to have account changes noticed",
} as const;

/**
 * What the account read means; the e-mail goes into the keyed hash and no further. A ChatGPT
 * account without one is never identified (`noAccountLabel`, no hash: fail closed).
 */
export function accountAnswer(serverData: string, a: Account | null | undefined): Omit<CodexDetection, "path" | "version" | "pinned"> {
  if (a === null || a === undefined) return { signedIn: false };
  const type = String((a as { type?: unknown }).type);
  if (type === "chatgpt") {
    const c = a as Extract<Account, { type: "chatgpt" }>;
    const planType = typeof c.planType === "string" && /^[a-z0-9_]{1,40}$/.test(c.planType) ? c.planType : "other";
    const base = { signedIn: true, authMethod: "chatgpt", planType } as const;
    if (typeof c.email !== "string" || c.email === "") return { ...base, problem: noLabel() };
    try {
      const status: AuthStatus = { signedIn: true, authMethod: "chatgpt", label: c.email };
      return { ...base, accountHash: accountsOf(serverData, HARNESS).hashOf(status, accountKey(serverData)) };
    } catch (e) {
      return { ...base, problem: e as FinError };
    }
  }
  if (type === "apiKey") {
    const base = { signedIn: true, authMethod: "apiKey", warnings: [UNIDENTIFIED] } as const;
    try {
      return { ...base, accountHash: accountsOf(serverData, HARNESS).hashOf({ signedIn: true, authMethod: "apiKey" }, accountKey(serverData)) };
    } catch (e) {
      return { ...base, problem: e as FinError };
    }
  }
  const authMethod = ACCOUNT_TYPES.has(type) ? type : "other";
  return { signedIn: true, authMethod, problem: unsupported(authMethod) };
}

// Detection runs on every `agent.providers` call, so its answers are kept: the version while the
// binary is the same file (realpath, mtime, size), the account for `AUTH_TTL_MS`; concurrent
// callers share one run and return the host it checked, never their own (review of 3bd3cfb15).
type Answer = Omit<CodexDetection, "path" | "pinned">;
let generation = 0;
const versions = new Map<string, string>();
const accounts = new Map<string, { at: number; answer: Omit<Answer, "version"> }>();
const flights = new Map<string, Promise<Exit.Exit<{ readonly answer: Answer; readonly host: CodexHost }, FinError>>>();

/**
 * Forgets what detection has kept: tests, and `agent.providers {fresh: true}` (#474, `rpc.ts`),
 * which asks the CLIs again. Nothing else needs it: `agents.codex` is read at each call and not
 * part of the cache, and a sign-in or out is a person's command in another process
 * (`provider signin|signout codex` only prints it), seen within `AUTH_TTL_MS`.
 */
export function invalidateCodexDetection(): void {
  generation++;
  invalidateCliSearch();
  // The trust check's membership answers too: a fresh detection sees a group or admin change at once.
  forgetChangeableAnswers();
  invalidateSchemaCache();
  versions.clear();
  accounts.clear();
  flights.clear();
}

/** Whether detection keeps anything (version, schema, account) of the file `real` with `identity` (tests). */
export function codexDetectionKept(real: string, identity: CliIdentity | undefined): boolean {
  const key = identityKey(real, identity);
  return key !== undefined && (versions.has(key) || schemaKnown(key) || [...accounts.keys()].some((k) => k.endsWith(`\0${key}`)));
}

function probe(deps: CodexDetectDeps, real: string, identity: CliIdentity | undefined, pinned: string, home: string, hostVersion: (version: string) => void): Effect.Effect<Answer, FinError> {
  const ms = deps.timeoutMs ?? DETECT_TIMEOUT_MS;
  const deadline: Deadline = { ms, after: deps.after ?? systemTimer };
  const now = deps.now ?? Date.now;
  const key = identityKey(real, identity);
  // Per home too (review of e1c555581): another home is another account.
  const accountKeyOf = key === undefined ? undefined : `${deps.sandbox.serverData}\0${home}\0${key}`;
  // The file the search checked (reviews of f8ae69812, ec8451e37): still the same as each spawn's
  // last step before the exec, after the schema is read and before anything is kept; else
  // everything of it is forgotten and detection refuses `binaryChanged`.
  const checkNow = (): void => {
    try {
      checkProbed(CODEX_SPEC, real, identity);
    } catch (e) {
      if (key !== undefined) {
        versions.delete(key);
        forgetSchema(key);
      }
      if (accountKeyOf !== undefined) accounts.delete(accountKeyOf);
      throw e;
    }
  };
  const unchanged = Effect.try({ try: checkNow, catch: (e) => e as FinError });
  // `account/read` runs on the user's own Codex home (`cliHome`, 7D Task 19), `--version` not; both read the install (`install.ts`).
  const os = deps.platform ?? deps.sandbox.platform ?? process.platform;
  const extraRead = codexInstallRead(real, os);
  const spawn = (box: SessionSandbox, args: readonly string[], cliHome = false) =>
    box.spawn([real, ...args], { cwd: box.workspace, stdio: "pipe", extraRead, beforeExec: checkNow, ...(cliHome ? { cliHome: true as const, env: APP_SERVER_ENV } : {}) }).pipe(Effect.mapError((e) => binaryDeniedRefusal(e, real, real, os)));
  return Effect.scoped(
    Effect.gen(function* () {
      const gen = generation;
      const kept = key === undefined ? undefined : versions.get(key);
      let version = kept;
      const hit = accountKeyOf === undefined ? undefined : accounts.get(accountKeyOf);
      let answer = hit !== undefined && now() - hit.at < AUTH_TTL_MS ? hit.answer : undefined;
      // Only the callers of the run that asked see the answer fresh; the cache's copy is not.
      let fresh = false;
      let box: SessionSandbox | undefined;
      const opened = Effect.suspend(() => (box !== undefined ? Effect.succeed(box) : openHostSandbox("detect", HARNESS, deps.sandbox).pipe(Effect.tap((b) => Effect.sync(() => (box = b))))));
      if (version === undefined) {
        const child = yield* spawn(yield* opened, ["--version"]);
        const out = yield* Effect.tryPromise({ try: () => runVersion(child, deadline), catch: (e) => e as FinError });
        version = yield* sync(() => parseCodexVersion(out));
      }
      // The protocol against the pin's (`drift.ts`): a refusal before anything else runs.
      // Its own schema runs in this run's sandbox, opened here (in this scope) when it is not kept.
      const ownBox = deps.schema === undefined && !schemaKnown(key) ? yield* opened : undefined;
      const own = (b: SessionSandbox) =>
        Effect.runPromise(
          Effect.gen(function* () {
            const made = yield* sync(() => schemaDir(b.workspace));
            const child = yield* spawn(b, schemaArgs(made.dir));
            return yield* Effect.promise(() => runSchema(child, made, ms, deadline.after));
          }),
        );
      const schema = yield* Effect.promise(() => schemaFor(key, () => (deps.schema !== undefined ? deps.schema(real) : ownBox !== undefined ? own(ownBox) : Promise.resolve(undefined))));
      // A schema of another file is no verdict on this one.
      yield* unchanged;
      const verdict = yield* sync(() => codexSchemaVerdict(referenceSchema(pinned), schema, version, pinned));
      if ("problem" in verdict) return yield* Effect.fail(verdict.problem);
      yield* sync(() => hostVersion(version));
      const added = verdict.added;
      if (answer === undefined) {
        const readAt = Date.now();
        const read = yield* Effect.result(
          sync(() => appServerArgs(DETECT_CONFIG, disabledFeatures(pinnedFeatures(pinned, os), { ...DETECT_FEATURES, os }))).pipe(
            Effect.flatMap((argv) => Effect.flatMap(opened, (b) => spawn(b, argv, true))),
            Effect.flatMap((child) => Effect.tryPromise({ try: () => readAccount(child, deadline), catch: (e) => e as FinError })),
            Effect.flatMap((r) => sync(() => accountAnswer(deps.sandbox.serverData, r.account))),
          ),
        );
        const got = read._tag === "Failure" ? { signedIn: null, problem: read.failure } : read.success;
        // A spawn refused as another file refuses detection, never an answer.
        if (read._tag === "Failure" && (read.failure.details as { reason?: unknown } | null)?.reason === "binaryChanged") return yield* Effect.fail(read.failure);
        answer = { ...got, readAt };
        fresh = true;
      }
      // Kept only while the file is still the one checked (review of f8ae69812).
      yield* unchanged;
      if (key !== undefined && gen === generation && kept === undefined) versions.set(key, version);
      if (fresh && accountKeyOf !== undefined && gen === generation) accounts.set(accountKeyOf, { at: now(), answer: answer! });
      const drift = added.length > 0;
      // A Codex whose protocol adds to the pin's is trusted only as far as its handshake decodes (module docs).
      // A sign-in Finisher refuses (an unsupported account, one naming no e-mail) is an answer, not drift.
      const failed = answer!.signedIn === null && answer!.problem !== undefined ? answer!.problem : undefined;
      // Reported as the pin's failed read is (review of e1c555581): an answer with `signedIn: null`
      // and the problem, which refuses every session (`detectionRefusal`); an additive one's is drift.
      const read = drift && failed !== undefined ? { ...answer!, problem: codexDrifted(version, pinned, failed) } : answer!;
      return { version, ...read, ...(drift ? { untested: true as const, added } : {}), ...(fresh ? { fresh } : {}) };
    }),
  );
}

/**
 * Finds the user's Codex, reads its version (drift against the pin, module docs) and whether it is signed in. Runs it in a host sandbox (twice at most; answers are
 * reused); reads nothing under `providers/`.
 */
export function detectCodex(deps: CodexDetectDeps): Effect.Effect<CodexDetection, FinError> {
  return Effect.gen(function* () {
    const pin = deps.pin ?? defaultPinDeps();
    const settings = (deps.settings ?? (() => codexSettings(deps.sandbox.serverData)))();
    // The file the search checked, and its identity then (review of e1c555581): never resolved afresh.
    const { path, real, identity } = yield* Effect.tryPromise({ try: () => findCodex(deps, settings, pin), catch: (e) => e as FinError });
    // Unreadable here: nothing is kept, and the probe refuses it (`binaryChanged`).
    const key = identityKey(real, identity);
    const home = yield* Effect.tryPromise({ try: () => cliHomeKey(HARNESS, deps.sandbox.serverData, deps.platform ?? deps.sandbox.platform ?? process.platform, deps.sandbox.parent ?? process.env), catch: (e) => toFinError(e) });
    const host = yield* sync(() => checkCodeModeHost(real, { platform: deps.platform ?? deps.sandbox.platform ?? process.platform, ...(home === "" ? {} : { codexHome: home }), ...(deps.isFile === undefined ? {} : { isFile: deps.isFile }), ...(deps.trust === undefined ? {} : { trust: deps.trust }), dev: devCodexBinary(pin) !== undefined }));
    const flightKey = key === undefined ? undefined : `${deps.sandbox.serverData}\0${home}\0${key}`;
    let flight = flightKey === undefined ? undefined : flights.get(flightKey);
    if (flight === undefined) {
      const started = Effect.runPromiseExit(probe(deps, real, identity, pin.version, home, (v) => checkCodeModeHostVersion(host, v)).pipe(Effect.map((answer) => ({ answer, host }))));
      flight = started;
      if (flightKey !== undefined) {
        flights.set(flightKey, started);
        void started.finally(() => {
          if (flights.get(flightKey) === started) flights.delete(flightKey);
        });
      }
    }
    const r = yield* Effect.promise(() => flight);
    const { answer: d, host: checked } = yield* r;
    return { path, real, ...(identity === undefined ? {} : { identity }), host: checked, pinned: pin.version, ...d } satisfies CodexDetection;
  });
}

/** The user's Codex (module docs): `FIN_CODEX_BIN` in a test-hooks build, else the search. */
export function findCodex(deps: Omit<CodexDetectDeps, "sandbox"> & { sandbox?: Pick<SessionSandboxDeps, "platform"> }, settings: CodexSettings, pin: PinDeps = deps.pin ?? defaultPinDeps()): Promise<Located> {
  try {
    const dev = devCodexBinary(pin);
    if (dev !== undefined) {
      const real = realpathSync(dev);
      const identity = cliIdentity(real);
      return Promise.resolve({ path: dev, real, ...(identity === undefined ? {} : { identity }) });
    }
  } catch (e) {
    return Promise.reject(e);
  }
  const platform = deps.platform ?? deps.sandbox?.platform ?? process.platform;
  return locateCodex({
    setting: settings.path,
    ownPath: deps.pathEnv ?? process.env.PATH ?? process.env.Path,
    platform,
    ...(deps.isFile === undefined ? {} : { isFile: deps.isFile }),
    ...(deps.trust === undefined ? {} : { trust: deps.trust }),
    ...(deps.search === undefined ? {} : { search: deps.search }),
  });
}

/**
 * Codex's line in `agent.providers`: what detection found, the pin, whether it is signed in and
 * how (one word), the plan type, the account's keyed hash and whether sessions may start on it.
 * Never a label or token. Off (`agents.codex.enabled: false`; on by default, owner 2026-11-16):
 * the binary is looked for but not run. Each fresh answer is recorded (`cli/account.ts`; a cached one is not): an account
 * other than the recorded one, unconfirmed, is the problem `PROVIDER_ACCOUNT_CHANGED`.
 */
export function codexProviderInfo(deps: CodexDetectDeps): Effect.Effect<ProviderInfo> {
  return Effect.suspend(() => {
    const settings = (deps.settings ?? (() => codexSettings(deps.sandbox.serverData)))();
    const base = { harness: HARNESS, capabilities: CODEX_CAPABILITIES, enabled: settings.enabled } as const;
    if (!settings.enabled) {
      return Effect.promise(() =>
        findCodex(deps, settings).then(
          () => true,
          () => false,
        ),
      ).pipe(
        Effect.map(
          (found): ProviderInfo => ({
            ...base,
            detected: found,
            problem: { code: "PROVIDER_UNAVAILABLE", message: "Codex is off on this server", fix: "set agents.codex.enabled to true in settings.json" },
          }),
        ),
      );
    }
    return detectCodex({ ...deps, settings: () => settings }).pipe(
      Effect.map((d): ProviderInfo => {
        let problem = d.problem;
        let waiting: string | undefined;
        try {
          const record = accountsOf(deps.sandbox.serverData, HARNESS);
          // Recorded once, from the run that asked (a cached answer is not news), as of when it
          // asked: an answer older than the record changes nothing (`CliAccounts.record`).
          const seen =
            d.accountHash === undefined || d.problem?.code === "PROVIDER_AUTH" || d.fresh !== true ? undefined : record.record(d.accountHash, d.authMethod, d.readAt === undefined ? {} : { readAt: d.readAt });
          waiting = seen?.changed === true ? seen.hash : record.pending();
          // An unsupported account is the more specific refusal: it stays.
          if (waiting !== undefined && d.problem?.code !== "PROVIDER_AUTH") problem = accountChanged(waiting, HARNESS);
        } catch (e) {
          problem = e as FinError;
        }
        // A waiting change is the account shown: the one `provider account confirm` takes.
        const accountHash = waiting ?? d.accountHash;
        return {
          ...base,
          detected: true,
          path: d.real ?? d.path,
          version: d.version,
          // A newer Codex whose handshake failed is detected but not supported (module docs).
          supported: d.problem?.code !== "PROVIDER_VERSION",
          signedIn: d.signedIn,
          ...(d.authMethod === undefined ? {} : { authMethod: d.authMethod }),
          ...(d.planType === undefined ? {} : { planType: d.planType }),
          ...(accountHash === undefined ? {} : { accountHash }),
          ...(d.warnings === undefined && d.untested !== true ? {} : { warnings: [...(d.warnings ?? []), ...(d.untested === true ? [untestedWarning(d.version, d.pinned, d.added)] : [])] }),
          ...(problem === undefined ? {} : { problem: problemOf(problem) }),
        };
      }),
      // The server-wide overlap (review 7D codexo-13): a CLI-home inventory source in any session's
      // writable area is the user's layout, so the line says so with the fix, for every session alike.
      Effect.flatMap((info) =>
        info.problem !== undefined
          ? Effect.succeed(info)
          : Effect.promise(() => homeOverlapProblem("codex", deps.sandbox.serverData, deps.sandbox.platform ?? process.platform, deps.sandbox.parent ?? process.env, deps.sandbox.projectDirs?.() ?? [], deps.sandbox.sessionRoots?.(), undefined, (folders) => deps.sandbox.log?.(`codex providers line: the CLI-home overlap check left out ${folders.length} folder(s) on a mount that does not answer: ${folders.join(", ")}`)).catch(() => undefined)).pipe(
              Effect.map((o): ProviderInfo => (o === undefined ? info : { ...info, problem: { code: o.code, message: o.message, ...(o.fix === undefined ? {} : { fix: o.fix }) } })),
            ),
      ),
      Effect.catch((e: FinError) => {
        const version = (e.details as { version?: unknown } | null)?.version;
        const detected = e.code === "PROVIDER_VERSION" || e.code === "PROVIDER_PROTOCOL" || codeModeHostRefusal(e);
        const account = detected && typeof version !== "string" && !codeModeHostRefusal(e) ? accountProblem(deps.sandbox.serverData, HARNESS) : undefined;
        return Effect.succeed<ProviderInfo>({
          ...base,
          detected,
          ...(typeof version === "string" ? { version, supported: false } : {}),
          problem: problemOf(account ?? e),
        });
      }),
      Effect.catchCause((c) => Effect.succeed<ProviderInfo>({ ...base, detected: false, problem: { code: "INTERNAL", message: `detection failed: ${String(c).slice(0, 200)}` } })),
    );
  });
}

// The sign-in commands -------------------------------------------------------------------------

const shQuote = (s: string) => `'${s.replaceAll("'", `'\\''`)}'`;
/** PowerShell treats `'` and U+2018 to U+201B alike as a single quote: each is doubled. */
const psQuote = (s: string) => `'${s.replace(/['‘-‛]/g, (c) => c + c)}'`;
/** Variables that make Codex use a credential or endpoint other than its own store. */
const CRED_VARS = ["OPENAI_API_KEY", "CODEX_API_KEY", "CODEX_ACCESS_TOKEN", "OPENAI_BASE_URL", "OPENAI_ORG_ID", "OPENAI_PROJECT_ID"];
const WHERE = "# It signs in the Codex home finisherd runs on: agents.codex.home, else CODEX_HOME from finisherd's or your login shell's environment, else ~/.codex (set it here the same way).";

/**
 * The commands a person runs in a terminal on the server to sign the user's Codex in (`login`,
 * and its `--device-auth` variant for a headless server) or out (`logout`): the CLI's own flow
 * into its own home (Decision 21 as amended, spec §8.6.1), with no variable, store override,
 * `umask` or directory; a sign-in made with the user's own `codex` works the same. Unix: the CLI
 * run without any of `CRED_VARS`; Windows: the PowerShell form. Lines starting with `#` are
 * comments in both shells.
 */
export function codexSigninCommands(verb: "login" | "logout", i: { path: string; platform: NodeJS.Platform; enabled?: boolean; home?: string | undefined }): string[] {
  const exe = safe(i.path);
  // A home other than the default is named on the command (review of e1c555581), quoted.
  const home = i.home === undefined ? undefined : safe(i.home);
  const off = i.enabled === false ? ["# Codex is off on this server: sessions start on it once agents.codex.enabled is true in settings.json."] : [];
  const variants = verb === "login" ? [["# Sign in with a browser (a ChatGPT account, or an API key it offers):", ""], ["# Or, on a headless server, with a device code:", " --device-auth"]] : [["", ""]];
  const lines = (run: (flag: string) => string) => variants.flatMap(([note, flag]) => [...(note === "" ? [] : [note!]), run(flag!)]);
  if (i.platform === "win32") {
    return [
      "# Run in a new PowerShell window on this server, as the account that runs finisherd (it changes that window's environment).",
      ...off,
      WHERE,
      `Remove-Item ${CRED_VARS.map((v) => `Env:${v}`).join(", ")} -ErrorAction SilentlyContinue`,
      ...(home === undefined ? [] : [`$env:CODEX_HOME = ${psQuote(home)}`]),
      ...lines((flag) => `& ${psQuote(exe)} ${verb}${flag}`),
    ];
  }
  return ["# Run in sh, bash or zsh on this server, as the account that runs finisherd.", ...off, WHERE, ...lines((flag) => `env ${CRED_VARS.map((v) => `-u ${v}`).join(" ")}${home === undefined ? "" : ` CODEX_HOME=${shQuote(home)}`} ${shQuote(exe)} ${verb}${flag}`)];
}

/**
 * `finisherd provider signin|signout codex`: the user's Codex as the server finds it, and the
 * commands for it. Runs nothing and opens nothing (the CLI's home is the CLI's); rejects `PROVIDER_UNAVAILABLE`.
 */
export async function codexSigninLines(
  serverData: string,
  verb: "login" | "logout",
  o: { platform?: NodeJS.Platform; pin?: PinDeps; settings?: CodexSettings; pathEnv?: string; isFile?: (p: string) => boolean; search?: CliSearch; path?: string; local?: true; home?: string | null } = {},
): Promise<string[]> {
  const platform = o.platform ?? process.platform;
  const settings = o.settings ?? codexSettings(serverData);
  const { settings: _, path: given, local, home: givenHome, ...find } = o;
  const path = given ?? (await findCodex({ ...find, ...(o.search === undefined ? { search: codexSearch(platform, { loginPath: () => resolveLoginPath({ platform }) }) } : {}), platform }, settings)).real;
  // The home as the server chooses it (`null`: the default; tests), read the way it reads it.
  const home = givenHome === null ? undefined : (givenHome ?? (await chosenHome(HARNESS, serverData, platform, process.env, () => resolveLoginEnv({ platform }).then((e) => e?.homes ?? {}))));
  const lines = codexSigninCommands(verb, { path, platform, enabled: settings.enabled, home });
  // Where it came from (#874): the running server's answer, or this console's own lookup.
  const note = given !== undefined ? "# This is the Codex the running finisherd uses." : local === true ? "# finisherd is not running, so this is the Codex this console finds, looking as the server does." : undefined;
  return note === undefined ? lines : [lines[0]!, note, ...lines.slice(1)];
}
