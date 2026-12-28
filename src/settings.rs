use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::zpl::{Alignment, FontFamily, FontSizePreset, LabelSizePreset, Orientation};

/// Hard caps on stored lists to keep disk usage tiny and bounded.
pub const MAX_RECENT_ADDRESSES: usize = 20;
pub const MAX_SAVED_RECIPIENTS: usize = 500;
pub const MAX_SAVED_RETURNS: usize = 50;
const MAX_NAME_CHARS: usize = 100;
const MAX_ADDRESS_CHARS: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddressEntry {
    pub name: String,
    pub address: String,
}

impl AddressEntry {
    pub fn new(name: &str, address: &str) -> Option<Self> {
        let norm_addr = normalize_newlines(address.trim());
        if norm_addr.is_empty() {
            return None;
        }
        let clean_name = name.trim();
        let final_name = if clean_name.is_empty() {
            norm_addr.lines().next().unwrap_or("Saved Address").trim()
        } else {
            clean_name
        };
        Some(Self {
            name: final_name.chars().take(MAX_NAME_CHARS).collect(),
            address: norm_addr.chars().take(MAX_ADDRESS_CHARS).collect(),
        })
    }

    pub fn summary_line(&self) -> String {
        let preview = self
            .address
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .filter(|l| !l.eq_ignore_ascii_case(&self.name))
            .take(2)
            .collect::<Vec<_>>()
            .join(", ");
        if preview.is_empty() {
            self.name.clone()
        } else {
            format!("{}  -  {}", self.name, preview)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSettings {
    pub return_address: String,
    pub include_return: bool,
    pub size_preset: LabelSizePreset,
    pub orientation: Orientation,
    pub font_family: FontFamily,
    pub font_bold: bool,
    pub font_italic: bool,
    pub font_size: FontSizePreset,
    pub alignment: Alignment,
    pub auto_update: bool,
    pub dark_mode: bool,
    pub last_bt_orgbro: String,
    pub recent_addresses: Vec<String>,
    pub saved_recipients: Vec<AddressEntry>,
    pub saved_returns: Vec<AddressEntry>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            return_address: String::new(),
            include_return: false,
            size_preset: LabelSizePreset::AutoDetected,
            orientation: Orientation::Landscape,
            font_family: FontFamily::ZebraBuiltin,
            font_bold: true,
            font_italic: false,
            font_size: FontSizePreset::AutoFit,
            alignment: Alignment::LeftBlock,
            auto_update: true,
            dark_mode: true,
            last_bt_orgbro: String::new(),
            recent_addresses: Vec::new(),
            saved_recipients: Vec::new(),
            saved_returns: Vec::new(),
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

    pub fn upsert_recipient(&mut self, name: &str, address: &str) -> bool {
        let Some(entry) = AddressEntry::new(name, address) else {
            return false;
        };
        upsert_entry(&mut self.saved_recipients, entry, MAX_SAVED_RECIPIENTS);
        true
    }

    pub fn upsert_return(&mut self, name: &str, address: &str) -> bool {
        let Some(entry) = AddressEntry::new(name, address) else {
            return false;
        };
        upsert_entry(&mut self.saved_returns, entry, MAX_SAVED_RETURNS);
        true
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "include_return={}\n",
            if self.include_return { 1 } else { 0 }
        ));
        out.push_str(&format!("size_preset={}\n", self.size_preset.to_index()));
        out.push_str(&format!("orientation={}\n", self.orientation.to_index()));
        out.push_str(&format!("font_family={}\n", self.font_family.to_index()));
        out.push_str(&format!(
            "font_bold={}\n",
            if self.font_bold { 1 } else { 0 }
        ));
        out.push_str(&format!(
            "font_italic={}\n",
            if self.font_italic { 1 } else { 0 }
        ));
        out.push_str(&format!("font_size={}\n", self.font_size.to_index()));
        out.push_str(&format!("alignment={}\n", self.alignment.to_index()));
        out.push_str(&format!(
            "auto_update={}\n",
            if self.auto_update { 1 } else { 0 }
        ));
        out.push_str(&format!(
            "dark_mode={}\n",
            if self.dark_mode { 1 } else { 0 }
        ));
        if !self.last_bt_orgbro.is_empty() {
            out.push_str(&format!("last_bt_orgbro={}\n", escape_ini(&self.last_bt_orgbro)));
        }
        let ret_bounded: String = normalize_newlines(&self.return_address)
            .chars()
            .take(MAX_ADDRESS_CHARS)
            .collect();
        out.push_str(&format!("return_address={}\n", escape_ini(&ret_bounded)));
        for addr in self.recent_addresses.iter().take(MAX_RECENT_ADDRESSES) {
            out.push_str(&format!("recent={}\n", escape_ini(addr)));
        }
        for e in self.saved_recipients.iter().take(MAX_SAVED_RECIPIENTS) {
            out.push_str(&format!(
                "saved_recipient={}|{}\n",
                escape_ini(&e.name),
                escape_ini(&e.address)
            ));
        }
        for e in self.saved_returns.iter().take(MAX_SAVED_RETURNS) {
            out.push_str(&format!(
                "saved_return={}|{}\n",
                escape_ini(&e.name),
                escape_ini(&e.address)
            ));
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
                "font_family" => {
                    if let Ok(i) = v.trim().parse::<usize>() {
                        s.font_family = FontFamily::from_index(i);
                    }
                }
                "font_bold" => s.font_bold = v.trim() == "1",
                "font_italic" => s.font_italic = v.trim() == "1",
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
                "auto_update" => s.auto_update = v.trim() != "0",
                "dark_mode" => s.dark_mode = v.trim() != "0",
                "last_bt_orgbro" => {
                    s.last_bt_orgbro = unescape_ini(v).trim().chars().take(32).collect();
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
                "saved_recipient" => {
                    if s.saved_recipients.len() < MAX_SAVED_RECIPIENTS {
                        if let Some((n, a)) = split_escaped_pipe(v) {
                            if let Some(entry) = AddressEntry::new(&unescape_ini(n), &unescape_ini(a)) {
                                s.saved_recipients.push(entry);
                            }
                        }
                    }
                }
                "saved_return" => {
                    if s.saved_returns.len() < MAX_SAVED_RETURNS {
                        if let Some((n, a)) = split_escaped_pipe(v) {
                            if let Some(entry) = AddressEntry::new(&unescape_ini(n), &unescape_ini(a)) {
                                s.saved_returns.push(entry);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        sort_entries(&mut s.saved_recipients);
        sort_entries(&mut s.saved_returns);
        s
    }
}

fn upsert_entry(list: &mut Vec<AddressEntry>, entry: AddressEntry, cap: usize) {
    if let Some(existing) = list
        .iter_mut()
        .find(|e| e.name.eq_ignore_ascii_case(&entry.name))
    {
        *existing = entry;
    } else {
        if list.len() >= cap {
            list.truncate(cap - 1);
        }
        list.push(entry);
    }
    sort_entries(list);
}

fn sort_entries(list: &mut [AddressEntry]) {
    list.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
}

#[cfg(windows)]
pub fn settings_path() -> Option<PathBuf> {
    let appdata = env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Bommerts")
            .join("ZebraPrinterHero")
            .join("settings.ini"),
    )
}

#[cfg(not(windows))]
pub fn settings_path() -> Option<PathBuf> {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Some(
                PathBuf::from(xdg)
                    .join("zebra-printer-hero")
                    .join("settings.ini"),
            );
        }
    }
    let home = env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("zebra-printer-hero")
            .join("settings.ini"),
    )
}

#[cfg(windows)]
fn legacy_settings_path() -> Option<PathBuf> {
    let appdata = env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("Bommerts")
            .join("ZebraHero")
            .join("settings.ini"),
    )
}

#[cfg(not(windows))]
fn legacy_settings_path() -> Option<PathBuf> {
    None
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
            '|' => out.push_str("\\p"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

fn split_escaped_pipe(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'|' {
            return Some((&s[..i], &s[i + 1..]));
        }
        i += 1;
    }
    None
}

fn unescape_ini(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('p') => out.push('|'),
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
    fn round_trip_address_book_and_fonts() {
        let mut s = AppSettings {
            return_address: "Joe Farrell\n100 Lake Dr\nMI 48326".to_string(),
            include_return: true,
            size_preset: LabelSizePreset::Size4x6,
            orientation: Orientation::Portrait,
            font_family: FontFamily::Georgia,
            font_bold: false,
            font_italic: true,
            font_size: FontSizePreset::Large,
            alignment: Alignment::Center,
            auto_update: false,
            dark_mode: false,
            last_bt_orgbro: String::new(),
            recent_addresses: Vec::new(),
            saved_recipients: Vec::new(),
            saved_returns: Vec::new(),
        };
        s.upsert_recipient("Eric Guckian", "Eric Guckian\n6412 Bolton Rd\nAlpena, MI 49707");
        s.upsert_return("Home | Office", "Joe Farrell\n100 Lake Dr\nMI 48326");
        for i in 0..30 {
            s.record_recent(&format!("Person {i}\n{i} Main St\nCity, MI 49707"));
        }
        assert_eq!(s.recent_addresses.len(), MAX_RECENT_ADDRESSES);
        assert_eq!(s.saved_recipients.len(), 1);
        assert_eq!(s.saved_returns.len(), 1);

        let raw = s.serialize();
        let parsed = AppSettings::parse(&raw);
        assert_eq!(parsed, s);
    }
}
