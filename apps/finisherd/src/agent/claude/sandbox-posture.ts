// The session's own check of Claude Code's Bash sandbox (Gitea #296, owner Q3 and Q6;
// `bash-sandbox.ts`). Claude Code merges array settings across sources, so the user's own
// `settings.json` (or a managed policy) can widen what Finisher's `--settings` narrow; scalars
// from `--settings` win over the user's. Each instance therefore asks its own CLI the control
// request `get_sandbox_dialog` (stream-json, free, answered unsigned: verified on 2.1.327), which
// returns the merged, enforced posture:
//   `{enabled, unavailable_reason?, mode: "regular" | "auto-allow", unsandboxed_fallback,
//     excluded_commands, policy_origins, restrictions: {fs_allow_write, unix_sockets,
//     allow_all_unix_sockets, network_allowed_domains, …}}`.
// `classifyPosture` compares it with Finisher's keys (owner Q3): commands that skip the sandbox
// (`excludedCommands`, a policy's `allowUnsandboxedCommands` or `autoAllowBashIfSandboxed`), extra
// write folders (`filesystem.allowWrite`) and extra connections (Unix sockets,
// `allowAllUnixSockets`, `allowLocalBinding`, local hosts or ports in `allowedDomains`) are
// loosened; other domains are extra websites. The answer has no sources and no
// `allowLocalBinding`, so the settings files are read too (`settingsSources`: the managed file and
// its drop-ins, then the user's): each loosening names the files holding it, else the policy's
// sources (`policy_origins`), else `unknown`.
import { readdir, readFile } from "node:fs/promises";
import { join, posix } from "node:path";
import type { Loosened, Posture, SandboxSettings } from "./bash-sandbox.ts";

/** `get_sandbox_dialog`'s answer, the parts the check reads. */
export interface SandboxDialog {
  readonly enabled: boolean;
  readonly unavailableReason?: string;
  readonly autoAllow: boolean;
  readonly unsandboxedFallback: boolean;
  readonly excludedCommands: readonly string[];
  readonly allowWrite: readonly string[];
  readonly unixSockets: readonly string[];
  readonly allowAllUnixSockets: boolean;
  readonly allowedDomains: readonly string[];
  readonly policyOrigins: readonly string[];
}

const strings = (v: unknown): string[] | undefined => (Array.isArray(v) && v.every((x) => typeof x === "string") ? (v as string[]) : undefined);

/** The answer as read; undefined when it is not one (an older CLI, an error, a fake's `{}`). */
export function parseSandboxDialog(body: unknown): SandboxDialog | undefined {
  if (body === null || typeof body !== "object") return undefined;
  const b = body as Record<string, unknown>;
  const r = b.restrictions as Record<string, unknown> | undefined;
  if (typeof b.enabled !== "boolean" || r === null || typeof r !== "object") return undefined;
  const excluded = strings(b.excluded_commands);
  const write = strings(r.fs_allow_write);
  const sockets = strings(r.unix_sockets);
  const domains = strings(r.network_allowed_domains);
  if (excluded === undefined || write === undefined || sockets === undefined || domains === undefined) return undefined;
  return {
    enabled: b.enabled,
    ...(typeof b.unavailable_reason === "string" && b.unavailable_reason !== "" ? { unavailableReason: b.unavailable_reason } : {}),
    autoAllow: b.mode === "auto-allow",
    unsandboxedFallback: b.unsandboxed_fallback === true,
    excludedCommands: excluded,
    allowWrite: write,
    unixSockets: sockets,
    allowAllUnixSockets: r.allow_all_unix_sockets === true,
    allowedDomains: domains,
    policyOrigins: strings(b.policy_origins) ?? [],
  };
}

/** One settings file as read. */
export interface SettingsSource {
  readonly file: string;
  readonly settings: unknown;
}

/** The files Claude Code reads under `--setting-sources user` besides Finisher's: the managed file, its drop-ins, the user's. */
export function settingsSources(os: NodeJS.Platform, env: Readonly<Record<string, string | undefined>>): string[] {
  const managed = os === "darwin" ? "/Library/Application Support/ClaudeCode" : "/etc/claude-code";
  const config = env.CLAUDE_CONFIG_DIR !== undefined && env.CLAUDE_CONFIG_DIR !== "" ? env.CLAUDE_CONFIG_DIR : posix.join(env.HOME ?? "", ".claude");
  return [posix.join(managed, "managed-settings.json"), posix.join(managed, "managed-settings.d"), posix.join(config, "settings.json")];
}

/** Each path read (a directory: its `*.json` files, sorted); a missing or unreadable one is skipped. */
export async function readSettingsSources(paths: readonly string[]): Promise<SettingsSource[]> {
  const out: SettingsSource[] = [];
  const read = async (file: string) => {
    try {
      out.push({ file, settings: JSON.parse(await readFile(file, "utf8")) as unknown });
    } catch {
      // absent or not JSON: Claude Code does not apply it either
    }
  };
  for (const p of paths) {
    let names: string[] | undefined;
    try {
      names = (await readdir(p)).filter((n) => n.endsWith(".json")).sort();
    } catch {
      names = undefined;
    }
    if (names === undefined) await read(p);
    else for (const n of names) await read(join(p, n));
  }
  return out;
}

/** The value at a dotted path of one source's settings. */
function at(settings: unknown, path: string): unknown {
  let v: unknown = settings;
  for (const k of path.split(".")) v = v !== null && typeof v === "object" ? (v as Record<string, unknown>)[k] : undefined;
  return v;
}

/** A domain that names this machine (a loopback address, `localhost`, any host, an unspecified one): a connection, not a website. */
export function localHost(domain: string): boolean {
  const host = (domain.startsWith("[") ? domain.slice(1, domain.indexOf("]")) : domain.replace(/:\d+$/, "")).toLowerCase();
  return host === "*" || host === "localhost" || host.endsWith(".localhost") || /^127\.\d+\.\d+\.\d+$/.test(host) || host === "::1" || host === "0.0.0.0" || host === "::";
}

/**
 * What the merged posture `d` loosened beyond Finisher's `keys` (module docs), each named with
 * its sources, and the extra websites.
 */
export function classifyPosture(d: SandboxDialog, keys: SandboxSettings, sources: readonly SettingsSource[]): Posture {
  if (!d.enabled) return { started: false, ...(d.unavailableReason === undefined ? {} : { reason: d.unavailableReason }), loosened: [], sites: [] };
  const policy = d.policyOrigins.length > 0 ? [`managed policy (${d.policyOrigins.join(", ")})`] : ["unknown"];
  const from = (setting: string, holds: (v: unknown) => boolean): string[] => {
    const files = sources.filter((s) => holds(at(s.settings, setting))).map((s) => s.file);
    return files.length > 0 ? files : policy;
  };
  const listed = (setting: string, values: readonly string[]): Loosened[] =>
    values.length === 0 ? [] : [{ setting, values, from: from(setting, (v) => Array.isArray(v) && v.some((x) => values.includes(x as string))) }];
  const flag = (setting: string, on: boolean): Loosened[] => (on ? [{ setting, from: from(setting, (v) => v === true) }] : []);
  const ours = new Set([...(keys.network?.allowedDomains ?? []), ...(keys.network?.allowUnixSockets ?? [])]);
  const domains = d.allowedDomains.filter((x) => !ours.has(x));
  const localBinding = sources.some((s) => at(s.settings, "sandbox.network.allowLocalBinding") === true);
  const loosened = [
    ...listed("sandbox.excludedCommands", d.excludedCommands),
    ...flag("sandbox.autoAllowBashIfSandboxed", d.autoAllow),
    ...flag("sandbox.allowUnsandboxedCommands", d.unsandboxedFallback),
    ...listed("sandbox.filesystem.allowWrite", d.allowWrite),
    ...listed("sandbox.network.allowUnixSockets", d.unixSockets.filter((x) => !ours.has(x))),
    ...flag("sandbox.network.allowAllUnixSockets", d.allowAllUnixSockets),
    ...flag("sandbox.network.allowLocalBinding", localBinding),
    ...listed("sandbox.network.allowedDomains", domains.filter(localHost)),
  ];
  return { started: true, loosened, sites: domains.filter((x) => !localHost(x)) };
}
