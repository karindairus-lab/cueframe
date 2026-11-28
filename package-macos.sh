#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release --locked --offline --target-dir target
binary="$PWD/target/release/cueframe"
architecture="$(lipo -archs "$binary")"
deployment_target="$(vtool -show-build "$binary" | awk '$1 == "minos" { print $2 }')"
test -n "$deployment_target"
package_id="$(cargo pkgid --locked --offline)"
version="${package_id##*@}"

staging="$(mktemp -d "$PWD/target/package.XXXXXXXX")"
trap 'rm -rf "$staging"' EXIT
bundle="$staging/Cueframe.app"
mkdir -p "$bundle/Contents/MacOS" dist
install -m 755 "$binary" "$bundle/Contents/MacOS/cueframe"

cat > "$bundle/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Cueframe</string>
    <key>CFBundleIdentifier</key><string>local.cueframe.app</string>
    <key>CFBundleExecutable</key><string>cueframe</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHumanReadableCopyright</key><string>© Khang Duy</string>
    <key>LSMinimumSystemVersion</key><string>$deployment_target</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key>
    <string>Cueframe uses the local network for lighting output and remote control.</string>
</dict>
</plist>
EOF

cat > "$staging/requirements.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>arch</key><array><string>$architecture</string></array>
    <key>os</key><array><string>$deployment_target</string></array>
</dict>
</plist>
EOF

package="Cueframe-$version-macOS-$architecture.pkg"
plutil -lint "$bundle/Contents/Info.plist" "$staging/requirements.plist"
codesign --force --sign - "$bundle"
productbuild --product "$staging/requirements.plist" --component "$bundle" /Applications "$staging/$package"

pkgutil --expand-full "$staging/$package" "$staging/expanded"
payload="$(find "$staging/expanded" -type d -name Cueframe.app)"
cmp "$payload/Contents/Info.plist" "$bundle/Contents/Info.plist"
cmp "$payload/Contents/MacOS/cueframe" "$bundle/Contents/MacOS/cueframe"
codesign --verify --deep --strict "$payload"
mv -f "$staging/$package" "dist/$package"
printf '%s\n' "$PWD/dist/$package"
