#![cfg_attr(not(test), windows_subsystem = "windows")]

mod address_book;
mod orgbro;
mod outlook;
mod settings;
mod theme;
mod ui;
mod usb;
mod win32;
mod zpl;

fn main() {
    ui::run();
}
