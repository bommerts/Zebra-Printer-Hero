#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::mem;
#[cfg(windows)]
use std::ptr;

#[cfg(target_os = "linux")]
use crate::linux_gtk::*;
#[cfg(windows)]
use crate::win32::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelSizePreset {
    AutoDetected,
    Size4x6,
    Size4x2,
    Size3x2,
    Size225x125,
    Size2x1,
}

impl LabelSizePreset {
    pub const ALL: [LabelSizePreset; 6] = [
        LabelSizePreset::AutoDetected,
        LabelSizePreset::Size4x6,
        LabelSizePreset::Size4x2,
        LabelSizePreset::Size3x2,
        LabelSizePreset::Size225x125,
        LabelSizePreset::Size2x1,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::AutoDetected => "Auto (Printer Detected)",
            Self::Size4x6 => "4\" x 6\" Shipping",
            Self::Size4x2 => "4\" x 2\" Address",
            Self::Size3x2 => "3\" x 2\" Address",
            Self::Size225x125 => "2.25\" x 1.25\" Small",
            Self::Size2x1 => "2\" x 1\" Mini",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::AutoDetected)
    }

    pub fn to_index(self) -> usize {
        Self::ALL.iter().position(|&x| x == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Landscape,
    Portrait,
}

impl Orientation {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Portrait,
            _ => Self::Landscape,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            Self::Landscape => 0,
            Self::Portrait => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontFamily {
    ZebraBuiltin,
    Arial,
    SegoeUI,
    Calibri,
    Georgia,
    TimesNewRoman,
    Verdana,
    Consolas,
    Impact,
}

impl FontFamily {
    pub const ALL: [FontFamily; 9] = [
        FontFamily::ZebraBuiltin,
        FontFamily::Arial,
        FontFamily::SegoeUI,
        FontFamily::Calibri,
        FontFamily::Georgia,
        FontFamily::TimesNewRoman,
        FontFamily::Verdana,
        FontFamily::Consolas,
        FontFamily::Impact,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ZebraBuiltin => "Zebra Built-in (Font 0)",
            Self::Arial => "Arial",
            Self::SegoeUI => "Segoe UI",
            Self::Calibri => "Calibri",
            Self::Georgia => "Georgia",
            Self::TimesNewRoman => "Times New Roman",
            Self::Verdana => "Verdana",
            Self::Consolas => "Consolas",
            Self::Impact => "Impact",
        }
    }

    pub fn win32_face_name(self) -> &'static str {
        match self {
            Self::ZebraBuiltin => "Arial Narrow",
            Self::Arial => "Arial",
            Self::SegoeUI => "Segoe UI",
            Self::Calibri => "Calibri",
            Self::Georgia => "Georgia",
            Self::TimesNewRoman => "Times New Roman",
            Self::Verdana => "Verdana",
            Self::Consolas => "Consolas",
            Self::Impact => "Impact",
        }
    }

    pub fn is_native_zpl(self) -> bool {
        matches!(self, Self::ZebraBuiltin)
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::ZebraBuiltin)
    }

    pub fn to_index(self) -> usize {
        Self::ALL.iter().position(|&x| x == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontSizePreset {
    AutoFit,
    Small,
    Medium,
    Large,
}

impl FontSizePreset {
    pub const ALL: [FontSizePreset; 4] = [
        FontSizePreset::AutoFit,
        FontSizePreset::Small,
        FontSizePreset::Medium,
        FontSizePreset::Large,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::AutoFit => "Auto-Fit",
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::AutoFit)
    }

    pub fn to_index(self) -> usize {
        Self::ALL.iter().position(|&x| x == self).unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    LeftBlock,
    Center,
}

impl Alignment {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Center,
            _ => Self::LeftBlock,
        }
    }

    pub fn to_index(self) -> usize {
        match self {
            Self::LeftBlock => 0,
            Self::Center => 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LabelRequest {
    pub recipient: String,
    pub include_return: bool,
    pub return_address: String,
    pub size_preset: LabelSizePreset,
    pub orientation: Orientation,
    pub font_family: FontFamily,
    pub font_bold: bool,
    pub font_italic: bool,
    pub font_size: FontSizePreset,
    pub alignment: Alignment,
    pub copies: u32,
    pub dpi: u32,
    pub printhead_width_dots: u32,
    pub detected_length_dots: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionedLine {
    pub vx: i32,
    pub vy: i32,
    pub font_h: i32,
    pub font_w: i32,
    pub est_width: i32,
    pub text: String,
    pub is_return: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DividerLine {
    pub vx: i32,
    pub vy: i32,
    pub length: i32,
    pub thickness: i32,
}

#[derive(Clone, Debug)]
pub struct LabelLayout {
    pub dpi: u32,
    pub media_w: i32,
    pub x_offset: i32,
    pub orientation: Orientation,
    pub font_family: FontFamily,
    pub font_bold: bool,
    pub font_italic: bool,
    pub visual_w: i32,
    pub visual_h: i32,
    pub lines: Vec<PositionedLine>,
    pub divider: Option<DividerLine>,
}

/// Normalizes pasted text into clean lines suitable for label printing.
pub fn normalize_lines(input: &str) -> Vec<String> {
    input
        .lines()
        .map(sanitize_for_zpl_display)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn sanitize_for_zpl_display(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\u{2018}' | '\u{2019}' | '\u{2032}' => out.push('\''),
            '\u{201C}' | '\u{201D}' | '\u{2033}' => out.push('"'),
            '\u{2013}' | '\u{2014}' | '\u{2212}' => out.push('-'),
            '\u{00A0}' | '\t' => out.push(' '),
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}

/// Escapes ZPL control characters using `^FH\` hexadecimal escaping (for native Font 0).
pub fn escape_zpl_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\5C"),
            '^' => out.push_str("\\5E"),
            '~' => out.push_str("\\7E"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => {}
        }
    }
    out
}

/// Estimates proportional Font 0 rendered width in dots for a line.
fn estimate_zpl0_line_width(text: &str, font_w: i32) -> i32 {
    let mut units = 0.0f32;
    for ch in text.chars() {
        let u = match ch {
            'i' | 'l' | 'I' | '!' | '.' | ',' | ':' | ';' | '\'' | '|' => 0.28,
            ' ' | '-' | '(' | ')' | '/' => 0.34,
            'f' | 'j' | 'r' | 't' => 0.38,
            'W' | 'M' | 'm' | 'w' => 0.72,
            'A'..='Z' | '0'..='9' | '#' | '&' | '@' => 0.56,
            _ => 0.49,
        };
        units += u;
    }
    (units * font_w as f32).ceil() as i32
}

struct TextMeasurer {
    #[cfg(windows)]
    hdc: HDC,
    #[cfg(target_os = "linux")]
    surface: *mut std::ffi::c_void,
    #[cfg(target_os = "linux")]
    cr: *mut std::ffi::c_void,
}

impl TextMeasurer {
    fn new(needed: bool) -> Option<Self> {
        if !needed {
            return None;
        }
        #[cfg(windows)]
        unsafe {
            let screen = GetDC(ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(ptr::null_mut(), screen);
            if dc.is_null() {
                None
            } else {
                Some(Self { hdc: dc })
            }
        }
        #[cfg(target_os = "linux")]
        unsafe {
            let surface = cairo_image_surface_create(CAIRO_FORMAT_A8, 8, 8);
            if surface.is_null() {
                return None;
            }
            let cr = cairo_create(surface);
            if cr.is_null() {
                cairo_surface_destroy(surface);
                return None;
            }
            Some(Self { surface, cr })
        }
    }

    fn measure(&self, text: &str, family: FontFamily, font_h: i32, bold: bool, italic: bool) -> i32 {
        if text.is_empty() {
            return 0;
        }
        #[cfg(windows)]
        unsafe {
            let face = to_wide(family.win32_face_name());
            let hfont = CreateFontW(
                -font_h,
                0,
                0,
                0,
                if bold { FW_BOLD } else { FW_NORMAL },
                if italic { 1 } else { 0 },
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                DEFAULT_PITCH,
                face.as_ptr(),
            );
            let old = SelectObject(self.hdc, hfont);
            let wide: Vec<u16> = text.encode_utf16().collect();
            let mut sz = SIZE::default();
            GetTextExtentPoint32W(self.hdc, wide.as_ptr(), wide.len() as i32, &mut sz);
            SelectObject(self.hdc, old);
            DeleteObject(hfont);
            sz.cx.max(0)
        }
        #[cfg(target_os = "linux")]
        unsafe {
            let layout = pango_cairo_create_layout(self.cr);
            let fstr = cstr(&pango_font_string(family.win32_face_name(), bold, italic));
            let desc = pango_font_description_from_string(fstr.as_ptr());
            pango_font_description_set_absolute_size(desc, (font_h as f64) * (PANGO_SCALE as f64));
            pango_layout_set_font_description(layout, desc);
            let ctext = cstr(text);
            pango_layout_set_text(layout, ctext.as_ptr(), -1);
            let mut w = 0;
            let mut h = 0;
            pango_layout_get_pixel_size(layout, &mut w, &mut h);
            pango_font_description_free(desc);
            g_object_unref(layout);
            w.max(0)
        }
    }
}

impl Drop for TextMeasurer {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            if !self.hdc.is_null() {
                DeleteDC(self.hdc);
            }
        }
        #[cfg(target_os = "linux")]
        unsafe {
            if !self.cr.is_null() {
                cairo_destroy(self.cr);
            }
            if !self.surface.is_null() {
                cairo_surface_destroy(self.surface);
            }
        }
    }
}

fn measure_line_width(
    measurer: Option<&TextMeasurer>,
    text: &str,
    family: FontFamily,
    font_h: i32,
    font_w: i32,
    bold: bool,
    italic: bool,
) -> i32 {
    if family.is_native_zpl() {
        estimate_zpl0_line_width(text, font_w)
    } else if let Some(m) = measurer {
        m.measure(text, family, font_h, bold, italic)
    } else {
        estimate_zpl0_line_width(text, font_h)
    }
}

pub fn resolve_media_dots(req: &LabelRequest) -> (i32, i32) {
    let dpi = req.dpi.max(150) as f32;
    let head_w = req.printhead_width_dots.max(400) as i32;
    match req.size_preset {
        LabelSizePreset::AutoDetected => {
            let media_w = head_w.min((4.0 * dpi).round() as i32);
            let raw_h = req.detected_length_dots.max(200) as i32;
            let gap_trim = (0.14 * dpi).round() as i32;
            let media_h = if raw_h > (2.0 * dpi) as i32 {
                (raw_h - gap_trim).max((1.0 * dpi) as i32)
            } else {
                raw_h
            };
            (media_w, media_h)
        }
        LabelSizePreset::Size4x6 => ((4.0 * dpi).round() as i32, (6.0 * dpi).round() as i32),
        LabelSizePreset::Size4x2 => ((4.0 * dpi).round() as i32, (2.0 * dpi).round() as i32),
        LabelSizePreset::Size3x2 => ((3.0 * dpi).round() as i32, (2.0 * dpi).round() as i32),
        LabelSizePreset::Size225x125 => ((2.25 * dpi).round() as i32, (1.25 * dpi).round() as i32),
        LabelSizePreset::Size2x1 => ((2.0 * dpi).round() as i32, (1.0 * dpi).round() as i32),
    }
}

pub fn build_layout(req: &LabelRequest) -> LabelLayout {
    let dpi = req.dpi.max(150);
    let printhead_w = req.printhead_width_dots.max(400) as i32;
    let (raw_w, media_h) = resolve_media_dots(req);
    let media_w = raw_w.min(printhead_w);
    let x_offset = ((printhead_w - media_w) / 2).max(0);

    let (visual_w, visual_h) = match req.orientation {
        Orientation::Landscape => (media_h, media_w),
        Orientation::Portrait => (media_w, media_h),
    };

    let recip_lines = normalize_lines(&req.recipient);
    let return_lines = if req.include_return {
        normalize_lines(&req.return_address)
    } else {
        Vec::new()
    };

    let margin_x = ((visual_w as f32) * 0.065).round().clamp(24.0, 72.0) as i32;
    let margin_y = ((visual_h as f32) * 0.065).round().clamp(24.0, 64.0) as i32;
    let usable_w = (visual_w - 2 * margin_x).max(60);

    // Create a temporary text measurement context for exact TrueType text widths
    let measurer = TextMeasurer::new(!req.font_family.is_native_zpl());
    let measure_ref = measurer.as_ref();

    let mut lines = Vec::new();
    let mut divider = None;
    let mut body_top = margin_y;

    // Layout optional return address in top-left corner
    if !return_lines.is_empty() {
        let max_ret_h = ((visual_h as f32) * 0.28).round() as i32;
        let base_ret_h = ((visual_h as f32) * 0.048).round().clamp(22.0, 42.0) as i32;
        let mut ret_h = base_ret_h;
        let ret_count = return_lines.len() as i32;
        while ret_h > 18 {
            let pitch = ((ret_h as f32) * 1.24).round() as i32;
            let total_h = ret_h + (ret_count - 1) * pitch;
            let ret_w = ((ret_h as f32) * 0.88).round() as i32;
            let widest = return_lines
                .iter()
                .map(|l| {
                    measure_line_width(
                        measure_ref,
                        l,
                        req.font_family,
                        ret_h,
                        ret_w,
                        req.font_bold,
                        req.font_italic,
                    )
                })
                .max()
                .unwrap_or(0);
            if total_h <= max_ret_h && widest <= (usable_w * 7 / 10).max(usable_w - 40) {
                break;
            }
            ret_h -= 2;
        }
        let ret_w = ((ret_h as f32) * 0.88).round() as i32;
        let pitch = ((ret_h as f32) * 1.24).round() as i32;
        let mut y = margin_y;
        for line in &return_lines {
            let est_width = measure_line_width(
                measure_ref,
                line,
                req.font_family,
                ret_h,
                ret_w,
                req.font_bold,
                req.font_italic,
            );
            lines.push(PositionedLine {
                vx: margin_x,
                vy: y,
                font_h: ret_h,
                font_w: ret_w,
                est_width,
                text: line.clone(),
                is_return: true,
            });
            y += pitch;
        }

        let div_y = y + (ret_h / 4).max(8);
        let div_thick = (dpi / 75).clamp(2, 4) as i32;
        divider = Some(DividerLine {
            vx: margin_x,
            vy: div_y,
            length: usable_w,
            thickness: div_thick,
        });
        body_top = div_y + div_thick + (margin_y / 2).max(16);
    }

    // Layout main recipient address block
    if !recip_lines.is_empty() {
        let avail_h = (visual_h - margin_y - body_top).max(40);
        let n = recip_lines.len() as i32;

        let target_max_h = match req.font_size {
            FontSizePreset::AutoFit => ((visual_h as f32) * 0.135).round().clamp(36.0, 118.0) as i32,
            FontSizePreset::Small => ((visual_h as f32) * 0.075).round().clamp(26.0, 62.0) as i32,
            FontSizePreset::Medium => ((visual_h as f32) * 0.105).round().clamp(34.0, 88.0) as i32,
            FontSizePreset::Large => ((visual_h as f32) * 0.145).round().clamp(44.0, 126.0) as i32,
        };

        let mut font_h = target_max_h;
        while font_h > 20 {
            let font_w = ((font_h as f32) * 0.88).round() as i32;
            let pitch = ((font_h as f32) * 1.32).round() as i32;
            let block_h = font_h + (n - 1) * pitch;
            let max_line_w = recip_lines
                .iter()
                .map(|l| {
                    measure_line_width(
                        measure_ref,
                        l,
                        req.font_family,
                        font_h,
                        font_w,
                        req.font_bold,
                        req.font_italic,
                    )
                })
                .max()
                .unwrap_or(0);
            if block_h <= avail_h && max_line_w <= usable_w {
                break;
            }
            font_h -= 2;
        }

        let font_w = ((font_h as f32) * 0.88).round() as i32;
        let pitch = ((font_h as f32) * 1.32).round() as i32;
        let block_h = font_h + (n - 1) * pitch;
        let start_y = body_top + ((avail_h - block_h) / 2).max(0);

        let block_w = recip_lines
            .iter()
            .map(|l| {
                measure_line_width(
                    measure_ref,
                    l,
                    req.font_family,
                    font_h,
                    font_w,
                    req.font_bold,
                    req.font_italic,
                )
            })
            .max()
            .unwrap_or(0)
            .min(usable_w);
        let left_block_x = margin_x + ((usable_w - block_w) / 2).max(0);

        for (i, line) in recip_lines.iter().enumerate() {
            let est_width = measure_line_width(
                measure_ref,
                line,
                req.font_family,
                font_h,
                font_w,
                req.font_bold,
                req.font_italic,
            );
            let vx = match req.alignment {
                Alignment::LeftBlock => left_block_x,
                Alignment::Center => margin_x + ((usable_w - est_width.min(usable_w)) / 2).max(0),
            };
            let vy = start_y + (i as i32) * pitch;
            lines.push(PositionedLine {
                vx,
                vy,
                font_h,
                font_w,
                est_width,
                text: line.clone(),
                is_return: false,
            });
        }
    }

    drop(measurer);

    LabelLayout {
        dpi,
        media_w,
        x_offset,
        orientation: req.orientation,
        font_family: req.font_family,
        font_bold: req.font_bold,
        font_italic: req.font_italic,
        visual_w,
        visual_h,
        lines,
        divider,
    }
}

pub fn render_zpl(layout: &LabelLayout, copies: u32) -> String {
    if layout.font_family.is_native_zpl() {
        render_native_zpl(layout, copies)
    } else {
        render_bitmap_zpl(layout, copies)
    }
}

fn render_native_zpl(layout: &LabelLayout, copies: u32) -> String {
    let copies = copies.clamp(1, 99);
    let mut zpl = String::with_capacity(512);
    zpl.push_str("^XA\r\n");
    zpl.push_str("^PON\r\n");
    zpl.push_str("^LH0,0\r\n");

    if let Some(div) = &layout.divider {
        match layout.orientation {
            Orientation::Portrait => {
                let px = (layout.x_offset + div.vx).max(0);
                let py = div.vy.max(0);
                zpl.push_str(&format!(
                    "^FO{px},{py}^GB{},{},{}^FS\r\n",
                    div.length, div.thickness, div.thickness
                ));
            }
            Orientation::Landscape => {
                let px = (layout.x_offset + layout.media_w - (div.vy + div.thickness)).max(0);
                let py = div.vx.max(0);
                zpl.push_str(&format!(
                    "^FO{px},{py}^GB{},{},{}^FS\r\n",
                    div.thickness, div.length, div.thickness
                ));
            }
        }
    }

    for line in &layout.lines {
        let escaped = escape_zpl_field(&line.text);
        match layout.orientation {
            Orientation::Portrait => {
                let px = (layout.x_offset + line.vx).max(0);
                let py = line.vy.max(0);
                zpl.push_str(&format!(
                    "^FO{px},{py}^A0N,{},{}^FH\\^FD{escaped}^FS\r\n",
                    line.font_h, line.font_w
                ));
            }
            Orientation::Landscape => {
                let px = (layout.x_offset + layout.media_w - (line.vy + line.font_h)).max(0);
                let py = line.vx.max(0);
                zpl.push_str(&format!(
                    "^FO{px},{py}^A0R,{},{}^FH\\^FD{escaped}^FS\r\n",
                    line.font_h, line.font_w
                ));
            }
        }
    }

    zpl.push_str(&format!("^PQ{copies}\r\n"));
    zpl.push_str("^XZ\r\n");
    zpl
}

/// Renders Windows TrueType fonts at exact printer DPI and encodes as compressed ZPL `^GFA`.
fn render_bitmap_zpl(layout: &LabelLayout, copies: u32) -> String {
    let copies = copies.clamp(1, 99);
    let vw = layout.visual_w.max(1);
    let vh = layout.visual_h.max(1);

    let visual_bits = render_layout_monochrome(layout, vw, vh);
    let (grid_w, grid_h, grid) = match layout.orientation {
        Orientation::Portrait => (vw as usize, vh as usize, visual_bits),
        Orientation::Landscape => rotate_90_cw(&visual_bits, vw as usize, vh as usize),
    };

    // Find tight bounding box of inked pixels
    let mut min_x = grid_w;
    let mut max_x = 0usize;
    let mut min_y = grid_h;
    let mut max_y = 0usize;
    for y in 0..grid_h {
        let row = &grid[y * grid_w..(y + 1) * grid_w];
        for (x, &dot) in row.iter().enumerate() {
            if dot != 0 {
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }

    let mut zpl = String::with_capacity(2048);
    zpl.push_str("^XA\r\n");
    zpl.push_str("^PON\r\n");
    zpl.push_str("^LH0,0\r\n");

    if min_x <= max_x && min_y <= max_y {
        let crop_w = max_x - min_x + 1;
        let crop_h = max_y - min_y + 1;
        let bytes_per_row = crop_w.div_ceil(8);
        let total_bytes = bytes_per_row * crop_h;

        let mut packed = vec![0u8; total_bytes];
        for y in 0..crop_h {
            let src_row = &grid[(min_y + y) * grid_w..(min_y + y + 1) * grid_w];
            let dst_row = &mut packed[y * bytes_per_row..(y + 1) * bytes_per_row];
            for x in 0..crop_w {
                if src_row[min_x + x] != 0 {
                    dst_row[x / 8] |= 1 << (7 - (x % 8));
                }
            }
        }

        let compressed = compress_zpl_gfa(&packed, bytes_per_row, crop_h);
        let px = layout.x_offset + min_x as i32;
        let py = min_y as i32;
        zpl.push_str(&format!(
            "^FO{px},{py}^GFA,{total_bytes},{total_bytes},{bytes_per_row},{compressed}^FS\r\n"
        ));
    }

    zpl.push_str(&format!("^PQ{copies}\r\n"));
    zpl.push_str("^XZ\r\n");
    zpl
}

#[cfg(windows)]
pub fn render_layout_monochrome(layout: &LabelLayout, vw: i32, vh: i32) -> Vec<u8> {
    let mut out = vec![0u8; (vw * vh) as usize];
    unsafe {
        let screen = GetDC(ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: mem::size_of::<BITMAPINFOHEADER>() as DWORD,
                biWidth: vw,
                biHeight: -vh, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0],
        };
        let mut bits_ptr: *mut c_void = ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, ptr::null_mut(), 0);
        if !bmp.is_null() && !bits_ptr.is_null() {
            let old_bmp = SelectObject(dc, bmp);

            // Fill pure white background
            let white_br = CreateSolidBrush(rgb(255, 255, 255));
            let full = RECT {
                left: 0,
                top: 0,
                right: vw,
                bottom: vh,
            };
            FillRect(dc, &full, white_br);
            DeleteObject(white_br);

            // Draw divider rule if present
            if let Some(div) = &layout.divider {
                let black_br = CreateSolidBrush(rgb(0, 0, 0));
                let r = RECT {
                    left: div.vx,
                    top: div.vy,
                    right: div.vx + div.length,
                    bottom: div.vy + div.thickness,
                };
                FillRect(dc, &r, black_br);
                DeleteObject(black_br);
            }

            // Draw each line in pure black using the selected TrueType font
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, rgb(0, 0, 0));
            let face = to_wide(layout.font_family.win32_face_name());
            for line in &layout.lines {
                let hfont = CreateFontW(
                    -line.font_h,
                    0,
                    0,
                    0,
                    if layout.font_bold { FW_BOLD } else { FW_NORMAL },
                    if layout.font_italic { 1 } else { 0 },
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    ANTIALIASED_QUALITY,
                    DEFAULT_PITCH,
                    face.as_ptr(),
                );
                let old_f = SelectObject(dc, hfont);
                let wide: Vec<u16> = line.text.encode_utf16().collect();
                TextOutW(dc, line.vx, line.vy, wide.as_ptr(), wide.len() as i32);
                SelectObject(dc, old_f);
                DeleteObject(hfont);
            }

            let pixels = std::slice::from_raw_parts(bits_ptr as *const u32, (vw * vh) as usize);
            for (i, &px) in pixels.iter().enumerate() {
                // DIB 32-bit is 0x00RRGGBB; threshold antialiased grayscale at 165 for crisp thermal strokes
                let r = (px >> 16) & 0xFF;
                let g = (px >> 8) & 0xFF;
                let b = px & 0xFF;
                let luma = (r * 30 + g * 59 + b * 11) / 100;
                if luma < 165 {
                    out[i] = 1;
                }
            }

            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(ptr::null_mut(), screen);
    }
    out
}

#[cfg(target_os = "linux")]
pub fn render_layout_monochrome(layout: &LabelLayout, vw: i32, vh: i32) -> Vec<u8> {
    let mut out = vec![0u8; (vw * vh) as usize];
    unsafe {
        let surface = cairo_image_surface_create(CAIRO_FORMAT_A8, vw, vh);
        if surface.is_null() {
            return out;
        }
        let cr = cairo_create(surface);
        if cr.is_null() {
            cairo_surface_destroy(surface);
            return out;
        }

        cairo_set_source_rgba(cr, 0.0, 0.0, 0.0, 1.0);

        if let Some(div) = &layout.divider {
            cairo_rectangle(
                cr,
                div.vx as f64,
                div.vy as f64,
                div.length as f64,
                div.thickness as f64,
            );
            cairo_fill(cr);
        }

        let pango_layout = pango_cairo_create_layout(cr);
        let bold = layout.font_family.is_native_zpl() || layout.font_bold;
        let italic = !layout.font_family.is_native_zpl() && layout.font_italic;
        let family_str = pango_font_string(layout.font_family.win32_face_name(), bold, italic);
        let c_family = cstr(&family_str);

        for line in &layout.lines {
            let desc = pango_font_description_from_string(c_family.as_ptr());
            pango_font_description_set_absolute_size(
                desc,
                (line.font_h as f64) * (PANGO_SCALE as f64),
            );
            pango_layout_set_font_description(pango_layout, desc);
            let ctext = cstr(&line.text);
            pango_layout_set_text(pango_layout, ctext.as_ptr(), -1);
            cairo_move_to(cr, line.vx as f64, line.vy as f64);
            pango_cairo_show_layout(cr, pango_layout);
            pango_font_description_free(desc);
        }

        cairo_surface_flush(surface);
        let data = cairo_image_surface_get_data(surface);
        let stride = cairo_image_surface_get_stride(surface) as usize;
        if !data.is_null() && stride >= vw as usize {
            let slice = std::slice::from_raw_parts(data, stride * vh as usize);
            for y in 0..vh as usize {
                let row = &slice[y * stride..y * stride + vw as usize];
                let dst = &mut out[y * vw as usize..(y + 1) * vw as usize];
                for x in 0..vw as usize {
                    if row[x] >= 90 {
                        dst[x] = 1;
                    }
                }
            }
        }

        g_object_unref(pango_layout);
        cairo_destroy(cr);
        cairo_surface_destroy(surface);
    }
    out
}

/// Rotates a visual bitmap (vw x vh) 90 degrees clockwise to match Zebra `^A0R` landscape orientation.
pub fn rotate_90_cw(src: &[u8], vw: usize, vh: usize) -> (usize, usize, Vec<u8>) {
    let dst_w = vh;
    let dst_h = vw;
    let mut dst = vec![0u8; dst_w * dst_h];
    for vy in 0..vh {
        let src_row = vy * vw;
        let px = vh - 1 - vy;
        for vx in 0..vw {
            let v = src[src_row + vx];
            if v != 0 {
                let py = vx;
                dst[py * dst_w + px] = 1;
            }
        }
    }
    (dst_w, dst_h, dst)
}

/// Compresses packed 1-bit rows into ZPL II ASCII Hex RLE (`G`-`Y`, `g`-`z`, `:`, `,`, `!`).
pub fn compress_zpl_gfa(packed: &[u8], bytes_per_row: usize, rows: usize) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(packed.len());
    let mut prev_hex = String::new();
    let mut cur_hex = String::with_capacity(bytes_per_row * 2);

    for r in 0..rows {
        cur_hex.clear();
        let row = &packed[r * bytes_per_row..(r + 1) * bytes_per_row];
        for &b in row {
            cur_hex.push(HEX[(b >> 4) as usize] as char);
            cur_hex.push(HEX[(b & 0x0F) as usize] as char);
        }

        if r > 0 && cur_hex == prev_hex {
            out.push(':');
            continue;
        }

        // Trim trailing all-zero or all-one nibbles using ZPL row fill markers
        let bytes = cur_hex.as_bytes();
        let mut end = bytes.len();
        let mut trailer = None;
        if end > 0 && bytes[end - 1] == b'0' {
            while end > 0 && bytes[end - 1] == b'0' {
                end -= 1;
            }
            if end < bytes.len() {
                trailer = Some(',');
            }
        } else if end > 0 && bytes[end - 1] == b'F' {
            while end > 0 && bytes[end - 1] == b'F' {
                end -= 1;
            }
            if end < bytes.len() {
                trailer = Some('!');
            }
        }

        let mut i = 0;
        while i < end {
            let ch = bytes[i];
            let mut run = 1usize;
            while i + run < end && bytes[i + run] == ch {
                run += 1;
            }
            push_zpl_run(&mut out, ch as char, run);
            i += run;
        }
        if let Some(t) = trailer {
            out.push(t);
        }

        prev_hex.clear();
        prev_hex.push_str(&cur_hex);
    }

    out
}

fn push_zpl_run(out: &mut String, hex_char: char, mut count: usize) {
    if count == 1 {
        out.push(hex_char);
        return;
    }
    if count == 2 {
        out.push(hex_char);
        out.push(hex_char);
        return;
    }
    while count >= 400 {
        out.push('z');
        out.push(hex_char);
        count -= 400;
    }
    if count >= 20 {
        let mult20 = count / 20; // 1..=19 => 'g'..'y'
        out.push((b'g' + (mult20 as u8 - 1)) as char);
        count %= 20;
        if count == 0 {
            out.push(hex_char);
            return;
        }
    }
    if count >= 2 {
        // 2..=19 => 'H'..'Y' ('G'=1, 'H'=2, ..., 'Y'=19)
        out.push((b'G' + (count as u8 - 1)) as char);
        out.push(hex_char);
    } else if count == 1 {
        out.push(hex_char);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_req() -> LabelRequest {
        LabelRequest {
            recipient: "Eric Guckian\n6412 Bolton Rd\nAlpena, MI 49707".to_string(),
            include_return: false,
            return_address: String::new(),
            size_preset: LabelSizePreset::Size4x6,
            orientation: Orientation::Landscape,
            font_family: FontFamily::ZebraBuiltin,
            font_bold: true,
            font_italic: false,
            font_size: FontSizePreset::AutoFit,
            alignment: Alignment::LeftBlock,
            copies: 1,
            dpi: 203,
            printhead_width_dots: 832,
            detected_length_dots: 1252,
        }
    }

    #[test]
    fn landscape_lines_descend_in_printer_x() {
        let layout = build_layout(&sample_req());
        assert_eq!(layout.lines.len(), 3);
        let zpl = render_zpl(&layout, 1);
        assert!(zpl.starts_with("^XA\r\n"));
        assert!(zpl.contains("^A0R,"));
        assert!(zpl.contains("Eric Guckian"));
        assert!(zpl.contains("Alpena, MI 49707"));
        assert!(zpl.ends_with("^PQ1\r\n^XZ\r\n"));

        let xs: Vec<i32> = zpl
            .lines()
            .filter_map(|l| l.strip_prefix("^FO"))
            .filter_map(|rest| rest.split(',').next())
            .filter_map(|n| n.parse::<i32>().ok())
            .collect();
        assert_eq!(xs.len(), 3);
        assert!(xs[0] > xs[1] && xs[1] > xs[2], "xs = {xs:?}");
    }

    #[test]
    fn escapes_zpl_special_chars() {
        assert_eq!(escape_zpl_field("A^B~C\\D"), "A\\5EB\\7EC\\5CD");
    }

    #[test]
    fn return_address_adds_divider_and_stays_above_body() {
        let mut req = sample_req();
        req.include_return = true;
        req.return_address = "Joe Farrell\n123 Main St\nDetroit, MI 48201".to_string();
        let layout = build_layout(&req);
        let div = layout.divider.as_ref().expect("divider expected");
        let ret_bottom = layout
            .lines
            .iter()
            .filter(|l| l.is_return)
            .map(|l| l.vy + l.font_h)
            .max()
            .unwrap();
        let body_top = layout
            .lines
            .iter()
            .filter(|l| !l.is_return)
            .map(|l| l.vy)
            .min()
            .unwrap();
        assert!(ret_bottom < div.vy);
        assert!(div.vy < body_top);
    }

    #[test]
    fn portrait_mode_uses_a0n() {
        let mut req = sample_req();
        req.orientation = Orientation::Portrait;
        let layout = build_layout(&req);
        let zpl = render_zpl(&layout, 2);
        assert!(zpl.contains("^A0N,"));
        assert!(zpl.contains("^PQ2"));
    }

    #[test]
    fn windows_truetype_font_produces_valid_gfa_zpl() {
        let mut req = sample_req();
        req.font_family = FontFamily::Georgia;
        req.font_bold = true;
        req.font_italic = true;
        let layout = build_layout(&req);
        let zpl = render_zpl(&layout, 1);
        assert!(zpl.starts_with("^XA\r\n"));
        assert!(zpl.contains("^GFA,"));
        assert!(zpl.ends_with("^PQ1\r\n^XZ\r\n"));
    }

    #[test]
    fn rotate_90_cw_maps_top_left_to_top_right_x() {
        // 3 wide x 2 tall: pixel at (vx=0, vy=0) -> (px=1, py=0), (vx=2, vy=0) -> (px=1, py=2)
        let mut src = vec![0u8; 3 * 2];
        src[0] = 1; // (0, 0)
        src[2] = 1; // (2, 0)
        let (dw, dh, dst) = rotate_90_cw(&src, 3, 2);
        assert_eq!((dw, dh), (2, 3));
        assert_eq!(dst[0 * 2 + 1], 1);
        assert_eq!(dst[2 * 2 + 1], 1);
        assert_eq!(dst.iter().filter(|&&b| b != 0).count(), 2);
    }

    #[test]
    fn zpl_gfa_compression_round_trips_exactly() {
        let bytes_per_row = 12;
        let rows = 5;
        let mut packed = vec![0u8; bytes_per_row * rows];
        // Row 0: all zeros
        // Row 1: mixed nibbles + trailing zeros
        packed[bytes_per_row] = 0xAA;
        packed[bytes_per_row + 1] = 0xAA;
        packed[bytes_per_row + 2] = 0x50;
        // Row 2: identical to row 1 (triggers ':')
        packed[bytes_per_row * 2] = 0xAA;
        packed[bytes_per_row * 2 + 1] = 0xAA;
        packed[bytes_per_row * 2 + 2] = 0x50;
        // Row 3: all 0xFF (triggers '!')
        for b in &mut packed[bytes_per_row * 3..bytes_per_row * 4] {
            *b = 0xFF;
        }
        // Row 4: long run of 0x33
        for b in &mut packed[bytes_per_row * 4..bytes_per_row * 5] {
            *b = 0x33;
        }

        let compressed = compress_zpl_gfa(&packed, bytes_per_row, rows);
        let decoded = decompress_zpl_gfa(&compressed, bytes_per_row, rows);
        assert_eq!(decoded, packed);
    }

    fn decompress_zpl_gfa(s: &str, bytes_per_row: usize, rows: usize) -> Vec<u8> {
        let row_nibbles = bytes_per_row * 2;
        let mut all_nibbles = Vec::with_capacity(row_nibbles * rows);
        let mut cur_row: Vec<u8> = Vec::with_capacity(row_nibbles);
        let mut prev_row: Vec<u8> = vec![0; row_nibbles];
        let mut repeat = 0usize;

        for ch in s.chars() {
            match ch {
                '0'..='9' | 'A'..='F' => {
                    let val = ch.to_digit(16).unwrap() as u8;
                    let cnt = if repeat == 0 { 1 } else { repeat };
                    repeat = 0;
                    for _ in 0..cnt {
                        cur_row.push(val);
                    }
                    if cur_row.len() == row_nibbles {
                        all_nibbles.extend_from_slice(&cur_row);
                        prev_row = cur_row.clone();
                        cur_row.clear();
                    }
                }
                'G'..='Y' => {
                    repeat += (ch as u8 - b'G' + 1) as usize;
                }
                'g'..='z' => {
                    repeat += ((ch as u8 - b'g' + 1) as usize) * 20;
                }
                ',' => {
                    while cur_row.len() < row_nibbles {
                        cur_row.push(0);
                    }
                    all_nibbles.extend_from_slice(&cur_row);
                    prev_row = cur_row.clone();
                    cur_row.clear();
                }
                '!' => {
                    while cur_row.len() < row_nibbles {
                        cur_row.push(0xF);
                    }
                    all_nibbles.extend_from_slice(&cur_row);
                    prev_row = cur_row.clone();
                    cur_row.clear();
                }
                ':' => {
                    all_nibbles.extend_from_slice(&prev_row);
                    cur_row.clear();
                }
                _ => {}
            }
        }

        let mut out = Vec::with_capacity(bytes_per_row * rows);
        for pair in all_nibbles.chunks_exact(2) {
            out.push((pair[0] << 4) | pair[1]);
        }
        out
    }
}
