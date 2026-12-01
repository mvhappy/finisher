// Bundled plugins without TUF (8A Task 10, Decision 24): the plugins that come with the app are
// unpacked in its resources, and the binary carries a compiled-in list of their ids, versions
// and tree hashes (`fin-node`'s `build.rs`). At start each tree is re-hashed:
//   - it matches and nothing is installed: installed, enabled (content packs), no approval;
//   - it matches a newer version than the installed one (the app was updated): replaced in
//     place by the same lock, plan and rows as an approval. A version that asks for more is
//     installed too, the app update counting as the person's acceptance (owner decision
//     2026-11-30, option (a), Gitea #877; `appUpdateAsksMore`): the person gets a
//     one-time notice with the permission diff, and "agents may call this plugin unasked" resets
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
import { attemptJson, toFinError } from "../errors.ts";
import { asksMoreOfDiff, bundledNotices, diffAsksMore } from "./pending-updates.ts";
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
  const notices = bundledNotices(tables);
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
   * A bundled replacement that asks for more (owner decision 2026-11-30, option (a), Gitea #877):
   * the app update is the acceptance, so it was installed, and this is the person's notice, kept
   * until they have seen it (`bundledNotices`; the audit row keeps its count). An update's plan
   * has the diff; a rebuild of the installed version is planned as an install, so its new
   * permissions are diffed against the grants it replaced (`granted`). A first install asks for
   * nothing beyond anything. This is the one place that decides it.
   */
  const appUpdateAsksMore = (done: Installed, replaced: { readonly version: string; readonly granted: ReadonlyArray<string> } | undefined): BundledAsksMore | undefined => {
    if (replaced === undefined) return undefined;
    const d: PermissionDiff =
      done.action === "install"
        ? (JSON.parse(native.permissionDiff(`[${replaced.granted.join(",")}]`, JSON.stringify(done.plan.permissions.map((p) => p.permission)))) as PermissionDiff)
        : done.plan.diff;
    return diffAsksMore(d) ? { from: done.plan.from ?? replaced.version, ...asksMoreOfDiff(d) } : undefined;
  };

  const one = (v: Verified, folders: ReadonlySet<string>): Effect.Effect<BundledItem, FinError> =>
    Effect.gen(function* () {
      const item: BundledItem = { id: v.id, version: v.version, ok: v.ok, ...(v.code === undefined ? {} : { code: v.code }) };
      const row = tables.installedFull(v.id);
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
      // What it replaces, read before the replacement deletes or rewrites the row.
      const replaced = row === undefined ? undefined : { version: row.version, granted: tables.grants(v.id) };
      const done = yield* lifecycle.installBundled(root, v);
      if (done === undefined) return item;
      audited(done);
      const notice = yield* Effect.try({ try: () => appUpdateAsksMore(done, replaced), catch: toFinError });
      if (notice === undefined) {
        notices.clear(v.id);
        return item;
      }
      notices.record(v.id, v.version, notice);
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

  /** The status with each plugin's notice that a person has not seen yet (`bundledNotices`). */
  const current = (): BundledStatus => ({
    ...status,
    plugins: status.plugins.map((p) => {
      const notice = p.ok ? notices.current(p.id) : undefined;
      return notice === undefined ? p : { ...p, asksMore: notice };
    }),
  });

  return {
    sync,
    status: current,
    /** A person's listing showed `ids`' notices: they are seen, and gone. */
    seen: (ids: ReadonlyArray<string>): void => {
      for (const id of ids) notices.clear(id);
    },
    actor: actorOf(by),
  };
}

export type Bundled = ReturnType<typeof makeBundled>;
