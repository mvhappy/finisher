// The URL reading the panel predicates share (plan 8K Task 16): the TypeScript twin of
// `fin-plugin-api`'s `panel::{split, plain_path, panel_host}`. A URL is read one way only,
// `<scheme>://<authority><rest>` with the authority ending at the first `/`, `?` or `#`, never
// through WHATWG `URL` (whose normalisation differs from Rust's and between schemes), so the
// Rust and TypeScript twins agree byte for byte on the golden cases.
import type { InstancePackage } from "@finisher/core-types";
import { PANEL_TABLES } from "../generated/panel-tables.ts";

export interface SplitUrl {
  readonly scheme: string;
  readonly authority: string;
  readonly rest: string;
}

/** `<scheme>://<authority><rest>`, or `undefined` (no `://`, or a scheme not lower-case). */
export function splitUrl(url: string): SplitUrl | undefined {
  const at = url.indexOf("://");
  if (at < 0) return undefined;
  const scheme = url.slice(0, at);
  if (!/^[a-z0-9+-]+$/.test(scheme)) return undefined;
  const after = url.slice(at + 3);
  const m = after.search(/[/?#]/);
  const end = m < 0 ? after.length : m;
  return { scheme, authority: after.slice(0, end), rest: after.slice(end) };
}

/**
 * Whether `rest` is an absolute path naming a file plainly: no `\`, control character or space,
 * no encoded dot, slash or backslash, no `.` or `..` segment (its query and fragment unread).
 */
export function plainPath(rest: string): boolean {
  const q = rest.search(/[?#]/);
  const path = q < 0 ? rest : rest.slice(0, q);
  if (!path.startsWith("/")) return false;
  for (let i = 0; i < path.length; i++) {
    const c = path.charCodeAt(i);
    if (c <= 0x20 || c === 0x7f || c === 0x5c) return false;
  }
  if (/%2e|%2f|%5c/i.test(path)) return false;
  return !path.split("/").some((s) => s === "." || s === "..");
}

const DEVICE_NAMES = new Set(["con", "prn", "aux", "nul", ...[1, 2, 3, 4, 5, 6, 7, 8, 9].flatMap((n) => [`com${n}`, `lpt${n}`])]);

function segmentOk(s: string, maxRest: number): boolean {
  return (
    s.length >= 2 &&
    s.length <= maxRest + 1 &&
    /^[a-z0-9][a-z0-9-]*$/.test(s) &&
    !s.includes("--") &&
    !s.endsWith("-") &&
    !DEVICE_NAMES.has(s.toLowerCase())
  );
}

/** A plugin id's two parts (`@<publisher>/<name>`, 8A Decision 2), or `undefined`. */
export function pluginIdParts(id: string): { readonly publisher: string; readonly name: string } | undefined {
  if (!id.startsWith("@")) return undefined;
  const slash = id.indexOf("/");
  if (slash < 0) return undefined;
  const publisher = id.slice(1, slash);
  const name = id.slice(slash + 1);
  return segmentOk(publisher, 38) && segmentOk(name, 63) ? { publisher, name } : undefined;
}

const BASE32 = "abcdefghijklmnopqrstuvwxyz234567";

/** `bytes` in lowercase base32 without padding (RFC 4648). */
export function base32Lower(bytes: Uint8Array): string {
  let out = "";
  let acc = 0;
  let bits = 0;
  for (const b of bytes) {
    acc = ((acc << 8) | b) & 0xffff;
    bits += 8;
    while (bits >= 5) {
      bits -= 5;
      out += BASE32[(acc >> bits) & 31];
    }
  }
  if (bits > 0) out += BASE32[(acc << (5 - bits)) & 31];
  return out;
}

/** An installed package as an instance names it: its id and tree hash (64 lowercase hex). */
export type PanelPackage = Readonly<InstancePackage>;

/** The host of a package's panel origin, `<hash>.<name>.<publisher>`, or `undefined`. */
export function panelHost(pkg: PanelPackage): string | undefined {
  const parts = pluginIdParts(pkg.id);
  if (parts === undefined || !/^[0-9a-f]{64}$/.test(pkg.treeHash)) return undefined;
  const bytes = new Uint8Array(32);
  for (let i = 0; i < 32; i++) bytes[i] = parseInt(pkg.treeHash.slice(2 * i, 2 * i + 2), 16);
  return `${base32Lower(bytes)}.${parts.name}.${parts.publisher}`;
}

/** A package's panel origin, `fin-panel://<hash>.<name>.<publisher>`, or `undefined`. */
export function panelOrigin(pkg: PanelPackage): string | undefined {
  const host = panelHost(pkg);
  return host === undefined ? undefined : `${PANEL_TABLES.panelScheme}://${host}`;
}
