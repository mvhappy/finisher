// The server's vault and identity key at start (5B Decisions 4, 5, 7).
//
// - The vault opens after the control store (it is per environment): `FIN_SECRETS` picks
//   `auto` (default), `keychain` or `file`; `FIN_SECRETS_KEY_FILE` wraps the file store. In
//   `auto` a locked, absent or failing keychain falls back to the file store without a prompt,
//   and `server.status` says so (`SECRETS_FILE_STORE`). `<server-data>/secrets/` is made
//   private first (on Windows the protected owner-only DACL, checked at every start).
// - The identity key is the vault's `identity`; `control.db` `meta.identitySpki` records its
//   pin, so a key that went missing (a wiped keychain, a lost file store) is told apart from a
//   first start: then a new key is a **rotation**, every device is revoked (they pair again)
//   and it is audited `identity.rotate {reason: lost, count}`. A key whose pin differs from the
//   recorded one refuses the start (`IDENTITY_MISMATCH`: another server data's secrets).
// - On a first start (no store on record) `auto` takes the keychain when its
//   probe answers; one that then refuses a write or a read outright (`keychainError`,
//   `keychainLocked`: a Windows Credential Manager that takes no new entries, #865) is a failing
//   keychain too: what it took is removed (best effort), the pin is forgotten and the start goes
//   on in the file store, `SECRETS_FILE_STORE {reason}`. A call past its deadline
//   (`keychainPrompt`, `keychainAbsent`) still fails the start: its write may land later.
// - **The store sticks** (`meta.secretsBackend`): `auto` keeps a file store chosen before, so a
//   keychain that unlocks later never strands secrets in the files; and when the keychain that
//   holds this environment's secrets does not answer (locked, absent), the server starts
//   **without** an identity key or a usable secret box (`SECRETS_KEYCHAIN_UNAVAILABLE`), never
//   reading the missing key as lost. Asking for another store (`FIN_SECRETS`, a key file)
//   switches to it, copying nothing: a key not found there is then a rotation, and a new data
//   key leaves provider keys sealed before unreadable.
// - At start a missing key is made, recorded, then stored: a crash in between is read as a lost
//   key at the next start. A rotation or reset of a live key is staged, committed, promoted
//   (`ServerSecrets.stageIdentity`, `recoverStaged`).
// - The PEM goes only to the TLS context (Task 10); it is never logged.
import { join } from "node:path";
import type { ErrorDetails } from "@finisher/contracts";
import { generateIdentityKey, identityKey, type IdentityKey, keychainAtStart, keychainWait, spkiPin, Vault, type VaultBackend } from "@finisher/fin-node";
import { finError } from "../errors.ts";
import type { DeviceStore } from "../auth/devices.ts";
import { ensurePrivateDir } from "../config.ts";
import type { Audit } from "../control/audit.ts";
import type { ControlStore } from "../control/db.ts";
import type { SecretBox } from "./box.ts";
import { DEK_NAME, vaultBox } from "./vault-box.ts";

export const IDENTITY_SPKI_META = "identitySpki";
export const SECRETS_BACKEND_META = "secretsBackend";

export interface ServerSecrets {
  /** The vault of the current environment (`promoteEnv` replaces it). */
  vault: Vault;
  readonly backend: VaultBackend;
  /**
   * The current identity key (`rotate` replaces it, Task 5); `undefined` while the keychain that
   * holds it does not answer (then nothing that needs it, pairing or the remote listener, runs).
   */
  identity: IdentityKey | undefined;
  /** The box `FileSecretStore` seals with. */
  readonly box: SecretBox;
  /** `server.status` warnings about where secrets are kept. */
  readonly warnings: () => ReadonlyArray<Record<string, unknown>>;
  /** Why `identity` is unavailable: the vault's reason for the keychain that holds it ([`keychainMissing`]). */
  readonly missing?: string;
  /**
   * A change of key or environment is **staged, committed, promoted** (review of Task 5), so a
   * crash leaves the old state or the new one, never a server that refuses to start:
   * `stageIdentity`/`stageEnv` write the new entries under staged names (`identity-next`,
   * `secrets-dek-next`; for a reset in the new environment's vault, the same store); the
   * caller then commits `control.db` (the new pin, the new `envId`) in one transaction; then
   * `promoteIdentity`/`promoteEnv` put them in place. At every start `recoverStaged` promotes
   * staged entries whose identity pin is the recorded one and discards any others.
   */
  stageIdentity(fresh: IdentityKey): void;
  promoteIdentity(fresh: IdentityKey): void;
  /** The new environment's vault (exactly this store, or it throws), with the data key and `fresh` staged in it. */
  stageEnv(envId: string, fresh: IdentityKey): Vault;
  promoteEnv(next: Vault, fresh: IdentityKey): void;
}

export interface OpenSecretsDeps {
  readonly serverData: string;
  readonly store: ControlStore;
  readonly audit: Audit;
  readonly devices: DeviceStore;
  readonly env?: NodeJS.ProcessEnv;
}

/**
 * Opens the vault of the control store's environment (`FIN_SECRETS`, `FIN_SECRETS_KEY_FILE`);
 * `recorded` is the store used before: `auto` stays on a file store.
 */
export function openVault(serverData: string, envId: string, env: NodeJS.ProcessEnv = process.env, recorded?: string): Vault {
  ensurePrivateDir(join(serverData, "secrets"));
  const keyFile = env.FIN_SECRETS_KEY_FILE;
  return Vault.open(serverData, envId, effectiveMode(env.FIN_SECRETS ?? "auto", recorded), keyFile === undefined || keyFile === "" ? undefined : keyFile);
}

/** `FIN_SECRETS` as the vault opens with it: `auto` stays on a file store used before. */
export function effectiveMode(asked: string, recorded: string | undefined): string {
  return (asked === "auto" || asked === "") && (recorded === "file" || recorded === "fileWrapped") ? "file" : asked;
}

/**
 * The reason the server runs without its secrets: the keychain recorded as holding them did not
 * answer, so `auto` fell back to files (a store the owner asked for is a move, not this).
 */
export function keychainMissing(recorded: string | undefined, backend: VaultBackend): string | undefined {
  return recorded === "keychain" && backend.kind !== "keychain" ? backend.reason : undefined;
}

function writeMeta(store: ControlStore, key: string, value: string): void {
  store.db.prepare("INSERT INTO meta (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value").run(key, value);
}

function readMeta(store: ControlStore, key: string): string | undefined {
  const row = store.db.prepare("SELECT value FROM meta WHERE key = ?").get(key) as { value: string } | undefined;
  return row?.value;
}

export function writeIdentitySpki(store: ControlStore, spki: string): void {
  writeMeta(store, IDENTITY_SPKI_META, spki);
}

/**
 * Every live device revoked for a new identity key (`reason`: `lost` at start, `owner` for
 * `env.rotateIdentity`), audited `identity.rotate {reason, count}`. The live connections are the
 * caller's to end (none exist at start).
 */
export function revokeForRotation(deps: { devices: DeviceStore; audit: Audit }, reason: "lost" | "owner", by: { kind: string; id: string }): number {
  let count = 0;
  for (const d of deps.devices.list()) if (deps.devices.markEnded(d.id, "rotation")) count++;
  deps.devices.persist();
  deps.audit.append({ kind: "identity.rotate", principal: by, outcome: "ok", details: { reason, count } });
  return count;
}

/** Loads the identity key (Decision 5); a lost key with an identity on record is a rotation. */
export function loadIdentity(vault: Vault, deps: { store: ControlStore; audit: Audit; devices: DeviceStore }): IdentityKey {
  const recorded = readMeta(deps.store, IDENTITY_SPKI_META);
  // `IDENTITY_MISMATCH` (a start error) when the vault's key is not the recorded one.
  const existing = identityKey(vault, recorded);
  if (existing !== undefined) {
    if (recorded !== existing.spki) writeIdentitySpki(deps.store, existing.spki);
    return existing;
  }
  // Record, revoke, then store: a crash before the store is a lost key at the next start.
  const fresh = generateIdentityKey();
  writeIdentitySpki(deps.store, fresh.spki);
  if (recorded !== undefined) revokeForRotation(deps, "lost", { kind: "system", id: "finisherd" });
  vault.set("identity", Buffer.from(fresh.pem, "utf8"));
  return fresh;
}

/** Where secrets are kept, as `server.status` warns about it (never a path, never a value). */
export function secretsWarnings(backend: VaultBackend): ReadonlyArray<Record<string, unknown>> {
  if (backend.kind === "keychain") return [];
  if (backend.kind === "fileWrapped" && backend.reason === undefined) return [];
  return [
    {
      code: "SECRETS_FILE_STORE",
      details: { reason: backend.reason ?? "requested", wrapped: backend.kind === "fileWrapped" },
      message:
        backend.kind === "fileWrapped"
          ? "the server keeps its secrets in encrypted files in its data folder"
          : "the server keeps its secrets in files in its private data folder: that folder's permissions are their only protection",
      fix: fileStoreFix(backend.reason),
    },
  ];
}

export const STAGED_IDENTITY = "identity-next";
export const STAGED_DEK = "secrets-dek-next";

/**
 * At start, before the identity loads: a staged identity whose pin is the recorded one was
 * committed (a rotation or reset that crashed before promoting it): promote it, with a staged
 * data key. Anything else staged (unreadable here, another pin) never committed: discard it.
 */
export function recoverStaged(vault: Vault, recordedSpki: string | undefined): "promoted" | "discarded" | "none" {
  let unreadable = false;
  const read = (name: string): Buffer | undefined => {
    try {
      return vault.get(name);
    } catch (e) {
      // Only an entry that does not open is unreadable: sealed for another environment (a
      // reset that never committed), or damaged. Anything else (a keychain that does not
      // answer, #76: a dialog, waited on at start, a refused one, locked, absent; a file store
      // that cannot be read) is no unreadable entry: dropping it would lose a committed key.
      const code = (e as { code?: unknown } | null)?.code;
      if (code !== "SECRET_CORRUPT" && code !== "SECRETS_KEY_INVALID") throw e;
      unreadable = true;
      return undefined;
    }
  };
  const drop = (name: string) => {
    try {
      vault.delete(name);
    } catch {
      // Nothing to drop, or the store refuses: the next start tries again.
    }
  };
  const staged = read(STAGED_IDENTITY);
  const stagedDek = read(STAGED_DEK);
  let promote = false;
  if (staged !== undefined) {
    try {
      promote = spkiPin(staged.toString("utf8")) === recordedSpki;
    } catch {
      promote = false;
    }
  }
  if (promote) {
    if (stagedDek !== undefined) vault.set(DEK_NAME, stagedDek);
    vault.set("identity", staged!);
  }
  drop(STAGED_IDENTITY);
  drop(STAGED_DEK);
  return promote ? "promoted" : staged !== undefined || stagedDek !== undefined || unreadable ? "discarded" : "none";
}

/** A box that refuses while the keychain holding the data key does not answer. */
function unavailableBox(reason: string): SecretBox {
  const refuse = (): never => {
    throw finError(
      "SECRET_STORE_UNAVAILABLE",
      "the system keychain that holds this server's secrets does not answer",
      { reason },
      keychainFix(reason),
    );
  };
  return { seal: refuse, open: refuse };
}

/** What the person does when the keychain holding the secrets does not answer for `reason` (the vault's). */
export function keychainFix(reason: string | undefined): string {
  // macOS, past the deadline (#76): most likely a Keychain dialog, which may be the locked
  // keychain's password prompt (no Always Allow there), or a slow `securityd`.
  return reason === "keychainPrompt"
    ? "If a Keychain dialog is showing on this Mac, unlock or answer it; then restart the server."
    : "Unlock the system keychain, then restart the server.";
}

/**
 * The details and fix of `SECRET_STORE_UNAVAILABLE` while the identity key is unavailable
 * (`ServerSecrets.missing`: the vault's reason, #76), for every path that needs the key.
 */
export function identityUnavailable(reason: string | undefined): { details: ErrorDetails["SECRET_STORE_UNAVAILABLE"]; fix: string } {
  return { details: reason === undefined ? {} : { reason }, fix: keychainFix(reason) };
}

/**
 * `SECRETS_FILE_STORE`'s fix. The file store chosen at a first start sticks (`meta.secretsBackend`;
 * `auto` stays on it), so a restart never changes it. `FIN_SECRETS=keychain` moves nothing: it
 * starts a new, empty store in the keychain, so the identity key is new (a rotation: paired
 * devices pair again) and so is the data key (`vault-box.ts`), under which provider keys sealed
 * before no longer open (`SECRET_CORRUPT`: set them again); the old files stay on disk.
 */
function fileStoreFix(reason: string | undefined): string {
  const start =
    "start the server with FIN_SECRETS=keychain: that starts a new store in the keychain, with a new identity key (paired devices pair again) and stored provider keys to set again; the old files under secrets/ stay on disk.";
  const stays = "The secrets stay in these files when the server restarts.";
  if (reason === "keychainLocked") return `${stays} To use the system keychain instead, unlock it and ${start}`;
  if (reason === "keychainPrompt") return `${stays} To use the system keychain instead, unlock or answer any Keychain dialog showing on this Mac and ${start}`;
  return "Keep the server-data folder private to your account; give the server a secrets key file to encrypt them.";
}

/** `server.status`'s warning while the keychain recorded as holding the secrets does not answer (`reason`: the vault's). */
export function keychainWarning(reason: string): Record<string, unknown> {
  return {
    code: "SECRETS_KEYCHAIN_UNAVAILABLE",
    details: { reason },
    message: "the system keychain that holds this server's identity and secrets does not answer: paired devices, remote access and stored provider keys are unavailable",
    fix: keychainFix(reason),
  };
}

/** The vault, the identity key and the secret box of a starting server. */
export function openSecrets(deps: OpenSecretsDeps): ServerSecrets {
  const recorded = readMeta(deps.store, SECRETS_BACKEND_META);
  const vault = openVault(deps.serverData, deps.store.envId, deps.env, recorded);
  const backend = vault.backend();
  const reason = keychainMissing(recorded, backend);
  if (reason !== undefined) {
    // The keychain holds this environment's secrets and does not answer: never a rotation.
    const warning = keychainWarning(reason);
    const refuse = (): never => {
      throw finError("SECRET_STORE_UNAVAILABLE", "the server's secrets are not available now", { reason }, keychainFix(reason));
    };
    return {
      vault,
      backend,
      identity: undefined,
      box: unavailableBox(reason),
      warnings: () => [warning],
      missing: reason,
      stageIdentity: refuse,
      promoteIdentity: refuse,
      stageEnv: refuse,
      promoteEnv: refuse,
    };
  }
  const env = deps.env ?? process.env;
  // Every completed open records its store, so none on record means no server ever ran on this
  // data (a pin without one was left by a start that failed before, #865).
  const asked = env.FIN_SECRETS ?? "auto";
  const firstStart = recorded === undefined && backend.kind === "keychain" && (asked === "auto" || asked === "");
  // Such a pin was never served: forgotten, a key it names is found and pinned again, and a
  // missing one is a first key, not a rotation.
  const forgetPin = () => deps.store.db.prepare("DELETE FROM meta WHERE key = ?").run(IDENTITY_SPKI_META);
  if (firstStart) forgetPin();
  let opened: Opened;
  try {
    opened = openReady(vault, backend, recorded, deps);
  } catch (e) {
    const why = firstStart ? refusedReason(e) : undefined;
    if (why === undefined) throw e;
    for (const name of ["identity", DEK_NAME]) {
      try {
        vault.delete(name);
      } catch (d) {
        // The entry stays, under this environment's account only; a later FIN_SECRETS=keychain
        // would read it (IDENTITY_MISMATCH), so say which one.
        process.stderr.write(`finisherd: warning: cannot remove any keychain entry ${deps.store.envId}:${name} (service finisher): ${String(d)}\n`);
      }
    }
    forgetPin();
    const files = openVault(deps.serverData, deps.store.envId, { ...env, FIN_SECRETS: "file" });
    opened = openReady(files, { kind: files.backend().kind, reason: why }, recorded, deps);
  }
  return readySecrets(opened, deps);
}

/** A vault ready to serve: its identity loaded, its box made, its store on record. */
interface Opened {
  readonly vault: Vault;
  readonly backend: VaultBackend;
  readonly identity: IdentityKey;
  readonly box: SecretBox;
}

function openReady(vault: Vault, backend: VaultBackend, recorded: string | undefined, deps: OpenSecretsDeps): Opened {
  recoverStaged(vault, readMeta(deps.store, IDENTITY_SPKI_META));
  const identity = loadIdentity(vault, deps);
  const box = vaultBox(vault);
  // Recorded last: a start that fails before here stays a first start (#865).
  if (recorded !== backend.kind) writeMeta(deps.store, SECRETS_BACKEND_META, backend.kind);
  return { vault, backend, identity, box };
}

/** The reason of a keychain that refused a call outright (#865); `undefined` for a deadline or any other error. */
function refusedReason(e: unknown): VaultBackend["reason"] {
  const reason = unavailableReason(e);
  return reason === "keychainError" || reason === "keychainLocked" ? reason : undefined;
}

function readySecrets({ vault, backend, identity, box }: Opened, deps: OpenSecretsDeps): ServerSecrets {
  const pem = (k: IdentityKey) => Buffer.from(k.pem, "utf8");
  const secrets: ServerSecrets = {
    vault,
    backend,
    identity,
    box,
    warnings: () => secretsWarnings(backend),
    stageIdentity: (fresh) => secrets.vault.set(STAGED_IDENTITY, pem(fresh)),
    promoteIdentity: (fresh) => {
      secrets.vault.set("identity", pem(fresh));
      secrets.vault.delete(STAGED_IDENTITY);
      secrets.identity = { ...fresh, created: false };
    },
    stageEnv: (envId, fresh) => {
      // Exactly this store: `keychain` insists on it, a file store stays one.
      const mode = backend.kind === "keychain" ? "keychain" : "file";
      const next = openVault(deps.serverData, envId, { ...(deps.env ?? process.env), FIN_SECRETS: mode });
      if (next.backend().kind !== backend.kind) {
        throw finError("SECRET_STORE_UNAVAILABLE", "the server's secret store changed since it started", {}, "Restart the server, then reset the environment again.");
      }
      const dek = secrets.vault.get(DEK_NAME);
      if (dek !== undefined) next.set(STAGED_DEK, dek);
      next.set(STAGED_IDENTITY, pem(fresh));
      return next;
    },
    promoteEnv: (next, fresh) => {
      const old = secrets.vault;
      const dek = next.get(STAGED_DEK);
      if (dek !== undefined) next.set(DEK_NAME, dek);
      next.set("identity", pem(fresh));
      next.delete(STAGED_DEK);
      next.delete(STAGED_IDENTITY);
      // A keychain keeps entries per environment: the old ones go (best effort; a file store
      // keeps one file per name, rewritten above).
      if (backend.kind === "keychain") {
        for (const name of ["identity", DEK_NAME]) {
          try {
            old.delete(name);
          } catch (e) {
            process.stderr.write(`finisherd: warning: cannot remove an old keychain entry: ${String(e)}\n`);
          }
        }
      }
      secrets.vault = next;
      secrets.identity = { ...fresh, created: false };
    },
  };
  return secrets;
}

/** How long a start waits on a Keychain dialog (#76) before it gives up as before. */
export const KEYCHAIN_WAIT_MS = 10 * 60_000;
/** How often the start says it is still waiting. */
export const KEYCHAIN_NOTE_MS = 30_000;
/** One slice of the wait: the start yields to the event loop between slices, so a signal stops it. */
const KEYCHAIN_SLICE_MS = 250;

/** What a start's wait on the keychain uses (tests inject them). */
export interface KeychainWaitIo {
  /** Remembers keychain calls past their deadline while the start runs (fin-node `keychainAtStart`). */
  readonly remember: (on: boolean) => void;
  /**
   * Waits at most `ms` for a keychain call a person may be answering (fin-node `keychainWait`):
   * `answered`, `waiting`, or `idle` when none waits (nothing to wait for).
   */
  readonly wait: (ms: number) => "answered" | "waiting" | "idle";
  readonly write: (line: string) => void;
  readonly now: () => number;
  /** Lets the event loop run (signals, timers) between slices. */
  readonly yieldNow: () => Promise<void>;
}

const defaultWaitIo: KeychainWaitIo = {
  remember: (on) => keychainAtStart(on),
  wait: (ms) => keychainWait(ms),
  write: (line) => void process.stderr.write(line),
  now: () => Date.now(),
  yieldNow: () => new Promise((resolve) => setImmediate(resolve)),
};

/** The reason a keychain call at start failed with, when it is `SECRET_STORE_UNAVAILABLE`. */
function unavailableReason(e: unknown): string | undefined {
  const err = e as { code?: unknown; details?: { reason?: unknown } } | null;
  return err?.code === "SECRET_STORE_UNAVAILABLE" && typeof err.details?.reason === "string" ? err.details.reason : undefined;
}

/**
 * [`openSecrets`] at a server's start, waiting on a Keychain dialog (#76): a keychain probe or
 * read past its 2 s deadline on macOS (`keychainPrompt`) is most likely a dialog, which answers
 * only the request that raised it (an "Always Allow" given after the process exited does not
 * stick). So instead of exiting, the start prints the hint and keeps waiting on that same call
 * (fin-node remembers calls during the start, `keychainAtStart`: it keeps the call running, so
 * no second call, no second dialog), saying so at most every 30 s, then opens again, taking its
 * answer: allowed, the start continues (the hint again if the next call prompts too); refused,
 * it fails as any keychain error does. A `keychainPrompt` with no call waiting (a write past its
 * deadline: writes are never remembered) fails at once as before: writing again could store a
 * second identity key behind the first. It gives up after [`KEYCHAIN_WAIT_MS`] (10 min) as before
 * (a session that cannot show a dialog, SSH or a LaunchDaemon, must not hang for good), and
 * `signal` (SIGINT/SIGTERM interrupting the start) stops the wait at once. Elsewhere a deadline
 * is `keychainAbsent` and nothing waits.
 */
export async function openSecretsAtStart(
  deps: OpenSecretsDeps,
  signal?: AbortSignal,
  io: KeychainWaitIo = defaultWaitIo,
  open: (deps: OpenSecretsDeps) => ServerSecrets = openSecrets,
): Promise<ServerSecrets> {
  io.remember(true);
  try {
    return await waitingOpen(deps, signal, io, open);
  } finally {
    // An interrupted start stops remembering here, once the loop sees the abort (at most one
    // 250 ms slice after the signal).
    io.remember(false);
  }
}

async function waitingOpen(
  deps: OpenSecretsDeps,
  signal: AbortSignal | undefined,
  io: KeychainWaitIo,
  open: (deps: OpenSecretsDeps) => ServerSecrets,
): Promise<ServerSecrets> {
  const started = io.now();
  let hinted = false;
  let noted = started;
  for (;;) {
    // Past the cap, the start ends as it did before the wait: `auto` without its secrets, else
    // the error.
    let giveUp: () => ServerSecrets;
    try {
      const secrets = open(deps);
      // `auto` on a keychain that holds the secrets: past the deadline it starts without them.
      if (secrets.missing !== "keychainPrompt") return secrets;
      giveUp = () => secrets;
    } catch (e) {
      if (unavailableReason(e) !== "keychainPrompt") throw e;
      giveUp = () => {
        throw e;
      };
    }
    if (io.now() - started >= KEYCHAIN_WAIT_MS) return giveUp();
    // Nothing a person could answer (a write past its deadline): fail as before the wait.
    const first = io.wait(0);
    if (first === "idle") return giveUp();
    if (first === "answered") {
      hinted = false;
      continue;
    }
    if (!hinted) {
      hinted = true;
      io.write(
        'finisherd: SECRET_STORE_UNAVAILABLE: the system keychain cannot be used now {"reason":"keychainPrompt"}\n' +
          "finisherd: If a Keychain dialog is showing on this Mac, unlock or answer it (an access dialog's Always Allow lets the server in from now on); the server continues once it is answered. Ctrl+C stops it.\n",
      );
    }
    for (;;) {
      const waited = io.wait(KEYCHAIN_SLICE_MS);
      if (waited === "idle") return giveUp();
      if (waited === "answered") {
        // A call answered: should the next open prompt again, it is another dialog (another
        // item), so the hint is printed again.
        hinted = false;
        break;
      }
      await io.yieldNow();
      if (signal?.aborted) throw signal.reason ?? new Error("interrupted");
      const now = io.now();
      if (now - started >= KEYCHAIN_WAIT_MS) break;
      if (now - noted >= KEYCHAIN_NOTE_MS) {
        noted = now;
        io.write(`finisherd: still waiting for the Keychain dialog (${Math.round((now - started) / 1000)} s)…\n`);
      }
    }
    if (signal?.aborted) throw signal.reason ?? new Error("interrupted");
  }
}
