// Reading a drawn frame back in a spec (#317): the frame id the clip carries in its pixels, and
// whether a canvas shows anything. The client-path run's frame, pending and presence steps and
// skew row S2 judge the player's canvas with these.
import type { Readback } from "./client-frame.ts";

/** The player canvas's long side in the drawn halves; the short one keeps the timeline's aspect. */
export const CANVAS_LONG = 640;

/** A picture read back: its size and its pixels, RGBA. */
export interface Picture {
  width: number;
  height: number;
  rgba: Uint8Array;
}

/** The frame-id reader the e2e look scenarios use (`scripts/e2e/look-lib.mjs`): untyped `.mjs`. */
export interface LookLib {
  readPng(path: string): Picture;
  readFrameId(p: Picture, place: (cx: number, cy: number) => [number, number], scale: number): number | undefined;
}
const LOOK_LIB: string = "../../../scripts/e2e/look-lib.mjs";
export const lookLib = (): Promise<LookLib> => import(new URL(LOOK_LIB, import.meta.url).href) as Promise<LookLib>;

export const pictureOf = (r: Readback): Picture => ({ width: r.width, height: r.height, rgba: new Uint8Array(Buffer.from(r.rgba, "base64")) });

/** The clip's frame id in `p`: its coded 960×540 grid contained, centred, in the picture (the clip is 16:9). */
export function frameIdOf(lib: LookLib, p: Picture): number | undefined {
  const scale = Math.min(p.width / 960, p.height / 540);
  const [x0, y0] = [(p.width - 960 * scale) / 2, (p.height - 540 * scale) / 2];
  return lib.readFrameId(p, (cx, cy) => [x0 + scale * cx, y0 + scale * cy], scale);
}

/** Whether every pixel of `p` is one colour (a canvas left at its clear colour is). */
export function uniform(p: Picture): boolean {
  for (let i = 4; i < p.rgba.length; i++) if (p.rgba[i] !== p.rgba[i % 4]) return false;
  return true;
}
