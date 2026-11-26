// The `media` family and its kinds, in registration order (#230 plan Task 8). Each kind's module
// holds its own `register` and the condition under which it registers (the dependencies it
// needs); this list only orders them. It is hand-written, not generated: the order is
// observable (the engine's kind list) and `test/media-kinds-pin.test.ts` pins it.
import type { KindRegistry } from "../kinds.ts";
import { registerShaderCacheKind } from "../../media/shader-cache.ts";
import * as capabilities from "./media.capabilities.ts";
import * as encoderQuality from "./media.encoderQuality.ts";
import * as exportCheck from "./media.exportCheck.ts";
import * as frames from "./media.frames.ts";
import * as listen from "./media.listen.ts";
import * as look from "./media.look.ts";
import * as matteEncode from "./media.matteEncode.ts";
import * as pcm from "./media.pcm.ts";
import * as previewFrames from "./media.previewFrames.ts";
import * as probe from "./media.probe.ts";
import * as probeDeep from "./media.probeDeep.ts";
import * as proxy from "./media.proxy.ts";
import * as render from "./media.render.ts";
import * as svgCheck from "./media.svgCheck.ts";
import * as templateCheck from "./media.templateCheck.ts";
import * as templateSizeCheck from "./media.templateSizeCheck.ts";
import * as thumbs from "./media.thumbs.ts";
import * as waveform from "./media.waveform.ts";

/** Registers the `media` family (with its `onCall`, `media.look.ts`) and every kind its `deps` allow. */
export function registerMediaKinds(registry: KindRegistry, deps: look.MediaKindDeps): void {
  look.registerMediaFamily(registry, deps);
  look.register(registry, deps);
  capabilities.register(registry, deps);
  encoderQuality.register(registry, deps);
  probe.register(registry, deps);
  exportCheck.register(registry, deps);
  registerShaderCacheKind(registry, deps);
  svgCheck.register(registry, deps);
  templateCheck.register(registry, deps);
  templateSizeCheck.register(registry, deps);
  probeDeep.register(registry, deps);
  proxy.register(registry, deps);
  thumbs.register(registry, deps);
  frames.register(registry, deps);
  previewFrames.register(registry, deps);
  pcm.register(registry, deps);
  waveform.register(registry, deps);
  listen.register(registry, deps);
  render.register(registry, deps);
  matteEncode.register(registry, deps);
  matteEncode.registerTestMatteProducer(registry, deps);
}
