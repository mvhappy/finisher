/**
 * A Lottie frame into the compositor (6F Decision 19, Task 17's hand-off to Task 9): the Lottie
 * worker's frame is dotlottie-web's raw buffer, **straight** (un-premultiplied) RGBA8, sRGB-encoded
 * like every raster. It is uploaded as it is into an `rgba8unorm` texture with
 * `queue.writeTexture` (no `ImageBitmap`, so no browser colour-space or alpha conversion touches
 * the bytes) and handed to the compositor as a `TexturePicture` with `premultiplied: false`, which
 * Task 9's ingest premultiplies in the shader. `writeTexture` rows need no 256-byte alignment, so
 * the rows stay tight.
 *
 * Not a `createImageBitmap` + `copyExternalImageToTexture` path: that copy converts to the
 * destination's alpha mode (`premultipliedAlpha` defaults to `false`, undoing a premultiplied
 * bitmap) and colour space unless told not to, and `ImageData` wants a `Uint8ClampedArray`.
 */
import type { FrameReply } from "./worker.ts";

/** `GPUTextureUsage.COPY_DST | GPUTextureUsage.TEXTURE_BINDING` (WebGPU's values; no global in a worker's types). */
export const LOTTIE_TEXTURE_USAGE = 0x02 | 0x04;

export interface LottieUpload {
  /** The texture to create (`device.createTexture`). */
  readonly texture: { readonly size: { readonly width: number; readonly height: number }; readonly format: "rgba8unorm"; readonly usage: number };
  /** The frame's bytes, as the worker sent them (not copied). */
  readonly data: Uint8Array;
  /** `queue.writeTexture`'s data layout. */
  readonly layout: { readonly offset: 0; readonly bytesPerRow: number; readonly rowsPerImage: number };
  /** The `TexturePicture`'s fields besides the texture: straight alpha, sRGB-encoded. */
  readonly picture: {
    readonly size: { readonly width: number; readonly height: number };
    readonly display: { readonly width: number; readonly height: number };
    readonly colour: "rec709Encoded";
    readonly premultiplied: false;
  };
}

/** What uploading `f` takes: its texture, bytes, layout and picture fields. Throws on a frame whose bytes are not `width × height × 4`. */
export function lottieUpload(f: FrameReply): LottieUpload {
  const { width, height } = f;
  if (!(Number.isInteger(width) && Number.isInteger(height) && width >= 1 && height >= 1)) throw new RangeError(`a Lottie frame is at least 1 px a side, not ${width} × ${height}`);
  const n = width * height * 4;
  if (f.rgba.length !== n) throw new RangeError(`a ${width} × ${height} frame needs ${n} bytes, it has ${f.rgba.length}`);
  const size = { width, height };
  return {
    texture: { size, format: "rgba8unorm", usage: LOTTIE_TEXTURE_USAGE },
    data: f.rgba,
    layout: { offset: 0, bytesPerRow: width * 4, rowsPerImage: height },
    picture: { size, display: { width: f.display.width, height: f.display.height }, colour: "rec709Encoded", premultiplied: false },
  };
}

/** What `writeLottieFrame` needs of a `GPUQueue`. */
export interface QueueLike {
  writeTexture(destination: { texture: unknown }, data: Uint8Array, layout: LottieUpload["layout"], size: LottieUpload["texture"]["size"]): void;
}

/** Writes `f` into `texture` (created from `lottieUpload(f).texture`) and answers the picture's fields. */
export function writeLottieFrame(queue: QueueLike, texture: unknown, f: FrameReply): LottieUpload["picture"] {
  const u = lottieUpload(f);
  queue.writeTexture({ texture }, u.data, u.layout, u.texture.size);
  return u.picture;
}
