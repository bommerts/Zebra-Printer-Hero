#!/usr/bin/env python3
"""Builds a standard Debian .deb package locally on any OS (Windows or Linux)."""

import io
import os
import sys
import tarfile
import time
from pathlib import Path


def make_tar_gz(entries: list[tuple[str, bytes, int]]) -> bytes:
    buf = io.BytesIO()
    now = int(time.time())
    with tarfile.open(fileobj=buf, mode="w:gz", format=tarfile.GNU_FORMAT) as tf:
        for arcname, data, mode in entries:
            ti = tarfile.TarInfo(name=arcname)
            ti.size = len(data)
            ti.mode = mode
            ti.uid = 0
            ti.gid = 0
            ti.uname = "root"
            ti.gname = "root"
            ti.mtime = now
            tf.addfile(ti, io.BytesIO(data))
    return buf.getvalue()


def make_ar_member(name: str, data: bytes, mtime: int) -> bytes:
    header = (
        f"{name:<16}"
        f"{mtime:<12}"
        f"{0:<6}"
        f"{0:<6}"
        f"{'100644':<8}"
        f"{len(data):<10}"
        "`\n"
    ).encode("ascii")
    assert len(header) == 60
    pad = b"\n" if len(data) % 2 == 1 else b""
    return header + data + pad


def main() -> None:
    version = sys.argv[1] if len(sys.argv) > 1 else "0.1.1"
    arch = sys.argv[2] if len(sys.argv) > 2 else "amd64"
    bin_path = Path(
        sys.argv[3]
        if len(sys.argv) > 3
        else "target/x86_64-unknown-linux-gnu/release/ZebraPrinterHero"
    )
    out_dir = Path("release")
    out_dir.mkdir(parents=True, exist_ok=True)

    elf_bytes = bin_path.read_bytes()
    if not elf_bytes.startswith(b"\x7fELF"):
        raise SystemExit(f"Expected Linux ELF binary at {bin_path}")

    desktop_bytes = Path("packaging/zebra-printer-hero.desktop").read_bytes().replace(b"\r\n", b"\n")
    icon_bytes = Path("assets/zebra-printer-hero.png").read_bytes()
    udev_bytes = Path("packaging/60-zebra-printer-hero.rules").read_bytes().replace(b"\r\n", b"\n")
    license_bytes = Path("LICENSE").read_bytes().replace(b"\r\n", b"\n")

    data_entries = [
        ("./usr/bin/zebra-printer-hero", elf_bytes, 0o755),
        ("./usr/share/applications/zebra-printer-hero.desktop", desktop_bytes, 0o644),
        ("./usr/share/icons/hicolor/256x256/apps/zebra-printer-hero.png", icon_bytes, 0o644),
        ("./lib/udev/rules.d/60-zebra-printer-hero.rules", udev_bytes, 0o644),
        ("./usr/share/doc/zebra-printer-hero/copyright", license_bytes, 0o644),
    ]
    installed_kb = max(1, sum(len(d) for _, d, _ in data_entries) // 1024)

    control_text = (
        f"Package: zebra-printer-hero\n"
        f"Version: {version}\n"
        f"Section: utils\n"
        f"Priority: optional\n"
        f"Architecture: {arch}\n"
        f"Installed-Size: {installed_kb}\n"
        f"Maintainer: Bommerts, LLC <https://github.com/bommerts/Zebra-Printer-Hero>\n"
        f"Homepage: https://github.com/bommerts/Zebra-Printer-Hero\n"
        f"Depends: libgtk-3-0 | libgtk-3-0t64, libcairo2, libpango-1.0-0, libpangocairo-1.0-0\n"
        f"Description: Direct USB thermal label printer app for Zebra ZPL and ORGBRO X3\n"
        f" Native Rust desktop utility for printing address labels directly to USB\n"
        f" Zebra ZPL and ORGBRO X3 thermal printers with dark mode, live preview,\n"
        f" saved recipient and return address book, and font customization.\n"
    ).encode("utf-8")

    postinst_text = (
        "#!/bin/sh\n"
        "set -e\n"
        "if command -v udevadm >/dev/null 2>&1; then\n"
        "    udevadm control --reload-rules >/dev/null 2>&1 || true\n"
        "    udevadm trigger >/dev/null 2>&1 || true\n"
        "fi\n"
        "if command -v update-desktop-database >/dev/null 2>&1; then\n"
        "    update-desktop-database /usr/share/applications >/dev/null 2>&1 || true\n"
        "fi\n"
        "if command -v gtk-update-icon-cache >/dev/null 2>&1; then\n"
        "    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || true\n"
        "fi\n"
        "exit 0\n"
    ).encode("utf-8")

    control_tar = make_tar_gz([
        ("./control", control_text, 0o644),
        ("./postinst", postinst_text, 0o755),
    ])
    data_tar = make_tar_gz(data_entries)
    debian_binary = b"2.0\n"

    now = int(time.time())
    deb_bytes = (
        b"!<arch>\n"
        + make_ar_member("debian-binary", debian_binary, now)
        + make_ar_member("control.tar.gz", control_tar, now)
        + make_ar_member("data.tar.gz", data_tar, now)
    )

    out_deb = out_dir / f"zebra-printer-hero_{version}_{arch}.deb"
    out_deb.write_bytes(deb_bytes)
    print(f"Built {out_deb} ({len(deb_bytes)} bytes)")


if __name__ == "__main__":
    main()
