// The media job results as the answers name them (#771, the second sanctioned pre-release pass;
// arch D39, agent spec §11.2). A worker's result is stored in its job row as the worker wrote it,
// and a cache keeps its own: stored shapes never change, so each key that broke one type per key
// across the outputs is renamed only here, as the answer leaves the server (as #571 did for
// `frames` → `stills`). Each rename keeps the key's place and touches an object only where the
// old key is there, so a value already in its wire form passes unchanged.

type Obj = Record<string, unknown>;

const isObj = (v: unknown): v is Obj => v !== null && typeof v === "object" && !Array.isArray(v);

/** `o` with each key of `names` renamed, in place in the key order; anything else as it is. */
export function renameKeys(o: unknown, names: Readonly<Record<string, string>>): unknown {
  if (!isObj(o) || !Object.keys(names).some((k) => k in o)) return o;
  return Object.fromEntries(Object.entries(o).map(([k, v]) => [names[k] ?? k, v]));
}

/** `o` with its member `key` replaced by `f` of it (when present). */
function at(o: unknown, key: string, f: (v: unknown) => unknown): unknown {
  if (!isObj(o) || !(key in o)) return o;
  return { ...o, [key]: f(o[key]) };
}

const each = (f: (v: unknown) => unknown) => (l: unknown): unknown => (Array.isArray(l) ? l.map(f) : l);

/** A GPU adapter (`GpuAdapter`): its PCI device id as `deviceId`, as `AdapterId` names it (`device` is a device's view elsewhere). */
export const adapterWire = (a: unknown): unknown => renameKeys(a, { device: "deviceId" });

/** A job's worker diagnostics (`JobMedia`): the frame-size bucket as `resolutionClass` (`resolution` is a frame size elsewhere). */
export const jobMediaWire = (m: unknown): unknown => renameKeys(m, { resolution: "resolutionClass" });

/** A look frame (`LookFrame`): its file's path as `path`, the plan's digest as `planDigest` (`file` and `plan` are objects elsewhere). */
const lookFrameWire = (f: unknown): unknown => renameKeys(f, { file: "path", plan: "planDigest" });

/** `media.look`'s answer of a `LookResult`: `frames` as `stills` (#571), and each part's renames (#771). */
export function lookWire(result: unknown): unknown {
  if (!isObj(result) || !("frames" in result)) return result;
  const { frames, ...rest } = result;
  const out = { stills: each(lookFrameWire)(frames), ...rest };
  return at(at(out, "adapter", adapterWire), "stats", (s) => at(s, "media", jobMediaWire));
}

/** One mix's statistics (`ListenStats`): the loudness range as `loudnessRange`, the first clipped sample's timeline position as `firstPosition` (`…At` is a wall-clock time). */
export const listenStatsWire = (s: unknown): unknown =>
  at(renameKeys(s, { range: "loudnessRange" }), "clipped", (c) => renameKeys(c, { firstAt: "firstPosition" }));

/** `media.listen`'s answer of a `ListenResult` (#771): the statistics, a note's item speed as `itemSpeed` (`speed` is a number elsewhere) and the job's diagnostics. */
export function listenWire(result: unknown): unknown {
  let out = at(result, "mix", listenStatsWire);
  out = at(out, "tracks", each((t) => at(t, "stats", listenStatsWire)));
  out = at(out, "notes", each((n) => renameKeys(n, { speed: "itemSpeed" })));
  return at(out, "stats", (s) => at(s, "media", jobMediaWire));
}

/** A capability row (`CodecCaps`, `AudioCodecCaps`): its codec profile's name as `codecProfile` (`profile` is a number elsewhere). */
const capRowWire = (r: unknown): unknown => renameKeys(r, { profile: "codecProfile" });

/** An encoder row: its export quality's one guidance line as `qualityGuidance` (`guidance` is a list elsewhere). */
const encoderWire = (e: unknown): unknown => at(e, "exportQuality", (q) => renameKeys(q, { guidance: "qualityGuidance" }));

/**
 * `media.capabilities`' answer (#771): the rows', the encoders' and the GPU's renames, and the
 * worker's as `workerInfo` (#571, as `fin media caps` names it: `worker` is a sandbox profile's
 * state elsewhere; `audio` → `audioCodecs` is #571's too, `capsAnswer`).
 */
export function capsWire(report: unknown): unknown {
  let out = renameKeys(report, { worker: "workerInfo" });
  out = at(out, "codecs", each(capRowWire));
  out = at(out, "audio", each(capRowWire));
  out = at(out, "audioCodecs", each(capRowWire));
  out = at(out, "encoders", each(encoderWire));
  return at(out, "gpu", adapterWire);
}

/** A source's HDR metadata (`HdrInfo`): the mastering display's primaries as `displayPrimaries` (`primaries` is a colour's name elsewhere). */
export const hdrWire = (h: unknown): unknown => at(h, "mastering", (m) => renameKeys(m, { primaries: "displayPrimaries" }));


/** A loudness measurement (`LoudnessMeasured`): its range as `loudnessRange`. */
const measuredWire = (m: unknown): unknown => renameKeys(m, { range: "loudnessRange" });

/**
 * An export report (`ExportReport`) as answered, `fin`'s `render_report` (`media_wire.rs`): #571's
 * `size` → `dimensions` and `template` → `templateRef` (a count of bytes and a template's name
 * elsewhere), the template's `templateVersion`; the tracks' encoder as `encoderName`, the video's
 * profile as `codecProfile`, the audio's rate as `sampleRate`, its loudness as `measuredBefore`,
 * `measuredAfter` and `loudnessTarget`; the plan's and the mix's digests as `planDigest` and
 * `mixDigest` (#771).
 */
function reportWire(r: unknown): unknown {
  let out = renameKeys(r, { size: "dimensions", template: "templateRef" });
  out = at(out, "templateRef", (t) => renameKeys(t, { version: "templateVersion" }));
  out = at(out, "video", (v) => renameKeys(v, { encoder: "encoderName", profile: "codecProfile" }));
  out = at(out, "audio", (a) =>
    at(renameKeys(a, { encoder: "encoderName", rate: "sampleRate" }), "loudness", (l) => {
      const named = renameKeys(l, { before: "measuredBefore", after: "measuredAfter", target: "loudnessTarget" });
      return at(at(named, "measuredBefore", measuredWire), "measuredAfter", measuredWire);
    }),
  );
  return at(out, "digests", (d) => renameKeys(d, { plan: "planDigest", mix: "mixDigest" }));
}

/** `media.render`'s answer of a `RenderResult` (#740 review B1): the report's renames, and its job diagnostics' (`media`). */
export const renderWire = (result: unknown): unknown => at(at(result, "report", reportWire), "media", jobMediaWire);
