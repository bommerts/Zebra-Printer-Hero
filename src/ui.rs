use std::collections::VecDeque;
use std::mem;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread;

use crate::address_book::{show_address_book, BookSelection, BookTab};
use crate::orgbro::{print_orgbro_bluetooth, print_orgbro_label};
use crate::outlook::OutlookContact;
use crate::settings::{load_settings, save_settings, AppSettings};
use crate::theme::*;
use crate::updater::{
    check_for_update, download_installer, launch_silent_installer_and_relaunch, ReleaseInfo,
    CURRENT_VERSION,
};
use crate::usb::{discover_all_printers, send_zpl, PrinterKind, PrinterStatus};
use crate::win32::*;
use crate::zpl::{
    build_layout, normalize_lines, render_zpl, Alignment, FontFamily, FontSizePreset, LabelLayout,
    LabelRequest, LabelSizePreset, Orientation,
};

const WM_APP_BG_EVENT: UINT = WM_APP + 1;
const TIMER_DEVICE_DEBOUNCE: usize = 1;
const TIMER_TOAST_CLEAR: usize = 2;
const TIMER_STARTUP_UPDATE: usize = 3;

const ID_EDIT_RECIPIENT: usize = 101;
const ID_COMBO_RECENT: usize = 102;
const ID_CHECK_RETURN: usize = 103;
const ID_EDIT_RETURN: usize = 104;
const ID_COMBO_SAVED_RETURN: usize = 105;
const ID_BTN_ADDR_BOOK: usize = 106;
const ID_BTN_OUTLOOK: usize = 107;
const ID_BTN_SAVE_RETURN: usize = 108;
const ID_COMBO_SIZE: usize = 109;
const ID_COMBO_ORIENT: usize = 110;
const ID_COMBO_FONT_FAMILY: usize = 111;
const ID_COMBO_FONT_SIZE: usize = 112;
const ID_CHECK_BOLD: usize = 113;
const ID_CHECK_ITALIC: usize = 114;
const ID_COMBO_ALIGN: usize = 115;
const ID_EDIT_COPIES: usize = 116;
const ID_BTN_PRINT: usize = 117;
const ID_BTN_CLEAR: usize = 118;
const ID_BTN_COPY_ZPL: usize = 119;
const ID_BTN_REFRESH: usize = 120;
const ID_COMBO_PRINTER: usize = 121;
const ID_CHECK_AUTO_UPDATE: usize = 122;
const ID_BTN_CHECK_UPDATE: usize = 123;
const ID_CHECK_DARK_MODE: usize = 124;

enum BgEvent {
    ProbeDone {
        printers: Vec<PrinterStatus>,
    },
    PrintDone {
        ok: bool,
        message: String,
    },
    UpdateCheckDone {
        manual: bool,
        result: Result<Option<ReleaseInfo>, String>,
    },
    UpdateInstallDone {
        result: Result<String, String>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DotState {
    Ready,
    BusyOrWarn,
    Error,
}

struct AppState {
    hwnd: HWND,
    dpi: u32,
    palette: ThemePalette,
    settings: AppSettings,
    outlook_cache: Vec<OutlookContact>,
    outlook_loaded: bool,
    printers: Vec<PrinterStatus>,
    selected_printer_idx: usize,
    probing: bool,
    printing: bool,
    updating: bool,
    header_dot: DotState,
    footer_text: String,
    footer_is_error: bool,
    events: Arc<Mutex<VecDeque<BgEvent>>>,

    // Controls
    combo_printer: HWND,
    check_auto_update: HWND,
    btn_check_update: HWND,
    check_dark_mode: HWND,
    lbl_recipient: HWND,
    btn_addr_book: HWND,
    btn_outlook: HWND,
    edit_recipient: HWND,
    combo_recent: HWND,
    check_return: HWND,
    combo_saved_return: HWND,
    btn_save_return: HWND,
    edit_return: HWND,
    lbl_size: HWND,
    combo_size: HWND,
    lbl_orient: HWND,
    combo_orient: HWND,
    lbl_font_family: HWND,
    combo_font_family: HWND,
    lbl_font_size: HWND,
    combo_font_size: HWND,
    check_bold: HWND,
    check_italic: HWND,
    lbl_align: HWND,
    combo_align: HWND,
    lbl_copies: HWND,
    edit_copies: HWND,
    btn_print: HWND,
    btn_clear: HWND,
    btn_copy_zpl: HWND,
    btn_refresh: HWND,

    // Cached layout rects
    header_rect: RECT,
    preview_title_rect: RECT,
    preview_rect: RECT,
    footer_rect: RECT,

    // GDI resources
    font_ui: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    brush_bg: HBRUSH,
    brush_header: HBRUSH,
    brush_surface: HBRUSH,
    app_icon: HICON,
}

impl AppState {
    fn scale(&self, px: i32) -> i32 {
        scale_dpi(px, self.dpi)
    }

    fn recreate_fonts(&mut self) {
        unsafe {
            if !self.font_ui.is_null() {
                DeleteObject(self.font_ui);
            }
            if !self.font_bold.is_null() {
                DeleteObject(self.font_bold);
            }
            if !self.font_small.is_null() {
                DeleteObject(self.font_small);
            }
        }
        self.font_ui = create_segoe_font(self.dpi, 14, FW_NORMAL);
        self.font_bold = create_segoe_font(self.dpi, 14, FW_SEMIBOLD);
        self.font_small = create_segoe_font(self.dpi, 13, FW_NORMAL);
    }

    fn active_printer(&self) -> Option<&PrinterStatus> {
        self.printers.get(self.selected_printer_idx)
    }

    fn populate_printers_combo(&self) {
        unsafe {
            SendMessageW(self.combo_printer, CB_RESETCONTENT, 0, 0);
            if self.probing {
                let w = to_wide("Scanning USB and Bluetooth for Zebra / ORGBRO printers...");
                SendMessageW(self.combo_printer, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
                SendMessageW(self.combo_printer, CB_SETCURSEL, 0, 0);
                EnableWindow(self.combo_printer, 0);
                return;
            }
            if self.printers.is_empty() {
                let w = to_wide("No Zebra or ORGBRO printer found (USB or Bluetooth)");
                SendMessageW(self.combo_printer, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
                SendMessageW(self.combo_printer, CB_SETCURSEL, 0, 0);
                EnableWindow(self.combo_printer, 0);
                return;
            }
            for p in &self.printers {
                let w = to_wide(&p.dropdown_label());
                SendMessageW(self.combo_printer, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            }
            SendMessageW(
                self.combo_printer,
                CB_SETCURSEL,
                self.selected_printer_idx.min(self.printers.len() - 1),
                0,
            );
            EnableWindow(self.combo_printer, 1);
        }
    }

    fn apply_fonts_to_controls(&self) {
        let regular = [
            self.btn_addr_book,
            self.btn_outlook,
            self.edit_recipient,
            self.combo_recent,
            self.check_return,
            self.combo_saved_return,
            self.btn_save_return,
            self.edit_return,
            self.combo_size,
            self.combo_orient,
            self.combo_font_family,
            self.combo_font_size,
            self.check_bold,
            self.check_italic,
            self.combo_align,
            self.edit_copies,
            self.btn_clear,
            self.btn_copy_zpl,
            self.btn_refresh,
            self.check_auto_update,
            self.btn_check_update,
            self.check_dark_mode,
        ];
        let bold = [
            self.combo_printer,
            self.lbl_recipient,
            self.lbl_size,
            self.lbl_orient,
            self.lbl_font_family,
            self.lbl_font_size,
            self.lbl_align,
            self.lbl_copies,
            self.btn_print,
        ];
        unsafe {
            for h in regular {
                if !h.is_null() {
                    SendMessageW(h, WM_SETFONT, self.font_ui as WPARAM, 1);
                }
            }
            for h in bold {
                if !h.is_null() {
                    SendMessageW(h, WM_SETFONT, self.font_bold as WPARAM, 1);
                }
            }
        }
    }

    fn populate_recent_combo(&self) {
        unsafe {
            SendMessageW(self.combo_recent, CB_RESETCONTENT, 0, 0);
            let placeholder = to_wide("Recent addresses...");
            SendMessageW(
                self.combo_recent,
                CB_ADDSTRING,
                0,
                placeholder.as_ptr() as LPARAM,
            );
            for addr in &self.settings.recent_addresses {
                let first_line = addr.lines().next().unwrap_or(addr).trim();
                let second_line = addr.lines().nth(1).unwrap_or("").trim();
                let label = if second_line.is_empty() {
                    first_line.to_string()
                } else {
                    format!("{first_line} - {second_line}")
                };
                let w = to_wide(&label);
                SendMessageW(self.combo_recent, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            }
            SendMessageW(self.combo_recent, CB_SETCURSEL, 0, 0);
            EnableWindow(
                self.combo_recent,
                if self.settings.recent_addresses.is_empty() {
                    0
                } else {
                    1
                },
            );
        }
    }

    fn populate_saved_returns_combo(&self) {
        unsafe {
            SendMessageW(self.combo_saved_return, CB_RESETCONTENT, 0, 0);
            let placeholder = to_wide("Saved returns...");
            SendMessageW(
                self.combo_saved_return,
                CB_ADDSTRING,
                0,
                placeholder.as_ptr() as LPARAM,
            );
            for e in &self.settings.saved_returns {
                let w = to_wide(&e.name);
                SendMessageW(self.combo_saved_return, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            }
            SendMessageW(self.combo_saved_return, CB_SETCURSEL, 0, 0);
            EnableWindow(
                self.combo_saved_return,
                if self.settings.saved_returns.is_empty() {
                    0
                } else {
                    1
                },
            );
        }
    }

    fn build_request(&self) -> LabelRequest {
        let recipient = get_window_text(self.edit_recipient);
        let return_address = get_window_text(self.edit_return);
        let include_return = unsafe {
            SendMessageW(self.check_return, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
        };
        let size_idx = unsafe { SendMessageW(self.combo_size, CB_GETCURSEL, 0, 0).max(0) as usize };
        let orient_idx =
            unsafe { SendMessageW(self.combo_orient, CB_GETCURSEL, 0, 0).max(0) as usize };
        let family_idx =
            unsafe { SendMessageW(self.combo_font_family, CB_GETCURSEL, 0, 0).max(0) as usize };
        let font_idx =
            unsafe { SendMessageW(self.combo_font_size, CB_GETCURSEL, 0, 0).max(0) as usize };
        let font_bold =
            unsafe { SendMessageW(self.check_bold, BM_GETCHECK, 0, 0) as usize == BST_CHECKED };
        let font_italic =
            unsafe { SendMessageW(self.check_italic, BM_GETCHECK, 0, 0) as usize == BST_CHECKED };
        let align_idx =
            unsafe { SendMessageW(self.combo_align, CB_GETCURSEL, 0, 0).max(0) as usize };
        let copies = get_window_text(self.edit_copies)
            .trim()
            .parse::<u32>()
            .unwrap_or(1)
            .clamp(1, 99);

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

    fn sync_settings_from_controls(&mut self) {
        self.settings.return_address = get_window_text(self.edit_return).replace("\r\n", "\n");
        self.settings.include_return = unsafe {
            SendMessageW(self.check_return, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
        };
        let size_idx = unsafe { SendMessageW(self.combo_size, CB_GETCURSEL, 0, 0).max(0) as usize };
        let orient_idx =
            unsafe { SendMessageW(self.combo_orient, CB_GETCURSEL, 0, 0).max(0) as usize };
        let family_idx =
            unsafe { SendMessageW(self.combo_font_family, CB_GETCURSEL, 0, 0).max(0) as usize };
        let font_idx =
            unsafe { SendMessageW(self.combo_font_size, CB_GETCURSEL, 0, 0).max(0) as usize };
        let align_idx =
            unsafe { SendMessageW(self.combo_align, CB_GETCURSEL, 0, 0).max(0) as usize };
        self.settings.size_preset = LabelSizePreset::from_index(size_idx);
        self.settings.orientation = Orientation::from_index(orient_idx);
        self.settings.font_family = FontFamily::from_index(family_idx);
        self.settings.font_bold =
            unsafe { SendMessageW(self.check_bold, BM_GETCHECK, 0, 0) as usize == BST_CHECKED };
        self.settings.font_italic =
            unsafe { SendMessageW(self.check_italic, BM_GETCHECK, 0, 0) as usize == BST_CHECKED };
        self.settings.font_size = FontSizePreset::from_index(font_idx);
        self.settings.alignment = Alignment::from_index(align_idx);
        self.settings.auto_update = unsafe {
            SendMessageW(self.check_auto_update, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
        };
        self.settings.dark_mode = unsafe {
            SendMessageW(self.check_dark_mode, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
        };
    }

    fn apply_theme(&mut self, dark: bool) {
        self.palette = ThemePalette::for_mode(dark);
        unsafe {
            if !self.brush_bg.is_null() {
                DeleteObject(self.brush_bg);
            }
            if !self.brush_header.is_null() {
                DeleteObject(self.brush_header);
            }
            if !self.brush_surface.is_null() {
                DeleteObject(self.brush_surface);
            }
            self.brush_bg = CreateSolidBrush(self.palette.bg);
            self.brush_header = CreateSolidBrush(self.palette.header_bg);
            self.brush_surface = CreateSolidBrush(self.palette.surface);

            apply_window_dark_mode(self.hwnd, dark);

            for cb in [
                self.check_auto_update,
                self.check_dark_mode,
                self.check_return,
                self.check_bold,
                self.check_italic,
            ] {
                apply_control_theme(cb, ControlKind::Checkbox, dark);
            }
            for combo in [
                self.combo_printer,
                self.combo_recent,
                self.combo_saved_return,
                self.combo_size,
                self.combo_orient,
                self.combo_font_family,
                self.combo_font_size,
                self.combo_align,
            ] {
                apply_control_theme(combo, ControlKind::ComboBox, dark);
            }
            for ed in [self.edit_recipient, self.edit_return, self.edit_copies] {
                apply_control_theme(ed, ControlKind::EditOrList, dark);
            }

            InvalidateRect(self.hwnd, ptr::null(), 1);
            for ctrl in [
                self.combo_printer,
                self.check_auto_update,
                self.btn_check_update,
                self.check_dark_mode,
                self.btn_refresh,
                self.lbl_recipient,
                self.btn_addr_book,
                self.btn_outlook,
                self.edit_recipient,
                self.combo_recent,
                self.check_return,
                self.combo_saved_return,
                self.btn_save_return,
                self.edit_return,
                self.lbl_size,
                self.combo_size,
                self.lbl_orient,
                self.combo_orient,
                self.lbl_font_family,
                self.combo_font_family,
                self.lbl_font_size,
                self.combo_font_size,
                self.check_bold,
                self.check_italic,
                self.lbl_align,
                self.combo_align,
                self.lbl_copies,
                self.edit_copies,
                self.btn_print,
                self.btn_clear,
                self.btn_copy_zpl,
            ] {
                if !ctrl.is_null() {
                    InvalidateRect(ctrl, ptr::null(), 1);
                }
            }
        }
    }

    fn update_button_states(&self) {
        let has_text = !normalize_lines(&get_window_text(self.edit_recipient)).is_empty();
        let active = self.active_printer();
        let can_print = active.is_some() && !self.printing && !self.probing && !self.updating && has_text;
        let is_zpl_printer = active.map(|p| p.kind == PrinterKind::ZebraZpl).unwrap_or(true);
        let family_idx =
            unsafe { SendMessageW(self.combo_font_family, CB_GETCURSEL, 0, 0).max(0) as usize };
        let allow_styles = !is_zpl_printer || !FontFamily::from_index(family_idx).is_native_zpl();
        unsafe {
            EnableWindow(self.btn_print, if can_print { 1 } else { 0 });
            EnableWindow(self.btn_refresh, if self.probing || self.printing || self.updating { 0 } else { 1 });
            EnableWindow(self.btn_check_update, if self.updating { 0 } else { 1 });
            EnableWindow(self.btn_copy_zpl, if has_text && is_zpl_printer { 1 } else { 0 });
            EnableWindow(self.check_bold, if allow_styles { 1 } else { 0 });
            EnableWindow(self.check_italic, if allow_styles { 1 } else { 0 });
            InvalidateRect(self.btn_print, ptr::null(), 0);
            InvalidateRect(self.btn_refresh, ptr::null(), 0);
            InvalidateRect(self.btn_check_update, ptr::null(), 0);
            InvalidateRect(self.btn_copy_zpl, ptr::null(), 0);
        }
    }

    fn start_update_check(&mut self, manual: bool) {
        if self.updating {
            return;
        }
        self.updating = true;
        self.update_button_states();
        if manual {
            self.set_footer("Checking for Zebra Printer Hero app updates...", false);
        }

        let hwnd_raw = self.hwnd as usize;
        let events = Arc::clone(&self.events);
        thread::spawn(move || {
            let result = check_for_update();
            if let Ok(mut q) = events.lock() {
                q.push_back(BgEvent::UpdateCheckDone { manual, result });
            }
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_BG_EVENT, 0, 0);
            }
        });
    }

    fn start_update_install(&mut self, info: ReleaseInfo) {
        self.updating = true;
        self.update_button_states();
        self.set_footer(
            &format!("Downloading Zebra Printer Hero app {}...", info.version),
            false,
        );

        let hwnd_raw = self.hwnd as usize;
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
                PostMessageW(hwnd_raw as HWND, WM_APP_BG_EVENT, 0, 0);
            }
        });
    }

    fn open_address_book(&mut self, tab: BookTab) {
        self.sync_settings_from_controls();
        let cur_recip = get_window_text(self.edit_recipient).replace("\r\n", "\n");
        let cur_ret = get_window_text(self.edit_return).replace("\r\n", "\n");
        let selection = show_address_book(
            self.hwnd,
            tab,
            &mut self.settings,
            &cur_recip,
            &cur_ret,
            &mut self.outlook_cache,
            &mut self.outlook_loaded,
        );
        self.populate_saved_returns_combo();
        match selection {
            BookSelection::UseRecipient(addr) => {
                set_window_text(self.edit_recipient, &addr);
                self.set_footer("Loaded recipient address from Address Book.", false);
            }
            BookSelection::UseReturn(addr) => {
                set_window_text(self.edit_return, &addr);
                unsafe {
                    SendMessageW(self.check_return, BM_SETCHECK, BST_CHECKED, 0);
                    EnableWindow(self.edit_return, 1);
                }
                self.sync_settings_from_controls();
                save_settings(&self.settings);
                self.set_footer("Loaded return address from Address Book.", false);
            }
            BookSelection::None => {}
        }
        self.update_button_states();
        self.invalidate_preview();
    }

    fn start_probe(&mut self, force_bt_scan: bool) {
        if self.probing {
            return;
        }
        self.probing = true;
        self.header_dot = DotState::BusyOrWarn;
        self.populate_printers_combo();
        self.update_button_states();
        self.invalidate_header();

        let hwnd_raw = self.hwnd as usize;
        let events = Arc::clone(&self.events);
        let cached_bt = if self.settings.last_bt_orgbro.is_empty() {
            None
        } else {
            Some(self.settings.last_bt_orgbro.clone())
        };
        thread::spawn(move || {
            let printers = discover_all_printers(cached_bt.as_deref(), force_bt_scan);
            if let Ok(mut q) = events.lock() {
                q.push_back(BgEvent::ProbeDone { printers });
            }
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_BG_EVENT, 0, 0);
            }
        });
    }

    fn start_print(&mut self) {
        if self.printing || self.probing {
            return;
        }
        let Some(printer) = self.active_printer().cloned() else {
            self.set_footer("No printer connected. Click Refresh to retry.", true);
            return;
        };
        let req = self.build_request();
        if normalize_lines(&req.recipient).is_empty() {
            self.set_footer("Enter a recipient address before printing.", true);
            return;
        }

        self.sync_settings_from_controls();
        self.settings.record_recent(&req.recipient);
        save_settings(&self.settings);
        self.populate_recent_combo();

        let layout = build_layout(&req);
        let copies = req.copies;
        let model = printer.model.clone();
        let path = printer.path.clone();
        let kind = printer.kind;

        self.printing = true;
        self.header_dot = DotState::BusyOrWarn;
        self.set_footer(&format!("Sending label to {model}..."), false);
        self.update_button_states();
        self.invalidate_header();

        let hwnd_raw = self.hwnd as usize;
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
                        ok: true,
                        message: format!("Printed {copies} {noun} to {model}."),
                    }
                }
                Err(err) => BgEvent::PrintDone {
                    ok: false,
                    message: format!("Print failed: {err}"),
                },
            };
            if let Ok(mut q) = events.lock() {
                q.push_back(ev);
            }
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_BG_EVENT, 0, 0);
            }
        });
    }

    fn set_footer(&mut self, msg: &str, is_error: bool) {
        self.footer_text = msg.to_string();
        self.footer_is_error = is_error;
        self.invalidate_footer();
        unsafe {
            KillTimer(self.hwnd, TIMER_TOAST_CLEAR);
            if !is_error {
                SetTimer(self.hwnd, TIMER_TOAST_CLEAR, 5000, ptr::null());
            }
        }
    }

    fn invalidate_header(&self) {
        unsafe {
            InvalidateRect(self.hwnd, &self.header_rect, 0);
        }
    }

    fn invalidate_preview(&self) {
        unsafe {
            InvalidateRect(self.hwnd, &self.preview_title_rect, 0);
            InvalidateRect(self.hwnd, &self.preview_rect, 0);
        }
    }

    fn invalidate_footer(&self) {
        unsafe {
            InvalidateRect(self.hwnd, &self.footer_rect, 0);
        }
    }

    fn layout_controls(&mut self) {
        let mut rc = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut rc);
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w <= 0 || h <= 0 {
            return;
        }

        let pad = self.scale(16);
        let gap = self.scale(10);
        let small_gap = self.scale(6);
        let header_h = self.scale(50);
        let refresh_w = self.scale(76);
        let dark_w = self.scale(56);
        let update_w = self.scale(90);
        let auto_w = self.scale(128);
        let refresh_h = self.scale(30);

        self.header_rect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: header_h,
        };
        let refresh_x = w - pad - refresh_w;
        let dark_x = refresh_x - small_gap - dark_w;
        let update_x = dark_x - small_gap - update_w;
        let auto_x = update_x - small_gap - auto_w;
        let combo_printer_x = self.scale(38);
        let combo_printer_w = (auto_x - gap - combo_printer_x).max(self.scale(180));
        unsafe {
            MoveWindow(
                self.combo_printer,
                combo_printer_x,
                (header_h - self.scale(28)) / 2,
                combo_printer_w,
                self.scale(220),
                1,
            );
            MoveWindow(
                self.check_auto_update,
                auto_x,
                (header_h - self.scale(22)) / 2,
                auto_w,
                self.scale(22),
                1,
            );
            MoveWindow(
                self.btn_check_update,
                update_x,
                (header_h - refresh_h) / 2,
                update_w,
                refresh_h,
                1,
            );
            MoveWindow(
                self.check_dark_mode,
                dark_x,
                (header_h - self.scale(22)) / 2,
                dark_w,
                self.scale(22),
                1,
            );
            MoveWindow(
                self.btn_refresh,
                refresh_x,
                (header_h - refresh_h) / 2,
                refresh_w,
                refresh_h,
                1,
            );
        }

        let left_w = ((w - pad * 3) * 46 / 100).clamp(self.scale(370), self.scale(460));
        let left_x = pad;
        let right_x = left_x + left_w + pad;
        let right_w = (w - right_x - pad).max(self.scale(260));
        let top_y = header_h + pad;

        let lbl_h = self.scale(20);
        let combo_h = self.scale(26);
        let combo_drop_h = self.scale(240);
        let mini_btn_h = self.scale(26);
        let btn_h = self.scale(38);

        let mut y = top_y;

        // Recipient header row: label + Address Book + Outlook buttons
        let outlook_w = self.scale(82);
        let book_w = self.scale(112);
        let rec_lbl_w = (left_w - book_w - outlook_w - small_gap * 2).max(self.scale(110));
        unsafe {
            MoveWindow(self.lbl_recipient, left_x, y + self.scale(4), rec_lbl_w, lbl_h, 1);
            MoveWindow(
                self.btn_addr_book,
                left_x + left_w - outlook_w - small_gap - book_w,
                y,
                book_w,
                mini_btn_h,
                1,
            );
            MoveWindow(
                self.btn_outlook,
                left_x + left_w - outlook_w,
                y,
                outlook_w,
                mini_btn_h,
                1,
            );
        }
        y += mini_btn_h + small_gap;

        // Reserve fixed height for everything below recipient edit
        let recent_block = small_gap + combo_h;
        let return_block = gap + mini_btn_h + small_gap + self.scale(68);
        let options_block = gap + (lbl_h + combo_h + self.scale(8)) * 2 + (lbl_h + combo_h);
        let action_block = gap + btn_h + pad;
        let recip_h = (h - y - recent_block - return_block - options_block - action_block)
            .clamp(self.scale(86), self.scale(200));

        unsafe {
            MoveWindow(self.edit_recipient, left_x, y, left_w, recip_h, 1);
        }
        y += recip_h + small_gap;

        unsafe {
            MoveWindow(self.combo_recent, left_x, y, left_w, combo_drop_h, 1);
        }
        y += combo_h + gap;

        // Return address header: checkbox + saved returns dropdown + Save button
        let save_ret_w = self.scale(58);
        let chk_w = self.scale(164);
        let saved_ret_w = (left_w - chk_w - save_ret_w - small_gap * 2).max(self.scale(90));
        unsafe {
            MoveWindow(self.check_return, left_x, y + self.scale(2), chk_w, self.scale(22), 1);
            MoveWindow(
                self.combo_saved_return,
                left_x + chk_w + small_gap,
                y,
                saved_ret_w,
                combo_drop_h,
                1,
            );
            MoveWindow(
                self.btn_save_return,
                left_x + left_w - save_ret_w,
                y,
                save_ret_w,
                mini_btn_h,
                1,
            );
        }
        y += mini_btn_h + small_gap;

        let ret_edit_h = self.scale(68);
        unsafe {
            MoveWindow(self.edit_return, left_x, y, left_w, ret_edit_h, 1);
        }
        y += ret_edit_h + gap;

        // Options grid
        let half_w = (left_w - gap) / 2;
        let col2_x = left_x + half_w + gap;
        let row_gap = self.scale(8);

        // Row 1: Label Size | Orientation
        unsafe {
            MoveWindow(self.lbl_size, left_x, y, half_w, lbl_h, 1);
            MoveWindow(self.lbl_orient, col2_x, y, half_w, lbl_h, 1);
            MoveWindow(self.combo_size, left_x, y + lbl_h, half_w, combo_drop_h, 1);
            MoveWindow(self.combo_orient, col2_x, y + lbl_h, half_w, combo_drop_h, 1);
        }
        y += lbl_h + combo_h + row_gap;

        // Row 2: Font Family | Font Size
        unsafe {
            MoveWindow(self.lbl_font_family, left_x, y, half_w, lbl_h, 1);
            MoveWindow(self.lbl_font_size, col2_x, y, half_w, lbl_h, 1);
            MoveWindow(self.combo_font_family, left_x, y + lbl_h, half_w, combo_drop_h, 1);
            MoveWindow(self.combo_font_size, col2_x, y + lbl_h, half_w, combo_drop_h, 1);
        }
        y += lbl_h + combo_h + row_gap;

        // Row 3: Bold + Italic | Alignment | Copies
        let copies_w = self.scale(66);
        let align_w = self.scale(120);
        let style_w = (left_w - align_w - copies_w - gap * 2).max(self.scale(120));
        let align_x = left_x + style_w + gap;
        let copies_x = align_x + align_w + gap;
        let bold_w = style_w / 2;
        unsafe {
            MoveWindow(self.check_bold, left_x, y + lbl_h + self.scale(2), bold_w, self.scale(22), 1);
            MoveWindow(
                self.check_italic,
                left_x + bold_w + self.scale(4),
                y + lbl_h + self.scale(2),
                style_w - bold_w - self.scale(4),
                self.scale(22),
                1,
            );
            MoveWindow(self.lbl_align, align_x, y, align_w, lbl_h, 1);
            MoveWindow(self.combo_align, align_x, y + lbl_h, align_w, combo_drop_h, 1);
            MoveWindow(self.lbl_copies, copies_x, y, copies_w, lbl_h, 1);
            MoveWindow(self.edit_copies, copies_x, y + lbl_h, copies_w, self.scale(26), 1);
        }

        // Bottom action buttons
        let action_y = (h - pad - btn_h).max(y + lbl_h + combo_h + gap);
        let clear_w = self.scale(74);
        let copy_w = self.scale(92);
        let print_w = (left_w - clear_w - copy_w - small_gap * 2).max(self.scale(110));
        unsafe {
            MoveWindow(self.btn_print, left_x, action_y, print_w, btn_h, 1);
            MoveWindow(
                self.btn_clear,
                left_x + print_w + small_gap,
                action_y,
                clear_w,
                btn_h,
                1,
            );
            MoveWindow(
                self.btn_copy_zpl,
                left_x + print_w + small_gap + clear_w + small_gap,
                action_y,
                copy_w,
                btn_h,
                1,
            );
        }

        // Right column: preview
        let footer_h = self.scale(24);
        self.preview_title_rect = RECT {
            left: right_x,
            top: top_y,
            right: right_x + right_w,
            bottom: top_y + self.scale(26),
        };
        self.footer_rect = RECT {
            left: right_x,
            top: h - pad - footer_h,
            right: right_x + right_w,
            bottom: h - pad,
        };
        self.preview_rect = RECT {
            left: right_x,
            top: self.preview_title_rect.bottom + small_gap,
            right: right_x + right_w,
            bottom: (self.footer_rect.top - small_gap).max(self.preview_title_rect.bottom + 80),
        };

        unsafe {
            InvalidateRect(self.hwnd, ptr::null(), 1);
        }
    }

    fn paint(&self, hdc: HDC) {
        let mut client = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut client);
        }
        let w = client.right - client.left;
        let h = client.bottom - client.top;
        if w <= 0 || h <= 0 {
            return;
        }

        unsafe {
            let mem_dc = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, h);
            let old_bmp = SelectObject(mem_dc, bmp);

            FillRect(mem_dc, &client, self.brush_bg);
            self.paint_header(mem_dc);

            let req = self.build_request();
            let layout = build_layout(&req);
            self.paint_preview_title(mem_dc, &layout);
            self.paint_preview_canvas(mem_dc, &layout);
            self.paint_footer(mem_dc);

            BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
            SelectObject(mem_dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
        }
    }

    unsafe fn paint_header(&self, hdc: HDC) {
        let rc = self.header_rect;
        let header_br = CreateSolidBrush(self.palette.header_bg);
        FillRect(hdc, &rc, header_br);
        DeleteObject(header_br);

        let pen = CreatePen(PS_SOLID, 1, self.palette.border);
        let old_pen = SelectObject(hdc, pen);
        MoveToEx(hdc, rc.left, rc.bottom - 1, ptr::null_mut());
        LineTo(hdc, rc.right, rc.bottom - 1);
        SelectObject(hdc, old_pen);
        DeleteObject(pen);

        let dot_color = match self.header_dot {
            DotState::Ready => self.palette.green,
            DotState::BusyOrWarn => self.palette.amber,
            DotState::Error => self.palette.red,
        };
        let dot_d = self.scale(11);
        let dot_x = self.scale(18);
        let dot_y = (rc.top + rc.bottom - dot_d) / 2;
        let dot_br = CreateSolidBrush(dot_color);
        let null_pen = GetStockObject(NULL_PEN);
        let old_br = SelectObject(hdc, dot_br);
        let old_p = SelectObject(hdc, null_pen);
        Ellipse(hdc, dot_x, dot_y, dot_x + dot_d, dot_y + dot_d);
        SelectObject(hdc, old_p);
        SelectObject(hdc, old_br);
        DeleteObject(dot_br);
    }

    unsafe fn paint_preview_title(&self, hdc: HDC, layout: &LabelLayout) {
        let mut rc = self.preview_title_rect;
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, self.palette.text);
        let old_font = SelectObject(hdc, self.font_bold);
        let title = to_wide("Live Label Preview");
        DrawTextW(
            hdc,
            title.as_ptr(),
            -1,
            &mut rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );

        SelectObject(hdc, self.font_small);
        SetTextColor(hdc, self.palette.muted);
        let orient_name = match layout.orientation {
            Orientation::Landscape => "Landscape",
            Orientation::Portrait => "Portrait",
        };
        let vis_w_in = layout.visual_w as f32 / layout.dpi as f32;
        let vis_h_in = layout.visual_h as f32 / layout.dpi as f32;
        let dim_str = format!(
            "{vis_w_in:.2}\" x {vis_h_in:.2}\" {orient_name}  |  {}",
            layout.font_family.display_name()
        );
        let dim_w = to_wide(&dim_str);
        DrawTextW(
            hdc,
            dim_w.as_ptr(),
            -1,
            &mut rc,
            2 | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(hdc, old_font);
    }

    unsafe fn paint_preview_canvas(&self, hdc: HDC, layout: &LabelLayout) {
        let area = self.preview_rect;
        let mat_br = CreateSolidBrush(self.palette.mat_bg);
        let border_pen = CreatePen(PS_SOLID, 1, self.palette.border);
        let old_br = SelectObject(hdc, mat_br);
        let old_pen = SelectObject(hdc, border_pen);
        let rad = self.scale(10);
        RoundRect(hdc, area.left, area.top, area.right, area.bottom, rad, rad);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_br);
        DeleteObject(border_pen);
        DeleteObject(mat_br);

        let pad = self.scale(22);
        let avail_w = (area.right - area.left - pad * 2).max(40) as f32;
        let avail_h = (area.bottom - area.top - pad * 2).max(40) as f32;

        let vw = layout.visual_w.max(1) as f32;
        let vh = layout.visual_h.max(1) as f32;
        let scale = (avail_w / vw).min(avail_h / vh);

        let draw_w = (vw * scale).round() as i32;
        let draw_h = (vh * scale).round() as i32;
        let label_x = area.left + ((area.right - area.left) - draw_w) / 2;
        let label_y = area.top + ((area.bottom - area.top) - draw_h) / 2;

        // Drop shadow
        let sh_off = self.scale(4);
        let sh_br = CreateSolidBrush(self.palette.label_shadow);
        let null_pen = GetStockObject(NULL_PEN);
        let ob = SelectObject(hdc, sh_br);
        let op = SelectObject(hdc, null_pen);
        let lrad = self.scale(8);
        RoundRect(
            hdc,
            label_x + sh_off,
            label_y + sh_off,
            label_x + draw_w + sh_off,
            label_y + draw_h + sh_off,
            lrad,
            lrad,
        );
        SelectObject(hdc, op);
        SelectObject(hdc, ob);
        DeleteObject(sh_br);

        // Thermal label stock (always crisp white paper)
        let paper_br = CreateSolidBrush(rgb(255, 255, 255));
        let paper_pen = CreatePen(PS_SOLID, 1, self.palette.label_border);
        let ob2 = SelectObject(hdc, paper_br);
        let op2 = SelectObject(hdc, paper_pen);
        RoundRect(
            hdc,
            label_x,
            label_y,
            label_x + draw_w,
            label_y + draw_h,
            lrad,
            lrad,
        );
        SelectObject(hdc, op2);
        SelectObject(hdc, ob2);
        DeleteObject(paper_pen);
        DeleteObject(paper_br);

        if let Some(div) = &layout.divider {
            let x1 = label_x + (div.vx as f32 * scale).round() as i32;
            let x2 = label_x + ((div.vx + div.length) as f32 * scale).round() as i32;
            let y1 = label_y + (div.vy as f32 * scale).round() as i32;
            let th = ((div.thickness as f32 * scale).round() as i32).max(1);
            let r = RECT {
                left: x1,
                top: y1,
                right: x2,
                bottom: y1 + th,
            };
            let br = CreateSolidBrush(rgb(15, 23, 42));
            FillRect(hdc, &r, br);
            DeleteObject(br);
        }

        if layout.lines.is_empty() {
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, rgb(156, 163, 175));
            let old_f = SelectObject(hdc, self.font_ui);
            let mut r = RECT {
                left: label_x + 12,
                top: label_y + 12,
                right: label_x + draw_w - 12,
                bottom: label_y + draw_h - 12,
            };
            let msg = to_wide("Type, paste, or pick an address from Address Book / Outlook");
            DrawTextW(
                hdc,
                msg.as_ptr(),
                -1,
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(hdc, old_f);
            return;
        }

        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, rgb(15, 23, 42));
        let face = to_wide(layout.font_family.win32_face_name());
        let is_zpl_printer = self
            .active_printer()
            .map(|p| p.kind == PrinterKind::ZebraZpl)
            .unwrap_or(true);
        let native_zpl_only = is_zpl_printer && layout.font_family.is_native_zpl();
        let weight = if native_zpl_only || layout.font_bold {
            FW_BOLD
        } else {
            FW_NORMAL
        };
        let italic = if !native_zpl_only && layout.font_italic {
            1
        } else {
            0
        };

        for line in &layout.lines {
            let px_h = ((line.font_h as f32 * scale).round() as i32).max(8);
            let f = CreateFontW(
                -px_h,
                0,
                0,
                0,
                weight,
                italic,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH,
                face.as_ptr(),
            );
            let old_f = SelectObject(hdc, f);
            let x = label_x + (line.vx as f32 * scale).round() as i32;
            let y = label_y + (line.vy as f32 * scale).round() as i32;
            let mut text_rc = RECT {
                left: x,
                top: y,
                right: label_x + draw_w - 4,
                bottom: y + px_h + 8,
            };
            let wtext = to_wide(&line.text);
            DrawTextW(
                hdc,
                wtext.as_ptr(),
                -1,
                &mut text_rc,
                DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(hdc, old_f);
            DeleteObject(f);
        }
    }

    unsafe fn paint_footer(&self, hdc: HDC) {
        let mut rc = self.footer_rect;
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(
            hdc,
            if self.footer_is_error {
                self.palette.red
            } else {
                self.palette.muted
            },
        );
        let old_f = SelectObject(hdc, self.font_small);
        let text = to_wide(&self.footer_text);
        DrawTextW(
            hdc,
            text.as_ptr(),
            -1,
            &mut rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(hdc, old_f);
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        unsafe {
            if !self.font_ui.is_null() {
                DeleteObject(self.font_ui);
            }
            if !self.font_bold.is_null() {
                DeleteObject(self.font_bold);
            }
            if !self.font_small.is_null() {
                DeleteObject(self.font_small);
            }
            if !self.brush_bg.is_null() {
                DeleteObject(self.brush_bg);
            }
            if !self.brush_header.is_null() {
                DeleteObject(self.brush_header);
            }
            if !self.brush_surface.is_null() {
                DeleteObject(self.brush_surface);
            }
            if !self.app_icon.is_null() {
                DestroyIcon(self.app_icon);
            }
        }
    }
}

unsafe fn init_controls(state: &mut AppState, hinst: HINSTANCE) {
    let hwnd = state.hwnd;
    state.combo_printer = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_PRINTER,
        hinst,
    );
    state.check_auto_update = create_child(
        0,
        "BUTTON",
        "App auto-update",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
        hwnd,
        ID_CHECK_AUTO_UPDATE,
        hinst,
    );
    state.btn_check_update = create_child(
        0,
        "BUTTON",
        "App Update",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
        hwnd,
        ID_BTN_CHECK_UPDATE,
        hinst,
    );
    state.check_dark_mode = create_child(
        0,
        "BUTTON",
        "Dark",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
        hwnd,
        ID_CHECK_DARK_MODE,
        hinst,
    );
    state.lbl_recipient = create_child(
        0,
        "STATIC",
        "Recipient Address",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
        hinst,
    );
    state.btn_addr_book = create_child(
        0,
        "BUTTON",
        "Address Book",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
        hwnd,
        ID_BTN_ADDR_BOOK,
        hinst,
    );
    state.btn_outlook = create_child(
        0,
        "BUTTON",
        "Outlook",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
        hwnd,
        ID_BTN_OUTLOOK,
        hinst,
    );
    state.edit_recipient = create_child(
        WS_EX_CLIENTEDGE,
        "EDIT",
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_VSCROLL
            | ES_LEFT
            | ES_MULTILINE
            | ES_AUTOVSCROLL
            | ES_WANTRETURN,
        hwnd,
        ID_EDIT_RECIPIENT,
        hinst,
    );
    state.combo_recent = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_RECENT,
        hinst,
    );
    state.check_return = create_child(
        0,
        "BUTTON",
        "Include return address",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
        hwnd,
        ID_CHECK_RETURN,
        hinst,
    );
    state.combo_saved_return = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_SAVED_RETURN,
        hinst,
    );
    state.btn_save_return = create_child(
        0,
        "BUTTON",
        "Save",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
        hwnd,
        ID_BTN_SAVE_RETURN,
        hinst,
    );
    state.edit_return = create_child(
        WS_EX_CLIENTEDGE,
        "EDIT",
        "",
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WS_VSCROLL
            | ES_LEFT
            | ES_MULTILINE
            | ES_AUTOVSCROLL
            | ES_WANTRETURN,
        hwnd,
        ID_EDIT_RETURN,
        hinst,
    );

    state.lbl_size = create_child(
        0,
        "STATIC",
        "Label Size",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
        hinst,
    );
    state.combo_size = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_SIZE,
        hinst,
    );
    state.lbl_orient = create_child(
        0,
        "STATIC",
        "Orientation",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
        hinst,
    );
    state.combo_orient = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_ORIENT,
        hinst,
    );
    state.lbl_font_family = create_child(
        0,
        "STATIC",
        "Font",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
        hinst,
    );
    state.combo_font_family = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_FONT_FAMILY,
        hinst,
    );
    state.lbl_font_size = create_child(
        0,
        "STATIC",
        "Font Size",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
        hinst,
    );
    state.combo_font_size = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_FONT_SIZE,
        hinst,
    );
    state.check_bold = create_child(
        0,
        "BUTTON",
        "Bold",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
        hwnd,
        ID_CHECK_BOLD,
        hinst,
    );
    state.check_italic = create_child(
        0,
        "BUTTON",
        "Italic",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
        hwnd,
        ID_CHECK_ITALIC,
        hinst,
    );
    state.lbl_align = create_child(
        0,
        "STATIC",
        "Alignment",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
        hinst,
    );
    state.combo_align = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_ALIGN,
        hinst,
    );
    state.lbl_copies = create_child(
        0,
        "STATIC",
        "Copies",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
        hinst,
    );
    state.edit_copies = create_child(
        WS_EX_CLIENTEDGE,
        "EDIT",
        "1",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_LEFT | ES_NUMBER,
        hwnd,
        ID_EDIT_COPIES,
        hinst,
    );

    state.btn_print = create_child(
        0,
        "BUTTON",
        "Print Label",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
        hwnd,
        ID_BTN_PRINT,
        hinst,
    );
    state.btn_clear = create_child(
        0,
        "BUTTON",
        "Clear",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
        hwnd,
        ID_BTN_CLEAR,
        hinst,
    );
    state.btn_copy_zpl = create_child(
        0,
        "BUTTON",
        "Copy ZPL",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
        hwnd,
        ID_BTN_COPY_ZPL,
        hinst,
    );
    state.btn_refresh = create_child(
        0,
        "BUTTON",
        "Refresh",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW,
        hwnd,
        ID_BTN_REFRESH,
        hinst,
    );

    // Populate dropdown choices
    for p in LabelSizePreset::ALL {
        let w = to_wide(p.display_name());
        SendMessageW(state.combo_size, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
    }
    for name in ["Landscape", "Portrait"] {
        let w = to_wide(name);
        SendMessageW(state.combo_orient, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
    }
    for f in FontFamily::ALL {
        let w = to_wide(f.display_name());
        SendMessageW(state.combo_font_family, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
    }
    for f in FontSizePreset::ALL {
        let w = to_wide(f.display_name());
        SendMessageW(state.combo_font_size, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
    }
    for name in ["Left Block", "Centered"] {
        let w = to_wide(name);
        SendMessageW(state.combo_align, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
    }

    // Apply saved preferences
    SendMessageW(
        state.combo_size,
        CB_SETCURSEL,
        state.settings.size_preset.to_index(),
        0,
    );
    SendMessageW(
        state.combo_orient,
        CB_SETCURSEL,
        state.settings.orientation.to_index(),
        0,
    );
    SendMessageW(
        state.combo_font_family,
        CB_SETCURSEL,
        state.settings.font_family.to_index(),
        0,
    );
    SendMessageW(
        state.combo_font_size,
        CB_SETCURSEL,
        state.settings.font_size.to_index(),
        0,
    );
    SendMessageW(
        state.check_bold,
        BM_SETCHECK,
        if state.settings.font_bold {
            BST_CHECKED
        } else {
            BST_UNCHECKED
        },
        0,
    );
    SendMessageW(
        state.check_italic,
        BM_SETCHECK,
        if state.settings.font_italic {
            BST_CHECKED
        } else {
            BST_UNCHECKED
        },
        0,
    );
    SendMessageW(
        state.combo_align,
        CB_SETCURSEL,
        state.settings.alignment.to_index(),
        0,
    );
    SendMessageW(
        state.check_return,
        BM_SETCHECK,
        if state.settings.include_return {
            BST_CHECKED
        } else {
            BST_UNCHECKED
        },
        0,
    );
    SendMessageW(
        state.check_auto_update,
        BM_SETCHECK,
        if state.settings.auto_update {
            BST_CHECKED
        } else {
            BST_UNCHECKED
        },
        0,
    );
    SendMessageW(
        state.check_dark_mode,
        BM_SETCHECK,
        if state.settings.dark_mode {
            BST_CHECKED
        } else {
            BST_UNCHECKED
        },
        0,
    );
    set_window_text(state.edit_return, &state.settings.return_address);
    EnableWindow(
        state.edit_return,
        if state.settings.include_return { 1 } else { 0 },
    );

    let margin_val = ((8u32) << 16) | 8u32;
    SendMessageW(
        state.edit_recipient,
        EM_SETMARGINS,
        EC_LEFTMARGIN | EC_RIGHTMARGIN,
        margin_val as LPARAM,
    );
    SendMessageW(
        state.edit_return,
        EM_SETMARGINS,
        EC_LEFTMARGIN | EC_RIGHTMARGIN,
        margin_val as LPARAM,
    );
    SendMessageW(
        state.edit_copies,
        EM_SETMARGINS,
        EC_LEFTMARGIN | EC_RIGHTMARGIN,
        ((4u32 << 16) | 4u32) as LPARAM,
    );

    state.populate_recent_combo();
    state.populate_saved_returns_combo();
    state.recreate_fonts();
    state.apply_fonts_to_controls();
}

unsafe fn get_state<'a>(hwnd: HWND) -> Option<&'a mut AppState> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() { None } else { Some(&mut *ptr) }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: UINT,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let dpi = GetDpiForWindow(hwnd).max(96);
            let hinst = GetModuleHandleW(ptr::null());
            let icon = create_app_icon();
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG, icon as LPARAM);
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL, icon as LPARAM);
            }

            let loaded = load_settings();
            let palette = ThemePalette::for_mode(loaded.dark_mode);
            let state = Box::new(AppState {
                hwnd,
                dpi,
                palette,
                settings: loaded,
                outlook_cache: Vec::new(),
                outlook_loaded: false,
                printers: Vec::new(),
                selected_printer_idx: 0,
                probing: false,
                printing: false,
                updating: false,
                header_dot: DotState::BusyOrWarn,
                footer_text: "Shortcut: Ctrl+Enter or Ctrl+P to print, F5 to refresh printers."
                    .to_string(),
                footer_is_error: false,
                events: Arc::new(Mutex::new(VecDeque::new())),
                combo_printer: ptr::null_mut(),
                check_auto_update: ptr::null_mut(),
                btn_check_update: ptr::null_mut(),
                check_dark_mode: ptr::null_mut(),
                lbl_recipient: ptr::null_mut(),
                btn_addr_book: ptr::null_mut(),
                btn_outlook: ptr::null_mut(),
                edit_recipient: ptr::null_mut(),
                combo_recent: ptr::null_mut(),
                check_return: ptr::null_mut(),
                combo_saved_return: ptr::null_mut(),
                btn_save_return: ptr::null_mut(),
                edit_return: ptr::null_mut(),
                lbl_size: ptr::null_mut(),
                combo_size: ptr::null_mut(),
                lbl_orient: ptr::null_mut(),
                combo_orient: ptr::null_mut(),
                lbl_font_family: ptr::null_mut(),
                combo_font_family: ptr::null_mut(),
                lbl_font_size: ptr::null_mut(),
                combo_font_size: ptr::null_mut(),
                check_bold: ptr::null_mut(),
                check_italic: ptr::null_mut(),
                lbl_align: ptr::null_mut(),
                combo_align: ptr::null_mut(),
                lbl_copies: ptr::null_mut(),
                edit_copies: ptr::null_mut(),
                btn_print: ptr::null_mut(),
                btn_clear: ptr::null_mut(),
                btn_copy_zpl: ptr::null_mut(),
                btn_refresh: ptr::null_mut(),
                header_rect: RECT::default(),
                preview_title_rect: RECT::default(),
                preview_rect: RECT::default(),
                footer_rect: RECT::default(),
                font_ui: ptr::null_mut(),
                font_bold: ptr::null_mut(),
                font_small: ptr::null_mut(),
                brush_bg: CreateSolidBrush(palette.bg),
                brush_header: CreateSolidBrush(palette.header_bg),
                brush_surface: CreateSolidBrush(palette.surface),
                app_icon: icon,
            });
            let raw = Box::into_raw(state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);

            let st = &mut *raw;
            if dpi > 96 {
                let w = st.scale(1040);
                let h = st.scale(680);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    0,
                    0,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE | 0x0002,
                );
            }
            init_controls(st, hinst);
            let dark = st.settings.dark_mode;
            st.apply_theme(dark);
            st.layout_controls();
            st.update_button_states();
            st.start_probe(false);
            if st.settings.auto_update {
                SetTimer(hwnd, TIMER_STARTUP_UPDATE, 1200, ptr::null());
            }
            SetFocus(st.edit_recipient);
            0
        }
        WM_GETMINMAXINFO => {
            if let Some(st) = get_state(hwnd) {
                let mmi = &mut *(lparam as *mut MINMAXINFO);
                mmi.ptMinTrackSize.x = st.scale(840);
                mmi.ptMinTrackSize.y = st.scale(600);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SIZE => {
            if let Some(st) = get_state(hwnd) {
                st.layout_controls();
            }
            0
        }
        WM_DPICHANGED => {
            if let Some(st) = get_state(hwnd) {
                st.dpi = loword(wparam) as u32;
                st.recreate_fonts();
                st.apply_fonts_to_controls();
                let suggested = &*(lparam as *const RECT);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                st.layout_controls();
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = mem::zeroed::<PAINTSTRUCT>();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(st) = get_state(hwnd) {
                st.paint(hdc);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            if let Some(st) = get_state(hwnd) {
                let hdc = wparam as HDC;
                let ctrl = lparam as HWND;
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, st.palette.text);
                if ctrl == st.check_auto_update || ctrl == st.check_dark_mode {
                    return st.brush_header as LRESULT;
                }
                return st.brush_bg as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            if let Some(st) = get_state(hwnd) {
                let hdc = wparam as HDC;
                SetBkColor(hdc, st.palette.surface);
                SetTextColor(hdc, st.palette.text);
                return st.brush_surface as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DRAWITEM => {
            if let Some(st) = get_state(hwnd) {
                let dis = &*(lparam as *const DRAWITEMSTRUCT);
                let variant = match dis.CtlID as usize {
                    ID_BTN_PRINT => ButtonVariant::Primary,
                    ID_BTN_REFRESH | ID_BTN_CHECK_UPDATE => ButtonVariant::HeaderSecondary,
                    _ => ButtonVariant::Secondary,
                };
                draw_styled_button(dis, variant, &st.palette, st.dpi, st.font_ui, st.font_bold);
                return 1;
            }
            0
        }
        WM_COMMAND => {
            let id = loword(wparam) as usize;
            let code = hiword(wparam);
            if let Some(st) = get_state(hwnd) {
                match (id, code) {
                    (ID_EDIT_RECIPIENT, EN_CHANGE) | (ID_EDIT_RETURN, EN_CHANGE) => {
                        st.update_button_states();
                        st.invalidate_preview();
                    }
                    (ID_EDIT_COPIES, EN_CHANGE) => {
                        st.invalidate_preview();
                    }
                    (ID_CHECK_RETURN, BN_CLICKED) => {
                        let checked =
                            SendMessageW(st.check_return, BM_GETCHECK, 0, 0) as usize
                                == BST_CHECKED;
                        EnableWindow(st.edit_return, if checked { 1 } else { 0 });
                        st.sync_settings_from_controls();
                        save_settings(&st.settings);
                        st.invalidate_preview();
                    }
                    (ID_CHECK_BOLD, BN_CLICKED)
                    | (ID_CHECK_ITALIC, BN_CLICKED)
                    | (ID_CHECK_AUTO_UPDATE, BN_CLICKED) => {
                        st.sync_settings_from_controls();
                        save_settings(&st.settings);
                        st.invalidate_preview();
                    }
                    (ID_CHECK_DARK_MODE, BN_CLICKED) => {
                        st.sync_settings_from_controls();
                        save_settings(&st.settings);
                        let dark = st.settings.dark_mode;
                        st.apply_theme(dark);
                    }
                    (ID_BTN_CHECK_UPDATE, BN_CLICKED) => {
                        st.start_update_check(true);
                    }
                    (ID_COMBO_PRINTER, CBN_SELCHANGE) => {
                        let idx = SendMessageW(st.combo_printer, CB_GETCURSEL, 0, 0).max(0) as usize;
                        if idx < st.printers.len() {
                            st.selected_printer_idx = idx;
                            st.header_dot = match st.active_printer() {
                                Some(p) if p.is_ready() => DotState::Ready,
                                Some(_) => DotState::BusyOrWarn,
                                None => DotState::Error,
                            };
                            st.update_button_states();
                            st.invalidate_header();
                            st.invalidate_preview();
                        }
                    }
                    (ID_COMBO_SIZE, CBN_SELCHANGE)
                    | (ID_COMBO_ORIENT, CBN_SELCHANGE)
                    | (ID_COMBO_FONT_FAMILY, CBN_SELCHANGE)
                    | (ID_COMBO_FONT_SIZE, CBN_SELCHANGE)
                    | (ID_COMBO_ALIGN, CBN_SELCHANGE) => {
                        st.sync_settings_from_controls();
                        save_settings(&st.settings);
                        st.update_button_states();
                        st.invalidate_preview();
                    }
                    (ID_COMBO_RECENT, CBN_SELCHANGE) => {
                        let idx = SendMessageW(st.combo_recent, CB_GETCURSEL, 0, 0);
                        if idx > 0 {
                            if let Some(addr) =
                                st.settings.recent_addresses.get((idx - 1) as usize).cloned()
                            {
                                set_window_text(st.edit_recipient, &addr);
                                st.update_button_states();
                                st.invalidate_preview();
                            }
                            SendMessageW(st.combo_recent, CB_SETCURSEL, 0, 0);
                        }
                    }
                    (ID_COMBO_SAVED_RETURN, CBN_SELCHANGE) => {
                        let idx = SendMessageW(st.combo_saved_return, CB_GETCURSEL, 0, 0);
                        if idx > 0 {
                            if let Some(entry) =
                                st.settings.saved_returns.get((idx - 1) as usize).cloned()
                            {
                                set_window_text(st.edit_return, &entry.address);
                                SendMessageW(st.check_return, BM_SETCHECK, BST_CHECKED, 0);
                                EnableWindow(st.edit_return, 1);
                                st.sync_settings_from_controls();
                                save_settings(&st.settings);
                                st.invalidate_preview();
                                st.set_footer(
                                    &format!("Selected return address: {}", entry.name),
                                    false,
                                );
                            }
                            SendMessageW(st.combo_saved_return, CB_SETCURSEL, 0, 0);
                        }
                    }
                    (ID_BTN_ADDR_BOOK, BN_CLICKED) => {
                        st.open_address_book(BookTab::Recipients);
                    }
                    (ID_BTN_OUTLOOK, BN_CLICKED) => {
                        st.open_address_book(BookTab::Outlook);
                    }
                    (ID_BTN_SAVE_RETURN, BN_CLICKED) => {
                        let cur = get_window_text(st.edit_return).replace("\r\n", "\n");
                        if cur.trim().is_empty() {
                            st.open_address_book(BookTab::Returns);
                        } else {
                            let name = cur.lines().next().unwrap_or("Return Address").trim().to_string();
                            if st.settings.upsert_return(&name, &cur) {
                                save_settings(&st.settings);
                                st.populate_saved_returns_combo();
                                st.set_footer(
                                    &format!("Saved return address \"{name}\"."),
                                    false,
                                );
                            }
                        }
                    }
                    (ID_BTN_PRINT, BN_CLICKED) => {
                        st.start_print();
                    }
                    (ID_BTN_CLEAR, BN_CLICKED) => {
                        set_window_text(st.edit_recipient, "");
                        SetFocus(st.edit_recipient);
                        st.update_button_states();
                        st.invalidate_preview();
                    }
                    (ID_BTN_COPY_ZPL, BN_CLICKED) => {
                        let req = st.build_request();
                        let layout = build_layout(&req);
                        let zpl = render_zpl(&layout, req.copies);
                        if copy_text_to_clipboard(hwnd, &zpl) {
                            st.set_footer("Copied raw ZPL to clipboard.", false);
                        } else {
                            st.set_footer("Could not copy ZPL to clipboard.", true);
                        }
                    }
                    (ID_BTN_REFRESH, BN_CLICKED) => {
                        st.start_probe(true);
                    }
                    _ => {}
                }
            }
            0
        }
        WM_DEVICECHANGE => {
            if wparam == DBT_DEVNODES_CHANGED
                || wparam == DBT_DEVICEARRIVAL
                || wparam == DBT_DEVICEREMOVECOMPLETE
            {
                KillTimer(hwnd, TIMER_DEVICE_DEBOUNCE);
                SetTimer(hwnd, TIMER_DEVICE_DEBOUNCE, 600, ptr::null());
            }
            0
        }
        WM_TIMER => {
            if let Some(st) = get_state(hwnd) {
                if wparam == TIMER_DEVICE_DEBOUNCE {
                    KillTimer(hwnd, TIMER_DEVICE_DEBOUNCE);
                    st.start_probe(false);
                } else if wparam == TIMER_STARTUP_UPDATE {
                    KillTimer(hwnd, TIMER_STARTUP_UPDATE);
                    if st.settings.auto_update {
                        st.start_update_check(false);
                    }
                } else if wparam == TIMER_TOAST_CLEAR {
                    KillTimer(hwnd, TIMER_TOAST_CLEAR);
                    st.footer_text =
                        "Shortcut: Ctrl+Enter or Ctrl+P to print, F5 to refresh printer."
                            .to_string();
                    st.footer_is_error = false;
                    st.invalidate_footer();
                }
            }
            0
        }
        WM_APP_BG_EVENT => {
            if let Some(st) = get_state(hwnd) {
                let pending: Vec<BgEvent> = match st.events.lock() {
                    Ok(mut q) => q.drain(..).collect(),
                    Err(_) => Vec::new(),
                };
                for ev in pending {
                    match ev {
                        BgEvent::ProbeDone { printers } => {
                            let prev_path = st.active_printer().map(|p| p.path.clone());
                            st.probing = false;
                            if let Some(bt) = printers
                                .iter()
                                .find(|p| p.kind == PrinterKind::OrgbroX3Bluetooth)
                            {
                                if st.settings.last_bt_orgbro != bt.path {
                                    st.settings.last_bt_orgbro = bt.path.clone();
                                    save_settings(&st.settings);
                                }
                            }
                            st.printers = printers;
                            st.selected_printer_idx = prev_path
                                .and_then(|pp| st.printers.iter().position(|p| p.path == pp))
                                .unwrap_or(0);
                            st.header_dot = match st.active_printer() {
                                Some(p) if p.is_ready() => DotState::Ready,
                                Some(_) => DotState::BusyOrWarn,
                                None => DotState::Error,
                            };
                            st.populate_printers_combo();
                            st.update_button_states();
                            st.invalidate_header();
                            st.invalidate_preview();
                        }
                        BgEvent::PrintDone { ok, message } => {
                            st.printing = false;
                            st.header_dot = match st.active_printer() {
                                Some(p) if p.is_ready() => DotState::Ready,
                                Some(_) => DotState::BusyOrWarn,
                                None => DotState::Error,
                            };
                            st.set_footer(&message, !ok);
                            st.update_button_states();
                            st.invalidate_header();
                        }
                        BgEvent::UpdateCheckDone { manual, result } => {
                            st.updating = false;
                            st.update_button_states();
                            match result {
                                Ok(Some(info)) => {
                                    let prompt = to_wide(&format!(
                                        "A newer version of the Zebra Printer Hero app ({}) is available (you have {}).\r\nThis updates the desktop app only, not your printer's firmware.\r\n\r\nDownload, silently install, and restart the app now?",
                                        info.version, CURRENT_VERSION
                                    ));
                                    let cap = to_wide("App Update Available - Zebra Printer Hero");
                                    let answer = MessageBoxW(
                                        hwnd,
                                        prompt.as_ptr(),
                                        cap.as_ptr(),
                                        MB_YESNO | MB_ICONINFORMATION,
                                    );
                                    if answer == IDYES {
                                        st.start_update_install(info);
                                    } else {
                                        st.set_footer(
                                            "App update skipped. Click App Update anytime to install.",
                                            false,
                                        );
                                    }
                                }
                                Ok(None) => {
                                    if manual {
                                        st.set_footer(
                                            &format!(
                                                "Zebra Printer Hero app {} is up to date.",
                                                CURRENT_VERSION
                                            ),
                                            false,
                                        );
                                    }
                                }
                                Err(err) => {
                                    if manual {
                                        st.set_footer(&format!("App update check failed: {err}"), true);
                                    }
                                }
                            }
                        }
                        BgEvent::UpdateInstallDone { result } => {
                            st.updating = false;
                            st.update_button_states();
                            match result {
                                Ok(ver) => {
                                    st.set_footer(
                                        &format!("Installing Zebra Printer Hero {ver} and restarting..."),
                                        false,
                                    );
                                    st.sync_settings_from_controls();
                                    save_settings(&st.settings);
                                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                                }
                                Err(err) => {
                                    st.set_footer(&format!("Update failed: {err}"), true);
                                }
                            }
                        }
                    }
                }
            }
            0
        }
        WM_CLOSE => {
            if let Some(st) = get_state(hwnd) {
                st.sync_settings_from_controls();
                save_settings(&st.settings);
            }
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut AppState;
            if !ptr.is_null() {
                drop(Box::from_raw(ptr));
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run() {
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: mem::size_of::<INITCOMMONCONTROLSEX>() as DWORD,
            dwICC: ICC_STANDARD_CLASSES | ICC_WIN95_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(ptr::null());
        let class_name = to_wide("BommertsZebraPrinterHeroWindow");
        let wc = WNDCLASSEXW {
            cbSize: mem::size_of::<WNDCLASSEXW>() as UINT,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: ptr::null_mut(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let title = to_wide(&format!("Zebra Printer Hero {}", env!("CARGO_PKG_VERSION")));
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1040,
            680,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }

        let pref: DWORD = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const DWORD as *const std::ffi::c_void,
            mem::size_of::<DWORD>() as DWORD,
        );

        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg = mem::zeroed::<MSG>();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN {
                let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                if ctrl && (msg.wParam == b'A' as usize) && is_edit_control(msg.hwnd) {
                    SendMessageW(msg.hwnd, EM_SETSEL, 0, -1);
                    continue;
                }
                if ctrl && (msg.wParam == b'P' as usize || msg.wParam == VK_RETURN) {
                    SendMessageW(hwnd, WM_COMMAND, ID_BTN_PRINT, 0);
                    continue;
                }
                if msg.wParam == VK_F5 {
                    SendMessageW(hwnd, WM_COMMAND, ID_BTN_REFRESH, 0);
                    continue;
                }
            }
            if IsDialogMessageW(hwnd, &mut msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
