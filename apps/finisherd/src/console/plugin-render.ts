// How the console shows a plan, an installed plugin and a registry to the person who decides
// (plan 8A Task 12b; spec §5.3): the warnings that matter first and in plain words, every
// permission on its own line with its risk, and what an update adds. Text only: nothing here
// connects or asks.
import type { InstallPlan, Listing, Permission, PluginInfo } from "@finisher/core-types";
import type { BundledAsksMore, InstalledRow, PendingUpdate, RegistryEntry } from "@finisher/contracts";
import { agentContentLines, HOOK_WARNINGS, hookLines } from "./plugin-agent-content.ts";
import { safe } from "./safe.ts";
import { whatItIs } from "../plugins/provenance.ts";

/** The warnings the person must see before anything else, with the words they are shown in. */
const LOUD: Record<string, (w: { details?: Record<string, unknown> }) => string[]> = {
  thirdPartyCode: () => [
    "!! THIRD-PARTY CODE — HIGH RISK",
    "   This plugin is code written by someone else. Nothing confines it: once it can run, it acts with",
    "   your rights on this computer, whatever permissions it lists. This version of Finisher cannot run",
    "   code plugins yet, so it installs switched off.",
  ],
  registryChanged: () => [
    "!! REGISTRY CHANGED",
    "   This plugin was installed from another registry, or from one whose root has changed since.",
    "   Go ahead only if you trust the registry named below.",
  ],
  yanked: () => ["!! YANKED", "   The publisher withdrew this version."],
};

const asText = (v: unknown): string => (Array.isArray(v) ? v.map(asText).join(", ") : typeof v === "object" && v !== null ? safe(JSON.stringify(v)) : safe(v));

/** `net (origins: https://api.example.org)` — the permission's key and what it grants. */
export function permissionText(p: Permission): string {
  const { perm, ...rest } = p as { perm: string } & Record<string, unknown>;
  const detail = Object.entries(rest).map(([k, v]) => `${safe(k)}: ${asText(v)}`);
  return detail.length === 0 ? safe(perm) : `${safe(perm)} (${detail.map(safe).join("; ")})`;
}

const bytesText = (n: number): string => (!Number.isFinite(n) ? "?" : n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KiB` : `${(n / 1024 / 1024).toFixed(1)} MiB`);

const quieter = (w: { code: string; details?: Record<string, unknown> }): string => {
  const d = w.details ?? {};
  switch (w.code) {
    case "copyleft": {
      const backends = Array.isArray(d.backends) ? (d.backends as { id?: unknown; spdx?: unknown }[]) : [];
      const of = backends.length === 0 ? "" : ` through codec backend${backends.length === 1 ? "" : "s"} ${backends.map((b) => `${safe(b.id)} (${safe(b.spdx)})`).join(", ")}`;
      return `Licence: ${asText(d.spdx)} (${asText(d.class)})${of}; installing it means accepting its terms (add --accept-copyleft)`;
    }
    case "licenceUnknown":
      return `Licence: ${asText(d.spdx)} is not a licence Finisher recognises`;
    case "lookalikeId":
      return `Its id looks like ${asText(d.similar)}: check it is the plugin you meant`;
    case "registryStale":
      return `Its registry's data is ${asText(d.days)} days past its expiry`;
    case "advisory":
      return `Advisory: ${asText(d.summary ?? d.id ?? "see the registry")}`;
    default:
      return Object.keys(d).length === 0 ? safe(w.code) : `${safe(w.code)}: ${safe(JSON.stringify(d))}`;
  }
};

/** What a plan says about the permissions an update adds, widens or drops. */
function diffLines(plan: InstallPlan): string[] {
  const { added, widened, removed, riskUp } = plan.diff;
  if (plan.action === "install") return [];
  const out: string[] = [`Compared with ${safe(plan.from ?? "the installed version")}:`];
  if (added.length + widened.length + removed.length === 0) out.push("  No permission changes.");
  for (const p of added) out.push(`  + adds ${permissionText(p)}`);
  for (const w of widened) out.push(`  ~ widens ${permissionText(w.from)}  →  ${permissionText(w.to)}`);
  for (const p of removed) out.push(`  - drops ${permissionText(p)}`);
  if (riskUp) out.push("  The overall risk goes up.");
  const wf = plan.workflowDiff;
  if (wf !== undefined) {
    if (wf.installedUnknown === true) {
      out.push("  ? workflows unknown (could not read the installed manifest to compare)");
    }
    for (const name of wf.added ?? []) out.push(`  + adds workflow ${safe(name)}`);
    for (const name of wf.changed ?? []) out.push(`  ~ changes workflow ${safe(name)}`);
    for (const name of wf.removed ?? []) out.push(`  - removes workflow ${safe(name)}`);
  }
  return out;
}

/** Whether `plan` asks for more than the installed version had. */
export const widens = (plan: InstallPlan): boolean => plan.diff.added.length + plan.diff.widened.length > 0 || plan.diff.riskUp;

export interface Rendered {
  readonly lines: string[];
  readonly thirdPartyCode: boolean;
  readonly copyleft: boolean;
}

/** The plan as the person reads it, loud warnings first. */
export function renderPlan(plan: InstallPlan): Rendered {
  const warnings = plan.warnings ?? [];
  const lines: string[] = [];
  for (const [code, say] of Object.entries(LOUD)) {
    const w = warnings.find((x) => x.code === code);
    if (w !== undefined) lines.push(...say(w), "");
  }
  const { plugin } = plan;
  const verb = plan.action === "install" ? "Install" : plan.action === "update" ? "Update" : "DOWNGRADE";
  const move = plan.from == null ? safe(plugin.version) : `${safe(plan.from)} → ${safe(plugin.version)}`;
  const of = whatItIs.ofPlan(plan);
  const from = "registry" in of ? ` from registry ${safe(of.registry)}` : ` (${safe(of.source)})`;
  lines.push(`${verb} ${safe(plugin.id)} ${move}${from}`);
  lines.push(`  ${plugin.kind === "code" ? "a code plugin" : "a content pack"} by ${safe(plugin.publisher)}, ${bytesText(plan.bytes)} unpacked`);
  lines.push(`  Licence: ${safe(plan.licence.spdx)} (${safe(plan.licence.class)})`);
  for (const b of plan.licence.backends ?? []) lines.push(`  Codec backend ${safe(b.id)}: ${safe(b.spdx)} (${safe(b.class)})`);
  lines.push(`  Risk: ${safe(plan.risk)}`);
  if (plan.permissions.length === 0) lines.push("Permissions: none");
  else {
    lines.push(`Permissions (${plan.permissions.length}):`);
    for (const p of plan.permissions) lines.push(`  [${safe(p.risk)}] ${permissionText(p.permission)}`);
  }
  lines.push(...diffLines(plan));
  for (const m of plan.models ?? []) lines.push(`Model: ${safe(m.id)} (${bytesText(m.bytes)}, ${safe(m.licence)})`);
  const rest = warnings.filter((w) => !(w.code in LOUD) && !HOOK_WARNINGS.has(w.code));
  if (rest.length > 0) {
    lines.push("Also:");
    for (const w of rest) lines.push(`  ${quieter(w)}`);
  }
  if (plan.registryStaleDays != null && !rest.some((w) => w.code === "registryStale")) lines.push(`  Its registry's data is ${safe(plan.registryStaleDays)} days past its expiry`);
  lines.push(...hookLines(plan), ...agentContentLines(plan));
  if (plan.agentFacing === true && plan.action === "update") lines.push("Agent-facing: an update of this plugin is never installed without your approval.");
  lines.push(...agentLines(plan));
  lines.push(`Plan ${safe(plan.planId)} expires ${new Date(plan.expiresAt).toISOString()}`);
  return { lines, thirdPartyCode: warnings.some((w) => w.code === "thirdPartyCode"), copyleft: warnings.some((w) => w.code === "copyleft") };
}

/**
 * The plan's "agents may call this plugin unasked" (8J Task 2), offered when the new version holds
 * `net` or `secrets`: what the record is and how `--agents` changes it. An update that widens what
 * it reaches sets it to ask unless ticked again; one that does not keeps it.
 */
export function agentLines(plan: InstallPlan): string[] {
  const a = plan.agentAccess;
  if (a?.offered !== true) return [];
  const out = ["Agents: it can reach the network or use secrets, so agents ask you before calling it unless you let them."];
  if (a.reset === true) out.push("  This update widens what it can reach, so agents ask you again unless you add --agents allow.");
  else if (a.current === true) out.push("  Agents may call it without asking you now; this update keeps that (--agents ask to change).");
  else out.push("  To let agents call it without asking you, add --agents allow.");
  return out;
}

/** "Agents may call this plugin unasked" as `plugin info` shows it; nothing when it does not apply. */
export function agentsLine(p: InstalledRow): string[] {
  if (p.agentsUnasked === undefined) return [];
  return [p.agentsUnasked ? `  agents: may call it without asking you (finisherd plugin agents ${safe(p.id)} ask to change)` : `  agents: ask you before calling it (finisherd plugin agents ${safe(p.id)} allow to change)`];
}

/** What a version asks for beyond the installed one, in one line: `adds net (origins: …); widens …`. */
export function asksMoreText(d: Pick<PendingUpdate, "added" | "widened" | "riskUp">): string {
  const parts = [
    ...d.added.map((p) => `adds ${permissionText(p as unknown as Permission)}`),
    ...d.widened.map((w) => `widens ${permissionText(w.granted as unknown as Permission)} → ${permissionText(w.asked as unknown as Permission)}`),
    ...(d.riskUp ? ["its risk goes up"] : []),
  ];
  return parts.join("; ");
}

/**
 * An update that waits for the person because it asks for more (owner decision 2026-11-30,
 * Gitea #877), as `plugin ls` and `plugin info` show it under the plugin; nothing without one.
 */
export function pendingLines(p: Pick<InstalledRow, "id" | "pendingUpdate">): string[] {
  const u = p.pendingUpdate;
  if (u === undefined) return [];
  return [`  !! ${pendingText({ id: p.id, ...u })}`];
}

/**
 * "@x 1.2.0 is available and asks for more: adds net (…) — run `finisherd plugin update @x@1.2.0`
 * to review". The command names the version the diff is of: a plain `plugin update` plans the
 * newest, which a later listing may have moved past this record (review, codex).
 */
export const pendingText = (u: { readonly id: string; readonly version: string } & Pick<PendingUpdate, "added" | "widened" | "riskUp">): string =>
  `${safe(u.id)} ${safe(u.version)} is available and asks for more: ${asksMoreText(u)} — run \`finisherd plugin update ${safe(u.id)}@${safe(u.version)}\` to review`;

/** A bundled plugin the app update replaced with a version that asks for more (#877, option (a)): the one-time notice. */
export const bundledAsksMoreText = (b: { readonly id: string; readonly version: string; readonly asksMore: BundledAsksMore }): string =>
  `!! the Finisher update replaced ${safe(b.id)} ${safe(b.asksMore.from)} with ${safe(b.version)}, which asks for more: ${asksMoreText(b.asksMore)}`;

/** Who disabled a row, as a line's state goes on (8I Task 9). */
const BY: Readonly<Record<NonNullable<InstalledRow["disabledBy"]>, string>> = {
  person: "disabled by a person",
  advisory: "disabled by a signed advisory",
  storeMissing: "disabled: plugin files missing",
};

/** What an advisory's disable holds of a code plugin (a content pack has no hooks). */
const HELD = " (its blocking hooks fail closed until you disable it or update it)";

/** One installed plugin as a line. */
export function installedLine(p: InstalledRow): string {
  const base = p.state === "active" ? (p.enabled ? "enabled" : "disabled") : p.state;
  const by = p.disabledBy === undefined ? "" : `${BY[p.disabledBy]}${p.disabledBy === "advisory" && p.kind === "code" ? HELD : ""}`;
  const state = p.enabled || p.disabledBy === undefined ? base : p.state === "active" || p.state === "disabled" ? by : `${base}, ${by}`;
  const of = whatItIs.ofRow(p);
  const from = "registry" in of ? ` from ${safe(of.registry)}` : ` (${safe(of.source)})`;
  return `${safe(p.id)} ${safe(p.version)}  ${safe(p.kind)}  ${safe(state)}${p.autoUpdate ? "  auto-update" : ""}${from}${p.registryStaleDays === undefined ? "" : `  registry ${safe(p.registryStaleDays)} days stale`}`;
}

/**
 * An installed plugin's crash loops in one project or one library (8J Task 1), a line each,
 * with what ends it: a project's its own enable; a library's only the server-wide one, which
 * ends every other loop of the plugin too.
 */
export function loopLines(p: InstalledRow): string[] {
  return (p.problems ?? []).map((l) => {
    const since = new Date(l.startedAt).toISOString();
    return l.projectId !== undefined
      ? `  !! crash loop in project ${safe(l.projectId)} since ${since}: finisherd plugin enable ${safe(p.id)} --project ${safe(l.projectId)}`
      : `  !! crash loop for library ${safe(l.libraryId ?? "?")} since ${since}: finisherd plugin enable ${safe(p.id)} (ends every crash loop of it)`;
  });
}

/**
 * A search hit as lines: the hit, then why this host would refuse it, indented: its host API
 * (`incompatible`, the `PLUGIN_HOST_API` details, #428), then its platform (`platformExcluded`,
 * the `PLUGIN_PLATFORM` details, #481), then its Node range (`nodeExcluded`, the
 * `PLUGIN_NODE_VERSION` details, #535), then signed metadata this host does not understand
 * (`needsNewerHost`, #652). The host API range is named as a need only when nothing is
 * missing: with `missing` it may admit this host.
 */
export function listingLines(l: Listing): string[] {
  const line = `${safe(l.id)} ${safe(l.latest)}  ${safe(l.kind)}  ${safe(l.license)}  registry ${safe(l.registryId)}`;
  const out = [line];
  const i = l.incompatible;
  if (i != null) {
    const missing = i.missing ?? [];
    const why =
      missing.length === 0
        ? `needs host API ${safe(i.wanted)} (this host ${safe(i.host)})`
        : `requires ${missing.map(safe).join(", ")}, which this host lacks (host API ${safe(i.wanted)}, this host ${safe(i.host)})`;
    out.push(`  not installable here: ${why}`);
  }
  const p = l.platformExcluded;
  if (p != null) out.push(`  not installable here: runs on ${p.platforms.map(safe).join(", ")} (this host ${safe(p.platform)})`);
  const n = l.nodeExcluded;
  if (n != null) out.push(`  not installable here: needs Node ${safe(n.wanted)} (this host ${safe(n.node)})`);
  if (l.needsNewerHost != null) out.push(`  not installable here: ${newerHostText(l.needsNewerHost.keys)}`);
  return out;
}

/** Why a version needs a newer Finisher (#652): the signed keys this host does not understand. */
function newerHostText(keys: ReadonlyArray<string>): string {
  return `needs a newer Finisher (does not understand ${keys.map(safe).join(", ")})`;
}

/** A registry as lines for `registry ls` and `registry status`. */
export function registryLines(e: RegistryEntry): string[] {
  const last = e.lastRefresh === undefined ? "never refreshed" : `refreshed ${new Date(e.lastRefresh.endedAt).toISOString()}${e.lastRefresh.ok ? "" : ` (failed: ${safe(e.lastRefresh.code ?? "error")})`}`;
  const stale = e.staleDays == null ? "" : `, ${safe(e.staleDays)} days past expiry (up to ${safe(e.maxStaleDays)} allowed)`;
  return [
    `${safe(e.id)}  ${safe(e.path ?? "")}`,
    `  root ${safe(e.rootSha256)}`,
    `  ${safe(e.pluginsTotal)} plugins, ${safe(e.advisoriesTotal)} advisories, ${last}${stale}`,
  ];
}

/** What a plugin's registries sign about it, for `plugin info`. */
export function infoLines(id: string, installed: InstalledRow | undefined, registries: ReadonlyArray<PluginInfo>): string[] {
  const out = [safe(id)];
  out.push(installed === undefined ? "  not installed" : `  installed: ${installedLine(installed)}`);
  if (installed !== undefined) out.push(...agentsLine(installed), ...pendingLines(installed), ...loopLines(installed).map((l) => `  ${l}`));
  for (const r of registries) {
    out.push(`  registry ${safe(r.registryId)}:`);
    for (const v of r.versions) out.push(`    ${safe(v.version)}  ${safe(v.kind)}  ${safe(v.license)}  ${bytesText(v.bytesUnpacked)}${v.yanked ? "  YANKED" : ""}${v.needsNewerHost == null ? "" : `  ${newerHostText(v.needsNewerHost.keys)}`}`);
    for (const a of r.advisories) out.push(`    advisory ${safe(a.id)} (${safe(a.severity)}, ${safe(a.action)}): ${safe(a.summary)}`);
  }
  if (registries.length === 0) out.push("  no registry lists it");
  return out;
}
