/**
 * The capability probe that chooses the proxy codec (6F Decision 8, spec §12, owner decision 2,
 * provisional). `probeCodecs` asks `VideoDecoder.isConfigSupported` for the two proxy codecs
 * with `prefer-hardware` and `prefer-software`; `preferredCodec` turns the answers into whether
 * the client accepts the server's H.264 (`h264`: it asks `media.proxy` for the server's own proxy,
 * H.264 where the server has a hardware encoder, else AV1) or asks for AV1 by name (`av1`).
 *
 * The answers are **hints, not proof**: the WebCodecs specification lets a browser ignore the
 * hardware preference. They only pick a first choice; correctness comes from an actual decode
 * (`DecoderPool`: the first GOP of an H.264 proxy must configure and decode, else the asset is
 * asked for again as AV1 and `codecFallback` is reported; so is a server whose `media.proxy`
 * refuses H.264 with `CODEC_UNAVAILABLE`). Whether a decode ran in hardware is a
 * host fact (Chromium's media log, 6F Tasks 24–26), never asserted here.
 */

export type ProxyCodec = "av1" | "h264";

/** Where the engine runs: a browser, Electron's default build, or Electron with its open-codecs ffmpeg (no software H.264). */
export type Shell = "browser" | "electron" | "electron-open-codecs";

/** The codec strings probed (the proxies' own: AV1 Main 8-bit level 4.0, H.264 High level 4.0). */
export const PROBE_CODECS = { av1: "av01.0.08M.08", h264: "avc1.640028" } as const;

/** A 1080p frame: what the `1080` proxy decodes at. */
const PROBE_SIZE = { codedWidth: 1920, codedHeight: 1080 } as const;

export interface CodecSupport {
  readonly preferHardware: boolean;
  readonly preferSoftware: boolean;
}

export interface CodecProbe {
  readonly av1: CodecSupport;
  readonly h264: CodecSupport;
}

export type IsConfigSupported = (config: VideoDecoderConfig) => Promise<{ supported?: boolean | undefined }>;

/** `VideoDecoder.isConfigSupported` of this realm, `undefined` without WebCodecs. */
export function defaultIsConfigSupported(): IsConfigSupported | undefined {
  const vd = (globalThis as { VideoDecoder?: { isConfigSupported(c: VideoDecoderConfig): Promise<VideoDecoderSupport> } }).VideoDecoder;
  return vd === undefined ? undefined : (c) => vd.isConfigSupported(c);
}

/** The four answers; a throw (an invalid or unknown config) and a missing WebCodecs are "unsupported". */
export async function probeCodecs(isConfigSupported: IsConfigSupported | undefined = defaultIsConfigSupported()): Promise<CodecProbe> {
  const ask = async (codec: string, hardwareAcceleration: HardwareAcceleration): Promise<boolean> => {
    if (isConfigSupported === undefined) return false;
    try {
      return (await isConfigSupported({ codec, ...PROBE_SIZE, hardwareAcceleration })).supported === true;
    } catch {
      return false;
    }
  };
  const one = async (codec: string): Promise<CodecSupport> => {
    const [preferHardware, preferSoftware] = await Promise.all([ask(codec, "prefer-hardware"), ask(codec, "prefer-software")]);
    return { preferHardware, preferSoftware };
  };
  const [av1, h264] = await Promise.all([one(PROBE_CODECS.av1), one(PROBE_CODECS.h264)]);
  return { av1, h264 };
}

/**
 * Whether the client accepts the server's H.264 proxies (`h264`; the server still picks: its own
 * proxy is AV1 without a hardware H.264 encoder, 6F Task 25), or asks for AV1 (`av1`).
 * H.264 only where `prefer-hardware` is supported, and in the Electron open-codecs shell only
 * then as well (its ffmpeg has no software H.264); everywhere else AV1 (decoded in hardware where
 * the device has it, else by the browser's dav1d). Software H.264 never picks H.264: the desktop
 * rule of spec §12 is about hardware decode, and a browser's software H.264 is not ours to rely
 * on. `shell` is part of the rule's input so that a shell-specific outcome of the spec's open
 * verification (spec §12 *(verify)*, Tasks 24–25) lands here; today every shell follows the same rule.
 */
export function preferredCodec(probe: CodecProbe, shell: Shell): ProxyCodec {
  switch (shell) {
    case "browser":
    case "electron":
    case "electron-open-codecs":
      return probe.h264.preferHardware ? "h264" : "av1";
  }
}

/**
 * The shell of a user agent: Electron names itself (`Electron/<version>`); its open-codecs build
 * cannot be told apart from JavaScript, and the rule above is the same for both.
 */
export function shellOf(userAgent: string | undefined): Shell {
  return userAgent !== undefined && /\bElectron\//.test(userAgent) ? "electron" : "browser";
}

/**
 * Whether this realm accepts the server's H.264 (the render worker's, once per provider): the
 * probe's answers through `preferredCodec`. A server that makes H.264 proxies (a hardware encoder,
 * e.g. VideoToolbox on macOS) gives them to a client that decodes H.264 in hardware; one that makes
 * AV1 (no hardware H.264 encoder, Windows' software-only Media Foundation H.264) gives it AV1.
 */
export async function proxyCodecHere(
  isConfigSupported: IsConfigSupported | undefined = defaultIsConfigSupported(),
  userAgent: string | undefined = (globalThis as { navigator?: { userAgent?: string } }).navigator?.userAgent,
): Promise<ProxyCodec> {
  return preferredCodec(await probeCodecs(isConfigSupported), shellOf(userAgent));
}
