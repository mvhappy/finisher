// The RPC answers typed in #740's review (B2, S2): each is passed through as sent, so typing
// changes no byte, key order included; under `FIN_STRICT_ERRORS=1` (the tests) each is checked
// against its type.
import { Schema } from "effect";
import { afterEach, expect, test } from "vitest";
import * as M from "./media-results.ts";
import * as P from "./plugins.ts";
import * as U from "./plugin-ui.ts";
import * as R from "./rpc-results.ts";

const typed: Record<string, Schema.Top> = {
  "media.look": M.MediaLookSuccess,
  "media.listen": M.MediaListenSuccess,
  "media.capabilities": M.MediaCapabilitiesSuccess,
  "media.probeDeep": M.MediaProbeDeepSuccess,
  "media.render": M.MediaRenderSuccess,
  "media.pcm": M.MediaPcmSuccess,
  "media.waveform": M.MediaWaveformSuccess,
  "media.proxy": M.MediaProxySuccess,
  "media.proxy.status": M.MediaProxyStatusSuccess,
  "media.thumbs": M.MediaThumbsSuccess,
  "media.cache.status": M.MediaCacheStatusSuccess,
  "media.cache.gc": M.MediaCacheGcSuccess,
  "media.matte.encode": M.MediaMatteEncodeSuccess,
  "asset.reprobe": M.AssetReprobeSuccess,
  "diagnostics.status": R.DiagnosticsStatusSuccess,
  "diagnostics.consent": R.DiagnosticsConsentSuccess,
  "diagnostics.purge": R.DiagnosticsPurgeSuccess,
  "eval.frame": R.FramePlanSchema,
  "eval.audio": R.AudioPlanSchema,
  "fonts.status": R.FontStatusSchema,
  "fonts.plan": R.FontsPlanSchema,
  "plugin.commands": R.PluginCommandsSuccess,
  "plugin.ui.contributions": U.PluginUiContributionsSuccess,
  "plugin.ui.actions": U.PluginUiActionsSuccess,
  "plugin.ui.card": U.PluginUiCardSuccess,
  "plugin.ui.edit.list": U.PluginUiEditListSuccess,
  "plugin.search": P.PluginSearchSuccess,
  "plugin.info": P.PluginInfoSuccess,
  "registry.status": P.RegistryStatusSuccess,
  "registry.list": P.RegistryListSuccess,
  "registry.refresh": P.RegistryRefreshSuccess,
  "models.watch": R.ModelEventWire,
};

const was = process.env.FIN_STRICT_ERRORS;
afterEach(() => {
  process.env.FIN_STRICT_ERRORS = was;
});

test("each typed answer is relayed byte for byte, in its writer's key order (S2)", () => {
  process.env.FIN_STRICT_ERRORS = "0";
  // keys out of any schema's order, a member no schema names, a nested object
  const sent = { zeta: 1, alpha: { y: [2, { b: 3, a: 4 }], x: null }, newer: "kept" };
  for (const [id, s] of Object.entries(typed)) {
    expect(JSON.stringify(Schema.encodeUnknownSync(s as Schema.Codec<unknown>)(sent)), id).toBe(JSON.stringify(sent));
    expect(JSON.stringify(Schema.decodeUnknownSync(s as Schema.Codec<unknown>)(sent)), id).toBe(JSON.stringify(sent));
  }
  expect(JSON.stringify(Schema.encodeUnknownSync(R.EmptySuccess)({}))).toBe("{}");
});

test("under the tests' switch each is checked against its type", () => {
  process.env.FIN_STRICT_ERRORS = "1";
  for (const [id, s] of Object.entries(typed)) {
    if (id === "eval.frame" || id === "eval.audio") continue; // stored: any object, kept whole
    expect(() => Schema.encodeUnknownSync(s as Schema.Codec<unknown>)({ zeta: 1 }), id).toThrow();
  }
  expect(() => Schema.encodeUnknownSync(R.EmptySuccess)({ extra: 1 })).toThrow();
  // the stored names are refused where the answer renames them (#771)
  const look = { stills: [], skipped: [], adapter: { adaptersSeen: 1, backend: "vulkan", deviceId: 2, deviceType: "discreteGpu", name: "G", pick: "preferredType", pinSource: "none", pinned: false, software: false, vendor: 1 }, stats: { deviceReused: false, sourcesOpened: 0, sourcesReused: 0, workerJobs: 1 }, rev: 3 };
  expect(JSON.stringify(Schema.encodeUnknownSync(M.MediaLookSuccess)(look))).toBe(JSON.stringify(look));
  // Each answer names the head it draws or measures (#688).
  const { rev: _rev, ...noRev } = look;
  expect(() => Schema.encodeUnknownSync(M.MediaLookSuccess)(noRev)).toThrow();
  expect(() => Schema.encodeUnknownSync(M.MediaLookSuccess)({ job: "j" })).toThrow();
  expect(Schema.encodeUnknownSync(M.MediaListenSuccess)({ job: "j", rev: 3 })).toEqual({ job: "j", rev: 3 });
  expect(() => Schema.encodeUnknownSync(M.MediaLookSuccess)({ ...look, adapter: { ...look.adapter, deviceId: undefined, device: 2 } })).toThrow();
  // a software encoder's row has no export quality (it is optional, as the worker writes it)
  const caps = { codecs: [], encoders: [{ backend: "svt-av1", class: "software", codec: "av1", hw: false, intraOnly: false }], workerInfo: { renderVersion: 4, sandbox: "landlock", version: "0.0.0" }, audioCodecs: [] };
  expect(JSON.stringify(Schema.encodeUnknownSync(M.MediaCapabilitiesSuccess)(caps))).toBe(JSON.stringify(caps));
});
