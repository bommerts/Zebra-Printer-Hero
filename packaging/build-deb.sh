#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:-0.1.0}"
ARCH="${2:-amd64}"
BIN_PATH="${3:-target/release/ZebraPrinterHero}"
OUT_DIR="release"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/bin" \
  "$STAGE/usr/share/applications" \
  "$STAGE/usr/share/icons/hicolor/256x256/apps" \
  "$STAGE/usr/share/doc/zebra-printer-hero" \
  "$STAGE/lib/udev/rules.d" \
  "$OUT_DIR"

install -m 0755 "$BIN_PATH" "$STAGE/usr/bin/zebra-printer-hero"
install -m 0644 packaging/zebra-printer-hero.desktop "$STAGE/usr/share/applications/zebra-printer-hero.desktop"
install -m 0644 assets/zebra-printer-hero.png "$STAGE/usr/share/icons/hicolor/256x256/apps/zebra-printer-hero.png"
install -m 0644 packaging/60-zebra-printer-hero.rules "$STAGE/lib/udev/rules.d/60-zebra-printer-hero.rules"
install -m 0644 LICENSE "$STAGE/usr/share/doc/zebra-printer-hero/copyright"

INSTALLED_KB="$(du -sk "$STAGE/usr" "$STAGE/lib" | awk '{sum+=$1} END {print sum}')"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: zebra-printer-hero
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Installed-Size: ${INSTALLED_KB}
Maintainer: Bommerts, LLC <https://github.com/bommerts/Zebra-Printer-Hero>
Homepage: https://github.com/bommerts/Zebra-Printer-Hero
Depends: libgtk-3-0 | libgtk-3-0t64, libcairo2, libpango-1.0-0, libpangocairo-1.0-0
Description: Direct USB thermal label printer app for Zebra ZPL and ORGBRO X3
 Native Rust desktop utility for printing address labels directly to USB
 Zebra ZPL and ORGBRO X3 thermal printers with live preview, saved
 recipient and return address book, and font customization.
EOF

cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v udevadm >/dev/null 2>&1; then
    udevadm control --reload-rules >/dev/null 2>&1 || true
    udevadm trigger >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
exit 0
EOF
chmod 0755 "$STAGE/DEBIAN/postinst"

OUT_DEB="${OUT_DIR}/zebra-printer-hero_${VERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group --build "$STAGE" "$OUT_DEB"
dpkg-deb --info "$OUT_DEB"
dpkg-deb --contents "$OUT_DEB"
