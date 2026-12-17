#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release --locked --offline --target-dir target
binary="$PWD/target/release/lumora"
# The offline AVPlayer probe mutes its own output. Catch stale objects from earlier shared builds.
if LC_ALL=C grep -aFq 'setMuted:' "$binary"; then
    echo "Muted AVPlayer probe found in release. Rebuild the macOS adapter before packaging." >&2
    exit 1
fi
architecture="$(lipo -archs "$binary")"
deployment_target="$(vtool -show-build "$binary" | awk '$1 == "minos" { print $2 }')"
test -n "$deployment_target"
package_id="$(cargo pkgid --locked --offline)"
version="${package_id##*@}"

staging="$(mktemp -d "$PWD/target/package.XXXXXXXX")"
trap 'rm -rf "$staging"' EXIT
app_name=Lumora
bundle_id=local.lumora.app
handler_rank=Owner
if [ "${LUMORA_TIMECODE_PREVIEW:-}" = 1 ]; then
    app_name="Lumora Timecode"
    bundle_id=local.lumora.timecode.preview
    handler_rank=Alternate
elif [ "${LUMORA_TIMECODE_PREVIEW:-}" = genre ]; then
    app_name="Lumora Motion"
    bundle_id=local.lumora.timecode.motion
    handler_rank=Alternate
elif [ "${LUMORA_TIMECODE_PREVIEW:-}" = geometry ]; then
    app_name="Lumora Geometry"
    bundle_id=local.lumora.timecode.geometry
    handler_rank=Alternate
fi
bundle="$staging/$app_name.app"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources" dist
install -m 755 "$binary" "$bundle/Contents/MacOS/lumora"

# The app draws its own icon; sips scales it to every size iconutil expects.
# Images of 32 px and under use the two-beam mark, because three beams merge at that size.
iconset="$staging/Lumora.iconset"
mkdir "$iconset"
"$binary" --icon "$staging/icon.png" --icon-small "$staging/icon-small.png"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        px=$((size * scale))
        name="icon_${size}x${size}"
        if [ "$scale" = 2 ]; then name="${name}@2x"; fi
        source="$staging/icon.png"
        if [ "$px" -le 32 ]; then source="$staging/icon-small.png"; fi
        sips -z "$px" "$px" "$source" --out "$iconset/$name.png" >/dev/null
    done
done
iconutil -c icns "$iconset" -o "$bundle/Contents/Resources/Lumora.icns"

cat > "$bundle/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>NSMicrophoneUsageDescription</key><string>Lumora uses the input you select to follow LTC timecode or analyse live music for lighting.</string>
    <key>CFBundleName</key><string>$app_name</string>
    <key>CFBundleIdentifier</key><string>$bundle_id</string>
    <key>CFBundleExecutable</key><string>lumora</string>
    <key>CFBundleIconFile</key><string>Lumora</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHumanReadableCopyright</key><string>© Khang Duy</string>
    <key>LSMinimumSystemVersion</key><string>$deployment_target</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key>
    <string>Lumora uses the local network for lighting output, MVR-xchange, and remote control.</string>
    <key>NSBonjourServices</key>
    <array><string>_mvrxchange._tcp</string></array>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Lumora Show</string>
            <key>CFBundleTypeRole</key><string>Editor</string>
            <key>LSHandlerRank</key><string>$handler_rank</string>
            <key>LSItemContentTypes</key>
            <array><string>local.lumora.show</string></array>
        </dict>
    </array>
    <key>UTExportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key><string>local.lumora.show</string>
            <key>UTTypeDescription</key><string>Lumora Show</string>
            <key>UTTypeConformsTo</key>
            <array><string>public.json</string><string>public.data</string></array>
            <key>UTTypeTagSpecification</key>
            <dict>
                <key>public.filename-extension</key>
                <array><string>lumora</string></array>
                <key>public.mime-type</key>
                <array><string>application/vnd.lumora.show+json</string></array>
            </dict>
        </dict>
    </array>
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

package="${app_name// /-}-$version-macOS-$architecture.pkg"
plutil -lint "$bundle/Contents/Info.plist" "$staging/requirements.plist"
codesign --force --sign - "$bundle"
productbuild --product "$staging/requirements.plist" --component "$bundle" /Applications "$staging/$package"

pkgutil --expand-full "$staging/$package" "$staging/expanded"
payload="$(find "$staging/expanded" -type d -name "$app_name.app")"
cmp "$payload/Contents/Info.plist" "$bundle/Contents/Info.plist"
cmp "$payload/Contents/MacOS/lumora" "$bundle/Contents/MacOS/lumora"
cmp "$payload/Contents/Resources/Lumora.icns" "$bundle/Contents/Resources/Lumora.icns"
codesign --verify --deep --strict "$payload"
mv -f "$staging/$package" "dist/$package"
printf '%s\n' "$PWD/dist/$package"
