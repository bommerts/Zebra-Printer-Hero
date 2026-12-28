use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::zpl::{Alignment, FontSizePreset, LabelSizePreset, Orientation};

/// Hard cap on stored recent addresses to keep disk usage tiny and bounded.
pub const MAX_RECENT_ADDRESSES: usize = 20;
const MAX_ADDRESS_CHARS: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub return_address: String,
    pub include_return: bool,
    pub size_preset: LabelSizePreset,
    pub orientation: Orientation,
    pub font_size: FontSizePreset,
    pub alignment: Alignment,
    pub recent_addresses: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            return_address: String::new(),
            include_return: false,
            size_preset: LabelSizePreset::AutoDetected,
            orientation: Orientation::Landscape,
            font_size: FontSizePreset::AutoFit,
            alignment: Alignment::LeftBlock,
            recent_addresses: Vec::new(),
        }
    }
}

impl AppSettings {
    pub fn record_recent(&mut self, addr: &str) {
        let trimmed = addr.trim();
        if trimmed.is_empty() {
            return;
        }
        let normalized = normalize_newlines(trimmed);
        let bounded: String = normalized.chars().take(MAX_ADDRESS_CHARS).collect();
        self.recent_addresses.retain(|x| x != &bounded);
        self.recent_addresses.insert(0, bounded);
        self.recent_addresses.truncate(MAX_RECENT_ADDRESSES);
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "include_return={}\n",
            if self.include_return { 1 } else { 0 }
        ));
        out.push_str(&format!("size_preset={}\n", self.size_preset.to_index()));
        out.push_str(&format!("orientation={}\n", self.orientation.to_index()));
        out.push_str(&format!("font_size={}\n", self.font_size.to_index()));
        out.push_str(&format!("alignment={}\n", self.alignment.to_index()));
        let ret_bounded: String = normalize_newlines(&self.return_address)
            .chars()
            .take(MAX_ADDRESS_CHARS)
            .collect();
        out.push_str(&format!("return_address={}\n", escape_ini(&ret_bounded)));
        for addr in self.recent_addresses.iter().take(MAX_RECENT_ADDRESSES) {
            out.push_str(&format!("recent={}\n", escape_ini(addr)));
        }
        out
    }

    pub fn parse(content: &str) -> Self {
        let mut s = Self::default();
        for line in content.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k.trim() {
                "include_return" => s.include_return = v.trim() == "1",
                "size_preset" => {
                    if let Ok(i) = v.trim().parse::<usize>() {
                        s.size_preset = LabelSizePreset::from_index(i);
                    }
                }
                "orientation" => {
                    if let Ok(i) = v.trim().parse::<usize>() {
                        s.orientation = Orientation::from_index(i);
                    }
                }
                "font_size" => {
                    if let Ok(i) = v.trim().parse::<usize>() {
                        s.font_size = FontSizePreset::from_index(i);
                    }
                }
                "alignment" => {
                    if let Ok(i) = v.trim().parse::<usize>() {
                        s.alignment = Alignment::from_index(i);
                    }
                }
                "return_address" => {
                    s.return_address = unescape_ini(v).chars().take(MAX_ADDRESS_CHARS).collect();
                }
                "recent" => {
                    if s.recent_addresses.len() < MAX_RECENT_ADDRESSES {
                        let val: String = unescape_ini(v).chars().take(MAX_ADDRESS_CHARS).collect();
                        if !val.trim().is_empty() && !s.recent_addresses.contains(&val) {
                            s.recent_addresses.push(val);
                        }
                    }
                }
                _ => {}
            }
        }
        s
    }
}

pub fn settings_path() -> Option<PathBuf> {
    let appdata = env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Bommerts")
            .join("ZebraPrinterHero")
            .join("settings.ini"),
    )
}

fn legacy_settings_path() -> Option<PathBuf> {
    let appdata = env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Bommerts")
            .join("ZebraHero")
            .join("settings.ini"),
    )
}

pub fn load_settings() -> AppSettings {
    let Some(path) = settings_path() else {
        return AppSettings::default();
    };
    if path.exists() {
        return load_settings_from(&path);
    }
    if let Some(legacy) = legacy_settings_path() {
        if legacy.exists() {
            return load_settings_from(&legacy);
        }
    }
    AppSettings::default()
}

pub fn load_settings_from(path: &Path) -> AppSettings {
    match fs::read_to_string(path) {
        Ok(content) => AppSettings::parse(&content),
        Err(_) => AppSettings::default(),
    }
}

pub fn save_settings(settings: &AppSettings) {
    let Some(path) = settings_path() else {
        return;
    };
    let _ = save_settings_to(&path, settings);
}

pub fn save_settings_to(path: &Path, settings: &AppSettings) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("ini.tmp");
    fs::write(&tmp, settings.serialize())?;
    let _ = fs::remove_file(path);
    fs::rename(&tmp, path)
}

fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

fn escape_ini(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn unescape_ini(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_recent_cap() {
        let mut s = AppSettings {
            return_address: "Joe Farrell\n100 Lake Dr\nMI 48326".to_string(),
            include_return: true,
            size_preset: LabelSizePreset::Size4x6,
            orientation: Orientation::Portrait,
            font_size: FontSizePreset::Large,
            alignment: Alignment::Center,
            recent_addresses: Vec::new(),
        };
        for i in 0..30 {
            s.record_recent(&format!("Person {i}\n{i} Main St\nCity, MI 49707"));
        }
        assert_eq!(s.recent_addresses.len(), MAX_RECENT_ADDRESSES);
        assert!(s.recent_addresses[0].starts_with("Person 29"));

        let raw = s.serialize();
        let parsed = AppSettings::parse(&raw);
        assert_eq!(parsed, s);
    }
}
