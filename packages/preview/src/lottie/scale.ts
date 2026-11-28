// The raster scale of a Lottie layer in the client (6F Task 9): the look's effective scale, so the
// client asks the Lottie worker for the raster the look would draw at the same output size.

/**
 * The scale a Lottie template of `intrinsic` size is drawn at in an output of `out` (the look's
 * `effective_scale`, `fin-workers` `lotties.rs`, as an SVG's): the `fit` base box over the intrinsic
 * width, × the larger transform scale, × the larger `out / frame` ratio. With no intrinsic size
 * known, the fit counts as 1.
 */
export function lottieScale(
  intrinsic: { readonly width: number; readonly height: number } | undefined,
  l: { readonly fit?: string; readonly transform?: { readonly scale?: readonly number[] } | undefined },
  frame: { readonly width: number; readonly height: number },
  out: { readonly width: number; readonly height: number },
): number {
  let fit = 1;
  if (intrinsic !== undefined) {
    const [dw, dh] = [Math.max(intrinsic.width, 1), Math.max(intrinsic.height, 1)];
    fit = l.fit === "none" ? 1 : l.fit === "cover" ? Math.max(frame.width / dw, frame.height / dh) : Math.min(frame.width / dw, frame.height / dh);
  }
  const [sx = 1, sy = 1] = l.transform?.scale ?? [1, 1];
  const ratio = Math.max(out.width / Math.max(frame.width, 1), out.height / Math.max(frame.height, 1));
  return fit * Math.max(Math.abs(sx), Math.abs(sy)) * ratio;
}
