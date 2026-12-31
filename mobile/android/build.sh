#!/bin/bash
# Build with the stock SDK only. No Maven, Gradle plugin or network required.
set -euo pipefail
cd "$(dirname "$0")"
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
tools="$sdk/build-tools/${STARS_ANDROID_TOOLS:-36.0.0}"
android="$sdk/platforms/android-${STARS_ANDROID_API:-35}/android.jar"
if [[ -z "${JAVA_HOME:-}" && -d '/Applications/Android Studio.app/Contents/jbr/Contents/Home' ]]; then
 export JAVA_HOME='/Applications/Android Studio.app/Contents/jbr/Contents/Home'
fi
export PATH="$JAVA_HOME/bin:$tools:$PATH"
out="../.build/android"
mkdir -p "$out"
work="$(mktemp -d "$out/build.XXXXXX")"
trap 'rm -rf -- "$work"' EXIT
mkdir "$work/gen" "$work/classes" "$work/dex"
aapt2 compile --dir res -o "$work/res.zip"
aapt2 link -I "$android" --manifest AndroidManifest.xml -A ../web --java "$work/gen" -o "$work/base.apk" "$work/res.zip"
javac -encoding UTF-8 -source 8 -target 8 -Xlint:-options -bootclasspath "$android:$tools/core-lambda-stubs.jar" -d "$work/classes" src/dev/stars/companion/*.java "$work/gen/dev/stars/companion/R.java"
jar cf "$work/classes.jar" -C "$work/classes" .
d8 --min-api 26 --lib "$android" --output "$work/dex" "$work/classes.jar"
zip -qj "$work/base.apk" "$work/dex/classes.dex"
zipalign -f -p 4 "$work/base.apk" "$out/Stars-unsigned.apk"
if [[ "${1:-}" == --debug ]]; then
  umask 077
  key="$out/development.jks"
  if [[ ! -f "$key" ]]; then
    keytool -genkeypair -keystore "$key" -storepass android -keypass android -alias development -keyalg RSA -keysize 2048 -validity 365 -dname "CN=Local Development"
  fi
  apksigner sign --ks "$key" --ks-pass pass:android --out "$out/Stars-debug.apk" "$out/Stars-unsigned.apk"
  apksigner verify --verbose "$out/Stars-debug.apk"
fi
ls -lh "$out"/*.apk
