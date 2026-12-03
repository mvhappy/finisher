// Bundled plugins without TUF (8A Task 10, Decision 24): the plugins that come with the app are
// unpacked in its resources, and the binary carries a compiled-in list of their ids, versions
// and tree hashes (`fin-node`'s `build.rs`). At start each tree is re-hashed:
//   - it matches and nothing is installed: installed, enabled (content packs), no approval;
//   - it matches a newer version than the installed one (the app was updated): replaced in
//     place by the same lock, plan and rows as an approval. A version that asks for more is
//     installed too, the app update counting as the person's acceptance (owner decision
//     2026-11-30, option (a), Gitea #877; `appUpdateAsksMore`): the person gets a
//     notice with the permission diff until they have listed it, and "agents may call this plugin unasked" resets
//     to ask (8J Decision 4);
//   - it matches what is installed: nothing changes (a revoked one is restored);
//   - it does not match (a changed, added, missing or unreadable file): never installed; an
//     installed one is revoked and disabled with `PLUGIN_BUNDLED_MISMATCH` in the status.
// A bundled plugin can be disabled but not removed (`PLUGIN_BUNDLED`), and updates only with
// the app (`plugin.plan` refuses it).
//
//
// Native packages (8C Decision 18): a build made from the assembled folder
// (`FIN_BUNDLED_NATIVE_DIR`, `scripts/bundle-native-plugins.mjs`) hashes their executables too
// (`executables: verified`; a changed one is `PLUGIN_BUNDLED_MISMATCH {reason: executable}`). A dev
// or test build hashes only their platform-free part (`executables: unverified`, logged): an
// assembled folder is accepted with whatever executables it holds, and the repository's own tree,
// which holds none, leaves the package out (not listed, not installed, nothing revoked).
//
// Before sub-project 11's code signing nothing signs the resources: the compiled-in hashes
// detect corruption and partial updates, not someone who rewrites both the resources and the
// binary (Decision 25). The status says so: `integrity: "hashesOnly"`.
import { fileURLToPath } from "node:url";
import type { BundledAsksMore, FinError } from "@finisher/contracts";
import type { PermissionDiff } from "@finisher/core-types";
import type { Registry } from "@finisher/fin-node";
import { Effect } from "effect";
import type { Audit } from "../control/audit.ts";
import { attemptJson } from "../errors.ts";
import { asksMoreOfDiff, bundledAcks, diffAsksMore } from "./pending-updates.ts";
import type { Installed, Lifecycle } from "./lifecycle.ts";
import { installedBy, verifiedBy } from "./provenance.ts";
import { actorOf } from "./tables.ts";
import type { PluginTables } from "./tables.ts";

/** What `finisherd` can say about the integrity of the resources it shipped with. */
export type BundledIntegrity = "hashesOnly" | "signed";

/**
 * `hashesOnly` on every build before sub-project 11 (its code-signature check over the
 * bundled resources reports `signed`): no build is signed yet.
 */
export const bundledIntegrity = (): BundledIntegrity => "hashesOnly";

/** One bundled plugin as the status shows it: never a hash. */
export interface BundledItem {
  readonly id: string;
  readonly version: string;
  readonly ok: boolean;
  /** `PLUGIN_BUNDLED_MISMATCH` when the resources do not match the app. */
  readonly code?: string;
  /** An app update replaced it with a version that asks for more (`appUpdateAsksMore`): the notice, until a person has seen it. */
  readonly asksMore?: BundledAsksMore;
}

export interface BundledStatus {
  readonly integrity: BundledIntegrity;
  /**
   * Whether the compiled-in hashes cover the bundled executables (8C Decision 18). In-process
   * only: `plugin.list`'s contract does not carry it yet.
   */
  readonly executables: "verified" | "unverified";
  readonly plugins: ReadonlyArray<BundledItem>;
}

interface Verified {
  readonly id: string;
  readonly version: string;
  readonly treeHash: string;
  readonly ok: boolean;
  readonly code?: string;
  /** An unverified build's native package with no executable for this platform: left out. */
  readonly omitted?: boolean;
}

/** `<repository>/resources/plugins/bundled`, or `FIN_BUNDLED_PLUGINS_DIR` (packaged apps set it). */
export function defaultBundledRoot(env: NodeJS.ProcessEnv = process.env): string {
  const set = env.FIN_BUNDLED_PLUGINS_DIR;
  if (set !== undefined && set !== "") return set;
  return fileURLToPath(new URL("../../../../resources/plugins/bundled", import.meta.url));
}

export interface BundledDeps {
  readonly native: Registry;
  readonly tables: PluginTables;
  readonly lifecycle: Lifecycle;
  readonly audit: Audit;
  /** Where the app's bundled plugin folders are. */
  readonly root: string;
}

export function makeBundled({ native, tables, lifecycle, audit, root }: BundledDeps) {
  const executables = native.bundledExecutables();
  /** The compiled-in native packages (those with a platform-free hash). */
  const nativeIds = new Set((JSON.parse(native.bundledList()) as Array<{ id: string; restHash?: string }>).filter((e) => e.restHash !== undefined).map((e) => e.id));
  let status: BundledStatus = { integrity: bundledIntegrity(), executables, plugins: [] };
  const acks = bundledAcks(tables);
  const by = installedBy.app;
  const record = (kind: "plugin.install" | "plugin.update" | "plugin.grant" | "plugin.revoke" | "plugin.enable" | "plugin.agents", details: Record<string, unknown>, code?: string) =>
    audit.append({ kind, principal: { kind: by.kind, id: by.id }, outcome: "ok", ...(code === undefined ? {} : { code }), details: code === undefined ? details : { ...details, code } });

  /**
   * The audit rows of an install or update: the permission count. The diff itself is not
   * audited (net origins are links, which the audit log never holds, 5A Decision 4); the
   * bundled status carries it (`asksMore`).
   */
  const audited = (done: Installed): void => {
    const p = done.plan;
    const added = p.diff.added.length + p.diff.widened.length;
    const base = { pluginId: p.plugin.id, version: p.plugin.version };
    record(done.action === "install" ? "plugin.install" : "plugin.update", { ...base, permissionsAdded: added, risk: p.risk, auto: true });
    if (added > 0) record("plugin.grant", { ...base, permissionsAdded: added, auto: true });
    // The preset of a first install, or the reset of a widening replacement (8J Task 2).
    if (done.agents !== undefined) record("plugin.agents", { ...base, ...done.agents, auto: true });
  };

  /**
   * A bundled plugin that asks for more than a person last acknowledged (owner decision
   * 2026-11-30, option (a), Gitea #877): an app update installed it, the app update being the
   * acceptance, and this is the person's notice: the widening of the installed grants over the
   * acknowledged ones (`bundledAcks`), derived from those two records whenever it is read, so a
   * rebuild, a restart or a crash after the install neither loses nor invents it. The audit row
   * keeps the count. This is the one place that decides it.
   */
  const appUpdateAsksMore = (id: string): BundledAsksMore | undefined => {
    const ack = acks.get(id);
    if (ack === undefined || tables.installedOne(id) === undefined) return undefined;
    let d: PermissionDiff;
    try {
      d = JSON.parse(native.permissionDiff(`[${ack.grants.join(",")}]`, `[${tables.grants(id).join(",")}]`)) as PermissionDiff;
    } catch {
      // Grants this build cannot read: no diff to show.
      return undefined;
    }
    return diffAsksMore(d) ? { from: ack.version, ...asksMoreOfDiff(d) } : undefined;
  };

  const one = (v: Verified, folders: ReadonlySet<string>): Effect.Effect<BundledItem, FinError> =>
    Effect.gen(function* () {
      const item: BundledItem = { id: v.id, version: v.version, ok: v.ok, ...(v.code === undefined ? {} : { code: v.code }) };
      const row = tables.installedFull(v.id);
      // What a person was last told of it; an install from before the record is acknowledged as it is.
      if (row !== undefined) acks.ensure(v.id);
      if (!v.ok) {
        if (yield* lifecycle.revokeBundled(v.id)) record("plugin.revoke", { pluginId: v.id, version: row?.version ?? v.version }, "PLUGIN_BUNDLED_MISMATCH");
        return item;
      }
      if (row !== undefined && verifiedBy.compiledHash(row) && row.version === v.version && row.treeHash === v.treeHash) {
        // Its store folder is gone (#192): placed again from the app, the row's switch kept.
        if (!folders.has(row.dir)) {
          yield* lifecycle.installBundled(root, v, { refill: true });
          return item;
        }
        if ((yield* lifecycle.restoreBundled(v.id)) === "enabled") record("plugin.enable", { pluginId: v.id });
        return item;
      }
      const done = yield* lifecycle.installBundled(root, v);
      if (done === undefined) return item;
      audited(done);
      // A first install: what it holds is what the person has.
      if (row === undefined) acks.ensure(v.id);
      const notice = appUpdateAsksMore(v.id);
      if (notice === undefined) return item;
      const reset = done.agents?.reset === true ? "; agents ask again before calling it" : "";
      yield* Effect.logWarning(`finisherd: the app update replaced bundled plugin ${v.id} ${notice.from} with ${v.version}, which asks for more permissions (finisherd plugin ls shows them)${reset}`);
      return item;
    });

  /** Checks and installs every bundled plugin; one failing does not stop the others. */
  const sync = (): Effect.Effect<BundledStatus, FinError> =>
    Effect.gen(function* () {
      const verified = yield* attemptJson<Verified[]>(() => native.bundledVerify(root));
      const folders = new Set((yield* attemptJson<Array<{ dir: string }>>(() => native.installedDirs())).map((d) => d.dir));
      const items: BundledItem[] = [];
      const omitted = verified.filter((v) => v.omitted === true).map((v) => v.id);
      if (omitted.length > 0)
        yield* Effect.logWarning(`finisherd: bundled ${omitted.join(", ")} left out: this build's resources hold no executable for this platform (assemble them with node scripts/bundle-native-plugins.mjs --out <dir> and set FIN_BUNDLED_PLUGINS_DIR)`);
      else if (executables === "unverified" && verified.some((v) => v.ok && nativeIds.has(v.id)))
        yield* Effect.logWarning("finisherd: the bundled executables are unverified: this build's hashes do not cover them (a dev or test build)");
      for (const v of verified) {
        if (v.omitted === true) continue;
        const item = yield* one(v, folders).pipe(
          Effect.catch((e) => Effect.as(Effect.logWarning(`finisherd: bundled plugin ${v.id} could not be installed: ${e.code}`), { id: v.id, version: v.version, ok: false, code: e.code } as BundledItem)),
        );
        items.push(item);
      }
      status = { integrity: bundledIntegrity(), executables, plugins: items };
      return status;
    });

  /** The status with each plugin's notice, derived now (`appUpdateAsksMore`). */
  const current = (): BundledStatus => ({
    ...status,
    plugins: status.plugins.map((p) => {
      const notice = p.ok ? appUpdateAsksMore(p.id) : undefined;
      return notice === undefined ? p : { ...p, asksMore: notice };
    }),
  });

  return {
    sync,
    status: current,
    /** A person's listing showed these bundled plugins: what they hold now is acknowledged. */
    seen: (ids: ReadonlyArray<string>): void => {
      for (const id of ids) acks.acknowledge(id);
    },
    actor: actorOf(by),
  };
}

export type Bundled = ReturnType<typeof makeBundled>;
