#!/usr/bin/env bash
# Build a local, ad-hoc signed macOS bundle. Debug packaging can reuse a build.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

usage() { echo "Usage: scripts/package-macos.sh [--release | --debug]"; }
[[ $# -le 1 ]] || { usage >&2; exit 2; }
case "${1:---release}" in
    --debug) profile=debug ;;
    --release) profile=release ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
esac
[[ $(uname -s) == Darwin ]] || { echo "macOS is required." >&2; exit 1; }

# Respect custom Cargo target directories and target triples.
target=${CARGO_TARGET_DIR:-target}
if [[ -n ${CARGO_BUILD_TARGET:-} ]]; then target="$target/$CARGO_BUILD_TARGET"; fi
binary="$target/$profile/stars"
if [[ "$profile" == release || ! -x "$binary" || Cargo.toml -nt "$binary" || Cargo.lock -nt "$binary" || build.rs -nt "$binary" || -n $(find src preview mobile/web assets -type f -newer "$binary" -print -quit 2>/dev/null) ]]; then
    if ! command -v cargo >/dev/null && [[ -x .local/cargo/bin/cargo ]]; then
        export CARGO_HOME="$PWD/.local/cargo" RUSTUP_HOME="$PWD/.local/rustup"
        export PATH="$CARGO_HOME/bin:$PATH"
    fi
    if [[ -z ${DEVELOPER_DIR:-} && -d /Applications/Xcode.app/Contents/Developer ]]; then
        export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
    fi
    if [[ -z ${GHOSTTY_RELEASE_DIR:-} && -f .local/ghostty/ghostty-vt-1.0.1.xcframework.zip ]]; then
        export GHOSTTY_RELEASE_DIR="$PWD/.local/ghostty"
    fi
    export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-13.0}
    if [[ "$profile" == release ]]; then
        cargo build --locked --release --bin stars
    else
        cargo build --locked --bin stars
    fi
else
    echo "Reusing $binary"
fi

version=$(awk -F '"' '/^version[[:space:]]*=/ {print $2; exit}' Cargo.toml)
version=${version%%[-+]*}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid bundle version." >&2; exit 1; }
identifier=dev.stars.desktop
output=dist/Stars.app
mkdir -p dist
if [[ -L "$output" || ( -e "$output" && $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$output/Contents/Info.plist" 2>/dev/null || true) != "$identifier" ) ]]; then
    echo "Cannot replace an unrelated bundle at $output." >&2
    exit 1
fi

# Keep the last working bundle intact until staging and verification succeed.
stage=$(mktemp -d dist/.stars.XXXXXX)
cleanup() {
    if [[ -d "$stage/previous.app" && ! -e "$output" ]]; then
        mv "$stage/previous.app" "$output"
    fi
    rm -rf -- "$stage"
}
trap cleanup EXIT
app="$stage/Stars.app"
plist="$app/Contents/Info.plist"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Helpers"
install -m 755 "$binary" "$app/Contents/MacOS/Stars"
ln -s ../MacOS/Stars "$app/Contents/Helpers/starsd"
# Build the independent host from the same sources, including when packaging
# a prebuilt debug binary from another machine or Cargo target directory.
arch=$(lipo -archs "$binary")
[[ "$arch" == arm64 || "$arch" == x86_64 ]] || { echo "Unsupported build architecture: $arch" >&2; exit 1; }
helper="$app/Contents/Helpers/StarsPreview"
xcrun --sdk macosx swiftc -swift-version 5 -target "$arch-apple-macosx13.0" -O \
    -module-cache-path "$stage/swift-modules" preview/*.swift -o "$helper"
if [[ -n ${STARS_OTHER_ARCH_BINARY:-} ]]; then
    other=$(lipo -archs "$STARS_OTHER_ARCH_BINARY")
    [[ ( "$arch" == arm64 && "$other" == x86_64 ) || ( "$arch" == x86_64 && "$other" == arm64 ) ]] ||
        { echo 'Expected two different Mac architectures.' >&2; exit 1; }
    xcrun --sdk macosx swiftc -swift-version 5 -target "$other-apple-macosx13.0" -O \
        -module-cache-path "$stage/swift-modules" preview/*.swift -o "$stage/preview-other"
    lipo -create "$helper" "$stage/preview-other" -output "$stage/universal-preview"
    mv "$stage/universal-preview" "$helper"
    lipo -create "$binary" "$STARS_OTHER_ARCH_BINARY" -output "$app/Contents/MacOS/Stars"
    for cpu in arm64 x86_64; do lipo "$app/Contents/MacOS/Stars" -verify_arch "$cpu"; done
fi
codesign --force --sign - --timestamp=none "$helper"
codesign --verify --strict "$helper"
cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleName</key><string>Stars</string>
    <key>CFBundleDisplayName</key><string>Stars</string>
    <key>CFBundleExecutable</key><string>Stars</string>
    <key>CFBundleIdentifier</key><string>$identifier</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict></plist>
PLIST
if [[ -f assets/Stars.icns ]]; then
    install -m 644 assets/Stars.icns "$app/Contents/Resources/Stars.icns"
    plutil -insert CFBundleIconFile -string Stars.icns "$plist"
fi
plutil -lint "$plist"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --verbose=2 "$app"
if [[ -d "$output" ]]; then mv "$output" "$stage/previous.app"; fi
mv "$app" "$output"
echo "Packaged $PWD/$output ($profile)"
