#![cfg(target_os = "linux")]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{c_int, c_void, CStr};
use std::mem;
use std::ptr;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;

use crate::linux_gtk::*;
use crate::orgbro::{print_orgbro_bluetooth, print_orgbro_label};
use crate::settings::{load_settings, save_settings, AppSettings};
use crate::updater::{
    check_for_update, download_installer, launch_silent_installer_and_relaunch, ReleaseInfo,
    CURRENT_VERSION,
};
use crate::usb::{discover_all_printers, send_zpl, PrinterKind, PrinterStatus};
use crate::zpl::{
    build_layout, normalize_lines, render_zpl, Alignment, FontFamily, FontSizePreset,
    LabelRequest, LabelSizePreset, Orientation,
};

enum BgEvent {
    ProbeDone { printers: Vec<PrinterStatus> },
    PrintDone { message: String },
    UpdateCheckDone {
        manual: bool,
        result: Result<Option<ReleaseInfo>, String>,
    },
    UpdateInstallDone {
        result: Result<String, String>,
    },
}

struct LinuxApp {
    window: *mut c_void,
    combo_printer: *mut c_void,
    check_auto_update: *mut c_void,
    btn_check_update: *mut c_void,
    check_dark_mode: *mut c_void,
    btn_refresh: *mut c_void,
    tv_recipient: *mut c_void,
    combo_recent: *mut c_void,
    check_return: *mut c_void,
    combo_saved_return: *mut c_void,
    tv_return: *mut c_void,
    combo_size: *mut c_void,
    combo_orient: *mut c_void,
    combo_font_family: *mut c_void,
    combo_font_size: *mut c_void,
    check_bold: *mut c_void,
    check_italic: *mut c_void,
    combo_align: *mut c_void,
    spin_copies: *mut c_void,
    btn_print: *mut c_void,
    btn_copy_zpl: *mut c_void,
    lbl_preview_dim: *mut c_void,
    drawing_area: *mut c_void,
    lbl_status: *mut c_void,

    settings: AppSettings,
    printers: Vec<PrinterStatus>,
    selected_printer_idx: usize,
    probing: bool,
    printing: bool,
    updating: bool,
    suppress_events: bool,
    events: Arc<Mutex<VecDeque<BgEvent>>>,
}

type SharedApp = Rc<RefCell<LinuxApp>>;

thread_local! {
    static ACTIVE_APP: RefCell<Option<SharedApp>> = const { RefCell::new(None) };
}

fn with_app<F: FnOnce(&mut LinuxApp)>(f: F) {
    ACTIVE_APP.with(|cell| {
        if let Some(rc) = cell.borrow().as_ref() {
            if let Ok(mut app) = rc.try_borrow_mut() {
                f(&mut app);
            }
        }
    });
}

unsafe fn get_textview_text(tv: *mut c_void) -> String {
    let buf = gtk_text_view_get_buffer(tv);
    let mut start: GtkTextIter = mem::zeroed();
    let mut end: GtkTextIter = mem::zeroed();
    gtk_text_buffer_get_start_iter(buf, &mut start);
    gtk_text_buffer_get_end_iter(buf, &mut end);
    let raw = gtk_text_buffer_get_text(buf, &start, &end, 0);
    if raw.is_null() {
        return String::new();
    }
    let s = CStr::from_ptr(raw).to_string_lossy().into_owned();
    g_free(raw as gpointer);
    s
}

unsafe fn set_textview_text(tv: *mut c_void, text: &str) {
    let buf = gtk_text_view_get_buffer(tv);
    let c = cstr(text);
    gtk_text_buffer_set_text(buf, c.as_ptr(), -1);
}

unsafe fn get_entry_text(entry: *mut c_void) -> String {
    let raw = gtk_entry_get_text(entry);
    if raw.is_null() {
        return String::new();
    }
    CStr::from_ptr(raw).to_string_lossy().into_owned()
}

unsafe fn set_entry_text(entry: *mut c_void, text: &str) {
    let c = cstr(text);
    gtk_entry_set_text(entry, c.as_ptr());
}

unsafe fn set_label_text(lbl: *mut c_void, text: &str) {
    let c = cstr(text);
    gtk_label_set_text(lbl, c.as_ptr());
}

impl LinuxApp {
    fn active_printer(&self) -> Option<&PrinterStatus> {
        self.printers.get(self.selected_printer_idx)
    }

    fn build_request(&self) -> LabelRequest {
        unsafe {
            let recipient = get_textview_text(self.tv_recipient);
            let return_address = get_textview_text(self.tv_return);
            let include_return = gtk_toggle_button_get_active(self.check_return) != 0;
            let size_idx = gtk_combo_box_get_active(self.combo_size).max(0) as usize;
            let orient_idx = gtk_combo_box_get_active(self.combo_orient).max(0) as usize;
            let family_idx = gtk_combo_box_get_active(self.combo_font_family).max(0) as usize;
            let font_idx = gtk_combo_box_get_active(self.combo_font_size).max(0) as usize;
            let font_bold = gtk_toggle_button_get_active(self.check_bold) != 0;
            let font_italic = gtk_toggle_button_get_active(self.check_italic) != 0;
            let align_idx = gtk_combo_box_get_active(self.combo_align).max(0) as usize;
            let copies = gtk_spin_button_get_value_as_int(self.spin_copies).clamp(1, 99) as u32;

            let (dpi, head_w, det_len) = match self.active_printer() {
                Some(p) => (p.dpi, p.print_width_dots, p.label_length_dots),
                None => (203, 832, 1252),
            };

            LabelRequest {
                recipient,
                include_return,
                return_address,
                size_preset: LabelSizePreset::from_index(size_idx),
                orientation: Orientation::from_index(orient_idx),
                font_family: FontFamily::from_index(family_idx),
                font_bold,
                font_italic,
                font_size: FontSizePreset::from_index(font_idx),
                alignment: Alignment::from_index(align_idx),
                copies,
                dpi,
                printhead_width_dots: head_w,
                detected_length_dots: det_len,
            }
        }
    }

    fn sync_settings(&mut self) {
        let req = self.build_request();
        self.settings.return_address = req.return_address;
        self.settings.include_return = req.include_return;
        self.settings.size_preset = req.size_preset;
        self.settings.orientation = req.orientation;
        self.settings.font_family = req.font_family;
        self.settings.font_bold = req.font_bold;
        self.settings.font_italic = req.font_italic;
        self.settings.font_size = req.font_size;
        self.settings.alignment = req.alignment;
        self.settings.auto_update =
            unsafe { gtk_toggle_button_get_active(self.check_auto_update) != 0 };
        self.settings.dark_mode =
            unsafe { gtk_toggle_button_get_active(self.check_dark_mode) != 0 };
        unsafe {
            set_gtk_dark_theme(self.settings.dark_mode);
        }
        save_settings(&self.settings);
    }

    fn populate_printers_combo(&mut self) {
        self.suppress_events = true;
        unsafe {
            gtk_combo_box_text_remove_all(self.combo_printer);
            if self.probing {
                let t = cstr("Scanning for Zebra and ORGBRO USB printers...");
                gtk_combo_box_text_append_text(self.combo_printer, t.as_ptr());
                gtk_combo_box_set_active(self.combo_printer, 0);
                gtk_widget_set_sensitive(self.combo_printer, 0);
            } else if self.printers.is_empty() {
                let t = cstr("No Zebra or ORGBRO USB printer found");
                gtk_combo_box_text_append_text(self.combo_printer, t.as_ptr());
                gtk_combo_box_set_active(self.combo_printer, 0);
                gtk_widget_set_sensitive(self.combo_printer, 0);
            } else {
                for p in &self.printers {
                    let t = cstr(&p.dropdown_label());
                    gtk_combo_box_text_append_text(self.combo_printer, t.as_ptr());
                }
                let idx = self.selected_printer_idx.min(self.printers.len() - 1);
                self.selected_printer_idx = idx;
                gtk_combo_box_set_active(self.combo_printer, idx as c_int);
                gtk_widget_set_sensitive(self.combo_printer, 1);
            }
        }
        self.suppress_events = false;
    }

    fn populate_recent_combo(&mut self) {
        self.suppress_events = true;
        unsafe {
            gtk_combo_box_text_remove_all(self.combo_recent);
            let ph = cstr("Recent addresses...");
            gtk_combo_box_text_append_text(self.combo_recent, ph.as_ptr());
            for addr in &self.settings.recent_addresses {
                let l1 = addr.lines().next().unwrap_or(addr).trim();
                let l2 = addr.lines().nth(1).unwrap_or("").trim();
                let label = if l2.is_empty() {
                    l1.to_string()
                } else {
                    format!("{l1} - {l2}")
                };
                let c = cstr(&label);
                gtk_combo_box_text_append_text(self.combo_recent, c.as_ptr());
            }
            gtk_combo_box_set_active(self.combo_recent, 0);
            gtk_widget_set_sensitive(
                self.combo_recent,
                if self.settings.recent_addresses.is_empty() { 0 } else { 1 },
            );
        }
        self.suppress_events = false;
    }

    fn populate_saved_returns_combo(&mut self) {
        self.suppress_events = true;
        unsafe {
            gtk_combo_box_text_remove_all(self.combo_saved_return);
            let ph = cstr("Saved returns...");
            gtk_combo_box_text_append_text(self.combo_saved_return, ph.as_ptr());
            for e in &self.settings.saved_returns {
                let c = cstr(&e.name);
                gtk_combo_box_text_append_text(self.combo_saved_return, c.as_ptr());
            }
            gtk_combo_box_set_active(self.combo_saved_return, 0);
            gtk_widget_set_sensitive(
                self.combo_saved_return,
                if self.settings.saved_returns.is_empty() { 0 } else { 1 },
            );
        }
        self.suppress_events = false;
    }

    fn update_controls_and_preview(&self) {
        let req = self.build_request();
        let has_text = !normalize_lines(&req.recipient).is_empty();
        let active = self.active_printer();
        let can_print = active.is_some() && !self.printing && !self.probing && !self.updating && has_text;
        let is_zpl = active.map(|p| p.kind == PrinterKind::ZebraZpl).unwrap_or(true);
        let allow_styles = !is_zpl || !req.font_family.is_native_zpl();

        let layout = build_layout(&req);
        let orient = match layout.orientation {
            Orientation::Landscape => "Landscape",
            Orientation::Portrait => "Portrait",
        };
        let w_in = layout.visual_w as f32 / layout.dpi as f32;
        let h_in = layout.visual_h as f32 / layout.dpi as f32;
        let dim = format!(
            "{w_in:.2}\" x {h_in:.2}\" {orient}  |  {}",
            layout.font_family.display_name()
        );

        unsafe {
            gtk_widget_set_sensitive(self.btn_print, if can_print { 1 } else { 0 });
            gtk_widget_set_sensitive(self.btn_refresh, if self.probing || self.printing || self.updating { 0 } else { 1 });
            gtk_widget_set_sensitive(self.btn_check_update, if self.updating { 0 } else { 1 });
            gtk_widget_set_sensitive(self.btn_copy_zpl, if has_text && is_zpl { 1 } else { 0 });
            gtk_widget_set_sensitive(self.check_bold, if allow_styles { 1 } else { 0 });
            gtk_widget_set_sensitive(self.check_italic, if allow_styles { 1 } else { 0 });
            gtk_widget_set_sensitive(self.tv_return, if req.include_return { 1 } else { 0 });
            set_label_text(self.lbl_preview_dim, &dim);
            gtk_widget_queue_draw(self.drawing_area);
        }
    }

    fn set_status(&self, msg: &str) {
        unsafe {
            set_label_text(self.lbl_status, msg);
        }
    }

    fn start_update_check(&mut self, manual: bool) {
        if self.updating {
            return;
        }
        self.updating = true;
        self.update_controls_and_preview();
        if manual {
            self.set_status("Checking for Zebra Printer Hero app updates...");
        }
        let events = Arc::clone(&self.events);
        thread::spawn(move || {
            let result = check_for_update();
            if let Ok(mut q) = events.lock() {
                q.push_back(BgEvent::UpdateCheckDone { manual, result });
            }
            unsafe {
                g_idle_add(on_bg_idle, ptr::null_mut());
            }
        });
    }

    fn start_update_install(&mut self, info: ReleaseInfo) {
        self.updating = true;
        self.update_controls_and_preview();
        self.set_status(&format!("Downloading Zebra Printer Hero app {}...", info.version));
        let events = Arc::clone(&self.events);
        thread::spawn(move || {
            let result = download_installer(&info).and_then(|path| {
                launch_silent_installer_and_relaunch(&path)?;
                Ok(info.version)
            });
            if let Ok(mut q) = events.lock() {
                q.push_back(BgEvent::UpdateInstallDone { result });
            }
            unsafe {
                g_idle_add(on_bg_idle, ptr::null_mut());
            }
        });
    }

    fn start_probe(&mut self) {
        if self.probing {
            return;
        }
        self.probing = true;
        self.populate_printers_combo();
        self.update_controls_and_preview();
        self.set_status("Scanning for Zebra and ORGBRO USB printers...");

        let events = Arc::clone(&self.events);
        thread::spawn(move || {
            let printers = discover_all_printers(None, false);
            if let Ok(mut q) = events.lock() {
                q.push_back(BgEvent::ProbeDone { printers });
            }
            unsafe {
                g_idle_add(on_bg_idle, ptr::null_mut());
            }
        });
    }

    fn start_print(&mut self) {
        if self.printing || self.probing {
            return;
        }
        let Some(printer) = self.active_printer().cloned() else {
            self.set_status("No printer connected. Click Refresh to retry.");
            return;
        };
        let req = self.build_request();
        if normalize_lines(&req.recipient).is_empty() {
            self.set_status("Enter a recipient address before printing.");
            return;
        }

        self.sync_settings();
        self.settings.record_recent(&req.recipient);
        save_settings(&self.settings);
        self.populate_recent_combo();

        let layout = build_layout(&req);
        let copies = req.copies;
        let model = printer.model.clone();
        let path = printer.path.clone();
        let kind = printer.kind;

        self.printing = true;
        self.update_controls_and_preview();
        self.set_status(&format!("Sending label to {model}..."));

        let events = Arc::clone(&self.events);
        thread::spawn(move || {
            let res = match kind {
                PrinterKind::ZebraZpl => {
                    let zpl = render_zpl(&layout, copies);
                    send_zpl(&path, &zpl)
                }
                PrinterKind::OrgbroX3 => print_orgbro_label(&path, &layout, copies),
                PrinterKind::OrgbroX3Bluetooth => print_orgbro_bluetooth(&path, &layout, copies),
            };
            let ev = match res {
                Ok(_) => {
                    let noun = if copies == 1 { "label" } else { "labels" };
                    BgEvent::PrintDone {
                        message: format!("Printed {copies} {noun} to {model}."),
                    }
                }
                Err(err) => BgEvent::PrintDone {
                    message: format!("Print failed: {err}"),
                },
            };
            if let Ok(mut q) = events.lock() {
                q.push_back(ev);
            }
            unsafe {
                g_idle_add(on_bg_idle, ptr::null_mut());
            }
        });
    }

    fn draw_preview(&self, cr: *mut c_void, alloc_w: i32, alloc_h: i32) {
        let req = self.build_request();
        let layout = build_layout(&req);
        let is_zpl = self
            .active_printer()
            .map(|p| p.kind == PrinterKind::ZebraZpl)
            .unwrap_or(true);
        let native_zpl_only = is_zpl && layout.font_family.is_native_zpl();

        unsafe {
            // Mat background
            if self.settings.dark_mode {
                cairo_set_source_rgb(cr, 0.07, 0.08, 0.10);
            } else {
                cairo_set_source_rgb(cr, 0.91, 0.93, 0.96);
            }
            cairo_rectangle(cr, 0.0, 0.0, alloc_w as f64, alloc_h as f64);
            cairo_fill(cr);

            let pad = 20.0;
            let avail_w = (alloc_w as f64 - pad * 2.0).max(40.0);
            let avail_h = (alloc_h as f64 - pad * 2.0).max(40.0);
            let vw = layout.visual_w.max(1) as f64;
            let vh = layout.visual_h.max(1) as f64;
            let scale = (avail_w / vw).min(avail_h / vh);

            let dw = vw * scale;
            let dh = vh * scale;
            let lx = (alloc_w as f64 - dw) / 2.0;
            let ly = (alloc_h as f64 - dh) / 2.0;

            // Shadow
            if self.settings.dark_mode {
                cairo_set_source_rgb(cr, 0.03, 0.04, 0.05);
            } else {
                cairo_set_source_rgb(cr, 0.80, 0.84, 0.89);
            }
            cairo_rectangle(cr, lx + 4.0, ly + 4.0, dw, dh);
            cairo_fill(cr);

            // White thermal label stock
            cairo_set_source_rgb(cr, 1.0, 1.0, 1.0);
            cairo_rectangle(cr, lx, ly, dw, dh);
            cairo_fill(cr);

            cairo_set_source_rgb(cr, 0.72, 0.76, 0.82);
            cairo_set_line_width(cr, 1.0);
            cairo_rectangle(cr, lx + 0.5, ly + 0.5, dw - 1.0, dh - 1.0);
            cairo_stroke(cr);

            cairo_save(cr);
            cairo_rectangle(cr, lx, ly, dw, dh);
            cairo_clip(cr);

            if let Some(div) = &layout.divider {
                cairo_set_source_rgb(cr, 0.06, 0.09, 0.16);
                cairo_rectangle(
                    cr,
                    lx + div.vx as f64 * scale,
                    ly + div.vy as f64 * scale,
                    div.length as f64 * scale,
                    (div.thickness as f64 * scale).max(1.0),
                );
                cairo_fill(cr);
            }

            let pango_layout = pango_cairo_create_layout(cr);
            if layout.lines.is_empty() {
                cairo_set_source_rgb(cr, 0.61, 0.64, 0.69);
                let fdesc = cstr("Sans 11");
                let desc = pango_font_description_from_string(fdesc.as_ptr());
                pango_layout_set_font_description(pango_layout, desc);
                let msg = cstr("Type, paste, or pick an address from Address Book");
                pango_layout_set_text(pango_layout, msg.as_ptr(), -1);
                let mut tw = 0;
                let mut th = 0;
                pango_layout_get_pixel_size(pango_layout, &mut tw, &mut th);
                cairo_move_to(cr, lx + (dw - tw as f64) / 2.0, ly + (dh - th as f64) / 2.0);
                pango_cairo_show_layout(cr, pango_layout);
                pango_font_description_free(desc);
            } else {
                cairo_set_source_rgb(cr, 0.06, 0.09, 0.16);
                let bold = native_zpl_only || layout.font_bold;
                let italic = !native_zpl_only && layout.font_italic;
                let fname = cstr(&pango_font_string(
                    layout.font_family.win32_face_name(),
                    bold,
                    italic,
                ));
                for line in &layout.lines {
                    let desc = pango_font_description_from_string(fname.as_ptr());
                    let px_h = (line.font_h as f64 * scale).max(8.0);
                    pango_font_description_set_absolute_size(desc, px_h * PANGO_SCALE as f64);
                    pango_layout_set_font_description(pango_layout, desc);
                    let ctext = cstr(&line.text);
                    pango_layout_set_text(pango_layout, ctext.as_ptr(), -1);
                    cairo_move_to(cr, lx + line.vx as f64 * scale, ly + line.vy as f64 * scale);
                    pango_cairo_show_layout(cr, pango_layout);
                    pango_font_description_free(desc);
                }
            }
            g_object_unref(pango_layout);
            cairo_restore(cr);
        }
    }
}

unsafe extern "C" fn on_bg_idle(_data: gpointer) -> gboolean {
    with_app(|app| {
        let pending: Vec<BgEvent> = match app.events.lock() {
            Ok(mut q) => q.drain(..).collect(),
            Err(_) => Vec::new(),
        };
        for ev in pending {
            match ev {
                BgEvent::ProbeDone { printers } => {
                    let prev_path = app.active_printer().map(|p| p.path.clone());
                    app.probing = false;
                    app.printers = printers;
                    app.selected_printer_idx = prev_path
                        .and_then(|pp| app.printers.iter().position(|p| p.path == pp))
                        .unwrap_or(0);
                    app.populate_printers_combo();
                    app.update_controls_and_preview();
                    if app.printers.is_empty() {
                        app.set_status("No Zebra or ORGBRO USB printer found. Click Refresh to retry.");
                    } else {
                        app.set_status("Shortcut: Ctrl+Enter or Ctrl+P to print, F5 to refresh.");
                    }
                }
                BgEvent::PrintDone { message } => {
                    app.printing = false;
                    app.update_controls_and_preview();
                    app.set_status(&message);
                }
                BgEvent::UpdateCheckDone { manual, result } => {
                    app.updating = false;
                    app.update_controls_and_preview();
                    match result {
                        Ok(Some(info)) => {
                            let confirmed = confirm_linux_update(app.window, &info.version);
                            if confirmed {
                                app.start_update_install(info);
                            } else {
                                app.set_status(
                                    "App update skipped. Click App Update anytime to install.",
                                );
                            }
                        }
                        Ok(None) => {
                            if manual {
                                app.set_status(&format!(
                                    "Zebra Printer Hero app {} is up to date.",
                                    CURRENT_VERSION
                                ));
                            }
                        }
                        Err(err) => {
                            if manual {
                                app.set_status(&format!("App update check failed: {err}"));
                            }
                        }
                    }
                }
                BgEvent::UpdateInstallDone { result } => {
                    app.updating = false;
                    app.update_controls_and_preview();
                    match result {
                        Ok(ver) => {
                            app.set_status(&format!(
                                "Installed Zebra Printer Hero {ver}. Restarting..."
                            ));
                            app.sync_settings();
                            gtk_main_quit();
                        }
                        Err(err) => {
                            app.set_status(&format!("Update failed: {err}"));
                        }
                    }
                }
            }
        }
    });
    0 // G_SOURCE_REMOVE
}

unsafe extern "C" fn on_destroy(_w: *mut c_void, _d: gpointer) {
    with_app(|app| app.sync_settings());
    gtk_main_quit();
}

unsafe extern "C" fn on_draw(widget: *mut c_void, cr: *mut c_void, _d: gpointer) -> gboolean {
    let w = gtk_widget_get_allocated_width(widget);
    let h = gtk_widget_get_allocated_height(widget);
    with_app(|app| app.draw_preview(cr, w, h));
    0
}

unsafe extern "C" fn on_text_changed(_buf: *mut c_void, _d: gpointer) {
    with_app(|app| {
        if !app.suppress_events {
            app.update_controls_and_preview();
        }
    });
}

unsafe extern "C" fn on_option_changed(_w: *mut c_void, _d: gpointer) {
    with_app(|app| {
        if !app.suppress_events {
            app.sync_settings();
            app.update_controls_and_preview();
        }
    });
}

unsafe extern "C" fn on_printer_changed(_w: *mut c_void, _d: gpointer) {
    with_app(|app| {
        if app.suppress_events {
            return;
        }
        let idx = gtk_combo_box_get_active(app.combo_printer);
        if idx >= 0 && (idx as usize) < app.printers.len() {
            app.selected_printer_idx = idx as usize;
            app.update_controls_and_preview();
        }
    });
}

unsafe extern "C" fn on_recent_changed(_w: *mut c_void, _d: gpointer) {
    with_app(|app| {
        if app.suppress_events {
            return;
        }
        let idx = gtk_combo_box_get_active(app.combo_recent);
        if idx > 0 {
            if let Some(addr) = app.settings.recent_addresses.get((idx - 1) as usize).cloned() {
                set_textview_text(app.tv_recipient, &addr);
                app.update_controls_and_preview();
            }
            app.suppress_events = true;
            gtk_combo_box_set_active(app.combo_recent, 0);
            app.suppress_events = false;
        }
    });
}

unsafe extern "C" fn on_saved_return_changed(_w: *mut c_void, _d: gpointer) {
    with_app(|app| {
        if app.suppress_events {
            return;
        }
        let idx = gtk_combo_box_get_active(app.combo_saved_return);
        if idx > 0 {
            if let Some(entry) = app.settings.saved_returns.get((idx - 1) as usize).cloned() {
                app.suppress_events = true;
                set_textview_text(app.tv_return, &entry.address);
                gtk_toggle_button_set_active(app.check_return, 1);
                gtk_combo_box_set_active(app.combo_saved_return, 0);
                app.suppress_events = false;
                app.sync_settings();
                app.update_controls_and_preview();
                app.set_status(&format!("Selected return address: {}", entry.name));
            }
        }
    });
}

unsafe extern "C" fn on_save_return_clicked(_w: *mut c_void, _d: gpointer) {
    with_app(|app| {
        let cur = get_textview_text(app.tv_return);
        if cur.trim().is_empty() {
            show_linux_address_book(app, true);
        } else {
            let name = cur.lines().next().unwrap_or("Return Address").trim().to_string();
            if app.settings.upsert_return(&name, &cur) {
                save_settings(&app.settings);
                app.populate_saved_returns_combo();
                app.set_status(&format!("Saved return address \"{name}\"."));
            }
        }
    });
}

unsafe extern "C" fn on_addr_book_clicked(_w: *mut c_void, _d: gpointer) {
    with_app(|app| show_linux_address_book(app, false));
}

unsafe fn confirm_linux_update(parent: *mut c_void, new_ver: &str) -> bool {
    let dlg = gtk_dialog_new();
    gtk_window_set_title(dlg, cstr("App Update Available - Zebra Printer Hero").as_ptr());
    gtk_window_set_transient_for(dlg, parent);
    gtk_window_set_modal(dlg, 1);
    let area = gtk_dialog_get_content_area(dlg);
    let msg = cstr(&format!(
        "A newer version of the Zebra Printer Hero app ({new_ver}) is available (you have {CURRENT_VERSION}).\nThis updates the desktop app only, not your printer's firmware.\n\nDownload, install, and restart the app now?"
    ));
    let lbl = gtk_label_new(msg.as_ptr());
    gtk_widget_set_margin_start(lbl, 16);
    gtk_widget_set_margin_end(lbl, 16);
    gtk_widget_set_margin_top(lbl, 14);
    gtk_widget_set_margin_bottom(lbl, 14);
    gtk_box_pack_start(area, lbl, 1, 1, 0);
    gtk_dialog_add_button(dlg, cstr("Later").as_ptr(), 0);
    gtk_dialog_add_button(dlg, cstr("Install & Restart").as_ptr(), 1);
    gtk_widget_show_all(dlg);
    let resp = gtk_dialog_run(dlg);
    gtk_widget_destroy(dlg);
    resp == 1
}

unsafe extern "C" fn on_update_clicked(_w: *mut c_void, _d: gpointer) {
    with_app(|app| app.start_update_check(true));
}

unsafe extern "C" fn on_refresh_clicked(_w: *mut c_void, _d: gpointer) {
    with_app(|app| app.start_probe());
}

unsafe extern "C" fn on_print_clicked(_w: *mut c_void, _d: gpointer) {
    with_app(|app| app.start_print());
}

unsafe extern "C" fn on_clear_clicked(_w: *mut c_void, _d: gpointer) {
    with_app(|app| {
        set_textview_text(app.tv_recipient, "");
        gtk_widget_grab_focus(app.tv_recipient);
        app.update_controls_and_preview();
    });
}

unsafe extern "C" fn on_copy_zpl_clicked(_w: *mut c_void, _d: gpointer) {
    with_app(|app| {
        let req = app.build_request();
        let layout = build_layout(&req);
        let zpl = render_zpl(&layout, req.copies);
        let atom_name = cstr("CLIPBOARD");
        let atom = gdk_atom_intern(atom_name.as_ptr(), 0);
        let clip = gtk_clipboard_get(atom);
        let czpl = cstr(&zpl);
        gtk_clipboard_set_text(clip, czpl.as_ptr(), -1);
        app.set_status("Copied raw ZPL to clipboard.");
    });
}

unsafe extern "C" fn on_key_press(_w: *mut c_void, ev: *mut GdkEventKey, _d: gpointer) -> gboolean {
    if ev.is_null() {
        return 0;
    }
    let e = &*ev;
    let ctrl = (e.state & GDK_CONTROL_MASK) != 0;
    if ctrl && (e.keyval == GDK_KEY_Return || e.keyval == GDK_KEY_KP_Enter || e.keyval == GDK_KEY_p || e.keyval == GDK_KEY_P) {
        with_app(|app| app.start_print());
        return 1;
    }
    if e.keyval == GDK_KEY_F5 {
        with_app(|app| app.start_probe());
        return 1;
    }
    0
}

// --- Modal Address Book dialog (Recipients + Return Addresses) ---

struct BookDlgState {
    dialog: *mut c_void,
    is_returns: bool,
    settings: AppSettings,
    cur_recipient: String,
    cur_return: String,
    filtered: Vec<usize>,
    selected_idx: Option<usize>,
    btn_tab_recip: *mut c_void,
    btn_tab_ret: *mut c_void,
    entry_search: *mut c_void,
    list_box: *mut c_void,
    entry_name: *mut c_void,
    tv_addr: *mut c_void,
    picked_recipient: Option<String>,
    picked_return: Option<String>,
}

unsafe fn book_rebuild_list(st: &mut BookDlgState) {
    let mut children = gtk_container_get_children(st.list_box);
    let head = children;
    while !children.is_null() {
        gtk_widget_destroy((*children).data);
        children = (*children).next;
    }
    if !head.is_null() {
        g_list_free(head);
    }

    let q = get_entry_text(st.entry_search).trim().to_ascii_lowercase();
    st.filtered.clear();
    let entries = if st.is_returns {
        &st.settings.saved_returns
    } else {
        &st.settings.saved_recipients
    };
    for (i, e) in entries.iter().enumerate() {
        if q.is_empty()
            || e.name.to_ascii_lowercase().contains(&q)
            || e.address.to_ascii_lowercase().contains(&q)
        {
            st.filtered.push(i);
            let txt = cstr(&e.summary_line());
            let lbl = gtk_label_new(txt.as_ptr());
            gtk_label_set_xalign(lbl, 0.0);
            gtk_widget_set_margin_start(lbl, 8);
            gtk_widget_set_margin_end(lbl, 8);
            gtk_widget_set_margin_top(lbl, 4);
            gtk_widget_set_margin_bottom(lbl, 4);
            gtk_list_box_insert(st.list_box, lbl, -1);
        }
    }
    gtk_widget_show_all(st.list_box);
    if !st.filtered.is_empty() {
        let row = gtk_list_box_get_row_at_index(st.list_box, 0);
        if !row.is_null() {
            gtk_list_box_select_row(st.list_box, row);
        }
    } else {
        st.selected_idx = None;
    }

    let r_lbl = cstr(&format!("Recipients ({})", st.settings.saved_recipients.len()));
    gtk_button_set_label(st.btn_tab_recip, r_lbl.as_ptr());
    let ret_lbl = cstr(&format!("Return Addresses ({})", st.settings.saved_returns.len()));
    gtk_button_set_label(st.btn_tab_ret, ret_lbl.as_ptr());
}

unsafe extern "C" fn book_on_tab_recip(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    st.is_returns = false;
    st.selected_idx = None;
    set_entry_text(st.entry_name, "");
    set_textview_text(st.tv_addr, "");
    book_rebuild_list(st);
}

unsafe extern "C" fn book_on_tab_ret(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    st.is_returns = true;
    st.selected_idx = None;
    set_entry_text(st.entry_name, "");
    set_textview_text(st.tv_addr, "");
    book_rebuild_list(st);
}

unsafe extern "C" fn book_on_search(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    book_rebuild_list(st);
}

unsafe extern "C" fn book_on_row_selected(_lb: *mut c_void, row: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    if row.is_null() {
        st.selected_idx = None;
        return;
    }
    let idx = gtk_list_box_row_get_index(row);
    if idx < 0 {
        return;
    }
    let Some(&real) = st.filtered.get(idx as usize) else {
        return;
    };
    st.selected_idx = Some(real);
    let list = if st.is_returns {
        &st.settings.saved_returns
    } else {
        &st.settings.saved_recipients
    };
    if let Some(e) = list.get(real) {
        set_entry_text(st.entry_name, &e.name);
        set_textview_text(st.tv_addr, &e.address);
    }
}

unsafe extern "C" fn book_on_new(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    st.selected_idx = None;
    set_entry_text(st.entry_name, "");
    set_textview_text(st.tv_addr, "");
    gtk_widget_grab_focus(st.entry_name);
}

unsafe extern "C" fn book_on_save(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    let name = get_entry_text(st.entry_name);
    let addr = get_textview_text(st.tv_addr);
    let ok = if st.is_returns {
        st.settings.upsert_return(&name, &addr)
    } else {
        st.settings.upsert_recipient(&name, &addr)
    };
    if ok {
        save_settings(&st.settings);
        book_rebuild_list(st);
    }
}

unsafe extern "C" fn book_on_delete(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    if let Some(idx) = st.selected_idx {
        let list = if st.is_returns {
            &mut st.settings.saved_returns
        } else {
            &mut st.settings.saved_recipients
        };
        if idx < list.len() {
            list.remove(idx);
            save_settings(&st.settings);
            st.selected_idx = None;
            set_entry_text(st.entry_name, "");
            set_textview_text(st.tv_addr, "");
            book_rebuild_list(st);
        }
    }
}

unsafe extern "C" fn book_on_grab(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    let src = if st.is_returns {
        st.cur_return.clone()
    } else {
        st.cur_recipient.clone()
    };
    let first = src.lines().next().unwrap_or("").trim().to_string();
    set_entry_text(st.entry_name, &first);
    set_textview_text(st.tv_addr, &src);
}

unsafe extern "C" fn book_on_use_recip(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    let addr = get_textview_text(st.tv_addr);
    if !addr.trim().is_empty() {
        st.picked_recipient = Some(addr);
        gtk_dialog_response(st.dialog, 1);
    }
}

unsafe extern "C" fn book_on_use_ret(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    let addr = get_textview_text(st.tv_addr);
    if !addr.trim().is_empty() {
        st.picked_return = Some(addr);
        gtk_dialog_response(st.dialog, 2);
    }
}

unsafe extern "C" fn book_on_close(_w: *mut c_void, data: gpointer) {
    let st = &mut *(data as *mut BookDlgState);
    gtk_dialog_response(st.dialog, 0);
}

unsafe fn show_linux_address_book(app: &mut LinuxApp, start_on_returns: bool) {
    let dlg = gtk_dialog_new();
    let title = cstr("Address Book - Zebra Printer Hero");
    gtk_window_set_title(dlg, title.as_ptr());
    gtk_window_set_default_size(dlg, 720, 480);
    gtk_window_set_transient_for(dlg, app.window);
    gtk_window_set_modal(dlg, 1);

    let area = gtk_dialog_get_content_area(dlg);
    let root = gtk_box_new(GTK_ORIENTATION_VERTICAL, 10);
    gtk_container_set_border_width(root, 12);
    gtk_box_pack_start(area, root, 1, 1, 0);

    let tab_bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
    let btn_tab_recip = gtk_button_new_with_label(cstr("Recipients").as_ptr());
    let btn_tab_ret = gtk_button_new_with_label(cstr("Return Addresses").as_ptr());
    gtk_box_pack_start(tab_bar, btn_tab_recip, 0, 0, 0);
    gtk_box_pack_start(tab_bar, btn_tab_ret, 0, 0, 0);
    gtk_box_pack_start(root, tab_bar, 0, 0, 0);

    let entry_search = gtk_entry_new();
    gtk_entry_set_placeholder_text(entry_search, cstr("Search by name or address...").as_ptr());
    gtk_box_pack_start(root, entry_search, 0, 0, 0);

    let cols = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
    gtk_box_pack_start(root, cols, 1, 1, 0);

    let sw_list = gtk_scrolled_window_new(ptr::null_mut(), ptr::null_mut());
    gtk_scrolled_window_set_policy(sw_list, GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_scrolled_window_set_shadow_type(sw_list, GTK_SHADOW_IN);
    gtk_widget_set_size_request(sw_list, 300, 260);
    let list_box = gtk_list_box_new();
    gtk_list_box_set_selection_mode(list_box, GTK_SELECTION_SINGLE);
    gtk_container_add(sw_list, list_box);
    gtk_box_pack_start(cols, sw_list, 1, 1, 0);

    let right = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    gtk_box_pack_start(cols, right, 1, 1, 0);

    let lbl_name = gtk_label_new(cstr("Name / Label").as_ptr());
    gtk_label_set_xalign(lbl_name, 0.0);
    let entry_name = gtk_entry_new();
    let lbl_addr = gtk_label_new(cstr("Address").as_ptr());
    gtk_label_set_xalign(lbl_addr, 0.0);
    let sw_addr = gtk_scrolled_window_new(ptr::null_mut(), ptr::null_mut());
    gtk_scrolled_window_set_shadow_type(sw_addr, GTK_SHADOW_IN);
    let tv_addr = gtk_text_view_new();
    gtk_text_view_set_wrap_mode(tv_addr, GTK_WRAP_WORD_CHAR);
    gtk_container_add(sw_addr, tv_addr);

    gtk_box_pack_start(right, lbl_name, 0, 0, 0);
    gtk_box_pack_start(right, entry_name, 0, 0, 0);
    gtk_box_pack_start(right, lbl_addr, 0, 0, 0);
    gtk_box_pack_start(right, sw_addr, 1, 1, 0);

    let mgmt = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
    let btn_new = gtk_button_new_with_label(cstr("New").as_ptr());
    let btn_save = gtk_button_new_with_label(cstr("Save").as_ptr());
    let btn_del = gtk_button_new_with_label(cstr("Delete").as_ptr());
    let btn_grab = gtk_button_new_with_label(cstr("Grab Current").as_ptr());
    for b in [btn_new, btn_save, btn_del, btn_grab] {
        gtk_box_pack_start(mgmt, b, 1, 1, 0);
    }
    gtk_box_pack_start(right, mgmt, 0, 0, 0);

    let bottom = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
    let btn_use_recip = gtk_button_new_with_label(cstr("Use as Recipient").as_ptr());
    let btn_use_ret = gtk_button_new_with_label(cstr("Use as Return").as_ptr());
    let btn_close = gtk_button_new_with_label(cstr("Close").as_ptr());
    gtk_box_pack_end(bottom, btn_close, 0, 0, 0);
    gtk_box_pack_end(bottom, btn_use_ret, 0, 0, 0);
    gtk_box_pack_end(bottom, btn_use_recip, 0, 0, 0);
    gtk_box_pack_start(root, bottom, 0, 0, 0);

    let mut st = Box::new(BookDlgState {
        dialog: dlg,
        is_returns: start_on_returns,
        settings: app.settings.clone(),
        cur_recipient: get_textview_text(app.tv_recipient),
        cur_return: get_textview_text(app.tv_return),
        filtered: Vec::new(),
        selected_idx: None,
        btn_tab_recip,
        btn_tab_ret,
        entry_search,
        list_box,
        entry_name,
        tv_addr,
        picked_recipient: None,
        picked_return: None,
    });
    let ptr_st: gpointer = &mut *st as *mut BookDlgState as gpointer;

    signal_connect(btn_tab_recip, "clicked", book_on_tab_recip as *const (), ptr_st);
    signal_connect(btn_tab_ret, "clicked", book_on_tab_ret as *const (), ptr_st);
    signal_connect(entry_search, "changed", book_on_search as *const (), ptr_st);
    signal_connect(list_box, "row-selected", book_on_row_selected as *const (), ptr_st);
    signal_connect(btn_new, "clicked", book_on_new as *const (), ptr_st);
    signal_connect(btn_save, "clicked", book_on_save as *const (), ptr_st);
    signal_connect(btn_del, "clicked", book_on_delete as *const (), ptr_st);
    signal_connect(btn_grab, "clicked", book_on_grab as *const (), ptr_st);
    signal_connect(btn_use_recip, "clicked", book_on_use_recip as *const (), ptr_st);
    signal_connect(btn_use_ret, "clicked", book_on_use_ret as *const (), ptr_st);
    signal_connect(btn_close, "clicked", book_on_close as *const (), ptr_st);

    book_rebuild_list(&mut st);
    gtk_widget_show_all(dlg);
    gtk_dialog_run(dlg);
    gtk_widget_destroy(dlg);

    app.settings = st.settings;
    app.populate_saved_returns_combo();
    if let Some(addr) = st.picked_recipient {
        set_textview_text(app.tv_recipient, &addr);
        app.set_status("Loaded recipient address from Address Book.");
    } else if let Some(addr) = st.picked_return {
        app.suppress_events = true;
        set_textview_text(app.tv_return, &addr);
        gtk_toggle_button_set_active(app.check_return, 1);
        app.suppress_events = false;
        app.sync_settings();
        app.set_status("Loaded return address from Address Book.");
    }
    app.update_controls_and_preview();
}

pub fn run() {
    unsafe {
        gtk_init(ptr::null_mut(), ptr::null_mut());

        let settings = load_settings();
        set_gtk_dark_theme(settings.dark_mode);

        let window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
        let title = cstr(&format!("Zebra Printer Hero {}", env!("CARGO_PKG_VERSION")));
        gtk_window_set_title(window, title.as_ptr());
        gtk_window_set_default_size(window, 1040, 680);

        let icon_path = cstr("/usr/share/icons/hicolor/256x256/apps/zebra-printer-hero.png");
        let _ = gtk_window_set_icon_from_file(window, icon_path.as_ptr(), ptr::null_mut());

        let outer = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
        gtk_container_add(window, outer);

        // Top printer selector header
        let header = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 10);
        gtk_container_set_border_width(header, 10);
        let combo_printer = gtk_combo_box_text_new();
        let check_auto_update = gtk_check_button_new_with_label(cstr("App auto-update").as_ptr());
        gtk_toggle_button_set_active(check_auto_update, if settings.auto_update { 1 } else { 0 });
        let btn_check_update = gtk_button_new_with_label(cstr("App Update").as_ptr());
        let check_dark_mode = gtk_check_button_new_with_label(cstr("Dark").as_ptr());
        gtk_toggle_button_set_active(check_dark_mode, if settings.dark_mode { 1 } else { 0 });
        let btn_refresh = gtk_button_new_with_label(cstr("Refresh").as_ptr());
        gtk_box_pack_start(header, combo_printer, 1, 1, 0);
        gtk_box_pack_end(header, btn_refresh, 0, 0, 0);
        gtk_box_pack_end(header, check_dark_mode, 0, 0, 0);
        gtk_box_pack_end(header, btn_check_update, 0, 0, 0);
        gtk_box_pack_end(header, check_auto_update, 0, 0, 0);
        gtk_box_pack_start(outer, header, 0, 0, 0);
        gtk_box_pack_start(outer, gtk_separator_new(GTK_ORIENTATION_HORIZONTAL), 0, 0, 0);

        // Main two-column body
        let body = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 16);
        gtk_container_set_border_width(body, 14);
        gtk_box_pack_start(outer, body, 1, 1, 0);

        let left = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
        gtk_widget_set_size_request(left, 390, -1);
        gtk_box_pack_start(body, left, 0, 1, 0);

        // Recipient header
        let recip_hdr = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        let lbl_recip = gtk_label_new(cstr("Recipient Address").as_ptr());
        gtk_label_set_xalign(lbl_recip, 0.0);
        let btn_addr_book = gtk_button_new_with_label(cstr("Address Book").as_ptr());
        gtk_box_pack_start(recip_hdr, lbl_recip, 1, 1, 0);
        gtk_box_pack_end(recip_hdr, btn_addr_book, 0, 0, 0);
        gtk_box_pack_start(left, recip_hdr, 0, 0, 0);

        let sw_recip = gtk_scrolled_window_new(ptr::null_mut(), ptr::null_mut());
        gtk_scrolled_window_set_shadow_type(sw_recip, GTK_SHADOW_IN);
        gtk_widget_set_size_request(sw_recip, -1, 110);
        let tv_recipient = gtk_text_view_new();
        gtk_text_view_set_wrap_mode(tv_recipient, GTK_WRAP_WORD_CHAR);
        gtk_container_add(sw_recip, tv_recipient);
        gtk_box_pack_start(left, sw_recip, 1, 1, 0);

        let combo_recent = gtk_combo_box_text_new();
        gtk_box_pack_start(left, combo_recent, 0, 0, 0);

        // Return address header
        let ret_hdr = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        let check_return = gtk_check_button_new_with_label(cstr("Include return address").as_ptr());
        let combo_saved_return = gtk_combo_box_text_new();
        let btn_save_return = gtk_button_new_with_label(cstr("Save").as_ptr());
        gtk_box_pack_start(ret_hdr, check_return, 0, 0, 0);
        gtk_box_pack_start(ret_hdr, combo_saved_return, 1, 1, 0);
        gtk_box_pack_end(ret_hdr, btn_save_return, 0, 0, 0);
        gtk_box_pack_start(left, ret_hdr, 0, 0, 0);

        let sw_ret = gtk_scrolled_window_new(ptr::null_mut(), ptr::null_mut());
        gtk_scrolled_window_set_shadow_type(sw_ret, GTK_SHADOW_IN);
        gtk_widget_set_size_request(sw_ret, -1, 70);
        let tv_return = gtk_text_view_new();
        gtk_text_view_set_wrap_mode(tv_return, GTK_WRAP_WORD_CHAR);
        gtk_container_add(sw_ret, tv_return);
        gtk_box_pack_start(left, sw_ret, 0, 1, 0);

        // Options grid
        let grid = gtk_grid_new();
        gtk_grid_set_row_spacing(grid, 6);
        gtk_grid_set_column_spacing(grid, 10);
        gtk_grid_set_column_homogeneous(grid, 1);

        let lbl_size = gtk_label_new(cstr("Label Size").as_ptr());
        gtk_label_set_xalign(lbl_size, 0.0);
        let combo_size = gtk_combo_box_text_new();
        for p in LabelSizePreset::ALL {
            gtk_combo_box_text_append_text(combo_size, cstr(p.display_name()).as_ptr());
        }

        let lbl_orient = gtk_label_new(cstr("Orientation").as_ptr());
        gtk_label_set_xalign(lbl_orient, 0.0);
        let combo_orient = gtk_combo_box_text_new();
        for name in ["Landscape", "Portrait"] {
            gtk_combo_box_text_append_text(combo_orient, cstr(name).as_ptr());
        }

        let lbl_font = gtk_label_new(cstr("Font").as_ptr());
        gtk_label_set_xalign(lbl_font, 0.0);
        let combo_font_family = gtk_combo_box_text_new();
        for f in FontFamily::ALL {
            gtk_combo_box_text_append_text(combo_font_family, cstr(f.display_name()).as_ptr());
        }

        let lbl_fsize = gtk_label_new(cstr("Font Size").as_ptr());
        gtk_label_set_xalign(lbl_fsize, 0.0);
        let combo_font_size = gtk_combo_box_text_new();
        for f in FontSizePreset::ALL {
            gtk_combo_box_text_append_text(combo_font_size, cstr(f.display_name()).as_ptr());
        }

        let style_box = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        let check_bold = gtk_check_button_new_with_label(cstr("Bold").as_ptr());
        let check_italic = gtk_check_button_new_with_label(cstr("Italic").as_ptr());
        gtk_box_pack_start(style_box, check_bold, 0, 0, 0);
        gtk_box_pack_start(style_box, check_italic, 0, 0, 0);

        let align_copies = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 6);
        let combo_align = gtk_combo_box_text_new();
        for name in ["Left Block", "Centered"] {
            gtk_combo_box_text_append_text(combo_align, cstr(name).as_ptr());
        }
        let spin_copies = gtk_spin_button_new_with_range(1.0, 99.0, 1.0);
        gtk_spin_button_set_value(spin_copies, 1.0);
        gtk_box_pack_start(align_copies, combo_align, 1, 1, 0);
        gtk_box_pack_end(align_copies, spin_copies, 0, 0, 0);

        gtk_grid_attach(grid, lbl_size, 0, 0, 1, 1);
        gtk_grid_attach(grid, lbl_orient, 1, 0, 1, 1);
        gtk_grid_attach(grid, combo_size, 0, 1, 1, 1);
        gtk_grid_attach(grid, combo_orient, 1, 1, 1, 1);
        gtk_grid_attach(grid, lbl_font, 0, 2, 1, 1);
        gtk_grid_attach(grid, lbl_fsize, 1, 2, 1, 1);
        gtk_grid_attach(grid, combo_font_family, 0, 3, 1, 1);
        gtk_grid_attach(grid, combo_font_size, 1, 3, 1, 1);
        gtk_grid_attach(grid, style_box, 0, 4, 1, 1);
        gtk_grid_attach(grid, align_copies, 1, 4, 1, 1);
        gtk_box_pack_start(left, grid, 0, 0, 4);

        // Action buttons
        let actions = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        let btn_print = gtk_button_new_with_label(cstr("Print Label").as_ptr());
        let ctx = gtk_widget_get_style_context(btn_print);
        gtk_style_context_add_class(ctx, cstr("suggested-action").as_ptr());
        let btn_clear = gtk_button_new_with_label(cstr("Clear").as_ptr());
        let btn_copy_zpl = gtk_button_new_with_label(cstr("Copy ZPL").as_ptr());
        gtk_box_pack_start(actions, btn_print, 1, 1, 0);
        gtk_box_pack_start(actions, btn_clear, 0, 0, 0);
        gtk_box_pack_start(actions, btn_copy_zpl, 0, 0, 0);
        gtk_box_pack_end(left, actions, 0, 0, 4);

        // Right column: Live preview
        let right = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
        gtk_box_pack_start(body, right, 1, 1, 0);

        let prev_hdr = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 8);
        let lbl_prev = gtk_label_new(cstr("Live Label Preview").as_ptr());
        gtk_label_set_xalign(lbl_prev, 0.0);
        let lbl_preview_dim = gtk_label_new(cstr("").as_ptr());
        gtk_label_set_xalign(lbl_preview_dim, 1.0);
        gtk_box_pack_start(prev_hdr, lbl_prev, 1, 1, 0);
        gtk_box_pack_end(prev_hdr, lbl_preview_dim, 0, 0, 0);
        gtk_box_pack_start(right, prev_hdr, 0, 0, 0);

        let drawing_area = gtk_drawing_area_new();
        gtk_widget_set_hexpand(drawing_area, 1);
        gtk_widget_set_vexpand(drawing_area, 1);
        gtk_box_pack_start(right, drawing_area, 1, 1, 0);

        let lbl_status = gtk_label_new(cstr("Checking for USB printers...").as_ptr());
        gtk_label_set_xalign(lbl_status, 0.0);
        gtk_box_pack_end(right, lbl_status, 0, 0, 0);

        // Initialize saved preferences
        gtk_combo_box_set_active(combo_size, settings.size_preset.to_index() as c_int);
        gtk_combo_box_set_active(combo_orient, settings.orientation.to_index() as c_int);
        gtk_combo_box_set_active(combo_font_family, settings.font_family.to_index() as c_int);
        gtk_combo_box_set_active(combo_font_size, settings.font_size.to_index() as c_int);
        gtk_toggle_button_set_active(check_bold, if settings.font_bold { 1 } else { 0 });
        gtk_toggle_button_set_active(check_italic, if settings.font_italic { 1 } else { 0 });
        gtk_combo_box_set_active(combo_align, settings.alignment.to_index() as c_int);
        gtk_toggle_button_set_active(check_return, if settings.include_return { 1 } else { 0 });
        set_textview_text(tv_return, &settings.return_address);

        let app = Rc::new(RefCell::new(LinuxApp {
            window,
            combo_printer,
            check_auto_update,
            btn_check_update,
            check_dark_mode,
            btn_refresh,
            tv_recipient,
            combo_recent,
            check_return,
            combo_saved_return,
            tv_return,
            combo_size,
            combo_orient,
            combo_font_family,
            combo_font_size,
            check_bold,
            check_italic,
            combo_align,
            spin_copies,
            btn_print,
            btn_copy_zpl,
            lbl_preview_dim,
            drawing_area,
            lbl_status,
            settings,
            printers: Vec::new(),
            selected_printer_idx: 0,
            probing: false,
            printing: false,
            updating: false,
            suppress_events: false,
            events: Arc::new(Mutex::new(VecDeque::new())),
        }));

        ACTIVE_APP.with(|cell| {
            *cell.borrow_mut() = Some(Rc::clone(&app));
        });

        {
            let mut st = app.borrow_mut();
            st.populate_recent_combo();
            st.populate_saved_returns_combo();
        }

        let buf_recip = gtk_text_view_get_buffer(tv_recipient);
        let buf_ret = gtk_text_view_get_buffer(tv_return);

        signal_connect(window, "destroy", on_destroy as *const (), ptr::null_mut());
        signal_connect(window, "key-press-event", on_key_press as *const (), ptr::null_mut());
        signal_connect(drawing_area, "draw", on_draw as *const (), ptr::null_mut());
        signal_connect(buf_recip, "changed", on_text_changed as *const (), ptr::null_mut());
        signal_connect(buf_ret, "changed", on_text_changed as *const (), ptr::null_mut());
        signal_connect(combo_printer, "changed", on_printer_changed as *const (), ptr::null_mut());
        signal_connect(combo_recent, "changed", on_recent_changed as *const (), ptr::null_mut());
        signal_connect(combo_saved_return, "changed", on_saved_return_changed as *const (), ptr::null_mut());
        signal_connect(btn_save_return, "clicked", on_save_return_clicked as *const (), ptr::null_mut());
        signal_connect(btn_addr_book, "clicked", on_addr_book_clicked as *const (), ptr::null_mut());
        signal_connect(btn_check_update, "clicked", on_update_clicked as *const (), ptr::null_mut());
        signal_connect(check_auto_update, "toggled", on_option_changed as *const (), ptr::null_mut());
        signal_connect(check_dark_mode, "toggled", on_option_changed as *const (), ptr::null_mut());
        signal_connect(btn_refresh, "clicked", on_refresh_clicked as *const (), ptr::null_mut());
        signal_connect(btn_print, "clicked", on_print_clicked as *const (), ptr::null_mut());
        signal_connect(btn_clear, "clicked", on_clear_clicked as *const (), ptr::null_mut());
        signal_connect(btn_copy_zpl, "clicked", on_copy_zpl_clicked as *const (), ptr::null_mut());
        for w in [
            check_return,
            combo_size,
            combo_orient,
            combo_font_family,
            combo_font_size,
            check_bold,
            check_italic,
            combo_align,
        ] {
            let sig = if w == check_return || w == check_bold || w == check_italic {
                "toggled"
            } else {
                "changed"
            };
            signal_connect(w, sig, on_option_changed as *const (), ptr::null_mut());
        }

        gtk_widget_show_all(window);
        gtk_widget_grab_focus(tv_recipient);
        {
            let mut st = app.borrow_mut();
            st.start_probe();
            if st.settings.auto_update {
                st.start_update_check(false);
            }
        }

        gtk_main();

        ACTIVE_APP.with(|cell| {
            *cell.borrow_mut() = None;
        });
    }
}
