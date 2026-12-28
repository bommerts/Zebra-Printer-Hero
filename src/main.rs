#![cfg_attr(not(test), windows_subsystem = "windows")]

mod settings;
mod ui;
mod usb;
mod win32;
mod zpl;

fn main() {
    ui::run();
}
