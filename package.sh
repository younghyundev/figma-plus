#!/bin/sh
set -eu
export MACOSX_DEPLOYMENT_TARGET=12.0
cargo build --release --locked
app="${CARGO_TARGET_DIR:-target}/release/figma-plus.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp WebP-LICENSE.txt "$app/Contents/Resources/"
# What's New shows the notes of the running version only. Development
# versions without notes ship none; a reused bundle drops older ones.
version=$(awk '
    /^\[/ { package_section = ($1 == "[package]") }
    package_section && /^version[[:space:]]*=/ { split($0, fields, "\""); print fields[2]; exit }
' Cargo.toml)
printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'
rm -f "$app/Contents/Resources/"release-notes-*.md
if [ -f "release-notes/$version.md" ]; then
    cp "release-notes/$version.md" "$app/Contents/Resources/release-notes-$version.md"
fi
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
<key>CFBundleShortVersionString</key><string>0.26.1</string>
<key>CFBundleVersion</key><string>27</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>CFBundleURLTypes</key>
<array><dict>
<key>CFBundleURLName</key><string>dev.younghyun.canvaspreview.link</string>
<key>CFBundleURLSchemes</key><array><string>figma-plus</string></array>
<key>CFBundleTypeRole</key><string>Viewer</string>
</dict><dict>
<key>CFBundleURLName</key><string>dev.younghyun.canvaspreview.figma</string>
<key>CFBundleURLSchemes</key><array><string>figma</string></array>
<key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string>
</dict></array>
<key>NSServices</key>
<array><dict>
<key>NSMenuItem</key><dict><key>default</key><string>Open in figma-plus</string><key>ko</key><string>figma-plus에서 열기</string></dict>
<key>NSMessage</key><string>openFigmaLink</string>
<key>NSPortName</key><string>figma-plus</string>
<key>NSSendTypes</key><array><string>public.url</string><string>public.utf8-plain-text</string><string>NSStringPboardType</string></array>
</dict></array>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
