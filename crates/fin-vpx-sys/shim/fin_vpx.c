/* Finisher's shim over libvpx's VP9 decoder (6B-2 plan Task 9): see fin_vpx.h. Finisher's own
 * code (MIT). */
#include "fin_vpx.h"

#include <stdlib.h>
#include <string.h>

#include "vpx/vp8dx.h"
#include "vpx/vpx_decoder.h"
#include "vpx/vpx_frame_buffer.h"

/* As many buffers as libvpx's own pool (vp9_frame_buffers.c); the decoder holds at most
 * FRAME_BUFFERS (12) at once. */
#define POOL (VP9_MAXIMUM_REF_BUFFERS + VPX_MAXIMUM_WORK_BUFFERS)
/* libvpx's decoder frame border (VP9_DEC_BORDER_IN_PIXELS) and its size limit
 * (`--size-limit=16384x16384`, DECODE_WIDTH_LIMIT and DECODE_HEIGHT_LIMIT). */
#define BORDER 32
#define DIM_LIMIT 16384

typedef struct FinVpxBuf {
  uint8_t *data;
  size_t size;
  int in_use;
} FinVpxBuf;

struct FinVpx {
  vpx_codec_ctx_t ctx;
  int live; /* ctx is initialised */
  vpx_codec_iter_t iter;
  unsigned threads;
  /* The largest buffer a decode may take: for 8-bit frames, and for high bit depth ones. */
  uint64_t max_bytes[2];
  /* During a decode: for each frame of the packet that asks for a buffer, in order, whether it
   * decodes at high bit depth (the caller's header check knows; the profile bit of an inter
   * frame does not, libvpx keeps the depth of the last key or intra-only frame), the number of
   * them and how many have asked. */
  const uint8_t *high;
  size_t frames;
  size_t asked;
  /* The buffer size refused in this decode, or 0. */
  size_t refused;
  /* The shim's own detail for its last error, or NULL for libvpx's. */
  const char *detail;
  FinVpxBuf bufs[POOL];
};

const char *fin_vpx_version(void) { return vpx_codec_version_str(); }

const char *fin_vpx_build_config(void) { return vpx_codec_build_config(); }

/* The bytes libvpx asks for a frame of aligned size `aw` x `ah` (vpx_realloc_frame_buffer in
 * vpx_scale/generic/yv12config.c, for 4:2:0, the decoder's border, no byte alignment, plus the
 * 31 bytes it adds for an external buffer's alignment). */
static uint64_t buffer_size(uint64_t aw, uint64_t ah, int high) {
  const uint64_t y_stride = (aw + 2 * BORDER + 31) & ~(uint64_t)31;
  const uint64_t y = (ah + 2 * BORDER) * y_stride;
  const uint64_t uv = ((ah >> 1) + BORDER) * (y_stride >> 1);
  return (uint64_t)(1 + high) * (y + 2 * uv) + 31;
}

/* The largest buffer any picture of at most `max_pixels` pixels (each side at most DIM_LIMIT)
 * needs: for each aligned width, the tallest picture its narrowest width allows. */
static uint64_t max_buffer(uint32_t max_pixels, int high) {
  uint64_t best = 0, aw;
  if (max_pixels == 0) return UINT64_MAX;
  for (aw = 8; aw <= DIM_LIMIT; aw += 8) {
    const uint64_t w = aw - 7;
    uint64_t h, s;
    if (w > max_pixels) break;
    h = max_pixels / w;
    if (h > DIM_LIMIT) h = DIM_LIMIT;
    s = buffer_size(aw, (h + 7) & ~(uint64_t)7, high);
    if (s > best) best = s;
  }
  return best;
}

/* libvpx's get-buffer callback: a pool buffer of at least `min_size` bytes, zeroed when it is
 * allocated (as libvpx's own pool does: its C loop filter reads the frame border), or -1 for a
 * size over the limit or an exhausted pool. */
static int get_fb(void *priv, size_t min_size, vpx_codec_frame_buffer_t *fb) {
  FinVpx *d = (FinVpx *)priv;
  FinVpxBuf *b = NULL;
  int i;
  /* libvpx asks once for each frame it decodes (setup_frame_size and
   * setup_frame_size_with_refs in vp9_decodeframe.c), in the packet's order. */
  if (d->asked >= d->frames) {
    d->detail = "libvpx asked for a frame buffer for a frame the header check did not list";
    return -1;
  }
  if ((uint64_t)min_size > d->max_bytes[d->high[d->asked++] ? 1 : 0]) {
    d->refused = min_size;
    return -1;
  }
  for (i = 0; i < POOL; i++) {
    if (!d->bufs[i].in_use) {
      b = &d->bufs[i];
      break;
    }
  }
  if (!b) return -1;
  if (b->size < min_size) {
    free(b->data);
    b->size = 0;
    b->data = (uint8_t *)calloc(1, min_size);
    if (!b->data) return -1;
    b->size = min_size;
  }
  fb->data = b->data;
  fb->size = b->size;
  fb->priv = b;
  b->in_use = 1;
  return 0;
}

/* libvpx's release callback: the buffer is no longer referenced; 0, or -1 for one not ours. */
static int release_fb(void *priv, vpx_codec_frame_buffer_t *fb) {
  FinVpx *d = (FinVpx *)priv;
  int i;
  for (i = 0; i < POOL; i++) {
    if (fb->priv == &d->bufs[i]) {
      d->bufs[i].in_use = 0;
      return 0;
    }
  }
  return -1;
}

/* Initialises the codec context with the decoder's configuration. */
static int start(FinVpx *d) {
  vpx_codec_dec_cfg_t cfg;
  vpx_codec_err_t e;
  memset(&cfg, 0, sizeof(cfg));
  cfg.threads = d->threads;
  e = vpx_codec_dec_init(&d->ctx, vpx_codec_vp9_dx(), &cfg, 0);
  if (e != VPX_CODEC_OK) return e;
  /* Before the first decode, which is when libvpx creates its decoder and takes them. */
  e = vpx_codec_set_frame_buffer_functions(&d->ctx, get_fb, release_fb, d);
  if (e == VPX_CODEC_OK && cfg.threads > 1) {
    /* Row multithreading: bit-exact with one thread (libvpx's own tests check it). */
    e = vpx_codec_control(&d->ctx, VP9D_SET_ROW_MT, 1);
  }
  if (e != VPX_CODEC_OK) {
    vpx_codec_destroy(&d->ctx);
    return e;
  }
  d->live = 1;
  return VPX_CODEC_OK;
}

/* Destroys the codec context (libvpx releases every buffer it holds as it goes). */
static void stop(FinVpx *d) {
  int i;
  if (d->live) vpx_codec_destroy(&d->ctx);
  d->live = 0;
  d->iter = NULL;
  memset(&d->ctx, 0, sizeof(d->ctx));
  for (i = 0; i < POOL; i++) d->bufs[i].in_use = 0;
}

int fin_vpx_open(unsigned threads, uint32_t max_pixels, FinVpx **out) {
  FinVpx *d;
  vpx_codec_err_t e;
  *out = NULL;
  d = (FinVpx *)calloc(1, sizeof(*d));
  if (!d) return VPX_CODEC_MEM_ERROR;
  d->threads = threads ? threads : 1;
  d->max_bytes[0] = max_buffer(max_pixels, 0);
  d->max_bytes[1] = max_buffer(max_pixels, 1);
  e = start(d);
  if (e != VPX_CODEC_OK) {
    free(d);
    return e;
  }
  *out = d;
  return VPX_CODEC_OK;
}

int fin_vpx_decode(FinVpx *d, const uint8_t *data, size_t len, const uint8_t *high,
                   size_t frames) {
  int e;
  d->iter = NULL;
  d->refused = 0;
  d->detail = NULL;
  if (!d->live) {
    d->detail = "the decoder did not restart after its last reset";
    return VPX_CODEC_ERROR;
  }
  if (len > UINT32_MAX) {
    d->detail = "the packet is over 4 GiB, more than libvpx takes in one call";
    return VPX_CODEC_INVALID_PARAM;
  }
  d->high = high;
  d->frames = high ? frames : 0;
  d->asked = 0;
  e = vpx_codec_decode(&d->ctx, data, (unsigned int)len, NULL, 0);
  d->high = NULL;
  d->frames = 0;
  return e;
}

int fin_vpx_next(FinVpx *d, FinVpxImage *out) {
  int k;
  vpx_image_t *img;
  if (!d->live) return 0;
  img = vpx_codec_get_frame(&d->ctx, &d->iter);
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

const char *fin_vpx_error_detail(FinVpx *d) {
  if (d->detail) return d->detail;
  return d->live ? vpx_codec_error_detail(&d->ctx) : NULL;
}

size_t fin_vpx_refused(FinVpx *d) { return d->refused; }

size_t fin_vpx_max_buffer(FinVpx *d, int high) {
  const uint64_t m = d->max_bytes[high ? 1 : 0];
  return m > SIZE_MAX ? SIZE_MAX : (size_t)m;
}

int fin_vpx_reset(FinVpx *d) {
  stop(d);
  d->refused = 0;
  d->detail = NULL;
  return start(d);
}

void fin_vpx_close(FinVpx *d) {
  int i;
  if (!d) return;
  stop(d);
  for (i = 0; i < POOL; i++) free(d->bufs[i].data);
  free(d);
}
