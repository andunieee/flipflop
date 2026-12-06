#!/usr/bin/env bash
# Regenerate every icon from assets/top.png (the app icon). The outputs are committed, so this only
# needs to run when the artwork changes. Needs ImageMagick 7.  Usage: packaging/icons.sh
set -euo pipefail
cd "$(dirname "$0")/.."
art=assets/top.png
bg='#FCF9F6'
out=packaging/icons
mkdir -p "$out" packaging/windows packaging/macos

# the artwork may have a transparent background (dropping near-invisible leftovers of a removed one): put it
# on the cream so every icon is an opaque square
src=$(mktemp --suffix=.png)
trap 'rm -f "$src"' EXIT
magick "$art" -channel A -fx 'u<0.08?0:u' +channel -background "$bg" -flatten "$src"

# rounded square of the artwork, $1 px (about the radius of a macOS / Android launcher icon)
rounded() {
    local s=$1 r=$(( $1 * 22 / 100 ))
    magick "$src" -resize "${s}x${s}" \( +clone -alpha extract -fill black -colorize 100 -fill white \
        -draw "roundrectangle 0,0,$((s-1)),$((s-1)),$r,$r" \) -alpha off -compose CopyOpacity -composite "$2"
}

# Linux hicolor theme (the packages, the window and `--install-desktop-entry` use these)
for s in 16 24 32 48 64 128 256 512; do rounded $s "$out/$s.png"; done

# Windows .ico (installer, exe, shortcuts)
magick "$out/16.png" "$out/24.png" "$out/32.png" "$out/48.png" "$out/64.png" "$out/128.png" "$out/256.png" packaging/windows/flipflop.ico

# macOS .icns: ImageMagick writes only the first image as a plain PNG, which macOS ignores, so the PNGs are put
# together here ("icns", total length, then each one as its type, its length and the PNG; @2x types reuse the
# bigger sizes). iconutil is not needed.
python3 - "$out" packaging/macos/flipflop.icns <<'PY'
import struct, sys
out, dest = sys.argv[1:]
types = [("icp4", 16), ("icp5", 32), ("icp6", 64), ("ic07", 128), ("ic08", 256), ("ic09", 512),
         ("ic11", 32), ("ic12", 64), ("ic13", 256), ("ic14", 512)]
body = b""
for t, s in types:
    png = open(f"{out}/{s}.png", "rb").read()
    body += t.encode() + struct.pack(">I", 8 + len(png)) + png
open(dest, "wb").write(b"icns" + struct.pack(">I", 8 + len(body)) + body)
PY

# the logo inside the app
rounded 256 app/icons/logo.png

# Android: legacy launcher icons, plus an adaptive icon (cream background colour + the shoes on transparent)
res=android/app/src/main/res
mkdir -p "$res/mipmap-anydpi-v26" "$res/values"
for d in mdpi:48:108 hdpi:72:162 xhdpi:96:216 xxhdpi:144:324 xxxhdpi:192:432; do
    IFS=: read -r n legacy fg <<<"$d"
    mkdir -p "$res/mipmap-$n"
    rounded "$legacy" "$res/mipmap-$n/ic_launcher.png"
    magick "$art" -channel A -fx 'u<0.08?0:u' +channel -resize "${fg}x${fg}" -fuzz 7% -transparent "$bg" "$res/mipmap-$n/ic_launcher_foreground.png"
done
cat > "$res/values/ic_launcher_background.xml" <<XML
<?xml version="1.0" encoding="utf-8"?>
<resources>
    <color name="ic_launcher_background">$bg</color>
</resources>
XML
cat > "$res/mipmap-anydpi-v26/ic_launcher.xml" <<'XML'
<?xml version="1.0" encoding="utf-8"?>
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@color/ic_launcher_background" />
    <foreground android:drawable="@mipmap/ic_launcher_foreground" />
</adaptive-icon>
XML
