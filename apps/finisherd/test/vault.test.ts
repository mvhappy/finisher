// 5B Task 2: the vault through fin-node (file and wrapped file stores), the identity key and
// its pin in `control.db`, a lost key as a rotation, a foreign key refusing the start, the
// vault box sealing 7A's secrets, and `server.status` saying where secrets are kept.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkPrivateDir, generateIdentityKey, keychainAtStart, keychainFakeCallsForTest, keychainFakeForTest, keychainWait, spkiPin, Vault } from "@finisher/fin-node";
import { ServerStatusSuccess } from "@finisher/contracts";
import { Effect, Exit, Fiber, Schema } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { manualClock } from "../src/agent/clock.ts";
import { warningLine } from "../src/console/commands/status.ts";
import { serverStatus } from "../src/server-admin.ts";
import { DeviceStore } from "../src/auth/devices.ts";
import { Audit } from "../src/control/audit.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { serve, StderrLogger } from "../src/server.ts";
import { identityBox } from "../src/secrets/box.ts";
import { FileSecretStore } from "../src/secrets/store.ts";
import { DEK_NAME, vaultBox } from "../src/secrets/vault-box.ts";
import { Environment, type EnvironmentDeps } from "../src/env/descriptor.ts";
import {
  effectiveMode, IDENTITY_SPKI_META, identityUnavailable, KEYCHAIN_WAIT_MS, keychainMissing, keychainWarning, type KeychainWaitIo, loadIdentity,
  openSecrets, openSecretsAtStart, openVault, type OpenSecretsDeps, SECRETS_BACKEND_META, type ServerSecrets, secretsWarnings, writeIdentitySpki,
} from "../src/secrets/vault.ts";
import { connectProved, ok, type ServerInfo } from "./support/ndjson-client.ts";

const ENV = "01envenvenvenvenvenvenvenv";
const KEY = "sk-or-v1-0123456789abcdef0123456789abcdef";
const unix = process.platform !== "win32";
let tmp: string;
let serverData: string;
let store: ControlStore | undefined;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-vault-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  await store?.close();
  store = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

const codeOf = (f: () => unknown): string | undefined => {
  try {
    f();
  } catch (e) {
    return (e as { code?: string }).code ?? String(e);
  }
  return undefined;
};

const keyFile = (bytes = randomBytes(32)) => {
  const p = join(tmp, `key-${bytes.toString("hex").slice(0, 6)}`);
  writeFileSync(p, `${bytes.toString("base64url")}\n`, { mode: 0o600 });
  return p;
};

const fileEnv = { FIN_SECRETS: "file" };

describe("Vault (fin-node)", () => {
  test("file_store_is_private", () => {
    const vault = openVault(serverData, ENV, fileEnv);
    expect(vault.backend()).toEqual({ kind: "file" });
    vault.set("identity", Buffer.from("v"));
    expect(vault.get("identity")?.toString()).toBe("v");
    expect(vault.get("absent")).toBeUndefined();
    const dir = join(serverData, "secrets");
    if (unix) {
      expect(statSync(dir).mode & 0o777).toBe(0o700);
      expect(statSync(join(dir, "identity")).mode & 0o777).toBe(0o600);
    }
    // Windows: the directory's DACL (fin-node `checkPrivateDir`; `{ok: true}` elsewhere).
    expect(checkPrivateDir(dir).ok).toBe(true);
    expect(vault.delete("identity")).toBe(true);
    expect(codeOf(() => vault.set("../escape", Buffer.from("x")))).toBe("INVALID_REQUEST");
  });

  test("wrapped_file_store_round_trips", () => {
    const k = keyFile();
    const vault = openVault(serverData, ENV, { FIN_SECRETS: "file", FIN_SECRETS_KEY_FILE: k });
    expect(vault.backend()).toEqual({ kind: "fileWrapped" });
    vault.set("identity", Buffer.from("a private value"));
    expect(readFileSync(join(serverData, "secrets", "identity")).includes(Buffer.from("a private value"))).toBe(false);
    expect(openVault(serverData, ENV, { FIN_SECRETS_KEY_FILE: k }).get("identity")?.toString()).toBe("a private value");
  });

  test("wrapped_file_with_wrong_key_is_secrets_key_invalid", () => {
    openVault(serverData, ENV, { FIN_SECRETS_KEY_FILE: keyFile() }).set("identity", Buffer.from("v"));
    const wrong = openVault(serverData, ENV, { FIN_SECRETS_KEY_FILE: keyFile() });
    expect(codeOf(() => wrong.get("identity"))).toBe("SECRETS_KEY_INVALID");
    const bad = join(tmp, "short-key");
    writeFileSync(bad, randomBytes(8).toString("base64url"));
    expect(codeOf(() => openVault(serverData, ENV, { FIN_SECRETS_KEY_FILE: bad }))).toBe("SECRETS_KEY_INVALID");
    expect(codeOf(() => Vault.open(serverData, ENV, "sometimes"))).toBe("INVALID_REQUEST");
  });
});

describe("the identity key", () => {
  const open = () => {
    const clock = manualClock();
    store = openControlStore(serverData, { serverId: "sid-1", checkpoint: false, clock: clock.now });
    const audit = new Audit(store, clock.now);
    return { store, audit, devices: new DeviceStore(store, audit, clock.now) };
  };
  const meta = () => (store!.db.prepare("SELECT value FROM meta WHERE key = ?").get(IDENTITY_SPKI_META) as { value: string } | undefined)?.value;
  const jwk = { kty: "EC" as const, crv: "P-256" as const, x: "x", y: "y" };

  test("identity_key_persists", async () => {
    const deps = open();
    const vault = openVault(serverData, deps.store.envId, fileEnv);
    const first = loadIdentity(vault, deps);
    expect(first.created).toBe(true);
    expect(first.spki).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(spkiPin(first.pem)).toBe(first.spki);
    expect(meta()).toBe(first.spki);
    const again = loadIdentity(openVault(serverData, deps.store.envId, fileEnv), deps);
    expect(again).toEqual({ ...first, created: false });
  });

  test("identity_spki_mismatch_refuses_start", async () => {
    const deps = open();
    loadIdentity(openVault(serverData, deps.store.envId, fileEnv), deps);
    // Another server data's secrets: the vault holds a key whose pin is not the recorded one.
    store!.db.prepare("UPDATE meta SET value = ? WHERE key = ?").run("A".repeat(43), IDENTITY_SPKI_META);
    expect(codeOf(() => loadIdentity(openVault(serverData, deps.store.envId, fileEnv), deps))).toBe("IDENTITY_MISMATCH");
    // And the server refuses to start with it.
    await store!.close();
    store = undefined;
    const exit = await Effect.runPromiseExit(serve({ serverData }).pipe(Effect.provide(StderrLogger)));
    expect(Exit.isFailure(exit)).toBe(true);
    expect(JSON.stringify(exit)).toContain("IDENTITY_MISMATCH");
    expect(JSON.stringify(exit)).not.toContain("PRIVATE KEY");
  });

  test("lost_identity_with_devices_is_rotation", () => {
    const deps = open();
    const first = loadIdentity(openVault(serverData, deps.store.envId, fileEnv), deps);
    const a = deps.devices.add({ name: "Tablet", platform: "ios", jwk: { ...jwk, x: "a" }, jkt: "jkt-a", approvedBy: "console:console" });
    deps.devices.add({ name: "Laptop", platform: "macos", jwk: { ...jwk, x: "b" }, jkt: "jkt-b", approvedBy: "console:console" });
    // The file store is lost (a wiped keychain is the same): a new key at the next start.
    rmSync(join(serverData, "secrets"), { recursive: true });
    const next = loadIdentity(openVault(serverData, deps.store.envId, fileEnv), deps);
    expect(next.created).toBe(true);
    expect(next.spki).not.toBe(first.spki);
    expect(meta()).toBe(next.spki);
    expect(deps.devices.list()).toEqual([]);
    expect(deps.devices.list(true).find((d) => d.id === a.id)?.revokedAt).toBeDefined();
    const row = store!.db.prepare("SELECT revokedReason FROM devices WHERE id = ?").get(a.id) as { revokedReason: string };
    expect(row.revokedReason).toBe("rotation");
    const audit = store!.db.prepare("SELECT details FROM audit WHERE kind = 'identity.rotate'").all() as Array<{ details: string }>;
    expect(audit.map((r) => JSON.parse(r.details))).toEqual([{ reason: "lost", count: 2 }]);
  });

  test("the store sticks: auto keeps a file store; a silent keychain is no rotation (review of Task 2)", () => {
    expect(effectiveMode("auto", "file")).toBe("file");
    expect(effectiveMode("auto", "fileWrapped")).toBe("file");
    expect(effectiveMode("auto", "keychain")).toBe("auto");
    expect(effectiveMode("auto", undefined)).toBe("auto");
    expect(effectiveMode("keychain", "file")).toBe("keychain");
    // The recorded keychain did not answer: the server runs without its secrets, it rotates nothing.
    expect(keychainMissing("keychain", { kind: "file", reason: "keychainLocked" })).toBe("keychainLocked");
    // The owner asked for the file store: a move.
    expect(keychainMissing("keychain", { kind: "file" })).toBeUndefined();
    expect(keychainMissing("keychain", { kind: "keychain" })).toBeUndefined();
    expect(keychainMissing("file", { kind: "file", reason: "keychainAbsent" })).toBeUndefined();
    // Past the deadline on macOS, most likely a Keychain dialog (#76): a reason of its own, and a
    // fix that says to unlock or answer it (no Always Allow: the probe's dialog is a password prompt).
    expect(keychainMissing("keychain", { kind: "file", reason: "keychainPrompt" })).toBe("keychainPrompt");
    const prompt = "If a Keychain dialog is showing on this Mac, unlock or answer it; then restart the server.";
    expect(keychainWarning("keychainPrompt")).toMatchObject({ details: { reason: "keychainPrompt" }, fix: prompt });
    expect(keychainWarning("keychainAbsent")).toMatchObject({ fix: "Unlock the system keychain, then restart the server." });
    // Every path that needs the missing identity key says the same (#76 review).
    expect(identityUnavailable("keychainPrompt")).toEqual({ details: { reason: "keychainPrompt" }, fix: prompt });
    expect(identityUnavailable(undefined)).toEqual({ details: {}, fix: "Unlock the system keychain, then restart the server." });
    // A file store chosen at a first start sticks: a restart keeps it, and FIN_SECRETS=keychain starts a new store in the keychain.
    for (const reason of ["keychainLocked", "keychainPrompt"]) {
      const fix = String(secretsWarnings({ kind: "file", reason: reason as "keychainLocked" })[0]!.fix);
      expect(fix).toMatch(/^The secrets stay in these files when the server restarts\. .*FIN_SECRETS=keychain: that starts a new store in the keychain, with a new identity key \(paired devices pair again\) and stored provider keys to set again; the old files under secrets\/ stay on disk\.$/);
      expect(fix).not.toMatch(/\bmoves?\b/);
      expect(fix).not.toMatch(/Always Allow/);
    }
    expect(String(secretsWarnings({ kind: "file", reason: "keychainPrompt" })[0]!.fix)).toMatch(/unlock or answer any Keychain dialog showing on this Mac/);
    // The environment refuses a rotation with the vault's reason and its fix.
    const silent = new Environment({ secrets: { identity: undefined, missing: "keychainPrompt" } } as unknown as EnvironmentDeps);
    let refused: unknown;
    try {
      silent.rotateIdentity("owner", { kind: "system", id: "test" });
    } catch (e) {
      refused = e;
    }
    expect(refused).toMatchObject({ code: "SECRET_STORE_UNAVAILABLE", details: { reason: "keychainPrompt" }, fix: prompt });
    // The first start records the store.
    const deps = open();
    openSecrets({ ...deps, serverData, env: fileEnv });
    expect((store!.db.prepare("SELECT value FROM meta WHERE key = ?").get(SECRETS_BACKEND_META) as { value: string }).value).toBe("file");
  });

  test("a new key is recorded before it is stored (review of Task 2)", () => {
    const deps = open();
    const vault = openVault(serverData, deps.store.envId, fileEnv);
    const first = loadIdentity(vault, deps);
    // A crash after the record and before the store: the next start reads a lost key, never a mismatch.
    vault.delete("identity");
    const next = loadIdentity(openVault(serverData, deps.store.envId, fileEnv), deps);
    expect(next.spki).not.toBe(first.spki);
    expect(meta()).toBe(next.spki);
  });

  test("a first start is no rotation", () => {
    const deps = open();
    loadIdentity(openVault(serverData, deps.store.envId, fileEnv), deps);
    expect(store!.db.prepare("SELECT COUNT(*) AS n FROM audit WHERE kind = 'identity.rotate'").get()).toEqual({ n: 0 });
  });
});

describe("the vault box (Decision 7)", () => {
  test("vault_box_seals_and_opens", () => {
    const vault = openVault(serverData, ENV, fileEnv);
    const box = vaultBox(vault);
    const sealed = box.seal(Buffer.from(KEY));
    expect(sealed.v).toBe(2);
    expect(Buffer.from(sealed.data, "base64url").includes(Buffer.from(KEY))).toBe(false);
    expect(box.open(sealed).toString()).toBe(KEY);
    // The data key lives in the vault; a box over the same vault opens it, another vault's does not.
    expect(vault.get(DEK_NAME)?.length).toBe(32);
    expect(vaultBox(openVault(serverData, ENV, fileEnv)).open(sealed).toString()).toBe(KEY);
    const elsewhere = join(tmp, "other");
    mkdirSync(elsewhere, { mode: 0o700 });
    const other = vaultBox(openVault(elsewhere, ENV, fileEnv));
    other.seal(Buffer.from("make its own key"));
    expect(() => other.open(sealed)).toThrow();
    // Tampering is caught.
    const flipped = Buffer.from(sealed.data, "base64url");
    flipped[0]! ^= 1;
    expect(() => box.open({ ...sealed, data: flipped.toString("base64url") })).toThrow();
  });

  test("v1_values_open_and_reseal", async () => {
    const dir = join(tmp, "agent-secrets");
    // Written by 7A's identity box.
    const before = new FileSecretStore(dir, { box: identityBox });
    const id = await before.put({ provider: "openrouter", label: "default", value: Buffer.from(KEY) });
    expect(JSON.parse(readFileSync(join(dir, "secrets.json"), "utf8")).entries[0].sealed.v).toBe(1);
    const store = new FileSecretStore(dir, { box: vaultBox(openVault(serverData, ENV, fileEnv)) });
    expect(store.reveal(id).toString()).toBe(KEY);
    // The next write reseals every older value.
    await store.put({ provider: "openrouter", label: "project", projectId: "01jb0000000000000000000001", value: Buffer.from(`${KEY}x`) });
    const doc = JSON.parse(readFileSync(join(dir, "secrets.json"), "utf8")) as { entries: Array<{ id: string; sealed: { v: number } }> };
    expect(doc.entries.map((e) => e.sealed.v)).toEqual([2, 2]);
    expect(readFileSync(join(dir, "secrets.json"), "utf8")).not.toContain(Buffer.from(KEY).toString("base64url"));
    expect(store.reveal(id).toString()).toBe(KEY);
  });

  test("secret_store_runs_on_windows", async () => {
    const dir = join(tmp, "win-secrets");
    const store = new FileSecretStore(dir, { platform: "win32", box: vaultBox(openVault(serverData, ENV, fileEnv)) });
    const id = await store.put({ provider: "openrouter", label: "default", value: Buffer.from(KEY) });
    expect(store.reveal(id).toString()).toBe(KEY);
    expect(readdirSync(dir)).toContain("secrets.json");
  });
});

describe("server.status", () => {
  test("warnings say where secrets are kept", () => {
    expect(secretsWarnings({ kind: "keychain" })).toEqual([]);
    expect(secretsWarnings({ kind: "fileWrapped" })).toEqual([]);
    expect(secretsWarnings({ kind: "file", reason: "keychainLocked" })[0]).toMatchObject({ code: "SECRETS_FILE_STORE", details: { reason: "keychainLocked", wrapped: false } });
    expect(secretsWarnings({ kind: "file" })[0]).toMatchObject({ code: "SECRETS_FILE_STORE", details: { reason: "requested" } });
  });

  test("a silent keychain: server.status encodes its warning with details.reason, and the console prints it (#571)", async () => {
    const caps = { killTree: "processGroup", watchdog: true, cgroupMemory: false, leafLimits: false, sandbox: "none", sandboxed: false, profiles: { worker: "disabled", plugin: "disabled" }, perJobGrants: false };
    const deps = {
      control: { envId: "env", listeners: () => [], stop: () => {}, warnings: () => [keychainWarning("keychainLocked")] },
      audit: { failures: () => 0 } as unknown as Audit,
      connections: { count: () => ({}) } as never,
      journalEnabled: () => false,
      jobCaps: () => caps as never,
    };
    const s = await Effect.runPromise(serverStatus(deps));
    const wire = Schema.encodeUnknownSync(ServerStatusSuccess)(s) as unknown as { warnings: Array<Record<string, unknown>> };
    const w = wire.warnings.find((x) => x.code === "SECRETS_KEYCHAIN_UNAVAILABLE")!;
    expect(w).toEqual({ code: "SECRETS_KEYCHAIN_UNAVAILABLE", details: { reason: "keychainLocked" }, message: expect.any(String), fix: "Unlock the system keychain, then restart the server." });
    expect(w).not.toHaveProperty("reason");
    expect(warningLine(w)).toMatch(/^Warning: SECRETS_KEYCHAIN_UNAVAILABLE \(keychainLocked\): the system keychain .* Fix: Unlock the system keychain, then restart the server\.$/);
  });

  test("a started server reports its file store and keeps the identity", async () => {
    let ready!: (i: ServerInfo) => void;
    const info = new Promise<ServerInfo>((r) => (ready = r));
    const fiber = Effect.runFork(serve({ serverData, onReady: (i) => ready(i as ServerInfo) }).pipe(Effect.provide(StderrLogger)));
    try {
      const c = await connectProved({ info: await info, serverData }, "console");
      const status = ok<{ warnings: Array<Record<string, unknown>> }>(await c.call("server.status", {}));
      expect(status.warnings.find((w) => w.code === "SECRETS_FILE_STORE")).toMatchObject({ details: { reason: "requested" } });
      await c.close();
    } finally {
      await Effect.runPromise(Fiber.interrupt(fiber));
    }
    // The key and its pin persist.
    const db = openControlStore(serverData, { serverId: "sid-x", checkpoint: false });
    const pin = (db.db.prepare("SELECT value FROM meta WHERE key = ?").get(IDENTITY_SPKI_META) as { value: string }).value;
    expect(spkiPin(openVault(serverData, db.envId, fileEnv).get("identity")!.toString())).toBe(pin);
    // `openSecrets` gives the same identity the server used.
    const audit = new Audit(db);
    expect(openSecrets({ serverData, store: db, audit, devices: new DeviceStore(db, audit), env: fileEnv }).identity?.spki).toBe(pin);
    await db.close();
  });
});


// #76: at start a keychain call past its deadline (`keychainPrompt`, a Keychain dialog) is waited
// on, not given up: the hint once, progress at most every 30 s, the same call's answer taken.
describe("a start waits on a Keychain dialog", () => {
  const prompt = () => Object.assign(new Error("the system keychain cannot be used now"), { code: "SECRET_STORE_UNAVAILABLE", details: { reason: "keychainPrompt" }, finNode: true });
  const denied = () => Object.assign(new Error("the system keychain cannot be used now"), { code: "SECRET_STORE_UNAVAILABLE", details: { reason: "keychainError" }, finNode: true });
  const opened = { missing: undefined } as unknown as ServerSecrets;
  const deps = {} as OpenSecretsDeps;
  /** A fake clock that moves by each wait slice; `answers` says after how many slices the dialog is answered. */
  function io(answerAfterMs: number): KeychainWaitIo & { lines: string[]; waits: number; remembering: boolean[] } {
    let now = 0;
    const out = {
      lines: [] as string[],
      waits: 0,
      remembering: [] as boolean[],
      remember: (on: boolean) => void out.remembering.push(on),
      wait: (ms: number) => {
        out.waits++;
        now += ms;
        return now >= answerAfterMs ? ("answered" as const) : ("waiting" as const);
      },
      write: (line: string) => void out.lines.push(line),
      now: () => now,
      yieldNow: () => Promise.resolve(),
    };
    return out;
  }

  test("an answer after 5 s continues the start, with one open after it and the hint once", async () => {
    const w = io(5_000);
    let opens = 0;
    const s = await openSecretsAtStart(deps, undefined, w, () => {
      opens++;
      if (opens === 1) throw prompt();
      return opened;
    });
    expect(s).toBe(opened);
    expect(opens).toBe(2);
    expect(w.lines.length).toBe(1);
    expect(w.lines[0]).toMatch(/keychainPrompt/);
    expect(w.lines[0]).toMatch(/the server continues once it is answered/);
    // fin-node remembers calls only during the start.
    expect(w.remembering).toEqual([true, false]);
  });

  test("the hint again when, once a call answered, another one prompts", async () => {
    // Each prompt is a new call, answered in the first full slice of its wait.
    let pending = false;
    const w = { ...io(0), wait: (ms: number) => (pending && ms > 0 ? ((pending = false), "answered" as const) : ("waiting" as const)) };
    let opens = 0;
    const s = await openSecretsAtStart(deps, undefined, w, () => {
      opens++;
      if (opens > 2) return opened;
      pending = true;
      throw prompt();
    });
    expect(s).toBe(opened);
    expect(w.lines.filter((l) => /keychainPrompt/.test(l)).length).toBe(2);
  });

  test("a prompt with no call waiting (a write past its deadline) fails at once, never writes again", async () => {
    const w = { ...io(0), wait: (_ms: number) => "idle" as const };
    let opens = 0;
    await expect(openSecretsAtStart(deps, undefined, w, () => { opens++; throw prompt(); })).rejects.toMatchObject({ details: { reason: "keychainPrompt" } });
    expect(opens).toBe(1);
    expect(w.lines).toEqual([]);
  });

  test("a refused dialog fails the start with the call's own error", async () => {
    const w = io(1_000);
    let opens = 0;
    await expect(
      openSecretsAtStart(deps, undefined, w, () => {
        opens++;
        throw opens === 1 ? prompt() : denied();
      }),
    ).rejects.toMatchObject({ details: { reason: "keychainError" } });
    expect(opens).toBe(2);
  });

  test("progress at most every 30 s, and the start gives up after 10 minutes", async () => {
    const w = io(Number.POSITIVE_INFINITY);
    await expect(openSecretsAtStart(deps, undefined, w, () => { throw prompt(); })).rejects.toMatchObject({ details: { reason: "keychainPrompt" } });
    const progress = w.lines.filter((l) => /still waiting for the Keychain dialog/.test(l));
    expect(progress.length).toBe(Math.floor(KEYCHAIN_WAIT_MS / 30_000) - 1);
    // `auto` on the keychain holding the secrets: after the cap it starts without them, as before.
    const missing = { missing: "keychainPrompt" } as unknown as ServerSecrets;
    expect(await openSecretsAtStart(deps, undefined, io(Number.POSITIVE_INFINITY), () => missing)).toBe(missing);
  });

  test("a signal while waiting stops the start at once", async () => {
    const stop = new AbortController();
    const base = io(Number.POSITIVE_INFINITY);
    const w = {
      ...base,
      wait: (ms: number) => {
        if (base.waits === 3) stop.abort(new Error("interrupted"));
        return base.wait(ms);
      },
    };
    let opens = 0;
    await expect(openSecretsAtStart(deps, stop.signal, w, () => { opens++; throw prompt(); })).rejects.toThrow("interrupted");
    expect(opens).toBe(1);
    expect(base.waits).toBeLessThanOrEqual(5);
  });

  test("other errors and a keychain that answers do not wait", async () => {
    const w = io(0);
    await expect(openSecretsAtStart(deps, undefined, w, () => { throw denied(); })).rejects.toMatchObject({ details: { reason: "keychainError" } });
    expect(await openSecretsAtStart(deps, undefined, w, () => opened)).toBe(opened);
    expect(w.waits).toBe(0);
    expect(w.lines).toEqual([]);
    // Stopped remembering even when the open threw.
    expect(w.remembering).toEqual([true, false, true, false]);
  });
});

// #76 review: the real chain (fin-node's `Vault`, its deadline and the calls it remembers) over
// the `test-hooks` fake keychain, never the OS one. Past a deadline is `keychainPrompt` only on
// macOS (elsewhere `keychainAbsent`: nothing waits).
describe.skipIf(process.platform !== "darwin")("a start waits through fin-node on a fake keychain", () => {
  afterEach(() => keychainFakeForTest!(undefined));

  const startDeps = () => {
    const clock = manualClock();
    store = openControlStore(serverData, { serverId: "sid-1", checkpoint: false, clock: clock.now });
    const audit = new Audit(store, clock.now);
    return { serverData, store, audit, devices: new DeviceStore(store, audit, clock.now), env: { FIN_SECRETS: "keychain" } };
  };
  const realIo = (lines: string[]): KeychainWaitIo => ({
    remember: keychainAtStart,
    wait: keychainWait,
    write: (l) => void lines.push(l),
    now: () => Date.now(),
    yieldNow: () => new Promise((resolve) => setImmediate(resolve)),
  });
  const counter = (calls: string[]) => (call: string) => calls.filter((c) => c === call).length;
  const rotations = () => (store!.db.prepare("SELECT count(*) AS n FROM audit WHERE kind = 'identity.rotate'").get() as { n: number }).n;
  const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

  test("recoverStaged and the identity read re-ask the same call: one raw read of each dialog", async () => {
    const deps = startDeps();
    // The staged identity's read and the identity's read each show a "dialog" (400 ms, past a 50 ms deadline).
    keychainFakeForTest!({ slow: ["identity-next", "identity"], delayMs: 400, deadlineMs: 50 });
    const lines: string[] = [];
    const secrets = await openSecretsAtStart(deps, undefined, realIo(lines));
    expect(secrets.backend).toEqual({ kind: "keychain" });
    expect(secrets.identity?.created).toBe(true);
    const count = counter(keychainFakeCallsForTest!());
    const env = deps.store.envId;
    // Each dialog's read ran once and its re-ask took its answer; the staged read was asked
    // again after its answer was taken (a new, fast call), never while it waited.
    expect(count(`get:${env}:identity`)).toBe(1);
    expect(count(`get:${env}:identity-next`)).toBe(2);
    expect(count(`set:${env}:identity`)).toBe(1);
    // Two dialogs, one after the other: the hint for each.
    expect(lines.filter((l) => /keychainPrompt/.test(l)).length).toBe(2);
    // After the start nothing is remembered.
    expect(keychainWait(0)).toBe("idle");
  });

  test("a staged identity behind a dialog is promoted once answered, never dropped while it waits", async () => {
    const deps = startDeps();
    const env = deps.store.envId;
    const staged = generateIdentityKey();
    writeIdentitySpki(deps.store, staged.spki);
    keychainFakeForTest!({ slow: ["identity-next"], seed: { [`${env}:identity-next`]: staged.pem }, delayMs: 400, deadlineMs: 50 });
    const secrets = await openSecretsAtStart(deps, undefined, realIo([]));
    expect(secrets.identity?.spki).toBe(staged.spki);
    const calls = keychainFakeCallsForTest!();
    const count = counter(calls);
    expect(count(`get:${env}:identity-next`)).toBe(1);
    // Dropped only after its answer was taken and promoted.
    expect(calls.indexOf(`delete:${env}:identity-next`)).toBeGreaterThan(calls.indexOf(`set:${env}:identity`));
    expect(rotations()).toBe(0);
  });

  test("a refused dialog on a staged read fails the start and keeps the staged entry", async () => {
    const deps = startDeps();
    const env = deps.store.envId;
    const staged = generateIdentityKey();
    writeIdentitySpki(deps.store, staged.spki);
    keychainFakeForTest!({ slow: ["identity-next"], deny: ["identity-next"], seed: { [`${env}:identity-next`]: staged.pem }, delayMs: 400, deadlineMs: 50 });
    const err = await openSecretsAtStart(deps, undefined, realIo([])).then(
      () => undefined,
      (e: unknown) => e as { details?: unknown; fix?: string },
    );
    expect(err).toMatchObject({ code: "SECRET_STORE_UNAVAILABLE", details: { reason: "keychainError" } });
    expect(err?.fix).toMatch(/denied or cancelled/);
    const calls = keychainFakeCallsForTest!();
    expect(calls.filter((c) => c.startsWith("delete:") || c.startsWith("set:"))).toEqual([]);
    expect(rotations()).toBe(0);
  });

  test("a write past its deadline fails the start once, and the next start finds the same key", async () => {
    const deps = startDeps();
    const env = deps.store.envId;
    keychainFakeForTest!({ slow: [], slowWrites: ["identity"], delayMs: 300, deadlineMs: 50 });
    const lines: string[] = [];
    await expect(openSecretsAtStart(deps, undefined, realIo(lines))).rejects.toMatchObject({ details: { reason: "keychainPrompt" } });
    expect(lines).toEqual([]);
    const count = counter(keychainFakeCallsForTest!());
    expect(count(`set:${env}:identity`)).toBe(1);
    const recorded = (deps.store.db.prepare("SELECT value FROM meta WHERE key = ?").get(IDENTITY_SPKI_META) as { value: string }).value;
    // The write lands late; the next start reads that key, the recorded one: no second key.
    await sleep(500);
    const secrets = await openSecretsAtStart(deps, undefined, realIo([]));
    expect(secrets.identity).toMatchObject({ spki: recorded, created: false });
    expect(counter(keychainFakeCallsForTest!())(`set:${env}:identity`)).toBe(1);
    expect(rotations()).toBe(0);
  });
});

// #865: on a first start `auto` takes the keychain when its probe answers, but a keychain that
// then refuses a write (Windows' Credential Manager full: "Not enough memory resources") is a
// failing keychain too, so the start falls back to the file store instead of exiting.
describe("auto falls back to files when a fresh keychain refuses writes (#865)", () => {
  afterEach(() => keychainFakeForTest!(undefined));

  const startDeps = (env: NodeJS.ProcessEnv = { FIN_SECRETS: "auto" }): OpenSecretsDeps & { store: ControlStore } => {
    const clock = manualClock();
    store ??= openControlStore(serverData, { serverId: "sid-1", checkpoint: false, clock: clock.now });
    const audit = new Audit(store, clock.now);
    return { serverData, store, audit, devices: new DeviceStore(store, audit, clock.now), env };
  };
  const meta = (key: string) => (store!.db.prepare("SELECT value FROM meta WHERE key = ?").get(key) as { value: string } | undefined)?.value;
  const rotations = () => (store!.db.prepare("SELECT count(*) AS n FROM audit WHERE kind = 'identity.rotate'").get() as { n: number }).n;

  test("a refused identity write: the file store, said so, and it sticks", () => {
    keychainFakeForTest!({ slow: [], refuseWrites: ["identity"], delayMs: 0, deadlineMs: 1000 });
    const deps = startDeps();
    const secrets = openSecrets(deps);
    expect(secrets.backend).toEqual({ kind: "file", reason: "keychainError" });
    expect(secrets.identity?.created).toBe(true);
    expect(secrets.warnings()[0]).toMatchObject({ code: "SECRETS_FILE_STORE", details: { reason: "keychainError", wrapped: false } });
    expect(meta(SECRETS_BACKEND_META)).toBe("file");
    expect(meta(IDENTITY_SPKI_META)).toBe(secrets.identity!.spki);
    expect(spkiPin(openVault(serverData, deps.store.envId, fileEnv).get("identity")!.toString())).toBe(secrets.identity!.spki);
    // A first start, not a lost key.
    expect(rotations()).toBe(0);
    // The box seals in the file store.
    expect(openVault(serverData, deps.store.envId, fileEnv).get(DEK_NAME)).toBeDefined();
    // The next start stays on the files with the same key, whatever the keychain does now.
    keychainFakeForTest!({ slow: [], delayMs: 0, deadlineMs: 1000 });
    const again = openSecrets(startDeps());
    expect(again.backend.kind).toBe("file");
    expect(again.identity).toMatchObject({ spki: secrets.identity!.spki, created: false });
    expect(rotations()).toBe(0);
  });

  test("a refused data-key write: the identity written to the keychain is removed, files hold both", () => {
    keychainFakeForTest!({ slow: [], refuseWrites: [DEK_NAME], delayMs: 0, deadlineMs: 1000 });
    const deps = startDeps();
    const secrets = openSecrets(deps);
    expect(secrets.backend).toEqual({ kind: "file", reason: "keychainError" });
    const env = deps.store.envId;
    expect(keychainFakeCallsForTest!()).toContain(`delete:${env}:identity`);
    expect(spkiPin(openVault(serverData, env, fileEnv).get("identity")!.toString())).toBe(secrets.identity!.spki);
    expect(rotations()).toBe(0);
  });

  test("a refused read, through the start's wait: the file store", async () => {
    keychainFakeForTest!({ slow: ["identity"], deny: ["identity"], delayMs: 0, deadlineMs: 1000 });
    const secrets = await openSecretsAtStart(startDeps({ FIN_SECRETS: "" }));
    expect(secrets.backend).toEqual({ kind: "file", reason: "keychainError" });
    expect(meta(SECRETS_BACKEND_META)).toBe("file");
    expect(rotations()).toBe(0);
  });

  test("a pin left by a start that failed before (no store on record): the file store", () => {
    const deps = startDeps();
    writeIdentitySpki(deps.store, generateIdentityKey().spki);
    keychainFakeForTest!({ slow: [], refuseWrites: ["identity"], delayMs: 0, deadlineMs: 1000 });
    const secrets = openSecrets(deps);
    expect(secrets.backend).toEqual({ kind: "file", reason: "keychainError" });
    expect(meta(IDENTITY_SPKI_META)).toBe(secrets.identity!.spki);
    expect(rotations()).toBe(0);
  });

  test("a refused data key leaves no store on record: the next start is a first start again", () => {
    keychainFakeForTest!({ slow: [], refuseWrites: [DEK_NAME], delayMs: 0, deadlineMs: 1000 });
    const deps = startDeps({ FIN_SECRETS: "keychain" });
    expect(codeOf(() => openSecrets(deps))).toBe("SECRET_STORE_UNAVAILABLE");
    expect(meta(SECRETS_BACKEND_META)).toBeUndefined();
  });

  test("a write past its deadline still fails an auto first start", () => {
    keychainFakeForTest!({ slow: [], slowWrites: ["identity"], delayMs: 300, deadlineMs: 50 });
    const deps = startDeps();
    const err = (() => {
      try {
        openSecrets(deps);
      } catch (e) {
        return e as { code?: string; details?: { reason?: string } };
      }
      return undefined;
    })();
    expect(err?.code).toBe("SECRET_STORE_UNAVAILABLE");
    expect(["keychainPrompt", "keychainAbsent"]).toContain(err?.details?.reason);
    expect(meta(SECRETS_BACKEND_META)).toBeUndefined();
  });

  test("a keychain asked for still refuses the start", () => {
    keychainFakeForTest!({ slow: [], refuseWrites: ["identity"], delayMs: 0, deadlineMs: 1000 });
    expect(codeOf(() => openSecrets(startDeps({ FIN_SECRETS: "keychain" })))).toBe("SECRET_STORE_UNAVAILABLE");
  });

  test("a server data whose secrets are in the keychain never moves them silently", () => {
    keychainFakeForTest!({ slow: [], delayMs: 0, deadlineMs: 1000 });
    const first = openSecrets(startDeps());
    expect(first.backend.kind).toBe("keychain");
    keychainFakeForTest!({ slow: [], refuseWrites: ["identity"], delayMs: 0, deadlineMs: 1000 });
    expect(codeOf(() => openSecrets(startDeps()))).toBe("SECRET_STORE_UNAVAILABLE");
    expect(meta(SECRETS_BACKEND_META)).toBe("keychain");
  });
});
