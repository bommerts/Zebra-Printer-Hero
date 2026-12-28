# Zebra Printer Hero

A lightweight, native Windows app written in Rust for printing address labels directly to USB thermal label printers with no Windows printer driver required.

## Supported Printers

- **Zebra ZPL printers** (such as the Zebra LP 2844-Z): connects directly via Windows `USBPRINT`, reads calibrated label size and live ready status, and prints native ZPL II or compressed 203-dpi `^GFA` graphics.
- **ORGBRO X3** (USB Serial and Wireless Bluetooth): connects over USB CDC serial (`VID_0483&PID_5720`) or directly over Classic Bluetooth RFCOMM (Windows, no manual pairing or virtual COM port required), reads device identity, and prints crisp 300-dpi monochrome raster labels (864 dots wide).
- Switch between connected printers anytime from the top header dropdown.

## Features

- **Address Book**: Save and manage both recipient addresses (up to 500) and return addresses (up to 50) with instant search, plus one-click saved return selection and a 20-item recent history stored locally in `%APPDATA%\Bommerts\ZebraPrinterHero\settings.ini`.
- **Classic Outlook Contacts**: Connects directly to local Classic Outlook via Windows COM Automation to search and pull contacts with mailing addresses (with zero cloud logins or extra drivers). Use a contact immediately or save it into your local Address Book.
- **Font options**: Choose between fast native `Zebra Built-in (Font 0)` or crisp Windows TrueType fonts (`Arial`, `Segoe UI`, `Calibri`, `Georgia`, `Times New Roman`, `Verdana`, `Consolas`, `Impact`) with **Bold** and **Italic** styles.
- **Live WYSIWYG preview**: Updates in real time as you type or switch printers, fonts, orientation, alignment, return address, or label size.
- **Flexible layouts**: Auto-detected printer label size plus common presets (`4" x 6"`, `4" x 2"`, `3" x 2"`, `2.25" x 1.25"`, `2" x 1"`), Landscape or Portrait orientation, Auto-Fit or fixed font sizing, Left Block or Centered alignment, optional return address with divider line, and copy count (`1` to `99`).
- **Dark mode (default)**: Clean dark theme enabled out of the box across the main window and Address Book, with a **Dark** toggle in the top bar to switch between dark and light anytime.
- **App auto-update**: Enabled by default (`App auto-update` checkbox in the top bar). Checks GitHub Releases for newer versions of the Zebra Printer Hero app itself (not printer firmware), asks for confirmation, downloads the platform installer, installs silently, and restarts the updated app.
- **Zero external crates**: Pure Rust standard library + native Win32/COM/WinHTTP (Windows) or GTK 3/Cairo (Linux) APIs, compiling into a single standalone executable.

## Shortcuts

- `Ctrl+Enter` or `Ctrl+P`: Print label
- `Ctrl+A`: Select all text in the active box
- `F5`: Refresh USB printers

## Installing

Download the latest installers from [GitHub Releases](https://github.com/bommerts/Zebra-Printer-Hero/releases):

- **Windows (x64)**: Run `ZebraPrinterHero-0.1.2-win-x64-Setup.exe` (no admin rights or printer drivers required).
- **Debian / Ubuntu (amd64)**:
  ```bash
  sudo apt install ./zebra-printer-hero_0.1.2_amd64.deb
  ```
  Includes udev rules for non-root USB printing to Zebra ZPL and ORGBRO X3 printers, plus a desktop menu entry.

## Building

- **Windows**: Requires the Windows MSVC Rust toolchain (`x86_64-pc-windows-msvc`).
  ```powershell
  cargo test
  cargo build --release
  Copy-Item target\release\ZebraPrinterHero.exe ZebraPrinterHero.exe -Force
  ```
- **Debian / Ubuntu**: Requires Rust and GTK 3 development libraries (`sudo apt install libgtk-3-dev libcairo2-dev libpango1.0-dev`).
  ```bash
  cargo test
  cargo build --release
  bash packaging/build-deb.sh 0.1.0 amd64 target/release/ZebraPrinterHero
  ```
