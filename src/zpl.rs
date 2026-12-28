#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelSizePreset {
    AutoDetected,
    Size4x6,
    Size4x2,
    Size3x2,
    Size225x125,
}

impl LabelSizePreset {
    pub const ALL: [LabelSizePreset; 5] = [
        LabelSizePreset::AutoDetected,
        LabelSizePreset::Size4x6,
        LabelSizePreset::Size4x2,
        LabelSizePreset::Size3x2,
        LabelSizePreset::Size225x125,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::AutoDetected => "Auto (Printer Detected)",
            Self::Size4x6 => "4\" x 6\" Shipping",
            Self::Size4x2 => "4\" x 2\" Address",
            Self::Size3x2 => "3\" x 2\" Address",
            Self::Size225x125 => "2.25\" x 1.25\" Small",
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
    pub visual_w: i32,
    pub visual_h: i32,
    pub lines: Vec<PositionedLine>,
    pub divider: Option<DividerLine>,
}

/// Normalizes pasted text into clean ASCII lines suitable for ZPL Font 0.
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
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => {}
        }
    }
    out
}

/// Escapes ZPL control characters using `^FH\` hexadecimal escaping.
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
fn estimate_line_width(text: &str, font_w: i32) -> i32 {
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

pub fn resolve_media_dots(req: &LabelRequest) -> (i32, i32) {
    let dpi = req.dpi.max(150) as f32;
    let head_w = req.printhead_width_dots.max(400) as i32;
    match req.size_preset {
        LabelSizePreset::AutoDetected => {
            // Standard 4" label on 832-dot head is ~812 printable dots; subtract ~34 dot gap from ~1252 if > 6"
            let media_w = head_w.min((4.0 * dpi).round() as i32);
            let raw_h = req.detected_length_dots.max(200) as i32;
            // Calibrated gap sensor often includes ~0.12-0.18" inter-label gap; keep slightly conservative printable height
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
    }
}

pub fn build_layout(req: &LabelRequest) -> LabelLayout {
    let dpi = req.dpi.max(150);
    let printhead_w = req.printhead_width_dots.max(400) as i32;
    let (raw_w, media_h) = resolve_media_dots(req);
    let media_w = raw_w.min(printhead_w);
    // LP 2844-Z media guides center narrower rolls on the printhead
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
                .map(|l| estimate_line_width(l, ret_w))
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
            let est_width = estimate_line_width(line, ret_w);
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
                .map(|l| estimate_line_width(l, font_w))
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
            .map(|l| estimate_line_width(l, font_w))
            .max()
            .unwrap_or(0)
            .min(usable_w);
        let left_block_x = margin_x + ((usable_w - block_w) / 2).max(0);

        for (i, line) in recip_lines.iter().enumerate() {
            let est_width = estimate_line_width(line, font_w);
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

    LabelLayout {
        dpi,
        media_w,
        x_offset,
        orientation: req.orientation,
        visual_w,
        visual_h,
        lines,
        divider,
    }
}

pub fn render_zpl(layout: &LabelLayout, copies: u32) -> String {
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

        // Verify printer X decreases from line 1 to line 3 for 90-degree clockwise rotation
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
}
