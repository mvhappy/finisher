// The host session's request filter (first-class spec §5.8 item 5; Fable judgement P8,
// 2026-11-28; plan 8K Task 16): what the desktop shell's own session calls from
// `webRequest.onBeforeRequest`. The TypeScript twin of `fin-plugin-api`'s `panel::host_filter`,
// held to the same golden cases (`PANEL_TABLES.hostOriginCases`, `hostFilterCases`). Allowed:
// the app's own scheme (`PANEL_TABLES.hostAppOrigin`) and the connected `finisherd`'s origin, by
// `http`/`ws` (or `https`/`wss`) on its host and port; everything else is cancelled. The
// `finisherd` origin is a literal (loopback, a remote `finisherd`'s IP literal, a tunnel's
// loopback origin): `hostFilterFor` refuses a name (fc §5.11 item 14), so no case admits one.
import { PANEL_TABLES } from "../generated/panel-tables.ts";
import { plainPath, splitUrl } from "./url.ts";
import type { PanelRequest } from "./filter.ts";

/** A `finisherd` origin the host filter admits. */
export interface HostFilter {
  readonly secure: boolean;
  /** The host by value (`hostKey`): two spellings of one address are one host. */
  readonly host: string;
  readonly port: number;
}

/** Why `hostFilterFor` refused an origin. */
export class HostOriginRefused extends Error {
  readonly reason: "shape" | "name" | "unspecified";
  constructor(reason: "shape" | "name" | "unspecified", origin: string) {
    super(`a finisherd origin for the host filter is http(s)://<IP literal or localhost>[:port] (${reason}): ${JSON.stringify(origin)}`);
    this.name = "HostOriginRefused";
    this.reason = reason;
  }
}

function hostPort(authority: string): { host: string; port: number | undefined } | undefined {
  if (authority.includes("@")) return undefined;
  let host: string;
  let port: string | undefined;
  if (authority.startsWith("[")) {
    const close = authority.indexOf("]");
    if (close < 0) return undefined;
    host = authority.slice(0, close + 1);
    const after = authority.slice(close + 1);
    if (after !== "") {
      if (!after.startsWith(":")) return undefined;
      port = after.slice(1);
    }
  } else {
    const colon = authority.indexOf(":");
    host = colon < 0 ? authority : authority.slice(0, colon);
    port = colon < 0 ? undefined : authority.slice(colon + 1);
  }
  if (port === undefined) return { host, port: undefined };
  if (!/^[0-9]{1,5}$/.test(port)) return undefined;
  const n = Number(port);
  return n >= 1 && n <= 65535 ? { host, port: n } : undefined;
}

function ipv4(s: string): number[] | undefined {
  const parts = s.split(".");
  if (parts.length !== 4) return undefined;
  if (!parts.every((p) => /^(0|[1-9][0-9]{0,2})$/.test(p) && Number(p) <= 255)) return undefined;
  return parts.map(Number);
}

/** An IPv6 address's eight groups (RFC 4291 text, an embedded IPv4 tail allowed), or `undefined`. */
function ipv6(s: string): number[] | undefined {
  const halves = s.split("::");
  if (halves.length > 2) return undefined;
  // An IPv4 tail is the address's last 32 bits: allowed only at the very end.
  const groups = (h: string, tailAllowed: boolean): number[] | undefined => {
    if (h === "") return [];
    const out: number[] = [];
    const words = h.split(":");
    for (let i = 0; i < words.length; i++) {
      const w = words[i]!;
      if (tailAllowed && i === words.length - 1 && w.includes(".")) {
        const v4 = ipv4(w);
        if (v4 === undefined) return undefined;
        out.push((v4[0]! << 8) | v4[1]!, (v4[2]! << 8) | v4[3]!);
      } else if (/^[0-9a-fA-F]{1,4}$/.test(w)) out.push(parseInt(w, 16));
      else return undefined;
    }
    return out;
  };
  const head = groups(halves[0]!, halves.length === 1);
  if (head === undefined) return undefined;
  if (halves.length === 1) return head.length === 8 ? head : undefined;
  const tail = groups(halves[1]!, true);
  if (tail === undefined || head.length + tail.length > 7) return undefined;
  return [...head, ...Array<number>(8 - head.length - tail.length).fill(0), ...tail];
}

/**
 * A URL host by value (the twin of Rust's `HostAddr`): `v4:<a.b.c.d>`, `v6:<eight groups>` or
 * `localhost` (lower case, as Chromium writes it); `undefined` for a name or a malformed literal.
 */
function hostKey(host: string): string | undefined {
  const v4 = ipv4(host);
  if (v4 !== undefined) return `v4:${v4.join(".")}`;
  if (host.startsWith("[")) {
    const v6 = host.endsWith("]") ? ipv6(host.slice(1, -1)) : undefined;
    return v6 === undefined ? undefined : `v6:${v6.join(":")}`;
  }
  return host === "localhost" ? "localhost" : undefined;
}

/** The host filter for a `finisherd` origin; throws `HostOriginRefused` for a name. */
export function hostFilterFor(origin: string): HostFilter {
  const s = splitUrl(origin);
  if (s === undefined || (s.scheme !== "http" && s.scheme !== "https") || s.rest !== "") throw new HostOriginRefused("shape", origin);
  const secure = s.scheme === "https";
  const hp = hostPort(s.authority);
  if (hp === undefined) throw new HostOriginRefused("shape", origin);
  const key = hostKey(hp.host);
  if (key === undefined) throw new HostOriginRefused(hp.host.startsWith("[") ? "shape" : "name", origin);
  if (key === "v4:0.0.0.0" || key === "v6:0:0:0:0:0:0:0:0") throw new HostOriginRefused("unspecified", origin);
  return { secure, host: key, port: hp.port ?? (secure ? 443 : 80) };
}

/** Whether the host session lets the request through, with `finisherd` at `filter`'s origin. */
export function hostRequestAllowedBy(filter: HostFilter, request: PanelRequest): boolean {
  const s = splitUrl(request.url);
  if (s === undefined || !plainPath(s.rest)) return false;
  if (`${s.scheme}://${s.authority}` === PANEL_TABLES.hostAppOrigin) return true;
  const [web, socket, dflt] = filter.secure ? ["https", "wss", 443] : ["http", "ws", 80];
  if (s.scheme !== web && s.scheme !== socket) return false;
  const hp = hostPort(s.authority);
  return hp !== undefined && hostKey(hp.host) === filter.host && (hp.port ?? dflt) === filter.port;
}

/** Whether the host session lets the request through, `finisherdOrigin` the connected one's. */
export function hostRequestAllowed(finisherdOrigin: string, request: PanelRequest): boolean {
  return hostRequestAllowedBy(hostFilterFor(finisherdOrigin), request);
}
