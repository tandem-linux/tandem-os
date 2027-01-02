// TandemOS Liquid Glass Lock Face for swaylock 1.8.2 (ext-session-lock-v1).
// Drawing only: upstream swaylock owns compositor lock, input, PAM, and readiness.
// Matches all 6 curated TandemOS Liquid Glass themes via `TANDEM_LOCK_THEME`.
#include <ctype.h>
#include <math.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <pango/pangocairo.h>
#include "loop.h"

static const double pi = 3.14159265358979323846;

typedef struct {
    double r, g, b, a;
} rgba_t;

typedef struct {
    const char *id;
    bool dark;
    rgba_t veil_top;
    rgba_t veil_bot;
    rgba_t ink;
    rgba_t ink_sub;
    rgba_t ink_muted;
    rgba_t card_fill;
    rgba_t card_top_glaze;
    rgba_t card_border;
    rgba_t card_rim;
    rgba_t field_fill;
    rgba_t field_border;
    rgba_t accent;
    rgba_t accent_text;
    rgba_t avatar_top;
    rgba_t avatar_bot;
    rgba_t danger;
} lock_palette_t;

static const lock_palette_t *active_palette(void) {
    static const lock_palette_t palettes[] = {
        {
            .id = "daylight_porcelain", .dark = false,
            .veil_top = {1.0, 1.0, 1.0, 0.06}, .veil_bot = {0.86, 0.90, 0.96, 0.10},
            .ink = {0.059, 0.090, 0.165, 1.0}, .ink_sub = {0.200, 0.255, 0.333, 1.0},
            .ink_muted = {0.357, 0.420, 0.510, 1.0},
            .card_fill = {0.929, 0.957, 0.988, 0.72}, .card_top_glaze = {1.0, 1.0, 1.0, 0.36},
            .card_border = {0.059, 0.090, 0.165, 0.14}, .card_rim = {1.0, 1.0, 1.0, 0.88},
            .field_fill = {1.0, 1.0, 1.0, 0.78}, .field_border = {0.059, 0.090, 0.165, 0.18},
            .accent = {0.145, 0.388, 0.922, 1.0}, .accent_text = {1.0, 1.0, 1.0, 1.0},
            .avatar_top = {0.918, 0.953, 1.0, 1.0}, .avatar_bot = {0.812, 0.886, 1.0, 1.0},
            .danger = {0.863, 0.149, 0.149, 1.0},
        },
        {
            .id = "frost_silver", .dark = false,
            .veil_top = {1.0, 1.0, 1.0, 0.06}, .veil_bot = {0.89, 0.91, 0.93, 0.10},
            .ink = {0.086, 0.094, 0.114, 1.0}, .ink_sub = {0.271, 0.294, 0.341, 1.0},
            .ink_muted = {0.408, 0.439, 0.494, 1.0},
            .card_fill = {0.933, 0.949, 0.969, 0.74}, .card_top_glaze = {1.0, 1.0, 1.0, 0.38},
            .card_border = {0.086, 0.094, 0.114, 0.14}, .card_rim = {1.0, 1.0, 1.0, 0.88},
            .field_fill = {1.0, 1.0, 1.0, 0.80}, .field_border = {0.086, 0.094, 0.114, 0.18},
            .accent = {0.200, 0.255, 0.333, 1.0}, .accent_text = {1.0, 1.0, 1.0, 1.0},
            .avatar_top = {0.945, 0.957, 0.973, 1.0}, .avatar_bot = {0.839, 0.871, 0.914, 1.0},
            .danger = {0.863, 0.149, 0.149, 1.0},
        },
        {
            .id = "warm_alabaster", .dark = false,
            .veil_top = {1.0, 0.99, 0.97, 0.06}, .veil_bot = {0.94, 0.89, 0.82, 0.10},
            .ink = {0.133, 0.110, 0.086, 1.0}, .ink_sub = {0.322, 0.275, 0.231, 1.0},
            .ink_muted = {0.459, 0.404, 0.353, 1.0},
            .card_fill = {0.984, 0.957, 0.910, 0.74}, .card_top_glaze = {1.0, 0.992, 0.973, 0.38},
            .card_border = {0.133, 0.110, 0.086, 0.14}, .card_rim = {1.0, 0.992, 0.973, 0.88},
            .field_fill = {1.0, 0.992, 0.973, 0.80}, .field_border = {0.133, 0.110, 0.086, 0.18},
            .accent = {0.722, 0.396, 0.141, 1.0}, .accent_text = {1.0, 1.0, 1.0, 1.0},
            .avatar_top = {0.992, 0.961, 0.910, 1.0}, .avatar_bot = {0.941, 0.855, 0.753, 1.0},
            .danger = {0.788, 0.204, 0.169, 1.0},
        },
        {
            .id = "blossom_mist", .dark = false,
            .veil_top = {1.0, 0.98, 0.99, 0.06}, .veil_bot = {0.94, 0.86, 0.91, 0.10},
            .ink = {0.133, 0.086, 0.118, 1.0}, .ink_sub = {0.329, 0.243, 0.306, 1.0},
            .ink_muted = {0.463, 0.373, 0.435, 1.0},
            .card_fill = {0.984, 0.941, 0.965, 0.74}, .card_top_glaze = {1.0, 0.984, 0.992, 0.38},
            .card_border = {0.133, 0.086, 0.118, 0.14}, .card_rim = {1.0, 0.984, 0.992, 0.88},
            .field_fill = {1.0, 0.984, 0.992, 0.80}, .field_border = {0.133, 0.086, 0.118, 0.18},
            .accent = {0.769, 0.286, 0.533, 1.0}, .accent_text = {1.0, 1.0, 1.0, 1.0},
            .avatar_top = {0.992, 0.941, 0.965, 1.0}, .avatar_bot = {0.957, 0.816, 0.886, 1.0},
            .danger = {0.851, 0.220, 0.282, 1.0},
        },
        {
            .id = "celadon_jade", .dark = false,
            .veil_top = {0.97, 1.0, 0.99, 0.06}, .veil_bot = {0.85, 0.93, 0.89, 0.10},
            .ink = {0.075, 0.125, 0.110, 1.0}, .ink_sub = {0.224, 0.322, 0.290, 1.0},
            .ink_muted = {0.353, 0.459, 0.424, 1.0},
            .card_fill = {0.918, 0.973, 0.949, 0.74}, .card_top_glaze = {0.973, 1.0, 0.988, 0.38},
            .card_border = {0.075, 0.125, 0.110, 0.14}, .card_rim = {0.973, 1.0, 0.988, 0.88},
            .field_fill = {0.973, 1.0, 0.988, 0.80}, .field_border = {0.075, 0.125, 0.110, 0.18},
            .accent = {0.082, 0.525, 0.408, 1.0}, .accent_text = {1.0, 1.0, 1.0, 1.0},
            .avatar_top = {0.925, 0.980, 0.957, 1.0}, .avatar_bot = {0.773, 0.910, 0.855, 1.0},
            .danger = {0.851, 0.220, 0.220, 1.0},
        },
        {
            .id = "obsidian_prism", .dark = true,
            .veil_top = {0.020, 0.043, 0.094, 0.16}, .veil_bot = {0.016, 0.035, 0.078, 0.28},
            .ink = {0.961, 0.973, 1.0, 1.0}, .ink_sub = {0.776, 0.820, 0.902, 1.0},
            .ink_muted = {0.561, 0.616, 0.722, 1.0},
            .card_fill = {0.075, 0.118, 0.212, 0.72}, .card_top_glaze = {1.0, 1.0, 1.0, 0.12},
            .card_border = {1.0, 1.0, 1.0, 0.20}, .card_rim = {1.0, 1.0, 1.0, 0.28},
            .field_fill = {0.043, 0.075, 0.149, 0.62}, .field_border = {1.0, 1.0, 1.0, 0.24},
            .accent = {0.431, 0.659, 1.0, 1.0}, .accent_text = {0.039, 0.078, 0.161, 1.0},
            .avatar_top = {0.118, 0.188, 0.337, 1.0}, .avatar_bot = {0.067, 0.110, 0.208, 1.0},
            .danger = {1.0, 0.522, 0.522, 1.0},
        },
    };
    const char *env = getenv("TANDEM_LOCK_THEME");
    if (env && *env) {
        for (size_t i = 0; i < sizeof(palettes) / sizeof(palettes[0]); ++i) {
            if (strcmp(env, palettes[i].id) == 0) {
                return &palettes[i];
            }
        }
        if (strcmp(env, "dark") == 0) {
            return &palettes[5];
        }
    }
    return &palettes[0];
}

static void set_rgba(cairo_t *cr, rgba_t c, double alpha_mul) {
    cairo_set_source_rgba(cr, c.r, c.g, c.b, c.a * alpha_mul);
}

static void rounded_rect(cairo_t *cr, double x, double y, double w, double h, double r) {
    if (r > w * 0.5) r = w * 0.5;
    if (r > h * 0.5) r = h * 0.5;
    cairo_new_path(cr);
    cairo_arc(cr, x + w - r, y + r, r, -pi * 0.5, 0);
    cairo_arc(cr, x + w - r, y + h - r, r, 0, pi * 0.5);
    cairo_arc(cr, x + r, y + h - r, r, pi * 0.5, pi);
    cairo_arc(cr, x + r, y + r, r, pi, pi * 1.5);
    cairo_close_path(cr);
}

static void tandem_shade(cairo_t *cr, int height) {
    const lock_palette_t *p = active_palette();
    cairo_save(cr);
    cairo_pattern_t *wash = cairo_pattern_create_linear(0, 0, 0, height);
    cairo_pattern_add_color_stop_rgba(wash, 0.0, p->veil_top.r, p->veil_top.g, p->veil_top.b, p->veil_top.a);
    cairo_pattern_add_color_stop_rgba(wash, 0.45, 0.0, 0.0, 0.0, 0.0);
    cairo_pattern_add_color_stop_rgba(wash, 1.0, p->veil_bot.r, p->veil_bot.g, p->veil_bot.b, p->veil_bot.a);
    cairo_set_source(cr, wash);
    cairo_paint(cr);
    cairo_pattern_destroy(wash);
    cairo_restore(cr);
}

static void text_at(cairo_t *cr, const char *family, const char *value, double x, double y,
        double size, int weight, double tracking, rgba_t color, bool dark_shadow, bool center) {
    PangoLayout *layout = pango_cairo_create_layout(cr);
    PangoFontDescription *font = pango_font_description_new();
    pango_font_description_set_family(font, family);
    pango_font_description_set_absolute_size(font, size * PANGO_SCALE);
    pango_font_description_set_weight(font, weight);
    pango_layout_set_font_description(layout, font);
    pango_font_description_free(font);
    pango_layout_set_single_paragraph_mode(layout, true);
    pango_layout_set_text(layout, value, -1);
    PangoAttrList *attrs = pango_attr_list_new();
    pango_attr_list_insert(attrs, pango_attr_letter_spacing_new(tracking * PANGO_SCALE));
    pango_layout_set_attributes(layout, attrs);
    pango_attr_list_unref(attrs);
    if (size < 40) {
        pango_layout_set_width(layout, 280 * PANGO_SCALE);
        pango_layout_set_ellipsize(layout, PANGO_ELLIPSIZE_END);
    }
    PangoRectangle ink;
    pango_layout_get_extents(layout, &ink, NULL);
    if (center) x -= (ink.x + ink.width * 0.5) / PANGO_SCALE;
    y -= (ink.y + ink.height * 0.5) / PANGO_SCALE;
    if (dark_shadow) {
        cairo_move_to(cr, x, y + (size > 40 ? 2.5 : 1.0));
        cairo_set_source_rgba(cr, 0.015, 0.035, 0.080, 0.24);
        pango_cairo_show_layout(cr, layout);
    }
    cairo_move_to(cr, x, y);
    set_rgba(cr, color, 1.0);
    pango_cairo_show_layout(cr, layout);
    g_object_unref(layout);
}

static void draw_monogram_avatar(cairo_t *cr, const lock_palette_t *p, const char *account, double cy) {
    char initial[2] = { 'T', '\0' };
    if (account && account[0]) {
        initial[0] = (char)toupper((unsigned char)account[0]);
    }

    cairo_save(cr);
    // Soft ambient avatar shadow
    cairo_arc(cr, 0, cy + 4.0, 34.0, 0, pi * 2);
    cairo_set_source_rgba(cr, 0.04, 0.07, 0.14, p->dark ? 0.32 : 0.10);
    cairo_fill(cr);

    // Sculpted glass gradient circle
    cairo_arc(cr, 0, cy, 33.0, 0, pi * 2);
    cairo_pattern_t *grad = cairo_pattern_create_linear(0, cy - 33.0, 0, cy + 33.0);
    cairo_pattern_add_color_stop_rgba(grad, 0.0, p->avatar_top.r, p->avatar_top.g, p->avatar_top.b, 1.0);
    cairo_pattern_add_color_stop_rgba(grad, 1.0, p->avatar_bot.r, p->avatar_bot.g, p->avatar_bot.b, 1.0);
    cairo_set_source(cr, grad);
    cairo_fill_preserve(cr);
    cairo_pattern_destroy(grad);

    cairo_set_line_width(cr, 1.8);
    set_rgba(cr, p->card_rim, p->dark ? 0.70 : 0.96);
    cairo_stroke(cr);

    // Subtle inner accent ring
    cairo_arc(cr, 0, cy, 29.5, 0, pi * 2);
    cairo_set_line_width(cr, 1.0);
    set_rgba(cr, p->accent, 0.18);
    cairo_stroke(cr);

    rgba_t mono_color = p->dark ? p->ink : p->accent;
    text_at(cr, "Inter Display,Inter,sans-serif", initial, 0, cy, 28, 600, 0.0, mono_color, false, true);
    cairo_restore(cr);
}

static void draw_auth_card(cairo_t *cr, struct swaylock_state *state,
        const lock_palette_t *p, const char *account, double card_y) {
    const double card_w = 332.0;
    const double card_h = 256.0;
    const double card_x = -card_w * 0.5;
    const double radius = 28.0;

    cairo_save(cr);

    // Multi-pass soft elevation shadow (unclipped, zero rectangular edge artifacts)
    for (int i = 6; i >= 1; --i) {
        double spread = i * 3.2;
        double y_off = 3.0 + i * 1.8;
        double a = (p->dark ? 0.055 : 0.018) * (7 - i) / 6.0;
        rounded_rect(cr, card_x - spread, card_y + y_off - spread * 0.5,
                card_w + spread * 2.0, card_h + spread * 1.5, radius + spread * 0.6);
        cairo_set_source_rgba(cr, 0.03, 0.06, 0.12, a);
        cairo_fill(cr);
    }

    // Translucent Liquid Glass body
    rounded_rect(cr, card_x, card_y, card_w, card_h, radius);
    set_rgba(cr, p->card_fill, 1.0);
    cairo_fill(cr);

    // Top-half crystal sheen gradient clipped to card
    cairo_save(cr);
    rounded_rect(cr, card_x, card_y, card_w, card_h, radius);
    cairo_clip(cr);
    cairo_pattern_t *sheen = cairo_pattern_create_linear(0, card_y, 0, card_y + card_h * 0.45);
    cairo_pattern_add_color_stop_rgba(sheen, 0.0,
            p->card_top_glaze.r, p->card_top_glaze.g, p->card_top_glaze.b, p->card_top_glaze.a);
    cairo_pattern_add_color_stop_rgba(sheen, 1.0,
            p->card_top_glaze.r, p->card_top_glaze.g, p->card_top_glaze.b, 0.0);
    cairo_set_source(cr, sheen);
    cairo_rectangle(cr, card_x, card_y, card_w, card_h * 0.5);
    cairo_fill(cr);
    cairo_pattern_destroy(sheen);
    cairo_restore(cr);

    // Inner luminous specular rim + crisp outer glass border
    rounded_rect(cr, card_x + 1.0, card_y + 1.0, card_w - 2.0, card_h - 2.0, radius - 1.0);
    cairo_set_line_width(cr, 1.2);
    set_rgba(cr, p->card_rim, p->dark ? 0.55 : 0.85);
    cairo_stroke(cr);

    rounded_rect(cr, card_x + 0.5, card_y + 0.5, card_w - 1.0, card_h - 1.0, radius);
    cairo_set_line_width(cr, 1.0);
    set_rgba(cr, p->card_border, 1.0);
    cairo_stroke(cr);

    // Monogram Avatar + Account Name
    draw_monogram_avatar(cr, p, account, card_y + 57.0);
    text_at(cr, "Inter,Noto Sans CJK SC,sans-serif", account,
            0, card_y + 116.0, 19, 600, -0.2, p->ink, false, true);

    // Frosted Pill Password Input
    const double field_w = 284.0;
    const double field_h = 44.0;
    const double field_x = -field_w * 0.5;
    const double field_y = card_y + 146.0;
    const double field_cy = field_y + field_h * 0.5;

    bool busy = state->auth_state == AUTH_STATE_VALIDATING;
    bool invalid = state->auth_state == AUTH_STATE_INVALID && !state->password.len;
    bool has_input = state->password.len > 0;

    rounded_rect(cr, field_x, field_y, field_w, field_h, field_h * 0.5);
    set_rgba(cr, p->field_fill, 1.0);
    cairo_fill_preserve(cr);
    cairo_set_line_width(cr, 1.7);
    set_rgba(cr, invalid ? p->danger : p->accent, invalid ? 0.95 : 0.85);
    cairo_stroke(cr);

    // Minimalist padlock icon on left
    cairo_save(cr);
    cairo_set_line_join(cr, CAIRO_LINE_JOIN_ROUND);
    cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND);
    set_rgba(cr, p->ink_sub, 0.90);
    cairo_set_line_width(cr, 1.55);
    double lx = field_x + 25.0;
    cairo_new_path(cr);
    cairo_arc(cr, lx, field_cy - 3.6, 3.6, pi, 2.0 * pi);
    cairo_line_to(cr, lx + 3.6, field_cy - 0.8);
    cairo_move_to(cr, lx - 3.6, field_cy - 3.6);
    cairo_line_to(cr, lx - 3.6, field_cy - 0.8);
    cairo_stroke(cr);
    rounded_rect(cr, lx - 5.6, field_cy - 0.8, 11.2, 8.6, 2.0);
    cairo_stroke(cr);

    // Right circular submit indicator (`→`)
    double bx = field_x + field_w - 22.0;
    cairo_arc(cr, bx, field_cy, 16.5, 0, pi * 2);
    if (has_input && !busy) {
        set_rgba(cr, p->accent, 1.0);
        cairo_fill(cr);
        set_rgba(cr, p->accent_text, 1.0);
    } else {
        set_rgba(cr, p->accent, 0.12);
        cairo_fill(cr);
        set_rgba(cr, p->ink_sub, 0.85);
    }
    cairo_set_line_width(cr, 1.7);
    cairo_move_to(cr, bx - 4.8, field_cy);
    cairo_line_to(cr, bx + 4.8, field_cy);
    cairo_move_to(cr, bx + 1.0, field_cy - 3.8);
    cairo_line_to(cr, bx + 4.8, field_cy);
    cairo_line_to(cr, bx + 1.0, field_cy + 3.8);
    cairo_stroke(cr);
    cairo_restore(cr);

    // Password dots / placeholder / validating status
    int dots = state->password.len > 18 ? 18 : (int)state->password.len;
    if (busy) {
        text_at(cr, "Inter,Noto Sans CJK SC,sans-serif", "正在验证…",
                0, field_cy, 14.5, 500, 0.1, p->ink_sub, false, true);
    } else {
        if (!dots) {
            text_at(cr, "Inter,Noto Sans CJK SC,sans-serif", "输入密码",
                    field_x + 48.0, field_cy, 14.5, 400, 0.1, p->ink_muted, false, false);
        }
        set_rgba(cr, p->ink, 0.96);
        for (int i = 0; i < dots; ++i) {
            cairo_arc(cr, field_x + 48.0 + 9.8 * i, field_cy, 3.0, 0, pi * 2);
            cairo_fill(cr);
        }
        set_rgba(cr, p->accent, 0.88);
        cairo_rectangle(cr, field_x + 43.0 + 9.8 * dots, field_cy - 9.0, 1.6, 18.0);
        cairo_fill(cr);
    }

    // Status / hint text inside card footer
    if (!busy) {
        const char *hint = state->xkb.caps_lock ? "大写锁定已开启" :
                           invalid ? "密码不正确，请重试" : "按回车键解锁";
        rgba_t hint_col = invalid ? p->danger : p->ink_muted;
        text_at(cr, "Inter,Noto Sans CJK SC,sans-serif", hint,
                0, card_y + 218.0, 13, 500, 0.1, hint_col, false, true);
    }

    cairo_restore(cr);
}

static void face(cairo_t *cr, struct swaylock_state *state, double width, double height) {
    const lock_palette_t *p = active_palette();
    double factor = fmin(width / 420.0, fmin(height / 520.0, fmin(1.25, fmax(0.84, height / 940.0))));
    if (factor <= 0) return;

    cairo_save(cr);
    cairo_translate(cr, width * 0.5, 0);
    cairo_scale(cr, factor, factor);
    height /= factor;

    time_t now = time(NULL);
    struct tm tm;
    if (localtime_r(&now, &tm)) {
        char date[64], clock_str[16];
        const char *days[] = {"日", "一", "二", "三", "四", "五", "六"};
        snprintf(date, sizeof(date), "%d 月 %d 日  ·  星期%s",
                tm.tm_mon + 1, tm.tm_mday, days[tm.tm_wday]);
        strftime(clock_str, sizeof(clock_str), "%H:%M", &tm);
        double date_y = fmax(76.0, height * 0.115);
        text_at(cr, "Inter,Noto Sans CJK SC,sans-serif", date,
                0, date_y, 18, 500, 0.15, p->ink_sub, p->dark, true);
        text_at(cr, "Inter Display,Inter,sans-serif", clock_str,
                0, date_y + 72.0, 112, 300, -3.5, p->ink, p->dark, true);
    }

    static char account[128];
    if (!account[0]) {
        struct passwd *user = getpwuid(getuid());
        const char *name = user ? user->pw_name : NULL;
        snprintf(account, sizeof(account), "%s",
                name && g_utf8_validate(name, -1, NULL) ? name : "tandem");
    }

    double card_y = fmin(height - 256.0 - 76.0, fmax(height * 0.56, height * 0.62 - 25.6));
    draw_auth_card(cr, state, p, account, card_y);

    cairo_restore(cr);
}

static bool render_frame(struct swaylock_surface *surface) {
    int width = (int)surface->width < 760 ? (int)surface->width : 760;
    int height = (int)surface->height;
    int scale = surface->scale;
    struct pool_buffer *buffer = get_next_buffer(surface->state->shm,
            surface->indicator_buffers, width * scale, height * scale);
    if (!buffer) return false;
    cairo_t *cr = buffer->cairo;
    cairo_save(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
    cairo_paint(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_OVER);
    cairo_scale(cr, scale, scale);
    face(cr, surface->state, width, height);
    cairo_restore(cr);
    wl_subsurface_set_position(surface->subsurface, (surface->width - width) / 2, 0);
    wl_surface_set_buffer_scale(surface->child, scale);
    wl_surface_attach(surface->child, buffer->buffer, 0, 0);
    wl_surface_damage_buffer(surface->child, 0, 0, INT32_MAX, INT32_MAX);
    wl_surface_commit(surface->child);
    return true;
}

void tandem_clock_start(struct swaylock_state *state);

static void clock_tick(void *data) {
    struct swaylock_state *state = data;
    damage_state(state);
    tandem_clock_start(state);
}

void tandem_clock_start(struct swaylock_state *state) {
    time_t now = time(NULL);
    loop_add_timer(state->eventloop, (60 - now % 60) * 1000, clock_tick, state);
}
