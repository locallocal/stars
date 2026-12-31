#!/usr/bin/env bash
# An explicit official run uses preconfigured Keychain identities and Apple
# notarization. The default local build never submits files to a remote service.
set -euo pipefail
cd "$(dirname "$0")/.."
local_only=1
universal=0
for arg in "$@"; do
  case "$arg" in
    --official) local_only=0 ;;
    --universal) universal=1 ;;
    --help) echo "scripts/release-macos.sh [--universal] [--official]"; exit 0 ;;
    *) echo "Unknown option $arg" >&2; exit 2 ;;
  esac
done
if (( ! local_only )); then
  : "${STARS_DEVELOPER_ID:?Set the full Developer ID Application identity}"
  : "${STARS_NOTARY_PROFILE:?Set the notarytool Keychain profile}"
  [[ "$STARS_DEVELOPER_ID" == "Developer ID Application: "* ]] || { echo "Developer ID Application required" >&2; exit 1; }
  security find-identity -v -p codesigning | grep -F "\"$STARS_DEVELOPER_ID\"" >/dev/null ||
    { echo 'Signing identity not found' >&2; exit 1; }
fi
[[ -z ${CARGO_BUILD_TARGET:-} ]] || { echo 'Unset CARGO_BUILD_TARGET for release builds' >&2; exit 2; }
unset STARS_OTHER_ARCH_BINARY
export MACOSX_DEPLOYMENT_TARGET=13.0
if (( universal )); then
  case "$(rustc -vV | awk '$1=="host:" {print $2}')" in
    aarch64-apple-darwin) other=x86_64-apple-darwin ;;
    x86_64-apple-darwin) other=aarch64-apple-darwin ;;
    *) echo 'Run on macOS' >&2; exit 1 ;;
  esac
  cargo build --locked --release --bin stars --target "$other"
  export STARS_OTHER_ARCH_BINARY="${CARGO_TARGET_DIR:-target}/$other/release/stars"
fi
scripts/package-macos.sh --release
mkdir -p dist
stage=$(mktemp -d dist/.release.XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
app="$stage/Stars.app"
ditto dist/Stars.app "$app"
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
arch=$(lipo -archs "$app/Contents/MacOS/Stars")
if (( universal )); then
  for file in MacOS/Stars Helpers/StarsPreview; do
    for cpu in arm64 x86_64; do lipo "$app/Contents/$file" -verify_arch "$cpu"; done
  done
  arch=universal
fi
suffix=-local
if (( ! local_only )); then
  suffix=""
  for path in "$app/Contents/Helpers/StarsPreview" "$app"; do
    codesign --force --timestamp --options runtime --sign "$STARS_DEVELOPER_ID" "$path"
  done
  codesign --verify --deep --strict --verbose=2 "$app"
  ditto -c -k --sequesterRsrc --keepParent "$app" "$stage/notary.zip"
  xcrun notarytool submit "$stage/notary.zip" --keychain-profile "$STARS_NOTARY_PROFILE" --wait --output-format plist > "$stage/result.plist"
  [[ $(/usr/libexec/PlistBuddy -c 'Print :status' "$stage/result.plist") == Accepted ]] || { echo 'Notarization failed.' >&2; exit 1; }
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
  spctl --assess --type execute --verbose=2 "$app"
fi
name="Stars-v$version-macos-$arch$suffix.zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$stage/$name"
ditto -x -k "$stage/$name" "$stage/check"
verified="$stage/check/Stars.app"
codesign --verify --deep --strict --verbose=2 "$verified"
[[ "$("$verified/Contents/Helpers/starsd" --version)" == "stars $version" ]]
if (( ! local_only )); then xcrun stapler validate "$verified"; fi
mv "$stage/$name" "dist/$name"
(cd dist && shasum -a 256 "$name" > "$name.sha256")
echo "Verified dist/$name"
