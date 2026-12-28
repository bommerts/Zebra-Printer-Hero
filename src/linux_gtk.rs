#![cfg(target_os = "linux")]
#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals, dead_code)]

use std::ffi::{c_char, c_double, c_int, c_uint, c_void, CString};

pub type gboolean = c_int;
pub type gint = c_int;
pub type guint = c_uint;
pub type gulong = usize;
pub type gpointer = *mut c_void;
pub type GCallback = unsafe extern "C" fn();

pub const GTK_ORIENTATION_HORIZONTAL: c_int = 0;
pub const GTK_ORIENTATION_VERTICAL: c_int = 1;
pub const GTK_WINDOW_TOPLEVEL: c_int = 0;
pub const GTK_POLICY_AUTOMATIC: c_int = 1;
pub const GTK_POLICY_NEVER: c_int = 2;
pub const GTK_SHADOW_IN: c_int = 1;
pub const GTK_ALIGN_START: c_int = 1;
pub const GTK_ALIGN_END: c_int = 2;
pub const GTK_ALIGN_CENTER: c_int = 3;
pub const GTK_WRAP_WORD_CHAR: c_int = 3;
pub const GTK_SELECTION_SINGLE: c_int = 1;
pub const GTK_DIALOG_MODAL: c_int = 1;

pub const CAIRO_FORMAT_A8: c_int = 2;
pub const PANGO_SCALE: c_int = 1024;
pub const GDK_CONTROL_MASK: c_uint = 1 << 2;
pub const GDK_KEY_Return: c_uint = 0xFF0D;
pub const GDK_KEY_KP_Enter: c_uint = 0xFF8D;
pub const GDK_KEY_F5: c_uint = 0xFFC2;
pub const GDK_KEY_p: c_uint = 0x0070;
pub const GDK_KEY_P: c_uint = 0x0050;

#[repr(C)]
pub struct GtkTextIter {
    pub dummy1: *mut c_void,
    pub dummy2: *mut c_void,
    pub dummy3: c_int,
    pub dummy4: c_int,
    pub dummy5: c_int,
    pub dummy6: c_int,
    pub dummy7: c_int,
    pub dummy8: c_int,
    pub dummy9: *mut c_void,
    pub dummy10: *mut c_void,
    pub dummy11: c_int,
    pub dummy12: c_int,
    pub dummy13: c_int,
    pub dummy14: *mut c_void,
}

#[repr(C)]
pub struct GdkEventKey {
    pub event_type: c_int,
    pub window: *mut c_void,
    pub send_event: i8,
    pub time: u32,
    pub state: c_uint,
    pub keyval: c_uint,
    pub length: c_int,
    pub string: *mut c_char,
    pub hardware_keycode: u16,
    pub group: u8,
    pub is_modifier: c_uint,
}

pub fn cstr(s: &str) -> CString {
    let clean: String = s.chars().filter(|&c| c != '\0').collect();
    CString::new(clean).unwrap_or_else(|_| CString::new("").unwrap())
}

extern "C" {
    // GTK / GLib / GObject
    pub fn gtk_init(argc: *mut c_int, argv: *mut *mut *mut c_char);
    pub fn gtk_main();
    pub fn gtk_main_quit();
    pub fn g_idle_add(
        func: unsafe extern "C" fn(gpointer) -> gboolean,
        data: gpointer,
    ) -> guint;
    pub fn g_free(mem: gpointer);
    pub fn g_signal_connect_data(
        instance: gpointer,
        detailed_signal: *const c_char,
        c_handler: GCallback,
        data: gpointer,
        destroy_data: *mut c_void,
        connect_flags: c_int,
    ) -> gulong;

    pub fn gtk_window_new(win_type: c_int) -> *mut c_void;
    pub fn gtk_window_set_title(window: *mut c_void, title: *const c_char);
    pub fn gtk_window_set_default_size(window: *mut c_void, width: c_int, height: c_int);
    pub fn gtk_window_set_transient_for(window: *mut c_void, parent: *mut c_void);
    pub fn gtk_window_set_modal(window: *mut c_void, modal: gboolean);
    pub fn gtk_window_set_icon_from_file(
        window: *mut c_void,
        filename: *const c_char,
        err: *mut *mut c_void,
    ) -> gboolean;

    pub fn gtk_widget_show_all(widget: *mut c_void);
    pub fn gtk_widget_destroy(widget: *mut c_void);
    pub fn gtk_widget_set_sensitive(widget: *mut c_void, sensitive: gboolean);
    pub fn gtk_widget_set_size_request(widget: *mut c_void, width: c_int, height: c_int);
    pub fn gtk_widget_set_hexpand(widget: *mut c_void, expand: gboolean);
    pub fn gtk_widget_set_vexpand(widget: *mut c_void, expand: gboolean);
    pub fn gtk_widget_set_halign(widget: *mut c_void, align: c_int);
    pub fn gtk_widget_set_margin_start(widget: *mut c_void, margin: c_int);
    pub fn gtk_widget_set_margin_end(widget: *mut c_void, margin: c_int);
    pub fn gtk_widget_set_margin_top(widget: *mut c_void, margin: c_int);
    pub fn gtk_widget_set_margin_bottom(widget: *mut c_void, margin: c_int);
    pub fn gtk_widget_queue_draw(widget: *mut c_void);
    pub fn gtk_widget_get_allocated_width(widget: *mut c_void) -> c_int;
    pub fn gtk_widget_get_allocated_height(widget: *mut c_void) -> c_int;
    pub fn gtk_widget_grab_focus(widget: *mut c_void);
    pub fn gtk_widget_get_style_context(widget: *mut c_void) -> *mut c_void;
    pub fn gtk_style_context_add_class(ctx: *mut c_void, class_name: *const c_char);

    pub fn gtk_container_add(container: *mut c_void, widget: *mut c_void);
    pub fn gtk_container_set_border_width(container: *mut c_void, border_width: c_uint);
    pub fn gtk_container_get_children(container: *mut c_void) -> *mut GList;
    pub fn g_list_free(list: *mut GList);

    pub fn gtk_box_new(orientation: c_int, spacing: c_int) -> *mut c_void;
    pub fn gtk_box_pack_start(
        box_w: *mut c_void,
        child: *mut c_void,
        expand: gboolean,
        fill: gboolean,
        padding: c_uint,
    );
    pub fn gtk_box_pack_end(
        box_w: *mut c_void,
        child: *mut c_void,
        expand: gboolean,
        fill: gboolean,
        padding: c_uint,
    );

    pub fn gtk_grid_new() -> *mut c_void;
    pub fn gtk_grid_set_row_spacing(grid: *mut c_void, spacing: c_uint);
    pub fn gtk_grid_set_column_spacing(grid: *mut c_void, spacing: c_uint);
    pub fn gtk_grid_set_column_homogeneous(grid: *mut c_void, homogeneous: gboolean);
    pub fn gtk_grid_attach(
        grid: *mut c_void,
        child: *mut c_void,
        left: c_int,
        top: c_int,
        width: c_int,
        height: c_int,
    );

    pub fn gtk_separator_new(orientation: c_int) -> *mut c_void;
    pub fn gtk_label_new(text: *const c_char) -> *mut c_void;
    pub fn gtk_label_set_text(label: *mut c_void, text: *const c_char);
    pub fn gtk_label_set_xalign(label: *mut c_void, xalign: f32);

    pub fn gtk_button_new_with_label(label: *const c_char) -> *mut c_void;
    pub fn gtk_button_set_label(button: *mut c_void, label: *const c_char);
    pub fn gtk_check_button_new_with_label(label: *const c_char) -> *mut c_void;
    pub fn gtk_toggle_button_get_active(toggle: *mut c_void) -> gboolean;
    pub fn gtk_toggle_button_set_active(toggle: *mut c_void, is_active: gboolean);

    pub fn gtk_combo_box_text_new() -> *mut c_void;
    pub fn gtk_combo_box_text_append_text(combo: *mut c_void, text: *const c_char);
    pub fn gtk_combo_box_text_remove_all(combo: *mut c_void);
    pub fn gtk_combo_box_get_active(combo: *mut c_void) -> c_int;
    pub fn gtk_combo_box_set_active(combo: *mut c_void, index: c_int);

    pub fn gtk_entry_new() -> *mut c_void;
    pub fn gtk_entry_set_text(entry: *mut c_void, text: *const c_char);
    pub fn gtk_entry_get_text(entry: *mut c_void) -> *const c_char;
    pub fn gtk_entry_set_placeholder_text(entry: *mut c_void, text: *const c_char);

    pub fn gtk_spin_button_new_with_range(min: c_double, max: c_double, step: c_double) -> *mut c_void;
    pub fn gtk_spin_button_set_value(spin: *mut c_void, value: c_double);
    pub fn gtk_spin_button_get_value_as_int(spin: *mut c_void) -> c_int;

    pub fn gtk_scrolled_window_new(hadj: *mut c_void, vadj: *mut c_void) -> *mut c_void;
    pub fn gtk_scrolled_window_set_policy(sw: *mut c_void, hpol: c_int, vpol: c_int);
    pub fn gtk_scrolled_window_set_shadow_type(sw: *mut c_void, shadow: c_int);

    pub fn gtk_text_view_new() -> *mut c_void;
    pub fn gtk_text_view_set_wrap_mode(tv: *mut c_void, wrap_mode: c_int);
    pub fn gtk_text_view_get_buffer(tv: *mut c_void) -> *mut c_void;
    pub fn gtk_text_buffer_set_text(buf: *mut c_void, text: *const c_char, len: c_int);
    pub fn gtk_text_buffer_get_start_iter(buf: *mut c_void, iter: *mut GtkTextIter);
    pub fn gtk_text_buffer_get_end_iter(buf: *mut c_void, iter: *mut GtkTextIter);
    pub fn gtk_text_buffer_get_text(
        buf: *mut c_void,
        start: *const GtkTextIter,
        end: *const GtkTextIter,
        include_hidden: gboolean,
    ) -> *mut c_char;

    pub fn gtk_list_box_new() -> *mut c_void;
    pub fn gtk_list_box_set_selection_mode(lb: *mut c_void, mode: c_int);
    pub fn gtk_list_box_insert(lb: *mut c_void, child: *mut c_void, position: c_int);
    pub fn gtk_list_box_get_selected_row(lb: *mut c_void) -> *mut c_void;
    pub fn gtk_list_box_select_row(lb: *mut c_void, row: *mut c_void);
    pub fn gtk_list_box_get_row_at_index(lb: *mut c_void, index: c_int) -> *mut c_void;
    pub fn gtk_list_box_row_get_index(row: *mut c_void) -> c_int;

    pub fn gtk_drawing_area_new() -> *mut c_void;
    pub fn gtk_clipboard_get(selection: *mut c_void) -> *mut c_void;
    pub fn gtk_clipboard_set_text(clip: *mut c_void, text: *const c_char, len: c_int);
    pub fn gdk_atom_intern(atom_name: *const c_char, only_if_exists: gboolean) -> *mut c_void;

    pub fn gtk_dialog_new() -> *mut c_void;
    pub fn gtk_dialog_get_content_area(dialog: *mut c_void) -> *mut c_void;
    pub fn gtk_dialog_run(dialog: *mut c_void) -> c_int;
    pub fn gtk_dialog_response(dialog: *mut c_void, response_id: c_int);
    pub fn gtk_dialog_add_button(
        dialog: *mut c_void,
        button_text: *const c_char,
        response_id: c_int,
    ) -> *mut c_void;

    // Cairo
    pub fn cairo_image_surface_create(format: c_int, width: c_int, height: c_int) -> *mut c_void;
    pub fn cairo_image_surface_get_data(surface: *mut c_void) -> *mut u8;
    pub fn cairo_image_surface_get_stride(surface: *mut c_void) -> c_int;
    pub fn cairo_surface_flush(surface: *mut c_void);
    pub fn cairo_surface_destroy(surface: *mut c_void);
    pub fn cairo_create(surface: *mut c_void) -> *mut c_void;
    pub fn cairo_destroy(cr: *mut c_void);
    pub fn cairo_set_source_rgb(cr: *mut c_void, r: c_double, g: c_double, b: c_double);
    pub fn cairo_set_source_rgba(cr: *mut c_void, r: c_double, g: c_double, b: c_double, a: c_double);
    pub fn cairo_rectangle(cr: *mut c_void, x: c_double, y: c_double, w: c_double, h: c_double);
    pub fn cairo_fill(cr: *mut c_void);
    pub fn cairo_stroke(cr: *mut c_void);
    pub fn cairo_set_line_width(cr: *mut c_void, w: c_double);
    pub fn cairo_move_to(cr: *mut c_void, x: c_double, y: c_double);
    pub fn cairo_save(cr: *mut c_void);
    pub fn cairo_restore(cr: *mut c_void);
    pub fn cairo_clip(cr: *mut c_void);

    // Pango + PangoCairo
    pub fn pango_cairo_create_layout(cr: *mut c_void) -> *mut c_void;
    pub fn pango_font_description_from_string(desc: *const c_char) -> *mut c_void;
    pub fn pango_font_description_set_absolute_size(desc: *mut c_void, size: c_double);
    pub fn pango_font_description_free(desc: *mut c_void);
    pub fn pango_layout_set_font_description(layout: *mut c_void, desc: *const c_void);
    pub fn pango_layout_set_text(layout: *mut c_void, text: *const c_char, length: c_int);
    pub fn pango_layout_get_pixel_size(layout: *mut c_void, width: *mut c_int, height: *mut c_int);
    pub fn pango_cairo_show_layout(cr: *mut c_void, layout: *mut c_void);
    pub fn g_object_unref(obj: *mut c_void);
}

#[repr(C)]
pub struct GList {
    pub data: gpointer,
    pub next: *mut GList,
    pub prev: *mut GList,
}

pub unsafe fn signal_connect(
    instance: *mut c_void,
    signal: &str,
    cb: *const (),
    data: gpointer,
) {
    let sig = cstr(signal);
    let func: GCallback = std::mem::transmute(cb);
    g_signal_connect_data(instance, sig.as_ptr(), func, data, std::ptr::null_mut(), 0);
}

pub unsafe fn pango_font_string(family_name: &str, bold: bool, italic: bool) -> String {
    let mut s = family_name.to_string();
    if bold {
        s.push_str(" Bold");
    }
    if italic {
        s.push_str(" Italic");
    }
    s
}
