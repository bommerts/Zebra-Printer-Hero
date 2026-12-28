# Zebra Printer Hero

A lightweight, native Windows app written in Rust for printing address labels directly to USB Zebra ZPL thermal printers (such as the Zebra LP 2844-Z) with no Windows printer driver required.

## Features

- **Direct USB printing**: Discovers attached Zebra printers through Windows `USBPRINT`, queries live status and calibrated label dimensions, and sends raw ZPL II commands directly over USB.
- **Live WYSIWYG preview**: Updates in real time as you type or adjust layout options.
- **Flexible layouts**: Auto-detected printer label size plus common presets (`4" x 6"`, `4" x 2"`, `3" x 2"`, `2.25" x 1.25"`), Landscape or Portrait orientation, Auto-Fit or fixed font sizing, Left Block or Centered alignment, optional saved return address with divider line, and copy count (`1` to `99`).
- **Quick workflow**: Bounded recent-address list (up to 20 entries saved locally in `%APPDATA%\Bommerts\ZebraPrinterHero\settings.ini`), one-click Copy ZPL, and keyboard shortcuts (`Ctrl+Enter` or `Ctrl+P` to print, `F5` to refresh printer status).
- **Zero external crates**: Pure Rust standard library + native Win32 APIs, compiling into a single ~250 KB standalone executable.

## Building

Requires the Windows MSVC Rust toolchain (`x86_64-pc-windows-msvc`).

```powershell
cargo test
cargo build --release
Copy-Item target\release\ZebraPrinterHero.exe ZebraPrinterHero.exe -Force
```

Run `ZebraPrinterHero.exe` directly with your Zebra ZPL printer connected via USB.
