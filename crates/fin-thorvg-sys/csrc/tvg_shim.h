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
    /* The composition's own size (Lottie w, h), whatever size it was last drawn at. */
    float width;
    float height;
} FinTvgInfo;

/* The canvas byte orders render can draw in; both are converted to RGBA8. */
#define FIN_TVG_ORDER_ABGR8888 0u
#define FIN_TVG_ORDER_ARGB8888 1u

/* The largest side render accepts (thorvg's software engine works in 32-bit coordinates). */
#define FIN_TVG_MAX_SIDE 16384u

/* The bounds a template must be inside to load (beyond them it is malformed, not a template):
 * frames (op - ip) at most 1,000,000 and a duration at most an hour (3600 s), both well past any
 * motion-graphics template and inside f32's exact integers (2^24), so render's frame numbers
 * convert exactly; a composition side at most 100,000 px (After Effects' largest is 30,000).
 * Frames >= 1 and a positive finite duration, frame rate and size are required too. A size has no
 * lower bound but > 0: a side of 1e-40 px loads, and the scale from it to a render size is then
 * past f32 (infinite), not finite; render still draws it without crashing (smoke.rs pins it). */
#define FIN_TVG_MAX_FRAMES 1000000.0f
#define FIN_TVG_MAX_SECONDS 3600.0f
#define FIN_TVG_MAX_COMP_SIDE 100000.0f

/* The deepest nesting of arrays and objects the JSON check accepts (a recursion bound). */
#define FIN_TVG_JSON_MAX_DEPTH 256u

/* "1.1.3": the version string of the linked thorvg. */
const char* fin_tvg_version(void);
/* 1 when the build evaluates Lottie expressions (never: JerryScript is not compiled). */
int fin_tvg_expressions_supported(void);

/* 0 when the len bytes are exactly one JSON value (RFC 8259: UTF-8, paired surrogate escapes,
 * nothing but whitespace after it, nested at most FIN_TVG_JSON_MAX_DEPTH), else
 * TVG_RESULT_INVALID_ARGUMENT. Load and set_slots run it (requiring an object) before thorvg.
 * The grammar only: a number past f64 (1e400) is accepted (thorvg reads it as infinity, and the
 * template bounds above refuse it there), and the depth is 256 where serde_json stops at 128. */
int fin_tvg_json_check(const uint8_t* json, size_t len);

/* Loads Lottie JSON (copied; the caller's buffer may go away). *out is NULL on failure: JSON that
 * is not exactly one object, or a template outside the bounds above, is refused. */
int fin_tvg_load(const uint8_t* json, size_t len, FinTvgAnim** out);
void fin_tvg_free(FinTvgAnim* a);
int fin_tvg_info(const FinTvgAnim* a, FinTvgInfo* info);

/* Applies Lottie slot JSON ({"sid": {"p": value}, ...}), replacing the slots set before. JSON
 * that is not exactly one object (fin_tvg_json_check), or names no slot of the template, is
 * refused before anything changes and the earlier slots stay. */
int fin_tvg_set_slots(FinTvgAnim* a, const char* json);
/* Back to the template's own values. */
int fin_tvg_clear_slots(FinTvgAnim* a);

/* Draws frame `frame` (0-based, < info.frames) scaled to w x h on a transparent canvas in
 * `order`, and writes w * h premultiplied RGBA8 pixels to out (out_len must be w * h * 4).
 * Slots set or cleared since the last render are drawn, on the same frame too. */
int fin_tvg_render(FinTvgAnim* a, uint32_t frame, uint32_t w, uint32_t h, uint32_t order,
                   uint8_t* out, size_t out_len);

#ifdef __cplusplus
}
#endif

#endif
