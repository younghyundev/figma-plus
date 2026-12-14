#!/bin/sh
set -eu
cargo build --release --locked
app="${CARGO_TARGET_DIR:-target}/release/figma-plus.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "${CARGO_TARGET_DIR:-target}/release/figma-plus" "$app/Contents/MacOS/figma-plus"
icons="${CARGO_TARGET_DIR:-target}/release/figma-plus.iconset"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/icon.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    double=$((size*2))
    sips -z "$double" "$double" assets/icon.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/figma-plus.icns"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>figma-plus</string>
<key>CFBundleIdentifier</key><string>dev.younghyun.canvaspreview</string>
<key>CFBundleIconFile</key><string>figma-plus.icns</string>
<key>CFBundleName</key><string>figma-plus</string>
<key>CFBundleDisplayName</key><string>figma-plus</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.3.0</string>
<key>CFBundleVersion</key><string>3</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
