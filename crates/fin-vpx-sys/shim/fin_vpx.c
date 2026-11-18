/* Finisher's shim over libvpx's VP9 decoder (6B-2 plan Task 9): see fin_vpx.h. Finisher's own
 * code (MIT). */
#include "fin_vpx.h"

#include <stdlib.h>
#include <string.h>

#include "vpx/vp8dx.h"
#include "vpx/vpx_decoder.h"

struct FinVpx {
  vpx_codec_ctx_t ctx;
  vpx_codec_iter_t iter;
};

const char *fin_vpx_version(void) { return vpx_codec_version_str(); }

const char *fin_vpx_build_config(void) { return vpx_codec_build_config(); }

int fin_vpx_open(unsigned threads, FinVpx **out) {
  FinVpx *d;
  vpx_codec_dec_cfg_t cfg;
  vpx_codec_err_t e;
  *out = NULL;
  d = (FinVpx *)calloc(1, sizeof(*d));
  if (!d) return VPX_CODEC_MEM_ERROR;
  memset(&cfg, 0, sizeof(cfg));
  cfg.threads = threads ? threads : 1;
  e = vpx_codec_dec_init(&d->ctx, vpx_codec_vp9_dx(), &cfg, 0);
  if (e != VPX_CODEC_OK) {
    free(d);
    return e;
  }
  if (cfg.threads > 1) {
    /* Row multithreading: bit-exact with one thread (libvpx's own tests check it). */
    e = vpx_codec_control(&d->ctx, VP9D_SET_ROW_MT, 1);
    if (e != VPX_CODEC_OK) {
      vpx_codec_destroy(&d->ctx);
      free(d);
      return e;
    }
  }
  *out = d;
  return VPX_CODEC_OK;
}

int fin_vpx_decode(FinVpx *d, const uint8_t *data, size_t len) {
  d->iter = NULL;
  if (len > UINT32_MAX) return VPX_CODEC_INVALID_PARAM;
  return vpx_codec_decode(&d->ctx, data, (unsigned int)len, NULL, 0);
}

int fin_vpx_next(FinVpx *d, FinVpxImage *out) {
  int k;
  vpx_image_t *img = vpx_codec_get_frame(&d->ctx, &d->iter);
  if (!img) return 0;
  memset(out, 0, sizeof(*out));
  for (k = 0; k < 3; k++) {
    out->planes[k] = img->planes[k];
    out->stride[k] = img->stride[k];
  }
  out->width = img->d_w;
  out->height = img->d_h;
  out->bit_depth = (int32_t)img->bit_depth;
  out->bytes = (img->fmt & VPX_IMG_FMT_HIGHBITDEPTH) ? 2 : 1;
  out->x_chroma_shift = (int32_t)img->x_chroma_shift;
  out->y_chroma_shift = (int32_t)img->y_chroma_shift;
  out->colour_space = (int32_t)img->cs;
  out->full_range = (int32_t)img->range;
  return 1;
}

const char *fin_vpx_error_detail(FinVpx *d) { return vpx_codec_error_detail(&d->ctx); }

void fin_vpx_close(FinVpx *d) {
  if (!d) return;
  vpx_codec_destroy(&d->ctx);
  free(d);
}

int fin_vpx_peek(const uint8_t *data, size_t len, FinVpxPeek *out) {
  vpx_codec_stream_info_t si;
  vpx_codec_err_t e;
  memset(out, 0, sizeof(*out));
  if (len > UINT32_MAX) return VPX_CODEC_INVALID_PARAM;
  memset(&si, 0, sizeof(si));
  si.sz = sizeof(si);
  e = vpx_codec_peek_stream_info(vpx_codec_vp9_dx(), data, (unsigned int)len, &si);
  out->width = si.w;
  out->height = si.h;
  out->is_keyframe = si.is_kf;
  return e;
}
