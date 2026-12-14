#!/bin/sh
set -eu
cargo build --release --locked
app="target/release/Canvas Preview.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/figma-webview "$app/Contents/MacOS/figma-webview"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>figma-webview</string>
<key>CFBundleIdentifier</key><string>dev.younghyun.canvaspreview</string>
<key>CFBundleName</key><string>Canvas Preview</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
