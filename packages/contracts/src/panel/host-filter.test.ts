// The host session's request filter's TypeScript twin (plan 8K Task 16), held to the golden
// cases `fin-plugin-api`'s `panel::host_filter` exports.
import { expect, test } from "vitest";
import { PANEL_TABLES } from "../generated/panel-tables.ts";
import { HostOriginRefused, hostFilterFor, hostRequestAllowed } from "./host-filter.ts";

const accepted = (origin: string): boolean => {
  try {
    hostFilterFor(origin);
    return true;
  } catch (e) {
    expect(e).toBeInstanceOf(HostOriginRefused);
    return false;
  }
};

test("host_filter_matches_golden_cases", () => {
  expect(PANEL_TABLES.hostOriginCases.length).toBeGreaterThan(10);
  for (const c of PANEL_TABLES.hostOriginCases) expect(accepted(c.finisherdOrigin), c.finisherdOrigin).toBe(c.accepted);
  expect(PANEL_TABLES.hostFilterCases.length).toBeGreaterThan(20);
  for (const c of PANEL_TABLES.hostFilterCases) {
    expect(hostRequestAllowed(c.finisherdOrigin, { url: c.requestUrl, resourceType: c.resourceType }), `${c.requestUrl} from ${c.finisherdOrigin}`).toBe(c.allowed);
  }
});

test("host_filter_allows_app_scheme_and_finisherd_only", () => {
  const ok = (url: string) => hostRequestAllowed("http://127.0.0.1:7777", { url, resourceType: "xhr" });
  expect(ok(`${PANEL_TABLES.hostAppOrigin}/index.html`)).toBe(true);
  expect(ok("http://127.0.0.1:7777/auth/token")).toBe(true);
  expect(ok("ws://127.0.0.1:7777/rpc")).toBe(true);
  for (const url of [
    "http://127.0.0.1:7778/rpc",
    "http://10.0.0.2:7777/rpc",
    "https://example.com/",
    `${PANEL_TABLES.panelScheme}://h6nayhjojnngs6ehs2s3jq6s4hyacerdgrcvmz3yrgnkxpgn33xq.storyboard.acme/ui/panel.html`,
    `${PANEL_TABLES.frameOrigin}/frame.html`,
  ]) {
    expect(ok(url), url).toBe(false);
  }
});

test("host_filter_refuses_name_origin", () => {
  for (const name of ["http://finisherd.lan:7777", "https://example.com", "http://box:7777"]) {
    expect(() => hostFilterFor(name), name).toThrow(HostOriginRefused);
    expect(() => hostRequestAllowed(name, { url: `${name}/rpc`, resourceType: "xhr" })).toThrow(HostOriginRefused);
  }
  for (const literal of ["http://127.0.0.1:7777", "http://[::1]:7777", "http://localhost:7777", "https://192.168.1.20:7443", "https://[2001:db8::5]:7443", "http://127.0.0.1:53111"]) {
    expect(hostFilterFor(literal).host, literal).not.toBe("");
  }
  expect(() => hostFilterFor("http://0.0.0.0:7777")).toThrow(/unspecified/);
  expect(() => hostFilterFor("http://[::]:7777")).toThrow(/unspecified/);
});

test("resolver_rules_loopback_only", () => {
  // The constant the shell starts the app with, as exported (Rust pins its parse).
  expect(PANEL_TABLES.resolverRules).toBe("MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE ::1, EXCLUDE localhost");
  const rules = PANEL_TABLES.resolverRules.split(",").map((r) => r.trim().split(/\s+/));
  expect(rules.filter((r) => r[0] === "MAP")).toEqual([["MAP", "*", "~NOTFOUND"]]);
  expect(rules.filter((r) => r[0] === "EXCLUDE").map((r) => r[1])).toEqual(PANEL_TABLES.resolverExcludes);
  expect(PANEL_TABLES.resolverExcludes).toEqual(["127.0.0.1", "::1", "localhost"]);
});
