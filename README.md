# Zebra Printer Hero

A lightweight, native Windows app written in Rust for printing address labels directly to USB Zebra ZPL thermal printers (such as the Zebra LP 2844-Z) with no Windows printer driver required.

## Features

- **Direct USB printing**: Discovers attached Zebra printers through Windows `USBPRINT`, queries live status and calibrated label dimensions, and sends raw ZPL II commands directly over USB.
- **Address Book**: Save and manage both recipient addresses (up to 500) and return addresses (up to 50) with instant search, plus one-click saved return selection and a 20-item recent history stored locally in `%APPDATA%\Bommerts\ZebraPrinterHero\settings.ini`.
- **Classic Outlook Contacts**: Connects directly to local Classic Outlook via Windows COM Automation to search and pull contacts with mailing addresses (with zero cloud logins or extra drivers). You can use an Outlook contact immediately or save it into your local Address Book.
- **Font options**: Choose between fast native `Zebra Built-in (Font 0)` or crisp 203-dpi Windows TrueType fonts (`Arial`, `Segoe UI`, `Calibri`, `Georgia`, `Times New Roman`, `Verdana`, `Consolas`, `Impact`) with **Bold** and **Italic** styles rendered directly into compressed ZPL `^GFA` graphics.
- **Live WYSIWYG preview**: Updates in real time as you type or adjust font, orientation, alignment, return address, or label size.
- **Flexible layouts**: Auto-detected printer label size plus common presets (`4" x 6"`, `4" x 2"`, `3" x 2"`, `2.25" x 1.25"`), Landscape or Portrait orientation, Auto-Fit or fixed font sizing, Left Block or Centered alignment, optional return address with divider line, and copy count (`1` to `99`).
- **Zero external crates**: Pure Rust standard library + native Win32/COM APIs, compiling into a single standalone executable.

## Shortcuts

- `Ctrl+Enter` or `Ctrl+P`: Print label
- `Ctrl+A`: Select all text in the active box
- `F5`: Refresh USB printer status

## Building

Requires the Windows MSVC Rust toolchain (`x86_64-pc-windows-msvc`).

```powershell
cargo test
cargo build --release
Copy-Item target\release\ZebraPrinterHero.exe ZebraPrinterHero.exe -Force
```

Run `ZebraPrinterHero.exe` directly with your Zebra ZPL printer connected via USB.
