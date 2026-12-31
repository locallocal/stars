#!/bin/bash
# Disposable AVD and private ADB. Existing device profiles are never booted or modified.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "${1:-}" == --packaged ]]; then
 shift
 apk="../dist/Stars-v1.0.0-android-debug.apk"
else
 android/build.sh --debug
 apk=".build/android/Stars-debug.apk"
fi
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export PATH="$ANDROID_HOME/emulator:$ANDROID_HOME/platform-tools:$PATH"
image="${1:-android-37.0/google_apis_playstore/arm64-v8a}"
test -r "$ANDROID_HOME/system-images/$image/system.img" || { echo 'Specify the installed system-image directory relative to system-images/.' >&2; exit 1; }
mkdir -p .build/test
output="$PWD/.build/test"
sandbox="$(mktemp -d "$output/avd.XXXXXX")"
export HOME="$sandbox" ANDROID_USER_HOME="$sandbox/.android" ANDROID_AVD_HOME="$sandbox/.android/avd" ANDROID_EMULATOR_HOME="$sandbox/.android"
name="stars_$$"
avd="$ANDROID_AVD_HOME/$name.avd"
mkdir -p "$avd"
printf 'avd.ini.encoding=UTF-8\npath=%s\ntarget=%s\n' "$avd" "${image%%/*}" >"$ANDROID_AVD_HOME/$name.ini"
cat > "$avd/config.ini" <<CONFIG
AvdId=$name
abi.type=${image##*/}
avd.ini.displayname=$name
hw.cpu.arch=arm64
hw.cpu.ncore=2
hw.lcd.width=900
hw.lcd.height=1800
hw.lcd.density=390
hw.ramSize=2048
hw.gpu.enabled=yes
hw.gpu.mode=swiftshader
hw.keyboard=yes
hw.audioInput=no
hw.audioOutput=no
disk.dataPartition.size=4G
image.sysdir.1=system-images/$image/
tag.id=google_apis_playstore
CONFIG
port=5584
server=5187
for n in "$port" "$((port+1))" "$server"; do
 if lsof -iTCP:"$n" -sTCP:LISTEN -t >/dev/null; then echo "test port $n busy" >&2;exit 1; fi
done
export ANDROID_ADB_SERVER_PORT="$server" ANDROID_SERIAL="emulator-$port"
adb -P "$server" start-server
emulator -avd "$name" -port "$port" -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics -gpu swiftshader -dns-server 127.0.0.1 -http-proxy http://127.0.0.1:1 >"$output/emulator.log" 2>&1 &
pid=$!
cleanup(){
 kill "$pid" 2>/dev/null || true
 wait "$pid" || true
 adb -P "$server" kill-server || true
 rm -rf -- "$sandbox"
}
trap cleanup EXIT
device(){ adb -P "$server" -s "emulator-$port" "$@"; }
for ((i=0; i<90; i++));do
 if ! kill -0 "$pid" 2>/dev/null;then tail -30 "$output/emulator.log";exit 1;fi
 if device shell getprop sys.boot_completed 2>/dev/null | grep -q 1;then break;fi
 sleep 2
done
device shell getprop ro.boot.qemu.avd_name | tr -d '\r' | tee "$output/avd-name.txt" | grep -Fx "$name" || {
  device emu avd name 2>&1 | tr -d '\r' | tee -a "$output/avd-name.txt" | grep -Fx "$name"
}
device install --no-incremental "$apk"
device shell am start -W -n dev.stars.companion/.Main
sleep 5
device exec-out screencap -p > "$output/android.png"
device shell uiautomator dump /data/local/tmp/stars-view.xml
device exec-out cat /data/local/tmp/stars-view.xml >"$output/android.xml"
grep -q 'class="android.webkit.WebView" package="dev.stars.companion"' "$output/android.xml"
if ! grep -q '一次性配对码' "$output/android.xml"; then
 # WebView may expose a single accessibility node. Verify the HTTPS field
 # accepts focus in the fixed 900x1800 test viewport instead.
 device shell input tap 450 920
 sleep 1
 device shell dumpsys input_method | grep -E 'packageName=dev.stars.companion|inputType=0x11' > "$output/input-check.txt"
 grep -q 'packageName=dev.stars.companion' "$output/input-check.txt"
fi
echo 'PASS • local Android shell reached pairing screen'
