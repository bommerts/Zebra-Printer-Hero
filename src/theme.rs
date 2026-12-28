use std::ptr;

use crate::win32::*;

// Shared Zebra Printer Hero light palette
pub const COL_BG: COLORREF = rgb(244, 246, 249);
pub const COL_HEADER_BG: COLORREF = rgb(255, 255, 255);
pub const COL_MAT_BG: COLORREF = rgb(232, 237, 244);
pub const COL_SURFACE: COLORREF = rgb(255, 255, 255);
pub const COL_BORDER: COLORREF = rgb(212, 218, 228);
pub const COL_TEXT: COLORREF = rgb(17, 24, 39);
pub const COL_MUTED: COLORREF = rgb(75, 85, 99);
pub const COL_ACCENT: COLORREF = rgb(29, 78, 216);
pub const COL_ACCENT_PRESSED: COLORREF = rgb(30, 64, 175);
pub const COL_ACCENT_DISABLED: COLORREF = rgb(147, 197, 253);
pub const COL_SEC_PRESSED: COLORREF = rgb(229, 231, 235);
pub const COL_TAB_ACTIVE_BG: COLORREF = rgb(219, 234, 254);
pub const COL_TAB_ACTIVE_TEXT: COLORREF = rgb(30, 64, 175);
pub const COL_GREEN: COLORREF = rgb(22, 163, 74);
pub const COL_AMBER: COLORREF = rgb(217, 119, 6);
pub const COL_RED: COLORREF = rgb(220, 38, 38);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    HeaderSecondary,
    TabActive,
    TabInactive,
}

pub fn scale_dpi(px: i32, dpi: u32) -> i32 {
    ((px as i64 * dpi as i64 + 48) / 96) as i32
}

pub fn create_segoe_font(dpi: u32, size_px: i32, weight: i32) -> HFONT {
    let face = to_wide("Segoe UI");
    unsafe {
        CreateFontW(
            -scale_dpi(size_px, dpi),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            DEFAULT_PITCH,
            face.as_ptr(),
        )
    }
}

pub fn get_window_text(hwnd: HWND) -> String {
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

pub fn set_window_text(hwnd: HWND, text: &str) {
    let win_text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let wide = to_wide(&win_text);
    unsafe {
        SetWindowTextW(hwnd, wide.as_ptr());
    }
}

pub fn is_edit_control(hwnd: HWND) -> bool {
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

pub unsafe fn create_child(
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

pub unsafe fn draw_styled_button(
    dis: &DRAWITEMSTRUCT,
    variant: ButtonVariant,
    dpi: u32,
    font_ui: HFONT,
    font_bold: HFONT,
) {
    let disabled = (dis.itemState & ODS_DISABLED) != 0;
    let pressed = (dis.itemState & ODS_SELECTED) != 0;
    let focused = (dis.itemState & ODS_FOCUS) != 0;

    let (bg, border, fg, parent_col, use_bold) = match variant {
        ButtonVariant::Primary => {
            let (b, f) = if disabled {
                (COL_ACCENT_DISABLED, rgb(255, 255, 255))
            } else if pressed {
                (COL_ACCENT_PRESSED, rgb(255, 255, 255))
            } else {
                (COL_ACCENT, rgb(255, 255, 255))
            };
            (b, b, f, COL_BG, true)
        }
        ButtonVariant::Secondary => {
            if disabled {
                (rgb(241, 245, 249), COL_BORDER, rgb(148, 163, 184), COL_BG, false)
            } else if pressed {
                (COL_SEC_PRESSED, rgb(148, 163, 184), COL_TEXT, COL_BG, false)
            } else {
                (COL_SURFACE, COL_BORDER, COL_TEXT, COL_BG, false)
            }
        }
        ButtonVariant::HeaderSecondary => {
            if disabled {
                (
                    rgb(241, 245, 249),
                    COL_BORDER,
                    rgb(148, 163, 184),
                    COL_HEADER_BG,
                    false,
                )
            } else if pressed {
                (
                    COL_SEC_PRESSED,
                    rgb(148, 163, 184),
                    COL_TEXT,
                    COL_HEADER_BG,
                    false,
                )
            } else {
                (COL_SURFACE, COL_BORDER, COL_TEXT, COL_HEADER_BG, false)
            }
        }
        ButtonVariant::TabActive => (
            COL_TAB_ACTIVE_BG,
            COL_ACCENT,
            COL_TAB_ACTIVE_TEXT,
            COL_HEADER_BG,
            true,
        ),
        ButtonVariant::TabInactive => {
            if pressed {
                (COL_SEC_PRESSED, COL_BORDER, COL_TEXT, COL_HEADER_BG, false)
            } else {
                (COL_HEADER_BG, COL_BORDER, COL_MUTED, COL_HEADER_BG, false)
            }
        }
    };

    let parent_br = CreateSolidBrush(parent_col);
    FillRect(dis.hDC, &dis.rcItem, parent_br);
    DeleteObject(parent_br);

    let br = CreateSolidBrush(bg);
    let pen_col = if focused && !disabled {
        if variant == ButtonVariant::Primary {
            rgb(15, 23, 42)
        } else {
            COL_ACCENT
        }
    } else {
        border
    };
    let pen_w = if focused && !disabled { 2 } else { 1 };
    let pen = CreatePen(PS_SOLID, pen_w, pen_col);
    let old_br = SelectObject(dis.hDC, br);
    let old_pen = SelectObject(dis.hDC, pen);
    let r = scale_dpi(7, dpi);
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
    let old_f = SelectObject(dis.hDC, if use_bold { font_bold } else { font_ui });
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
