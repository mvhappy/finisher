/* Finisher's shim over libvpx's VP9 decoder (6B-2 plan Task 9). It owns every libvpx struct
 * (the codec context, the configuration, the image) and the decoder's frame buffers, so Rust
 * declares only this file's types. Finisher's own code (MIT). */
#ifndef FIN_VPX_H
#define FIN_VPX_H

#include <stddef.h>
#include <stdint.h>

typedef struct FinVpx FinVpx;

/* One decoded picture, borrowed from the decoder until the next fin_vpx_decode,
 * fin_vpx_reset or fin_vpx_close. */
typedef struct FinVpxImage {
  const uint8_t *planes[3];
  int32_t stride[3]; /* bytes */
  uint32_t width;    /* display size (`d_w`, `d_h`) */
  uint32_t height;
  int32_t bit_depth;   /* 8, 10 or 12 */
  int32_t bytes;       /* bytes a sample: 1, or 2 for high bit depth */
  int32_t x_chroma_shift;
  int32_t y_chroma_shift;
  int32_t colour_space; /* vpx_color_space_t */
  int32_t full_range;   /* vpx_color_range_t */
} FinVpxImage;

/* "v1.17.0". */
const char *fin_vpx_version(void);
/* The configure line the library was built with. */
const char *fin_vpx_build_config(void);
/* A VP9 decoder with `threads` threads (row multithreading when more than one) whose frame
 * buffers come from the shim's pool: a buffer larger than any 4:2:0 picture of at most
 * `max_pixels` pixels needs (0: libvpx's own 16384 x 16384 limit only) is refused, which fails
 * that decode with VPX_CODEC_MEM_ERROR and fin_vpx_refused set. 0 or a vpx_codec_err_t. */
int fin_vpx_open(unsigned threads, uint32_t max_pixels, FinVpx **out);
/* Decodes one packet (a frame or a superframe); 0 or a vpx_codec_err_t. `high[k]` (`frames` of
 * them, read during the call only) is non-zero when the packet's k-th frame that asks for a frame
 * buffer (each but a shown existing frame) decodes at high bit depth: its buffer is held to that
 * depth's limit. A frame past the list gets no buffer (VPX_CODEC_MEM_ERROR, with a detail). */
int fin_vpx_decode(FinVpx *d, const uint8_t *data, size_t len, const uint8_t *high,
                   size_t frames);
/* The next picture of the last decode: 1 with `out` filled, 0 when none is left. */
int fin_vpx_next(FinVpx *d, FinVpxImage *out);
/* The decoder's detail for its last error (NULL when it has none). */
const char *fin_vpx_error_detail(FinVpx *d);
/* The frame buffer size (bytes) the last decode was refused for being over `max_pixels`, or 0. */
size_t fin_vpx_refused(FinVpx *d);
/* The largest frame buffer (bytes) a decode may take: at 8 bits (`high` 0) or above. */
size_t fin_vpx_max_buffer(FinVpx *d, int high);
/* Starts the decoder again with the same configuration: every reference is dropped (the pool's
 * memory is kept). 0 or a vpx_codec_err_t; on an error the decoder is unusable until closed. */
int fin_vpx_reset(FinVpx *d);
void fin_vpx_close(FinVpx *d);

#endif
