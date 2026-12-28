#include <pango/pangocairo.h>
#include <stdbool.h>
#include <stdint.h>
static void round_box(cairo_t *cr, double x, double y, double w, double h, double r) {
    double q = 1.570796327;
    cairo_new_sub_path(cr);
    cairo_arc(cr, x + w - r, y + r, r, -q, 0);
    cairo_arc(cr, x + w - r, y + h - r, r, 0, q);
    cairo_arc(cr, x + r, y + h - r, r, q, q * 2);
    cairo_arc(cr, x + r, y + r, r, q * 2, q * 3);
    cairo_close_path(cr);
}
static void ink(cairo_t *cr, int rgb, double alpha) {
    cairo_set_source_rgba(cr, (rgb >> 16) / 255., ((rgb >> 8) & 255) / 255., (rgb & 255) / 255.,
                          alpha);
}
enum LabelRole { Name, Hint, Heading };
static void label(cairo_t *cr, const char *s, int x, int y, enum LabelRole role) {
    PangoLayout *l = pango_cairo_create_layout(cr);
    PangoFontDescription *font =
        pango_font_description_from_string(role == Heading ? "Sans Bold 12px" : role == Hint ? "Sans 13px" : "Sans 14px");
    pango_layout_set_font_description(l, font);
    pango_layout_set_text(l, s, -1);
    int w, h;
    pango_layout_get_pixel_size(l, &w, &h);
    cairo_move_to(cr, role == Hint ? x - w : x, y - h / 2);
    pango_cairo_show_layout(cr, l);
    pango_font_description_free(font);
    g_object_unref(l);
}
struct PaintRow {
    int32_t width, height, scale, page_height, top, row_height;
    const char *name, *hint;
    bool first, dark, selected, disabled, arrow, checked, separator, heading;
};
void pureviewer_paint_row(uint32_t *pixels, const struct PaintRow *item) {
    int width = item->width, height = item->height, scale = item->scale;
    int top = item->top, row = item->row_height, h = item->page_height;
    bool dark = item->dark, selected = item->selected;
    cairo_surface_t *surface =
        cairo_image_surface_create_for_data((unsigned char *)pixels, CAIRO_FORMAT_ARGB32,
                                            width * scale, height * scale, width * scale * 4);
    cairo_t *cr = cairo_create(surface);
    cairo_scale(cr, scale, scale);
    if (item->first) {
        round_box(cr, .5, .5, width - 1, h - 1, 12);
        ink(cr, dark ? 0x29292c : 0xf8f8f9, .96);
        cairo_fill_preserve(cr);
        ink(cr, dark ? 0xffffff : 0, .23);
        cairo_set_line_width(cr, 1);
        cairo_stroke(cr);
    }
    if (item->separator) {
        ink(cr, dark ? 0xffffff : 0, .16);
        cairo_rectangle(cr, 14, top - 5, width - 28, 1);
        cairo_fill(cr);
    }
    if (selected) {
        round_box(cr, 6, top, width - 12, row, 6);
        ink(cr, dark ? 0x1265ce : 0x0867dc, 1);
        cairo_fill(cr);
    }
    int y = top + row / 2;
    int secondary = dark ? 0xc4c4c4 : 0x5c5c5c;
    if (item->heading)
        ink(cr, secondary, 1);
    else
        ink(cr, selected || dark ? 0xffffff : 0x202023, item->disabled ? .45 : 1);
    label(cr, item->name, 26, y, item->heading ? Heading : Name);
    cairo_set_line_width(cr, 1.8);
    cairo_set_line_join(cr, CAIRO_LINE_JOIN_ROUND);
    if (item->checked) {
        cairo_move_to(cr, 11, y);
        cairo_rel_line_to(cr, 3, 3);
        cairo_rel_line_to(cr, 6, -7);
        cairo_stroke(cr);
    }
    if (item->arrow) {
        cairo_move_to(cr, width - 21, y - 4);
        cairo_rel_line_to(cr, 4, 4);
        cairo_rel_line_to(cr, -4, 4);
        cairo_stroke(cr);
    } else if (*item->hint) {
        if (!selected)
            ink(cr, secondary, 1);
        label(cr, item->hint, width - 17, y, Hint);
    }
    cairo_destroy(cr);
    cairo_surface_flush(surface);
    cairo_surface_destroy(surface);
}
