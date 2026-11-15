/* Finisher's shim over thorvg's C API (6D plan Decision 15). Finisher's own code (MIT).
 *
 * The shim owns every thorvg handle: one animation, its picture and one software canvas per
 * template. Rust sees load, info, slots, and render into premultiplied RGBA8 (bytes R, G, B, A
 * in memory order on every host). Results are thorvg's Tvg_Result codes (0 is success).
 *
 * Not thread-safe: thorvg is built without THORVG_THREAD_SUPPORT, so its globals (the loader
 * cache, the renderer count, the bitmap colour space) are unguarded. Callers serialise every
 * call (fin-thorvg-sys's LOCK). */
#ifndef FIN_TVG_SHIM_H
#define FIN_TVG_SHIM_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct FinTvgAnim FinTvgAnim;

typedef struct FinTvgInfo {
    /* thorvg's total frame count (Lottie op - ip) and duration in seconds. */
    float frames;
    float duration;
    /* The composition's own size (Lottie w, h). */
    float width;
    float height;
} FinTvgInfo;

/* The canvas byte orders render can draw in; both are converted to RGBA8. */
#define FIN_TVG_ORDER_ABGR8888 0u
#define FIN_TVG_ORDER_ARGB8888 1u

/* The largest side render accepts (thorvg's software engine works in 32-bit coordinates). */
#define FIN_TVG_MAX_SIDE 16384u

/* "1.1.3": the version string of the linked thorvg. */
const char* fin_tvg_version(void);
/* 1 when the build evaluates Lottie expressions (never: JerryScript is not compiled). */
int fin_tvg_expressions_supported(void);

/* Loads Lottie JSON (copied; the caller's buffer may go away). *out is NULL on failure. */
int fin_tvg_load(const uint8_t* json, size_t len, FinTvgAnim** out);
void fin_tvg_free(FinTvgAnim* a);
int fin_tvg_info(const FinTvgAnim* a, FinTvgInfo* info);

/* Applies Lottie slot JSON ({"sid": {"p": value}, ...}), replacing the slots set before. JSON
 * that does not parse, or names no slot of the template, is refused and the earlier slots stay. */
int fin_tvg_set_slots(FinTvgAnim* a, const char* json);
/* Back to the template's own values. */
int fin_tvg_clear_slots(FinTvgAnim* a);

/* Draws frame `frame` (0-based, < info.frames) scaled to w x h on a transparent canvas in
 * `order`, and writes w * h premultiplied RGBA8 pixels to out (out_len must be w * h * 4). */
int fin_tvg_render(FinTvgAnim* a, uint32_t frame, uint32_t w, uint32_t h, uint32_t order,
                   uint8_t* out, size_t out_len);

#ifdef __cplusplus
}
#endif

#endif
