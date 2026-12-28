use std::collections::VecDeque;
use std::mem;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread;

use crate::settings::{load_settings, save_settings, AppSettings};
use crate::usb::{discover_printers, query_printer, send_zpl, PrinterStatus};
use crate::win32::*;
use crate::zpl::{
    build_layout, normalize_lines, render_zpl, Alignment, FontSizePreset, LabelLayout,
    LabelRequest, LabelSizePreset, Orientation,
};

const WM_APP_BG_EVENT: UINT = WM_APP + 1;
const TIMER_DEVICE_DEBOUNCE: usize = 1;
const TIMER_TOAST_CLEAR: usize = 2;

const ID_EDIT_RECIPIENT: usize = 101;
const ID_COMBO_RECENT: usize = 102;
const ID_CHECK_RETURN: usize = 103;
const ID_EDIT_RETURN: usize = 104;
const ID_COMBO_SIZE: usize = 105;
const ID_COMBO_ORIENT: usize = 106;
const ID_COMBO_FONT: usize = 107;
const ID_COMBO_ALIGN: usize = 108;
const ID_EDIT_COPIES: usize = 109;
const ID_BTN_PRINT: usize = 110;
const ID_BTN_CLEAR: usize = 111;
const ID_BTN_COPY_ZPL: usize = 112;
const ID_BTN_REFRESH: usize = 113;

// Palette
const COL_BG: COLORREF = rgb(244, 246, 249);
const COL_HEADER_BG: COLORREF = rgb(255, 255, 255);
const COL_MAT_BG: COLORREF = rgb(232, 237, 244);
const COL_SURFACE: COLORREF = rgb(255, 255, 255);
const COL_BORDER: COLORREF = rgb(212, 218, 228);
const COL_TEXT: COLORREF = rgb(17, 24, 39);
const COL_MUTED: COLORREF = rgb(75, 85, 99);
const COL_ACCENT: COLORREF = rgb(29, 78, 216);
const COL_ACCENT_PRESSED: COLORREF = rgb(30, 64, 175);
const COL_ACCENT_DISABLED: COLORREF = rgb(147, 197, 253);
const COL_SEC_PRESSED: COLORREF = rgb(229, 231, 235);
const COL_GREEN: COLORREF = rgb(22, 163, 74);
const COL_AMBER: COLORREF = rgb(217, 119, 6);
const COL_RED: COLORREF = rgb(220, 38, 38);

enum BgEvent {
    ProbeDone {
        printer: Option<PrinterStatus>,
        message: String,
    },
    PrintDone {
        ok: bool,
        message: String,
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
    settings: AppSettings,
    printer: Option<PrinterStatus>,
    probing: bool,
    printing: bool,
    header_text: String,
    header_dot: DotState,
    footer_text: String,
    footer_is_error: bool,
    events: Arc<Mutex<VecDeque<BgEvent>>>,

    // Controls
    lbl_recipient: HWND,
    combo_recent: HWND,
    edit_recipient: HWND,
    check_return: HWND,
    edit_return: HWND,
    lbl_size: HWND,
    combo_size: HWND,
    lbl_orient: HWND,
    combo_orient: HWND,
    lbl_font: HWND,
    combo_font: HWND,
    lbl_align: HWND,
    combo_align: HWND,
    lbl_copies: HWND,
    edit_copies: HWND,
    btn_print: HWND,
    btn_clear: HWND,
    btn_copy_zpl: HWND,
    btn_refresh: HWND,

    // Cached layout rects for custom painting
    header_rect: RECT,
    preview_title_rect: RECT,
    preview_rect: RECT,
    footer_rect: RECT,

    // GDI resources
    font_ui: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    brush_bg: HBRUSH,
    brush_white: HBRUSH,
    app_icon: HICON,
}

impl AppState {
    fn scale(&self, px: i32) -> i32 {
        ((px as i64 * self.dpi as i64 + 48) / 96) as i32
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
            let face = to_wide("Segoe UI");
            self.font_ui = CreateFontW(
                -self.scale(15),
                0,
                0,
                0,
                FW_NORMAL,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH,
                face.as_ptr(),
            );
            self.font_bold = CreateFontW(
                -self.scale(15),
                0,
                0,
                0,
                FW_SEMIBOLD,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH,
                face.as_ptr(),
            );
            self.font_small = CreateFontW(
                -self.scale(13),
                0,
                0,
                0,
                FW_NORMAL,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH,
                face.as_ptr(),
            );
        }
    }

    fn apply_fonts_to_controls(&self) {
        let regular = [
            self.combo_recent,
            self.edit_recipient,
            self.check_return,
            self.edit_return,
            self.combo_size,
            self.combo_orient,
            self.combo_font,
            self.combo_align,
            self.edit_copies,
            self.btn_clear,
            self.btn_copy_zpl,
            self.btn_refresh,
        ];
        let bold = [
            self.lbl_recipient,
            self.lbl_size,
            self.lbl_orient,
            self.lbl_font,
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

    fn build_request(&self) -> LabelRequest {
        let recipient = get_window_text(self.edit_recipient);
        let return_address = get_window_text(self.edit_return);
        let include_return = unsafe {
            SendMessageW(self.check_return, BM_GETCHECK, 0, 0) as usize == BST_CHECKED
        };
        let size_idx = unsafe { SendMessageW(self.combo_size, CB_GETCURSEL, 0, 0).max(0) as usize };
        let orient_idx =
            unsafe { SendMessageW(self.combo_orient, CB_GETCURSEL, 0, 0).max(0) as usize };
        let font_idx = unsafe { SendMessageW(self.combo_font, CB_GETCURSEL, 0, 0).max(0) as usize };
        let align_idx =
            unsafe { SendMessageW(self.combo_align, CB_GETCURSEL, 0, 0).max(0) as usize };
        let copies = get_window_text(self.edit_copies)
            .trim()
            .parse::<u32>()
            .unwrap_or(1)
            .clamp(1, 99);

        let (dpi, head_w, det_len) = match &self.printer {
            Some(p) => (p.dpi, p.print_width_dots, p.label_length_dots),
            None => (203, 832, 1252),
        };

        LabelRequest {
            recipient,
            include_return,
            return_address,
            size_preset: LabelSizePreset::from_index(size_idx),
            orientation: Orientation::from_index(orient_idx),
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
        let font_idx = unsafe { SendMessageW(self.combo_font, CB_GETCURSEL, 0, 0).max(0) as usize };
        let align_idx =
            unsafe { SendMessageW(self.combo_align, CB_GETCURSEL, 0, 0).max(0) as usize };
        self.settings.size_preset = LabelSizePreset::from_index(size_idx);
        self.settings.orientation = Orientation::from_index(orient_idx);
        self.settings.font_size = FontSizePreset::from_index(font_idx);
        self.settings.alignment = Alignment::from_index(align_idx);
    }

    fn update_button_states(&self) {
        let has_text = !normalize_lines(&get_window_text(self.edit_recipient)).is_empty();
        let can_print = self.printer.is_some() && !self.printing && !self.probing && has_text;
        unsafe {
            EnableWindow(self.btn_print, if can_print { 1 } else { 0 });
            EnableWindow(self.btn_refresh, if self.probing || self.printing { 0 } else { 1 });
            EnableWindow(self.btn_copy_zpl, if has_text { 1 } else { 0 });
            InvalidateRect(self.btn_print, ptr::null(), 0);
            InvalidateRect(self.btn_refresh, ptr::null(), 0);
            InvalidateRect(self.btn_copy_zpl, ptr::null(), 0);
        }
    }

    fn start_probe(&mut self) {
        if self.probing {
            return;
        }
        self.probing = true;
        self.header_text = "Checking for Zebra USB printer...".to_string();
        self.header_dot = DotState::BusyOrWarn;
        self.update_button_states();
        self.invalidate_header();

        let hwnd_raw = self.hwnd as usize;
        let events = Arc::clone(&self.events);
        thread::spawn(move || {
            let devices = discover_printers();
            let ev = if let Some(dev) = devices.first() {
                match query_printer(&dev.path) {
                    Ok(status) => {
                        let summary = format!(
                            "Zebra {}  |  {}  ({:.1}\" x {:.1}\", {} dpi)",
                            status.model,
                            status.state_summary(),
                            status.media_width_in(),
                            status.media_length_in(),
                            status.dpi
                        );
                        BgEvent::ProbeDone {
                            printer: Some(status),
                            message: summary,
                        }
                    }
                    Err(err) => BgEvent::ProbeDone {
                        printer: None,
                        message: format!("USB printer found, but could not query: {err}"),
                    },
                }
            } else {
                BgEvent::ProbeDone {
                    printer: None,
                    message: "No Zebra USB printer found. Check power and USB cable.".to_string(),
                }
            };
            if let Ok(mut q) = events.lock() {
                q.push_back(ev);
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
        let Some(printer) = self.printer.clone() else {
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
        let zpl = render_zpl(&layout, req.copies);
        let copies = req.copies;
        let model = printer.model.clone();
        let path = printer.path.clone();

        self.printing = true;
        self.header_dot = DotState::BusyOrWarn;
        self.set_footer("Sending label to Zebra...", false);
        self.update_button_states();
        self.invalidate_header();

        let hwnd_raw = self.hwnd as usize;
        let events = Arc::clone(&self.events);
        thread::spawn(move || {
            let ev = match send_zpl(&path, &zpl) {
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
        let header_h = self.scale(52);
        let refresh_w = self.scale(88);
        let refresh_h = self.scale(30);

        self.header_rect = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: header_h,
        };

        unsafe {
            MoveWindow(
                self.btn_refresh,
                w - pad - refresh_w,
                (header_h - refresh_h) / 2,
                refresh_w,
                refresh_h,
                1,
            );
        }

        let left_w = ((w - pad * 3) * 44 / 100).clamp(self.scale(330), self.scale(430));
        let left_x = pad;
        let right_x = left_x + left_w + pad;
        let right_w = (w - right_x - pad).max(self.scale(240));
        let top_y = header_h + pad;

        let lbl_h = self.scale(22);
        let combo_h = self.scale(28);
        let combo_drop_h = self.scale(220);
        let btn_h = self.scale(38);
        let small_gap = self.scale(6);

        let mut y = top_y;

        // Recipient header row + recent dropdown
        let rec_lbl_w = self.scale(145);
        unsafe {
            MoveWindow(self.lbl_recipient, left_x, y + self.scale(3), rec_lbl_w, lbl_h, 1);
            MoveWindow(
                self.combo_recent,
                left_x + rec_lbl_w + small_gap,
                y,
                left_w - rec_lbl_w - small_gap,
                combo_drop_h,
                1,
            );
        }
        y += combo_h + small_gap;

        // Bottom controls fixed height calculation so edit boxes flex nicely
        let check_h = self.scale(24);
        let ret_edit_h = self.scale(74);
        let options_h = (lbl_h + combo_h + gap) * 2 + (lbl_h + combo_h) + gap;
        let bottom_block =
            gap + check_h + small_gap + ret_edit_h + gap + options_h + gap + btn_h + pad;
        let recip_h = (h - y - bottom_block).clamp(self.scale(96), self.scale(220));

        unsafe {
            MoveWindow(self.edit_recipient, left_x, y, left_w, recip_h, 1);
        }
        y += recip_h + gap;

        // Return address toggle + edit box
        unsafe {
            MoveWindow(self.check_return, left_x, y, left_w, check_h, 1);
        }
        y += check_h + small_gap;
        unsafe {
            MoveWindow(self.edit_return, left_x, y, left_w, ret_edit_h, 1);
        }
        y += ret_edit_h + gap;

        // 2-column options grid
        let half_w = (left_w - gap) / 2;
        let col2_x = left_x + half_w + gap;

        // Row 1: Label Size | Orientation
        unsafe {
            MoveWindow(self.lbl_size, left_x, y, half_w, lbl_h, 1);
            MoveWindow(self.lbl_orient, col2_x, y, half_w, lbl_h, 1);
            MoveWindow(self.combo_size, left_x, y + lbl_h, half_w, combo_drop_h, 1);
            MoveWindow(self.combo_orient, col2_x, y + lbl_h, half_w, combo_drop_h, 1);
        }
        y += lbl_h + combo_h + gap;

        // Row 2: Font Size | Alignment
        unsafe {
            MoveWindow(self.lbl_font, left_x, y, half_w, lbl_h, 1);
            MoveWindow(self.lbl_align, col2_x, y, half_w, lbl_h, 1);
            MoveWindow(self.combo_font, left_x, y + lbl_h, half_w, combo_drop_h, 1);
            MoveWindow(self.combo_align, col2_x, y + lbl_h, half_w, combo_drop_h, 1);
        }
        y += lbl_h + combo_h + gap;

        // Row 3: Copies
        let copies_w = self.scale(84);
        unsafe {
            MoveWindow(self.lbl_copies, left_x, y + self.scale(4), self.scale(66), lbl_h, 1);
            MoveWindow(
                self.edit_copies,
                left_x + self.scale(70),
                y,
                copies_w,
                self.scale(26),
                1,
            );
        }

        // Action row anchored neatly at the bottom of the left column
        let action_y = (h - pad - btn_h).max(y + combo_h + gap);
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

        // Right column: Preview title, preview canvas, footer status
        let footer_h = self.scale(26);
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

            // Base background
            FillRect(mem_dc, &client, self.brush_bg);

            // Header bar
            self.paint_header(mem_dc);

            // Live preview title + canvas + footer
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
        let header_br = CreateSolidBrush(COL_HEADER_BG);
        FillRect(hdc, &rc, header_br);
        DeleteObject(header_br);

        // Bottom hairline border
        let pen = CreatePen(PS_SOLID, 1, COL_BORDER);
        let old_pen = SelectObject(hdc, pen);
        MoveToEx(hdc, rc.left, rc.bottom - 1, ptr::null_mut());
        LineTo(hdc, rc.right, rc.bottom - 1);
        SelectObject(hdc, old_pen);
        DeleteObject(pen);

        // Status dot
        let dot_color = match self.header_dot {
            DotState::Ready => COL_GREEN,
            DotState::BusyOrWarn => COL_AMBER,
            DotState::Error => COL_RED,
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

        // Status text
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COL_TEXT);
        let old_font = SelectObject(hdc, self.font_bold);
        let mut text_rc = RECT {
            left: dot_x + dot_d + self.scale(10),
            top: rc.top,
            right: rc.right - self.scale(120),
            bottom: rc.bottom,
        };
        let wide = to_wide(&self.header_text);
        DrawTextW(
            hdc,
            wide.as_ptr(),
            -1,
            &mut text_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(hdc, old_font);
    }

    unsafe fn paint_preview_title(&self, hdc: HDC, layout: &LabelLayout) {
        let mut rc = self.preview_title_rect;
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COL_TEXT);
        let old_font = SelectObject(hdc, self.font_bold);
        let title = to_wide("Live Label Preview");
        DrawTextW(
            hdc,
            title.as_ptr(),
            -1,
            &mut rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );

        // Dimensions caption on the right side
        SelectObject(hdc, self.font_small);
        SetTextColor(hdc, COL_MUTED);
        let orient_name = match layout.orientation {
            Orientation::Landscape => "Landscape",
            Orientation::Portrait => "Portrait",
        };
        let vis_w_in = layout.visual_w as f32 / layout.dpi as f32;
        let vis_h_in = layout.visual_h as f32 / layout.dpi as f32;
        let dim_str = format!(
            "{vis_w_in:.2}\" x {vis_h_in:.2}\" {orient_name}  ({} x {} dots)",
            layout.visual_w, layout.visual_h
        );
        let dim_w = to_wide(&dim_str);
        // Right-aligned via DT_RIGHT = 2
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
        let mat_br = CreateSolidBrush(COL_MAT_BG);
        let border_pen = CreatePen(PS_SOLID, 1, COL_BORDER);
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

        // Subtle drop shadow
        let sh_off = self.scale(4);
        let sh_br = CreateSolidBrush(rgb(203, 213, 225));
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

        // White thermal label stock
        let paper_br = CreateSolidBrush(COL_SURFACE);
        let paper_pen = CreatePen(PS_SOLID, 1, rgb(180, 190, 205));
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

        // Divider rule if return address is present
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

        // Placeholder text when empty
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
            let msg = to_wide("Type or paste an address on the left");
            DrawTextW(
                hdc,
                msg.as_ptr(),
                -1,
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(hdc, old_f);
            return;
        }

        // Render lines matching ZPL Font 0 (bold condensed sans-serif, Arial Narrow / Bahnschrift)
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, rgb(15, 23, 42));
        let face = to_wide("Arial Narrow");
        for line in &layout.lines {
            let px_h = ((line.font_h as f32 * scale).round() as i32).max(8);
            let f = CreateFontW(
                -px_h,
                0,
                0,
                0,
                FW_BOLD,
                0,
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
                bottom: y + px_h + 6,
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
        let col = if self.footer_is_error {
            COL_RED
        } else {
            COL_MUTED
        };
        SetTextColor(hdc, col);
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

    unsafe fn draw_owner_button(&self, dis: &DRAWITEMSTRUCT) {
        let is_primary = dis.CtlID as usize == ID_BTN_PRINT;
        let disabled = (dis.itemState & ODS_DISABLED) != 0;
        let pressed = (dis.itemState & ODS_SELECTED) != 0;
        let focused = (dis.itemState & ODS_FOCUS) != 0;

        let (bg, border, fg) = if is_primary {
            if disabled {
                (COL_ACCENT_DISABLED, COL_ACCENT_DISABLED, rgb(255, 255, 255))
            } else if pressed {
                (COL_ACCENT_PRESSED, COL_ACCENT_PRESSED, rgb(255, 255, 255))
            } else {
                (COL_ACCENT, COL_ACCENT, rgb(255, 255, 255))
            }
        } else if disabled {
            (rgb(241, 245, 249), COL_BORDER, rgb(148, 163, 184))
        } else if pressed {
            (COL_SEC_PRESSED, rgb(148, 163, 184), COL_TEXT)
        } else {
            (COL_SURFACE, COL_BORDER, COL_TEXT)
        };

        // Paint parent background behind rounded corners
        let parent_br = if dis.CtlID as usize == ID_BTN_REFRESH {
            CreateSolidBrush(COL_HEADER_BG)
        } else {
            CreateSolidBrush(COL_BG)
        };
        FillRect(dis.hDC, &dis.rcItem, parent_br);
        DeleteObject(parent_br);

        let br = CreateSolidBrush(bg);
        let pen_col = if focused && !disabled {
            if is_primary {
                rgb(15, 23, 42)
            } else {
                COL_ACCENT
            }
        } else {
            border
        };
        let pen = CreatePen(PS_SOLID, if focused && !disabled { 2 } else { 1 }, pen_col);
        let old_br = SelectObject(dis.hDC, br);
        let old_pen = SelectObject(dis.hDC, pen);
        let r = self.scale(7);
        RoundRect(
            dis.hDC,
            dis.rcItem.left,
            dis.rcItem.top,
            dis.rcItem.right,
            dis.rcItem.bottom,
            r,
            r,
        );
        SelectObject(dis.hDC, old_pen);
        SelectObject(dis.hDC, old_br);
        DeleteObject(pen);
        DeleteObject(br);

        SetBkMode(dis.hDC, TRANSPARENT);
        SetTextColor(dis.hDC, fg);
        let font = if is_primary {
            self.font_bold
        } else {
            self.font_ui
        };
        let old_f = SelectObject(dis.hDC, font);
        let text = to_wide(&get_window_text(dis.hwndItem));
        let mut trc = dis.rcItem;
        DrawTextW(
            dis.hDC,
            text.as_ptr(),
            -1,
            &mut trc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(dis.hDC, old_f);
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
            if !self.brush_white.is_null() {
                DeleteObject(self.brush_white);
            }
            if !self.app_icon.is_null() {
                DestroyIcon(self.app_icon);
            }
        }
    }
}

fn get_window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        from_wide_slice(&buf)
    }
}

fn set_window_text(hwnd: HWND, text: &str) {
    let win_text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let wide = to_wide(&win_text);
    unsafe {
        SetWindowTextW(hwnd, wide.as_ptr());
    }
}

fn is_edit_control(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let mut cls = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, cls.as_mut_ptr(), cls.len() as i32) };
    if n <= 0 {
        return false;
    }
    from_wide_slice(&cls[..n as usize]).eq_ignore_ascii_case("Edit")
}

unsafe fn create_child(
    ex_style: DWORD,
    class: &str,
    text: &str,
    style: DWORD,
    parent: HWND,
    id: usize,
    hinst: HINSTANCE,
) -> HWND {
    let c = to_wide(class);
    let t = to_wide(text);
    CreateWindowExW(
        ex_style,
        c.as_ptr(),
        t.as_ptr(),
        style,
        0,
        0,
        10,
        10,
        parent,
        id as HMENU,
        hinst,
        ptr::null_mut(),
    )
}

unsafe fn init_controls(state: &mut AppState, hinst: HINSTANCE) {
    let hwnd = state.hwnd;
    state.lbl_recipient = create_child(
        0,
        "STATIC",
        "Recipient Address",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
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
    state.check_return = create_child(
        0,
        "BUTTON",
        "Include return address",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
        hwnd,
        ID_CHECK_RETURN,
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
    state.lbl_font = create_child(
        0,
        "STATIC",
        "Font Size",
        WS_CHILD | WS_VISIBLE | SS_LEFT | SS_NOPREFIX,
        hwnd,
        0,
        hinst,
    );
    state.combo_font = create_child(
        0,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        hwnd,
        ID_COMBO_FONT,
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
    for f in FontSizePreset::ALL {
        let w = to_wide(f.display_name());
        SendMessageW(state.combo_font, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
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
        state.combo_font,
        CB_SETCURSEL,
        state.settings.font_size.to_index(),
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
    set_window_text(state.edit_return, &state.settings.return_address);
    EnableWindow(
        state.edit_return,
        if state.settings.include_return { 1 } else { 0 },
    );

    // Comfortable left/right padding inside edit boxes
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
    state.recreate_fonts();
    state.apply_fonts_to_controls();
}

unsafe fn get_state<'a>(hwnd: HWND) -> Option<&'a mut AppState> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if ptr.is_null() {
        None
    } else {
        Some(&mut *ptr)
    }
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

            let state = Box::new(AppState {
                hwnd,
                dpi,
                settings: load_settings(),
                printer: None,
                probing: false,
                printing: false,
                header_text: "Checking for Zebra USB printer...".to_string(),
                header_dot: DotState::BusyOrWarn,
                footer_text: "Shortcut: Ctrl+Enter or Ctrl+P to print, F5 to refresh printer."
                    .to_string(),
                footer_is_error: false,
                events: Arc::new(Mutex::new(VecDeque::new())),
                lbl_recipient: ptr::null_mut(),
                combo_recent: ptr::null_mut(),
                edit_recipient: ptr::null_mut(),
                check_return: ptr::null_mut(),
                edit_return: ptr::null_mut(),
                lbl_size: ptr::null_mut(),
                combo_size: ptr::null_mut(),
                lbl_orient: ptr::null_mut(),
                combo_orient: ptr::null_mut(),
                lbl_font: ptr::null_mut(),
                combo_font: ptr::null_mut(),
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
                brush_bg: CreateSolidBrush(COL_BG),
                brush_white: CreateSolidBrush(COL_SURFACE),
                app_icon: icon,
            });
            let raw = Box::into_raw(state);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);

            let st = &mut *raw;
            if dpi > 96 {
                let w = st.scale(960);
                let h = st.scale(640);
                SetWindowPos(hwnd, ptr::null_mut(), 0, 0, w, h, SWP_NOZORDER | SWP_NOACTIVATE | 0x0002);
            }
            init_controls(st, hinst);
            st.layout_controls();
            st.update_button_states();
            st.start_probe();
            SetFocus(st.edit_recipient);
            0
        }
        WM_GETMINMAXINFO => {
            if let Some(st) = get_state(hwnd) {
                let mmi = &mut *(lparam as *mut MINMAXINFO);
                mmi.ptMinTrackSize.x = st.scale(780);
                mmi.ptMinTrackSize.y = st.scale(540);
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
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, COL_TEXT);
                return st.brush_bg as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT => {
            if let Some(st) = get_state(hwnd) {
                let hdc = wparam as HDC;
                SetBkColor(hdc, COL_SURFACE);
                SetTextColor(hdc, COL_TEXT);
                return st.brush_white as LRESULT;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DRAWITEM => {
            if let Some(st) = get_state(hwnd) {
                let dis = &*(lparam as *const DRAWITEMSTRUCT);
                st.draw_owner_button(dis);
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
                    (ID_COMBO_SIZE, CBN_SELCHANGE)
                    | (ID_COMBO_ORIENT, CBN_SELCHANGE)
                    | (ID_COMBO_FONT, CBN_SELCHANGE)
                    | (ID_COMBO_ALIGN, CBN_SELCHANGE) => {
                        st.sync_settings_from_controls();
                        save_settings(&st.settings);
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
                        st.start_probe();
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
                    st.start_probe();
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
                        BgEvent::ProbeDone { printer, message } => {
                            st.probing = false;
                            st.header_dot = match &printer {
                                Some(p) if p.is_ready() => DotState::Ready,
                                Some(_) => DotState::BusyOrWarn,
                                None => DotState::Error,
                            };
                            st.printer = printer;
                            st.header_text = message;
                            st.update_button_states();
                            st.invalidate_header();
                            st.invalidate_preview();
                        }
                        BgEvent::PrintDone { ok, message } => {
                            st.printing = false;
                            st.header_dot = match &st.printer {
                                Some(p) if p.is_ready() => DotState::Ready,
                                Some(_) => DotState::BusyOrWarn,
                                None => DotState::Error,
                            };
                            st.set_footer(&message, !ok);
                            st.update_button_states();
                            st.invalidate_header();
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

        let title = to_wide("Zebra Printer Hero");
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            960,
            640,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }

        // Enable rounded window corners on Windows 11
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
