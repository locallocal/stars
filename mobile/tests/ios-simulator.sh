#!/bin/bash
# Build and launch only on a freshly-created, disposable iOS simulator.
set -euo pipefail
cd "$(dirname "$0")/.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
mkdir -p .build/test
if [[ "${1:-}" == --packaged ]]; then
  shift
  dest="$(mktemp -d .build/test/packaged-ios.XXXXXX)"
  unzip -q ../dist/Stars-v1.0.0-ios-simulator.zip -d "$dest"
  app="$dest/Stars.app"
  codesign --verify --strict --deep "$app"
else
  xcodebuild -quiet -project ios/Stars.xcodeproj -scheme Stars -destination 'generic/platform=iOS Simulator' \
    -configuration Debug -derivedDataPath .build/ios CODE_SIGN_IDENTITY=- build
  app=".build/ios/Build/Products/Debug-iphonesimulator/Stars.app"
fi
runtime="${1:-$(xcrun simctl list runtimes | awk '/^iOS .* - com.apple.CoreSimulator.SimRuntime.iOS-/ {id=$NF} END {print id}')}"
test -n "$runtime" || { echo 'Install an iOS simulator runtime in Xcode.' >&2; exit 1; }
device="$(xcrun simctl create "Stars test $$" com.apple.CoreSimulator.SimDeviceType.iPhone-16-Pro "$runtime")"
trap 'xcrun simctl shutdown "$device" || true; xcrun simctl delete "$device"' EXIT
xcrun simctl bootstatus "$device" -b
xcrun simctl install "$device" "$app"
xcrun simctl launch "$device" dev.stars.companion
sleep 6
xcrun simctl io "$device" screenshot .build/test/ios.png
