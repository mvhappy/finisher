/* Finisher's shim over libvpx's VP9 decoder (6B-2 plan Task 9). It owns every libvpx struct
 * (the codec context, the configuration, the image), so Rust declares only this file's types.
 * Finisher's own code (MIT). */
#ifndef FIN_VPX_H
#define FIN_VPX_H

#include <stddef.h>
#include <stdint.h>

typedef struct FinVpx FinVpx;

/* One decoded picture, borrowed from the decoder until the next fin_vpx_decode or
 * fin_vpx_close. */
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

/* What a frame header says before decoding (vpx_codec_peek_stream_info). */
typedef struct FinVpxPeek {
  uint32_t width;
  uint32_t height;
  int32_t is_keyframe;
} FinVpxPeek;

/* "v1.17.0". */
const char *fin_vpx_version(void);
/* The configure line the library was built with. */
const char *fin_vpx_build_config(void);
/* A VP9 decoder with `threads` threads (row multithreading when more than one); 0 or a
 * vpx_codec_err_t. */
int fin_vpx_open(unsigned threads, FinVpx **out);
/* Decodes one packet (a frame or a superframe); 0 or a vpx_codec_err_t. */
int fin_vpx_decode(FinVpx *d, const uint8_t *data, size_t len);
/* The next picture of the last decode: 1 with `out` filled, 0 when none is left. */
int fin_vpx_next(FinVpx *d, FinVpxImage *out);
/* The decoder's detail for its last error (NULL when it has none). */
const char *fin_vpx_error_detail(FinVpx *d);
void fin_vpx_close(FinVpx *d);
/* A frame header's size and kind; 0 or a vpx_codec_err_t (an inter frame's size is 0 x 0). */
int fin_vpx_peek(const uint8_t *data, size_t len, FinVpxPeek *out);

#endif
