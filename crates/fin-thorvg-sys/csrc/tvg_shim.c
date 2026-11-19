/* Finisher's shim over thorvg's C API (6D plan Decision 15). Finisher's own code (MIT).
 * See tvg_shim.h for the contract. */
#include "tvg_shim.h"

#include <float.h>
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
    /* Slots changed since the last render: the next one must rebuild its frame. */
    int stale;
    /* The composition's size (Lottie w, h), read at load: the picture's size is the last render's. */
    float comp_w, comp_h;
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

/* A strict JSON check (RFC 8259). thorvg's RapidJSON reader stops after the first value and keeps
 * what it read before an error, so on its own a truncated slot document, or one with bytes after
 * it, would apply. Recursive, so nesting is bounded (FIN_TVG_JSON_MAX_DEPTH). */
typedef struct {
    const uint8_t* p;
    const uint8_t* end;
} Js;

static void js_ws(Js* s) {
    while (s->p < s->end && (*s->p == ' ' || *s->p == '\t' || *s->p == '\n' || *s->p == '\r')) s->p++;
}

static int js_lit(Js* s, const char* lit) {
    size_t n = strlen(lit);
    if ((size_t)(s->end - s->p) < n || memcmp(s->p, lit, n) != 0) return 0;
    s->p += n;
    return 1;
}

static int js_digits(Js* s) {
    const uint8_t* start = s->p;
    while (s->p < s->end && *s->p >= '0' && *s->p <= '9') s->p++;
    return s->p > start;
}

static int js_number(Js* s) {
    if (s->p < s->end && *s->p == '-') s->p++;
    if (s->p >= s->end) return 0;
    if (*s->p == '0') {
        s->p++;
    } else if (!(*s->p >= '1' && *s->p <= '9') || !js_digits(s)) {
        return 0;
    }
    if (s->p < s->end && *s->p == '.') {
        s->p++;
        if (!js_digits(s)) return 0;
    }
    if (s->p < s->end && (*s->p == 'e' || *s->p == 'E')) {
        s->p++;
        if (s->p < s->end && (*s->p == '+' || *s->p == '-')) s->p++;
        if (!js_digits(s)) return 0;
    }
    return 1;
}

static int js_hex4(Js* s, uint32_t* v) {
    if (s->end - s->p < 4) return 0;
    *v = 0;
    for (int i = 0; i < 4; i++) {
        uint8_t c = *s->p++;
        uint32_t d;
        if (c >= '0' && c <= '9') d = (uint32_t)(c - '0');
        else if (c >= 'a' && c <= 'f') d = (uint32_t)(c - 'a' + 10);
        else if (c >= 'A' && c <= 'F') d = (uint32_t)(c - 'A' + 10);
        else return 0;
        *v = *v << 4 | d;
    }
    return 1;
}

/* One UTF-8 sequence: no overlong forms, surrogates or code points past U+10FFFF. */
static int js_utf8(Js* s) {
    uint8_t c = *s->p;
    size_t n;
    uint32_t cp, min;
    if (c < 0x80) {
        s->p++;
        return 1;
    }
    if (c >= 0xC2 && c <= 0xDF) n = 1, cp = c & 0x1Fu, min = 0x80;
    else if ((c & 0xF0) == 0xE0) n = 2, cp = c & 0x0Fu, min = 0x800;
    else if (c >= 0xF0 && c <= 0xF4) n = 3, cp = c & 0x07u, min = 0x10000;
    else return 0;
    if ((size_t)(s->end - s->p) <= n) return 0;
    for (size_t i = 1; i <= n; i++) {
        uint8_t t = s->p[i];
        if ((t & 0xC0) != 0x80) return 0;
        cp = cp << 6 | (t & 0x3Fu);
    }
    if (cp < min || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) return 0;
    s->p += n + 1;
    return 1;
}

/* A string, from its opening quote; \u escapes must pair surrogates. */
static int js_string(Js* s) {
    s->p++;
    while (s->p < s->end) {
        uint8_t c = *s->p;
        if (c == '"') {
            s->p++;
            return 1;
        }
        if (c < 0x20) return 0;
        if (c != '\\') {
            if (!js_utf8(s)) return 0;
            continue;
        }
        if (s->end - s->p < 2) return 0;
        c = s->p[1];
        s->p += 2;
        switch (c) {
        case '"': case '\\': case '/': case 'b': case 'f': case 'n': case 'r': case 't':
            break;
        case 'u': {
            uint32_t u, lo;
            if (!js_hex4(s, &u) || (u >= 0xDC00 && u <= 0xDFFF)) return 0;
            if (u >= 0xD800 && u <= 0xDBFF) {
                if (s->end - s->p < 2 || s->p[0] != '\\' || s->p[1] != 'u') return 0;
                s->p += 2;
                if (!js_hex4(s, &lo) || lo < 0xDC00 || lo > 0xDFFF) return 0;
            }
            break;
        }
        default:
            return 0;
        }
    }
    return 0;
}

static int js_value(Js* s, uint32_t depth) {
    js_ws(s);
    if (s->p >= s->end) return 0;
    switch (*s->p) {
    case '{':
    case '[': {
        const int obj = *s->p == '{';
        const uint8_t close = obj ? '}' : ']';
        if (depth >= FIN_TVG_JSON_MAX_DEPTH) return 0;
        s->p++;
        js_ws(s);
        if (s->p < s->end && *s->p == close) {
            s->p++;
            return 1;
        }
        for (;;) {
            if (obj) {
                js_ws(s);
                if (s->p >= s->end || *s->p != '"' || !js_string(s)) return 0;
                js_ws(s);
                if (s->p >= s->end || *s->p++ != ':') return 0;
            }
            if (!js_value(s, depth + 1)) return 0;
            js_ws(s);
            if (s->p >= s->end) return 0;
            const uint8_t c = *s->p++;
            if (c == close) return 1;
            if (c != ',') return 0;
        }
    }
    case '"':
        return js_string(s);
    case 't':
        return js_lit(s, "true");
    case 'f':
        return js_lit(s, "false");
    case 'n':
        return js_lit(s, "null");
    default:
        return js_number(s);
    }
}

/* 1 when the len bytes are exactly one JSON value (an object when `object`), whitespace aside. */
static int json_ok(const uint8_t* json, size_t len, int object) {
    if (!json) return 0;
    Js s = {json, json + len};
    js_ws(&s);
    if (object && (s.p >= s.end || *s.p != '{')) return 0;
    if (!js_value(&s, 0)) return 0;
    js_ws(&s);
    return s.p == s.end;
}

int fin_tvg_json_check(const uint8_t* json, size_t len) {
    return json_ok(json, len, 0) ? TVG_RESULT_SUCCESS : TVG_RESULT_INVALID_ARGUMENT;
}

/* 1 when 0 < v <= max (so neither NaN nor infinite). */
static int within(float v, float max) {
    return v > 0 && v <= max;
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
    /* Exactly one JSON object, as for slots (json_ok): thorvg's reader alone stops at the first value. */
    if (!json_ok(json, len, 1)) return TVG_RESULT_INVALID_ARGUMENT;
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
    float frames = 0, duration = 0;
    if (r == TVG_RESULT_SUCCESS) r = tvg_animation_get_total_frame(a->anim, &frames);
    if (r == TVG_RESULT_SUCCESS) r = tvg_animation_get_duration(a->anim, &duration);
    if (r == TVG_RESULT_SUCCESS) r = tvg_picture_get_size(a->picture, &a->comp_w, &a->comp_h);
    /* A document thorvg parses is a template only inside the bounds of tvg_shim.h: at least one
     * frame, a finite positive frame rate, duration and size, and no more than the limits (a size
     * has no lower bound but > 0, so the scale to a render size can still overflow f32). */
    if (r == TVG_RESULT_SUCCESS &&
        !(frames >= 1 && frames <= FIN_TVG_MAX_FRAMES && within(duration, FIN_TVG_MAX_SECONDS) &&
          within(frames / duration, FLT_MAX) && within(a->comp_w, FIN_TVG_MAX_COMP_SIDE) &&
          within(a->comp_h, FIN_TVG_MAX_COMP_SIDE)))
        r = TVG_RESULT_INVALID_ARGUMENT;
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
    info->width = a->comp_w;
    info->height = a->comp_h;
    return r;
}

int fin_tvg_set_slots(FinTvgAnim* a, const char* json) {
    if (!a || !json) return TVG_RESULT_INVALID_ARGUMENT;
    /* The whole document first: thorvg keeps what it read of a truncated or trailed one. */
    if (!json_ok((const uint8_t*)json, strlen(json), 1)) return TVG_RESULT_INVALID_ARGUMENT;
    /* gen only parses: a slot naming no slot of the template changes nothing. */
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
    a->stale = 1;
    return TVG_RESULT_SUCCESS;
}

int fin_tvg_clear_slots(FinTvgAnim* a) {
    if (!a) return TVG_RESULT_INVALID_ARGUMENT;
    Tvg_Result r = tvg_lottie_animation_apply_slot(a->anim, 0);
    if (r != TVG_RESULT_SUCCESS) return r;
    if (a->slot) tvg_lottie_animation_del_slot(a->anim, a->slot);
    a->slot = 0;
    a->stale = 1;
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
    if (a->stale) {
        /* thorvg skips a frame it is already on, so a slot applied since (a layer's position)
         * would not be built: step off the frame first, half a frame either way (total >= 1,
         * so one of the two is inside [0, total)). */
        const float off = (float)frame + 0.5f < total ? (float)frame + 0.5f : (float)frame - 0.5f;
        tvg_animation_set_frame(a->anim, off);
        a->stale = 0;
    }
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
