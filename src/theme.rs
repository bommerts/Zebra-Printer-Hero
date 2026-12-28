use std::mem;
use std::ptr;

use crate::win32::*;

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub bg: COLORREF,
    pub header_bg: COLORREF,
    pub mat_bg: COLORREF,
    pub surface: COLORREF,
    pub surface_disabled: COLORREF,
    pub border: COLORREF,
    pub text: COLORREF,
    pub text_disabled: COLORREF,
    pub muted: COLORREF,
    pub accent: COLORREF,
    pub accent_pressed: COLORREF,
    pub accent_disabled: COLORREF,
    pub sec_pressed: COLORREF,
    pub tab_active_bg: COLORREF,
    pub tab_active_text: COLORREF,
    pub label_shadow: COLORREF,
    pub label_border: COLORREF,
    pub green: COLORREF,
    pub amber: COLORREF,
    pub red: COLORREF,
}

impl ThemePalette {
    pub const fn for_mode(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub const fn dark() -> Self {
        Self {
            bg: rgb(24, 26, 31),
            header_bg: rgb(32, 35, 42),
            mat_bg: rgb(17, 19, 24),
            surface: rgb(38, 42, 51),
            surface_disabled: rgb(31, 34, 41),
            border: rgb(58, 64, 77),
            text: rgb(241, 245, 249),
            text_disabled: rgb(113, 122, 138),
            muted: rgb(156, 163, 175),
            accent: rgb(37, 99, 235),
            accent_pressed: rgb(29, 78, 216),
            accent_disabled: rgb(30, 58, 95),
            sec_pressed: rgb(52, 58, 70),
            tab_active_bg: rgb(30, 58, 95),
            tab_active_text: rgb(147, 197, 253),
            label_shadow: rgb(9, 11, 15),
            label_border: rgb(71, 85, 105),
            green: rgb(34, 197, 94),
            amber: rgb(245, 158, 11),
            red: rgb(239, 68, 68),
        }
    }

    pub const fn light() -> Self {
        Self {
            bg: rgb(244, 246, 249),
            header_bg: rgb(255, 255, 255),
            mat_bg: rgb(232, 237, 244),
            surface: rgb(255, 255, 255),
            surface_disabled: rgb(241, 245, 249),
            border: rgb(212, 218, 228),
            text: rgb(17, 24, 39),
            text_disabled: rgb(148, 163, 184),
            muted: rgb(75, 85, 99),
            accent: rgb(29, 78, 216),
            accent_pressed: rgb(30, 64, 175),
            accent_disabled: rgb(147, 197, 253),
            sec_pressed: rgb(229, 231, 235),
            tab_active_bg: rgb(219, 234, 254),
            tab_active_text: rgb(30, 64, 175),
            label_shadow: rgb(203, 213, 225),
            label_border: rgb(180, 190, 205),
            green: rgb(22, 163, 74),
            amber: rgb(217, 119, 6),
            red: rgb(220, 38, 38),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    HeaderSecondary,
    TabActive,
    TabInactive,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    Checkbox,
    ComboBox,
    EditOrList,
}

pub unsafe fn apply_window_dark_mode(hwnd: HWND, dark: bool) {
    let val: BOOL = if dark { 1 } else { 0 };
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &val as *const BOOL as *const std::ffi::c_void,
        mem::size_of::<BOOL>() as DWORD,
    );
}

pub unsafe fn apply_control_theme(ctrl: HWND, kind: ControlKind, dark: bool) {
    if ctrl.is_null() {
        return;
    }
    match (kind, dark) {
        (ControlKind::Checkbox, true) => {
            // Classic checkbox rendering lets WM_CTLCOLORSTATIC draw bright text in dark mode
            let empty = to_wide("");
            SetWindowTheme(ctrl, empty.as_ptr(), empty.as_ptr());
        }
        (ControlKind::Checkbox, false) => {
            SetWindowTheme(ctrl, ptr::null(), ptr::null());
        }
        (ControlKind::ComboBox, true) => {
            let theme = to_wide("DarkMode_CFD");
            SetWindowTheme(ctrl, theme.as_ptr(), ptr::null());
        }
        (ControlKind::ComboBox, false) => {
            SetWindowTheme(ctrl, ptr::null(), ptr::null());
        }
        (ControlKind::EditOrList, true) => {
            let theme = to_wide("DarkMode_Explorer");
            SetWindowTheme(ctrl, theme.as_ptr(), ptr::null());
        }
        (ControlKind::EditOrList, false) => {
            SetWindowTheme(ctrl, ptr::null(), ptr::null());
        }
    }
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
    pal: &ThemePalette,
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
                (pal.accent_disabled, rgb(226, 232, 240))
            } else if pressed {
                (pal.accent_pressed, rgb(255, 255, 255))
            } else {
                (pal.accent, rgb(255, 255, 255))
            };
            (b, b, f, pal.bg, true)
        }
        ButtonVariant::Secondary => {
            if disabled {
                (pal.surface_disabled, pal.border, pal.text_disabled, pal.bg, false)
            } else if pressed {
                (pal.sec_pressed, pal.border, pal.text, pal.bg, false)
            } else {
                (pal.surface, pal.border, pal.text, pal.bg, false)
            }
        }
        ButtonVariant::HeaderSecondary => {
            if disabled {
                (
                    pal.surface_disabled,
                    pal.border,
                    pal.text_disabled,
                    pal.header_bg,
                    false,
                )
            } else if pressed {
                (pal.sec_pressed, pal.border, pal.text, pal.header_bg, false)
            } else {
                (pal.surface, pal.border, pal.text, pal.header_bg, false)
            }
        }
        ButtonVariant::TabActive => (
            pal.tab_active_bg,
            pal.accent,
            pal.tab_active_text,
            pal.header_bg,
            true,
        ),
        ButtonVariant::TabInactive => {
            if pressed {
                (pal.sec_pressed, pal.border, pal.text, pal.header_bg, false)
            } else {
                (pal.header_bg, pal.border, pal.muted, pal.header_bg, false)
            }
        }
    };

    let parent_br = CreateSolidBrush(parent_col);
    FillRect(dis.hDC, &dis.rcItem, parent_br);
    DeleteObject(parent_br);

    let br = CreateSolidBrush(bg);
    let pen_col = if focused && !disabled {
        if variant == ButtonVariant::Primary {
            rgb(255, 255, 255)
        } else {
            pal.accent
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
