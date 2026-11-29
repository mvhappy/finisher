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
// write folders (`filesystem.allowWrite`), extra read holes (`filesystem.allowRead` beyond
// Finisher's own, #189: they re-open what its `Read` denies refuse) and extra connections (Unix sockets,
// `allowAllUnixSockets`, local hosts or ports in `allowedDomains`) are loosened; other domains
// are extra websites. The answer names no sources, so the managed settings file and its
// drop-ins are read (`settingsSources`, outside the CLI home); finisherd never reads a file under
// the CLI home (spec §8.6.1, review B1), so a loosening no managed file holds is named "your
// Claude settings" (user or project settings), after the policy's non-file sources when listed.
// The answer also hides `allowLocalBinding`, `enableWeakerNestedSandbox` and the proxy ports:
// Finisher's `--settings` pins the first two to false (a flag scalar wins over the user's), and
// a managed file's value of any of them (a policy outranks the flags) is loosened.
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
  /** `fs_allow_read` (2.1.325 to 2.1.330; absent in an older answer): holes in the read denies. */
  readonly allowRead: readonly string[];
  /** `ignored_glob_patterns`: rules the CLI's sandbox drops (Linux reads `* ? [ ]` as globs it may not apply); absent: none. */
  readonly ignoredGlobs: readonly string[];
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
  const read = r.fs_allow_read === undefined ? [] : strings(r.fs_allow_read);
  const ignored = r.ignored_glob_patterns === undefined ? [] : strings(r.ignored_glob_patterns);
  if (read === undefined || ignored === undefined || excluded === undefined || write === undefined || sockets === undefined || domains === undefined) return undefined;
  return {
    enabled: b.enabled,
    ...(typeof b.unavailable_reason === "string" && b.unavailable_reason !== "" ? { unavailableReason: b.unavailable_reason } : {}),
    autoAllow: b.mode === "auto-allow",
    unsandboxedFallback: b.unsandboxed_fallback === true,
    excludedCommands: excluded,
    allowWrite: write,
    allowRead: read,
    ignoredGlobs: ignored,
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

/** The managed settings Claude Code reads (the file and its drop-ins): never a file under the CLI home (module docs). */
export function settingsSources(os: NodeJS.Platform): string[] {
  const managed = os === "darwin" ? "/Library/Application Support/ClaudeCode" : "/etc/claude-code";
  return [posix.join(managed, "managed-settings.json"), posix.join(managed, "managed-settings.d")];
}

/** Where a loosening no managed file holds came from. */
const YOURS = "your Claude settings";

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

/** An IPv4 literal in any spelling `inet_aton` takes (`127.1`, `2130706433`, `0x7f000001`, `0177.0.0.1`), as a number. */
function ipv4(host: string): number | undefined {
  const parts = host.split(".");
  if (parts.length > 4) return undefined;
  const nums = parts.map((p) => (/^0x[0-9a-f]+$/.test(p) ? Number.parseInt(p.slice(2), 16) : /^0[0-7]*$/.test(p) ? Number.parseInt(p, 8) : /^[1-9]\d*$/.test(p) ? Number(p) : Number.NaN));
  if (nums.some((n) => !Number.isFinite(n))) return undefined;
  const last = nums.at(-1)!;
  const head = nums.slice(0, -1);
  if (head.some((n) => n > 255) || last >= 2 ** (8 * (5 - nums.length))) return undefined;
  return head.reduce((acc, n, i) => acc + n * 2 ** (24 - 8 * i), 0) + last;
}

/** An IPv6 literal as the URL parser writes it (`0:0:0:0:0:ffff:7f00:1` is `::ffff:7f00:1`); as given if it is none. */
function canonicalV6(host: string): string {
  try {
    return new URL(`http://[${host}]/`).hostname.slice(1, -1);
  } catch {
    return host;
  }
}

/**
 * A domain that names this machine: loopback in any spelling (IPv4 short, decimal, hex or octal
 * forms, IPv4-mapped IPv6 in dotted or hex form), the unspecified addresses, `localhost` (with a trailing dot too) and
 * its subdomains, or any host (`*`): a connection, not a website. A name that resolves here, or
 * the machine's LAN address, is not caught (spec, a residual).
 */
export function localHost(domain: string): boolean {
  let host = (domain.startsWith("[") ? domain.slice(1, domain.indexOf("]")) : domain.replace(/:\d+$/, "")).toLowerCase();
  if (host.endsWith(".") && host !== ".") host = host.slice(0, -1);
  if (host === "*" || host === "localhost" || host.endsWith(".localhost")) return true;
  if (host.includes(":")) host = canonicalV6(host);
  const mapped = /^::ffff:(.+)$/.exec(host)?.[1];
  if (host === "::1" || host === "::" || /^0*:(0*:)*0*1?$/.test(host)) return true;
  const hex = mapped === undefined ? undefined : /^([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(mapped);
  const v4 = hex ? Number.parseInt(hex[1]!, 16) * 65536 + Number.parseInt(hex[2]!, 16) : ipv4(mapped ?? host);
  return v4 !== undefined && (v4 === 0 || Math.floor(v4 / 2 ** 24) === 127);
}

/**
 * Which of Finisher's `Read` deny `rules` the sandbox ignores (review S2), and what the merged posture `d` loosened beyond Finisher's `keys` (module docs), each named with
 * where it came from, and the extra websites.
 */
export function classifyPosture(d: SandboxDialog, keys: SandboxSettings, sources: readonly SettingsSource[], rules: readonly string[] = []): Posture {
  if (!d.enabled) return { started: false, ...(d.unavailableReason === undefined ? {} : { reason: d.unavailableReason }), loosened: [], sites: [] };
  // Finisher's own `Read` denies the sandbox drops (review S2), named in any form it may list them.
  const forms = new Set(
    rules.flatMap((r) => {
      const inner = /^Read\((.*)\)$/.exec(r)?.[1];
      return inner === undefined ? [r] : [r, inner, inner.replace(/^\/\//, "/")];
    }),
  );
  const ignored = d.ignoredGlobs.filter((g) => forms.has(g));
  const policy = d.policyOrigins.filter((o) => o !== "file");
  const elsewhere = [...(policy.length > 0 ? [`managed policy (${policy.join(", ")})`] : []), YOURS];
  /** The managed files holding `values` (or a true flag), then `elsewhere` for what none holds. */
  const from = (setting: string, values?: readonly string[]): string[] => {
    const held = (v: unknown) => (values === undefined ? v === true : Array.isArray(v) ? values.filter((x) => v.includes(x)) : []);
    const files = sources.filter((s) => { const h = held(at(s.settings, setting)); return h === true || (Array.isArray(h) && h.length > 0); }).map((s) => s.file);
    const covered = values === undefined ? files.length > 0 : values.every((x) => sources.some((s) => { const v = at(s.settings, setting); return Array.isArray(v) && v.includes(x); }));
    return covered ? files : [...files, ...elsewhere];
  };
  const listed = (setting: string, values: readonly string[]): Loosened[] => (values.length === 0 ? [] : [{ setting, values, from: from(setting, values) }]);
  const flag = (setting: string, on: boolean): Loosened[] => (on ? [{ setting, from: from(setting) }] : []);
  /** A scalar the answer hides: loosened where a managed file sets it (it outranks Finisher's `--settings`). */
  const managedOnly = (setting: string, loose: (v: unknown) => boolean): Loosened[] => {
    const hits = sources.filter((s) => loose(at(s.settings, setting)));
    if (hits.length === 0) return [];
    const v = at(hits[0]!.settings, setting);
    return [{ setting, ...(typeof v === "number" ? { values: [String(v)] } : {}), from: hits.map((s) => s.file) }];
  };
  const ours = new Set([...(keys.network?.allowedDomains ?? []), ...(keys.network?.allowUnixSockets ?? [])]);
  const domains = d.allowedDomains.filter((x) => !ours.has(x));
  // Finisher's own holes in its `Read` denies (#189); any other re-opens a denied read.
  const holes = new Set(keys.filesystem?.allowRead ?? []);
  const port = (v: unknown) => typeof v === "number";
  const loosened = [
    ...listed("sandbox.excludedCommands", d.excludedCommands),
    ...flag("sandbox.autoAllowBashIfSandboxed", d.autoAllow),
    ...flag("sandbox.allowUnsandboxedCommands", d.unsandboxedFallback),
    // Finisher's own write hole, the session's CLI temporary directory (#189), is no loosening.
    ...listed("sandbox.filesystem.allowWrite", d.allowWrite.filter((x) => !(keys.filesystem?.allowWrite ?? []).includes(x))),
    ...listed("sandbox.filesystem.allowRead", d.allowRead.filter((x) => !holes.has(x))),
    ...listed("sandbox.network.allowUnixSockets", d.unixSockets.filter((x) => !ours.has(x))),
    ...flag("sandbox.network.allowAllUnixSockets", d.allowAllUnixSockets),
    ...managedOnly("sandbox.network.allowLocalBinding", (v) => v === true),
    ...managedOnly("sandbox.enableWeakerNestedSandbox", (v) => v === true),
    ...managedOnly("sandbox.network.httpProxyPort", port),
    ...managedOnly("sandbox.network.socksProxyPort", port),
    ...listed("sandbox.network.allowedDomains", domains.filter(localHost)),
  ];
  return { started: true, loosened, sites: domains.filter((x) => !localHost(x)), ignored };
}
