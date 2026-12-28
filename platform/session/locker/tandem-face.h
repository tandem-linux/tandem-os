// Drawing only. swaylock owns the compositor lock, input, PAM and readiness.
// The renderer never accesses the contents of the password buffer.
#include <pwd.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>
#include <pango/pangocairo.h>
#include "loop.h"

static const double pi = 3.14159265358979323846;

static void tandem_shade(cairo_t *cr, int height) {
    cairo_save(cr);
    cairo_pattern_t *wash = cairo_pattern_create_linear(0, 0, 0, height);
    cairo_pattern_add_color_stop_rgba(wash, 0, .025, .065, .14, .29);
    cairo_pattern_add_color_stop_rgba(wash, .23, .026, .074, .15, .34);
    cairo_pattern_add_color_stop_rgba(wash, .49, .022, .055, .13, .09);
    cairo_pattern_add_color_stop_rgba(wash, .79, .024, .058, .12, .43);
    cairo_pattern_add_color_stop_rgba(wash, 1, .022, .05, .11, .56);
    cairo_set_source(cr, wash);
    cairo_paint(cr);
    cairo_pattern_destroy(wash);
    cairo_restore(cr);
}

static void text_at(cairo_t *cr, const char *value, double x, double y,
        double size, int weight, double tracking, double alpha, bool center) {
    PangoLayout *layout = pango_cairo_create_layout(cr);
    PangoFontDescription *font = pango_font_description_new();
    pango_font_description_set_family(font, "DejaVu Sans,Noto Sans CJK SC,sans-serif");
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
        pango_layout_set_width(layout, 310 * PANGO_SCALE);
        pango_layout_set_ellipsize(layout, PANGO_ELLIPSIZE_END);
    }
    PangoRectangle ink;
    pango_layout_get_extents(layout, &ink, NULL);
    if (center) x -= (ink.x + ink.width * .5) / PANGO_SCALE;
    y -= (ink.y + ink.height * .5) / PANGO_SCALE;
    cairo_move_to(cr, x, y + (size > 40 ? 3 : 1));
    cairo_set_source_rgba(cr, .015, .037, .084, .16);
    pango_cairo_show_layout(cr, layout);
    cairo_move_to(cr, x, y);
    cairo_set_source_rgba(cr, 1, 1, 1, alpha);
    pango_cairo_show_layout(cr, layout);
    g_object_unref(layout);
}

static void capsule(cairo_t *cr, double left, double right, double y, double r) {
    cairo_new_path(cr);
    cairo_arc(cr, right-r, y, r, -pi/2, pi/2);
    cairo_arc(cr, left+r, y, r, pi/2, pi*1.5);
    cairo_close_path(cr);
}

// A small mountain landscape inside a circular, translucent rim.
static void portrait(cairo_t *cr, double y) {
    cairo_save(cr);
    cairo_translate(cr, 0, y);
    cairo_arc(cr, 0, 1.8, 38.5, 0, pi*2);
    cairo_set_source_rgba(cr, .02, .045, .09, .22);
    cairo_fill(cr);
    cairo_arc(cr, 0, 0, 37, 0, pi*2);
    cairo_clip(cr);
    cairo_pattern_t *sky = cairo_pattern_create_linear(-10, -36, 5, 25);
    cairo_pattern_add_color_stop_rgb(sky, 0, .26, .54, .85);
    cairo_pattern_add_color_stop_rgb(sky, .66, .94, .79, .7);
    cairo_pattern_add_color_stop_rgb(sky, 1, .96, .72, .63);
    cairo_set_source(cr, sky);
    cairo_paint(cr);
    cairo_pattern_destroy(sky);
    cairo_arc(cr, 12, -11, 8, 0, pi*2);
    cairo_set_source_rgb(cr, 1, .96, .82);
    cairo_fill(cr);
    cairo_move_to(cr, -42, 12);
    cairo_line_to(cr, -13, -12);
    cairo_line_to(cr, 8, 9);
    cairo_line_to(cr, 27, -4);
    cairo_line_to(cr, 44, 7);
    cairo_line_to(cr, 44, 44);
    cairo_line_to(cr, -42, 44);
    cairo_set_source_rgb(cr, .32, .45, .67);
    cairo_fill(cr);
    cairo_move_to(cr, -44, -3);
    cairo_curve_to(cr, -17, 7, -5, 18, 44, 23);
    cairo_line_to(cr, 42, 44);
    cairo_line_to(cr, -42, 44);
    cairo_set_source_rgb(cr, .15, .29, .51);
    cairo_fill(cr);
    cairo_move_to(cr, -27, 38);
    cairo_curve_to(cr, -9, 15, 16, 12, 42, 4);
    cairo_line_to(cr, 42, 44);
    cairo_line_to(cr, -27, 44);
    cairo_set_source_rgb(cr, .075, .16, .32);
    cairo_fill(cr);
    cairo_restore(cr);
    cairo_arc(cr, 0, y, 37, 0, pi*2);
    cairo_set_source_rgba(cr, 1, 1, 1, .76);
    cairo_set_line_width(cr, 1.65);
    cairo_stroke(cr);
}

static void unlock_field(cairo_t *cr, struct swaylock_state *state, double y) {
    bool busy = state->auth_state == AUTH_STATE_VALIDATING;
    bool invalid = state->auth_state == AUTH_STATE_INVALID && !state->password.len;
    cairo_save(cr);
    cairo_translate(cr, 0, y);
    cairo_set_line_join(cr, CAIRO_LINE_JOIN_ROUND);
    cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND);
    capsule(cr, -145, 145, 0, 24);
    cairo_set_source_rgba(cr, .04, .075, .15, .57);
    cairo_fill_preserve(cr);
    cairo_set_source_rgba(cr, 1, 1, 1, .13);
    cairo_fill_preserve(cr);
    cairo_set_line_width(cr, 1.5);
    cairo_set_source_rgba(cr, 1, invalid ? .69 : 1, invalid ? .64 : 1, invalid ? .95 : .68);
    cairo_stroke(cr);
    // Padlock and a Return key glyph. Keyboard focus is always active.
    cairo_set_source_rgba(cr, 1, 1, 1, .92);
    cairo_set_line_width(cr, 1.7);
    cairo_arc(cr, -118, -4, 4.5, pi, 2*pi);
    cairo_line_to(cr, -113.5, -1);
    cairo_move_to(cr, -122.5, -4);
    cairo_line_to(cr, -122.5, -1);
    cairo_rectangle(cr, -125, -1, 14, 10);
    cairo_stroke(cr);
    cairo_move_to(cr, 124, -6);
    cairo_line_to(cr, 124, 2);
    cairo_line_to(cr, 109, 2);
    cairo_move_to(cr, 114, -3);
    cairo_line_to(cr, 109, 2);
    cairo_line_to(cr, 114, 7);
    cairo_stroke(cr);
    int dots = state->password.len > 19 ? 19 : (int)state->password.len;
    if (busy) {
        text_at(cr, "正在验证…", 0, 0, 16, 500, .2, .96, true);
    } else {
        if (!dots) text_at(cr, "输入密码", -87, -1, 16, 400, .2, .87, false);
        cairo_set_source_rgba(cr, 1, 1, 1, .99);
        for (int i = 0; i < dots; ++i) {
            cairo_arc(cr, -89 + 9.5*i, 0, 2.9, 0, 2*pi);
            cairo_fill(cr);
        }
        cairo_rectangle(cr, -93 + 9.5*dots, -10, 1.75, 20);
        cairo_fill(cr);
    }
    const char *hint = state->xkb.caps_lock ? "大写锁定已开启" :
                       invalid ? "密码不正确，请重试" : "按回车键解锁";
    if (!busy) text_at(cr, hint, 0, 46, 14, 500, .2, .95, true);
    cairo_restore(cr);
}

static void face(cairo_t *cr, struct swaylock_state *state, double width, double height) {
    double factor = fmin(width/390, fmin(height/480, fmin(1.4, fmax(.83, height/900))));
    if (factor <= 0) return;
    cairo_save(cr);
    cairo_translate(cr, width*.5, 0);
    cairo_scale(cr, factor, factor);
    height /= factor;
    time_t now = time(NULL);
    struct tm tm;
    if (localtime_r(&now, &tm)) {
        char date[48], clock[12];
        const char *days[] = {"日", "一", "二", "三", "四", "五", "六"};
        snprintf(date, sizeof(date), "%d月%d日  星期%s", tm.tm_mon+1, tm.tm_mday, days[tm.tm_wday]);
        strftime(clock, sizeof(clock), "%H:%M", &tm);
        double date_y = height * .118;
        text_at(cr, date, 0, date_y, 23, 500, .15, .98, true);
        text_at(cr, clock, 0, date_y+88, 127, 700, -7.5, .98, true);
    }
    double field_y = height - fmax(80, height * .127);
    portrait(cr, field_y-119);
    static char account[128];
    if (!account[0]) {
        struct passwd *user = getpwuid(getuid());
        const char *name = user ? user->pw_name : NULL;
        snprintf(account, sizeof(account), "%s", name && g_utf8_validate(name, -1, NULL) ? name : "tandem");
    }
    text_at(cr, account, 0, field_y-54, 22, 600, -.35, 1, true);
    unlock_field(cr, state, field_y);
    cairo_restore(cr);
}

static bool render_frame(struct swaylock_surface *surface) {
    int width = (int)surface->width < 720 ? (int)surface->width : 720;
    int height = (int)surface->height;
    int scale = surface->scale;
    struct pool_buffer *buffer = get_next_buffer(surface->state->shm,
            surface->indicator_buffers, width*scale, height*scale);
    if (!buffer) return false;
    cairo_t *cr = buffer->cairo;
    cairo_save(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR);
    cairo_paint(cr);
    cairo_set_operator(cr, CAIRO_OPERATOR_OVER);
    cairo_scale(cr, scale, scale);
    face(cr, surface->state, width, height);
    cairo_restore(cr);
    wl_subsurface_set_position(surface->subsurface, (surface->width-width)/2, 0);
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
    loop_add_timer(state->eventloop, (60 - now % 60)*1000, clock_tick, state);
}
