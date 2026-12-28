#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod address_book;
#[cfg(target_os = "linux")]
mod linux_gtk;
#[cfg(target_os = "linux")]
mod linux_ui;
mod orgbro;
#[cfg(windows)]
mod outlook;
mod settings;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod ui;
mod updater;
mod usb;
#[cfg(windows)]
mod win32;
mod zpl;

fn main() {
    #[cfg(windows)]
    ui::run();

    #[cfg(target_os = "linux")]
    linux_ui::run();
}
