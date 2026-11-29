// The vault and the identity key (5B Task 2, Decisions 4–6).

/**
 * Which store a vault uses; `reason` says why a file store stands in for the keychain
 * (`keychainPrompt`: a macOS keychain call timed out, most likely behind a Keychain dialog, #76).
 */
export interface VaultBackend {
  kind: "keychain" | "file" | "fileWrapped";
  reason?: "keychainLocked" | "keychainAbsent" | "keychainPrompt" | "keychainError";
}

/**
 * Small named secrets (`identity`, `secrets-dek`): the OS keychain (service `finisher`,
 * account `<envId>:<name>`) or `<server-data>/secrets/<name>` (0600; AES-256-GCM with a key
 * file). Names are 1–64 lower-case letters, digits and dashes.
 */
export declare class Vault {
  private constructor();
  /**
   * `mode`: `auto` (the keychain when it answers without a prompt, else the file store, never
   * blocking), `keychain` (or `SECRET_STORE_UNAVAILABLE`) or `file`. `keyFile`: 32 random bytes
   * in base64url wrapping the file store (`SECRETS_KEY_INVALID` when unreadable).
   */
  static open(serverData: string, envId: string, mode: string, keyFile?: string): Vault;
  backend(): VaultBackend;
  /** The value, or `undefined`; `SECRETS_KEY_INVALID` when a wrapped file does not open. */
  get(name: string): Buffer | undefined;
  set(name: string, value: Buffer): void;
  delete(name: string): boolean;
}

/** The identity key: its PKCS#8 PEM (for the TLS context only, never logged), its pin, made now or not. */
export interface IdentityKey {
  pem: string;
  spki: string;
  created: boolean;
}

/**
 * The vault's `identity` (`created: false`), or `undefined` when there is none;
 * `IDENTITY_MISMATCH` when its pin is not `expectedSpki`, `SECRET_CORRUPT` when it is damaged.
 */
export declare function identityKey(vault: Vault, expectedSpki?: string): IdentityKey | undefined;
/**
 * Remembers keychain calls past their deadline (`true`, as the server starts) or no longer
 * (`false`, once it started or gave up; every remembered call is forgotten), #76. Only then is a
 * probe or a read past its deadline kept running, so asking it again takes its answer; every
 * other call keeps the plain 2 s deadline.
 */
export declare function keychainAtStart(on: boolean): void;
/**
 * Waits at most `ms` for a keychain call past its deadline that a person may be answering
 * (#76: a Keychain dialog): `answered` once one answered (opening the vault or reading the key
 * again takes its answer without a second call), `waiting` while all still wait, `idle` when
 * none is remembered as waiting (a write past its deadline, say: nothing to wait for).
 */
export declare function keychainWait(ms: number): "answered" | "waiting" | "idle";
/**
 * @internal `test-hooks` builds only: a new fake keychain in place of the OS one (`undefined`:
 * the OS one again). The first read of each name in `slow` (and the first write of each in
 * `slowWrites`) answers after `delayMs`, past `deadlineMs`; a slow read of a name in `deny`
 * answers a refused dialog; every write of a name in `refuseWrites` fails (`keychainError`);
 * `seed` maps accounts (`<envId>:<name>`) to UTF-8 values.
 */
export declare const keychainFakeForTest:
  | ((
      fake?:
        | { slow: string[]; deny?: string[]; slowWrites?: string[]; refuseWrites?: string[]; seed?: Record<string, string>; delayMs: number; deadlineMs: number }
        | undefined
        | null,
    ) => void)
  | undefined;
/** @internal `test-hooks` builds only: the fake keychain's raw calls so far (`get:<account>`, …). */
export declare const keychainFakeCallsForTest: (() => string[]) | undefined;
/** A new identity key (`created: true`), stored nowhere: the caller records its pin, then stores it. */
export declare function generateIdentityKey(): IdentityKey;
/** `base64url(SHA-256(SubjectPublicKeyInfo DER))` of a P-256 PKCS#8 PEM (43 characters). */
export declare function spkiPin(pem: string): string;

/**
 * `serverId` with why it was just renewed (5B): `otherMachine` (a copy from another machine, a
 * cloned machine), `otherInstance` (another container or VM instance, spec 4 §4.9.1),
 * `otherDirectory` (copied or moved to another place), `sharedId` (another live server was
 * found using this id) or `reset` (`fin server reset-id`); absent otherwise.
 */
export declare function serverIdentity(serverData: string): {
  id: string;
  renewed?: "otherMachine" | "otherInstance" | "otherDirectory" | "sharedId" | "reset";
};
