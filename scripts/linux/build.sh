#!/usr/bin/env bash
# Native GNU/Linux desktop build. No package manager, key generation or upload.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd -P)
root=$(cd "$here/../.." && pwd -P)
cd "$root"
fail() { printf 'stars · %s\n' "$*" >&2; exit 1; }
usage() {
    printf '%s\n' 'build.sh [--check] [--offline] [--deb] [--unsigned]' \
      'Release builds need STARS_SIGNING_KEY and STARS_VERIFY_KEY (RSA/ECDSA PEM).' \
      'Use --unsigned for development only.'
}
unsigned=0; deb=0; check=0; offline=0
for option in "$@"; do
    case "$option" in
        --unsigned) unsigned=1 ;;
        --check) check=1 ;;
        --offline) offline=1 ;;
        --deb) deb=1 ;;
        --help|-h) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done
[[ $(uname -s) = Linux ]] || fail 'Run this build on GNU/Linux.'
required=(cargo rustc cc c++ ar pkg-config python3 tar gzip openssl install ldd)
if ((deb)); then required+=(dpkg-deb); fi
for tool in "${required[@]}"; do command -v "$tool" >/dev/null || fail "Missing tool: $tool"; done
target=$(rustc -vV | awk '$1=="host:" {print $2}')
case "$target" in
    x86_64-unknown-linux-gnu) arch=x86_64; debarch=amd64 ;;
    aarch64-unknown-linux-gnu) arch=aarch64; debarch=arm64 ;;
    *) fail "Expected x86_64 or aarch64 GNU/Linux. Got $target." ;;
esac
for dep in x11 xcb xkbcommon xkbcommon-x11 wayland-client fontconfig freetype2; do
    pkg-config --exists "$dep" || fail "Missing development files: $dep"
done
[[ -z ${DOCS_RS:-} ]] || fail 'Unset DOCS_RS for a real native build.'
if [[ -n ${GHOSTTY_VT_LIB_DIR:-} ]]; then
    [[ -r "$GHOSTTY_VT_LIB_DIR/libghostty-vt.a" && ${GHOSTTY_VT_LIB_SHA256:-} =~ ^[A-Fa-f0-9]{64}$ ]] ||
        fail 'Provide libghostty-vt.a and its trusted GHOSTTY_VT_LIB_SHA256.'
else
    zig=${ZIG:-zig}
    command -v "$zig" >/dev/null || fail 'Install Zig 0.17.x or supply the pinned Ghostty static library.'
    [[ $("$zig" version) = 0.17.* ]] || fail 'This Ghostty pin needs Zig 0.17.x.'
    if ((offline)); then
        [[ -f "${GHOSTTY_SOURCE_DIR:-}/build.zig" && -d "${GHOSTTY_ZIG_SYSTEM_DIR:-}" ]] ||
            fail 'Offline Zig builds need GHOSTTY_SOURCE_DIR and GHOSTTY_ZIG_SYSTEM_DIR.'
    fi
fi
if ((!unsigned)); then
    [[ -f ${STARS_SIGNING_KEY:-} && -f ${STARS_VERIFY_KEY:-} ]] ||
        fail 'Supply signing and verification key paths or specify --unsigned.'
fi
flags=(--locked)
if ((offline)); then flags+=(--offline); fi
metadata=$(cargo metadata "${flags[@]}" --no-deps --format-version 1)
version=$(python3 -c 'import json,sys;print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="stars"))' <<< "$metadata")
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][A-Za-z0-9.-]+)?$ ]] || fail 'Unsupported version.'
target_dir=$(python3 -c 'import json,sys;print(json.load(sys.stdin)["target_directory"])' <<< "$metadata")
printf 'Stars %s · %s · X11 + Wayland\n' "$version" "$target"
if ((check)); then exit 0; fi
cargo build "${flags[@]}" --target "$target" --release --features desktop --bin stars
bin="$target_dir/$target/release/stars"
[[ -x $bin ]] || fail 'No desktop executable.'
[[ $("$bin" --version) = "stars $version" ]] || fail 'Executable version mismatch.'
linked=$(ldd "$bin")
if grep -q 'not found' <<< "$linked"; then printf '%s\n' "$linked" >&2; fail 'Unresolved dynamic libraries.'; fi
out="$root/dist/linux/$arch"
if ((unsigned)); then out="$out/unsigned"; fi
mkdir -p "$out"
stage=$(mktemp -d "$out/.stars.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
tree="$stage/package"
install -Dm755 "$bin" "$tree/usr/bin/stars"
ln -s stars "$tree/usr/bin/starsd"
install -Dm755 "$here/stars-desktop" "$tree/usr/bin/stars-desktop"
install -Dm644 "$here/dev.stars.Stars.desktop" "$tree/usr/share/applications/dev.stars.Stars.desktop"
install -Dm644 "$here/dev.stars.Stars.svg" "$tree/usr/share/icons/hicolor/scalable/apps/dev.stars.Stars.svg"
install -Dm644 "$root/docs/hosts.md" "$tree/usr/share/doc/stars/hosts.md"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$tree/usr/share/applications/dev.stars.Stars.desktop"; fi
base="stars-$version-linux-$arch"
artifacts=("$base.tar.gz")
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" \
    -C "$tree" -cf - usr | gzip -n -9 > "$stage/$base.tar.gz"
if ((deb)); then
    mkdir "$tree/DEBIAN"
    cat > "$tree/DEBIAN/control" <<META
Package: stars
Version: $version
Architecture: $debarch
Maintainer: Stars maintainers
Section: devel
Priority: optional
Depends: libc6, libgcc-s1, libstdc++6, libfontconfig1, libfreetype6, libx11-6, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libvulkan1, libssl3 | libssl3t64
Recommends: git, openssh-client, xdg-desktop-portal, fonts-noto-cjk
Description: Stars native desktop workspace for CLI agents
META
    dpkg-deb --root-owner-group --build "$tree" "$stage/$base.deb"
    dpkg-deb --info "$stage/$base.deb" >/dev/null
    artifacts+=("$base.deb")
fi
for file in "${artifacts[@]}"; do
    if ((!unsigned)); then
        openssl dgst -sha256 -sign "$STARS_SIGNING_KEY" -out "$stage/$file.sig" "$stage/$file"
        "$here/verify.sh" "$stage/$file" "$STARS_VERIFY_KEY"
    fi
done
for file in "${artifacts[@]}"; do
    mv -- "$stage/$file" "$out/$file"
    if ((!unsigned)); then mv -- "$stage/$file.sig" "$out/$file.sig"; fi
    printf '%s\n' "$out/$file"
done
