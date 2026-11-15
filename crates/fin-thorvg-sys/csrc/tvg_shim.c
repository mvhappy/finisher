/* Finisher's shim over thorvg's C API (6D plan Decision 15). Finisher's own code (MIT).
 * See tvg_shim.h for the contract. */
#include "tvg_shim.h"

#include <stdlib.h>
#include <string.h>

#include "thorvg_capi.h"

/* build.rs checks the release; the header must agree (fin-thorvg-sys VERSION). */
#if TVG_VERSION_MAJOR != 1 || TVG_VERSION_MINOR != 1 || TVG_VERSION_MICRO != 3
#error "thorvg_capi.h is not thorvg 1.1.3: re-check fin-thorvg-sys"
#endif

struct FinTvgAnim {
    Tvg_Animation anim;
    /* Owned by anim (thorvg refcounts it); the canvas holds a second reference. */
    Tvg_Paint picture;
    Tvg_Canvas canvas;
    /* The canvas target: w * h 32-bit pixels in `order`. */
    uint32_t* buf;
    uint32_t w, h, order;
    /* The applied slot, 0 for none. */
    uint32_t slot;
};

/* thorvg's engine is refcounted; the shim takes one reference for the process and keeps it. */
static int engine_ready(void) {
    static int ready = 0;
    if (!ready && tvg_engine_init(0) == TVG_RESULT_SUCCESS) ready = 1;
    return ready;
}

const char* fin_tvg_version(void) {
    const char* v = NULL;
    if (tvg_engine_version(NULL, NULL, NULL, &v) != TVG_RESULT_SUCCESS || !v) return "";
    return v;
}

int fin_tvg_expressions_supported(void) {
    return tvg_lottie_animation_expressions_supported() ? 1 : 0;
}

void fin_tvg_free(FinTvgAnim* a) {
    if (!a) return;
    /* The canvas drops its reference to the picture; the animation frees it. */
    if (a->canvas) tvg_canvas_destroy(a->canvas);
    if (a->anim) tvg_animation_del(a->anim);
    free(a->buf);
    free(a);
}

int fin_tvg_load(const uint8_t* json, size_t len, FinTvgAnim** out) {
    if (!out) return TVG_RESULT_INVALID_ARGUMENT;
    *out = NULL;
    if (!json || len == 0 || len > UINT32_MAX) return TVG_RESULT_INVALID_ARGUMENT;
    if (!engine_ready()) return TVG_RESULT_SYSTEM_ERROR;
    FinTvgAnim* a = (FinTvgAnim*)calloc(1, sizeof *a);
    if (!a) return TVG_RESULT_FAILED_ALLOCATION;
    a->anim = tvg_lottie_animation_new();
    a->picture = a->anim ? tvg_animation_get_picture(a->anim) : NULL;
    if (!a->picture) {
        fin_tvg_free(a);
        return TVG_RESULT_FAILED_ALLOCATION;
    }
    /* No resource path: an external asset reference cannot reach the file system (and file I/O
     * is compiled out). copy = true: thorvg keeps its own copy of the bytes. */
    Tvg_Result r = tvg_picture_load_data(a->picture, (const char*)json, (uint32_t)len,
                                         "lottie+json", NULL, true);
    float frames = 0;
    if (r == TVG_RESULT_SUCCESS) r = tvg_animation_get_total_frame(a->anim, &frames);
    /* A document thorvg parses but that has no frames is no template. */
    if (r == TVG_RESULT_SUCCESS && !(frames >= 1)) r = TVG_RESULT_INVALID_ARGUMENT;
    if (r != TVG_RESULT_SUCCESS) {
        fin_tvg_free(a);
        return r;
    }
    a->canvas = tvg_swcanvas_create(TVG_ENGINE_OPTION_DEFAULT);
    if (!a->canvas) {
        fin_tvg_free(a);
        return TVG_RESULT_FAILED_ALLOCATION;
    }
    r = tvg_canvas_add(a->canvas, a->picture);
    if (r != TVG_RESULT_SUCCESS) {
        fin_tvg_free(a);
        return r;
    }
    *out = a;
    return TVG_RESULT_SUCCESS;
}

int fin_tvg_info(const FinTvgAnim* a, FinTvgInfo* info) {
    if (!a || !info) return TVG_RESULT_INVALID_ARGUMENT;
    memset(info, 0, sizeof *info);
    Tvg_Result r = tvg_animation_get_total_frame(a->anim, &info->frames);
    if (r == TVG_RESULT_SUCCESS) r = tvg_animation_get_duration(a->anim, &info->duration);
    if (r == TVG_RESULT_SUCCESS) r = tvg_picture_get_size(a->picture, &info->width, &info->height);
    return r;
}

int fin_tvg_set_slots(FinTvgAnim* a, const char* json) {
    if (!a || !json) return TVG_RESULT_INVALID_ARGUMENT;
    /* gen only parses: a malformed slot (or one naming no slot of the template) changes nothing. */
    uint32_t id = tvg_lottie_animation_gen_slot(a->anim, json);
    if (id == 0) return TVG_RESULT_INVALID_ARGUMENT;
    /* Deleting a slot resets its targets to the template's values, so the old one goes first. */
    if (a->slot) tvg_lottie_animation_del_slot(a->anim, a->slot);
    a->slot = 0;
    Tvg_Result r = tvg_lottie_animation_apply_slot(a->anim, id);
    if (r != TVG_RESULT_SUCCESS) {
        /* Not expected after a successful gen; leave the template's own values. */
        tvg_lottie_animation_del_slot(a->anim, id);
        tvg_lottie_animation_apply_slot(a->anim, 0);
        return r;
    }
    a->slot = id;
    return TVG_RESULT_SUCCESS;
}

int fin_tvg_clear_slots(FinTvgAnim* a) {
    if (!a) return TVG_RESULT_INVALID_ARGUMENT;
    Tvg_Result r = tvg_lottie_animation_apply_slot(a->anim, 0);
    if (r != TVG_RESULT_SUCCESS) return r;
    if (a->slot) tvg_lottie_animation_del_slot(a->anim, a->slot);
    a->slot = 0;
    return TVG_RESULT_SUCCESS;
}

/* Points the canvas at a w x h buffer in `order`, reusing the one it has when nothing changed. */
static Tvg_Result target(FinTvgAnim* a, uint32_t w, uint32_t h, uint32_t order) {
    if (a->buf && a->w == w && a->h == h && a->order == order) return TVG_RESULT_SUCCESS;
    uint32_t* buf = (uint32_t*)malloc((size_t)w * h * sizeof *buf);
    if (!buf) return TVG_RESULT_FAILED_ALLOCATION;
    Tvg_Colorspace cs = order == FIN_TVG_ORDER_ARGB8888 ? TVG_COLORSPACE_ARGB8888 : TVG_COLORSPACE_ABGR8888;
    Tvg_Result r = tvg_swcanvas_set_target(a->canvas, buf, w, w, h, cs);
    if (r != TVG_RESULT_SUCCESS) {
        free(buf);
        /* The canvas may still point at the old buffer, which stays valid and recorded. */
        return r;
    }
    free(a->buf);
    a->buf = buf;
    a->w = w;
    a->h = h;
    a->order = order;
    return TVG_RESULT_SUCCESS;
}

int fin_tvg_render(FinTvgAnim* a, uint32_t frame, uint32_t w, uint32_t h, uint32_t order,
                   uint8_t* out, size_t out_len) {
    if (!a || !out) return TVG_RESULT_INVALID_ARGUMENT;
    if (w == 0 || h == 0 || w > FIN_TVG_MAX_SIDE || h > FIN_TVG_MAX_SIDE) return TVG_RESULT_INVALID_ARGUMENT;
    if (order != FIN_TVG_ORDER_ABGR8888 && order != FIN_TVG_ORDER_ARGB8888) return TVG_RESULT_INVALID_ARGUMENT;
    if (out_len != (size_t)w * h * 4) return TVG_RESULT_INVALID_ARGUMENT;
    float total = 0;
    Tvg_Result r = tvg_animation_get_total_frame(a->anim, &total);
    if (r != TVG_RESULT_SUCCESS) return r;
    if (!((float)frame < total)) return TVG_RESULT_INVALID_ARGUMENT;

    r = target(a, w, h, order);
    if (r != TVG_RESULT_SUCCESS) return r;
    r = tvg_picture_set_size(a->picture, (float)w, (float)h);
    if (r != TVG_RESULT_SUCCESS) return r;
    r = tvg_animation_set_frame(a->anim, (float)frame);
    if (r == TVG_RESULT_INSUFFICIENT_CONDITION) {
        /* thorvg answers this when the frame is already the current one. */
        float cur = -1;
        if (tvg_animation_get_frame(a->anim, &cur) == TVG_RESULT_SUCCESS && cur == (float)frame)
            r = TVG_RESULT_SUCCESS;
    }
    if (r != TVG_RESULT_SUCCESS) return r;
    r = tvg_canvas_update(a->canvas);
    if (r == TVG_RESULT_SUCCESS) r = tvg_canvas_draw(a->canvas, true);
    if (r == TVG_RESULT_SUCCESS) r = tvg_canvas_sync(a->canvas);
    if (r != TVG_RESULT_SUCCESS) return r;

    /* Both orders are premultiplied 32-bit words: ABGR8888 is (a << 24 | b << 16 | g << 8 | r),
     * ARGB8888 is (a << 24 | r << 16 | g << 8 | b). Read by value, so the bytes written are R, G,
     * B, A whatever the host's endianness. */
    const size_t n = (size_t)w * h;
    const int swap = order == FIN_TVG_ORDER_ARGB8888;
    for (size_t i = 0; i < n; i++) {
        uint32_t p = a->buf[i];
        uint8_t lo = (uint8_t)p, hi = (uint8_t)(p >> 16);
        out[4 * i + 0] = swap ? hi : lo;
        out[4 * i + 1] = (uint8_t)(p >> 8);
        out[4 * i + 2] = swap ? lo : hi;
        out[4 * i + 3] = (uint8_t)(p >> 24);
    }
    return TVG_RESULT_SUCCESS;
}
