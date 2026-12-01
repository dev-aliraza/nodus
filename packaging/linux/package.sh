#!/usr/bin/env bash
# Package a native release binary on Ubuntu 24.04, with its linked library dependencies.
set -euo pipefail
export LC_ALL=C

if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo "usage: package.sh <nodus binary> [output directory, default dist]" >&2
    exit 2
fi
binary=$(realpath "$1")
mkdir -p "${2:-dist}"
out=$(realpath "${2:-dist}")
root=$(cd "$(dirname "$0")/../.." && pwd)
arch=$(dpkg --print-architecture)
case "$arch" in
    amd64) asset_arch=x64; machine="Advanced Micro Devices X86-64" ;;
    arm64) asset_arch=arm64; machine="AArch64" ;;
    *) echo "Unsupported desktop package architecture: $arch" >&2; exit 1 ;;
esac
if [[ $(readelf -h "$binary" | awk -F ': *' '/Machine:/ {print $2}') != "$machine" ]]; then
    echo "Expected a native $arch executable at $binary" >&2
    exit 1
fi

pkgid=$(cargo pkgid --locked --manifest-path "$root/Cargo.toml" -p nodus)
version=${pkgid##*[#@]}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
stage=debian/nodus
id=dev.saleem.nodus
install -Dm755 "$binary" "$stage/usr/bin/nodus"
install -Dm644 "$root/packaging/linux/$id.desktop" "$stage/usr/share/applications/$id.desktop"
install -Dm644 "$root/build/icon.svg" "$stage/usr/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 "$root/LICENSE" "$stage/usr/share/doc/nodus/copyright"

install -m644 "$root/packaging/linux/control" debian/control
cat > debian/changelog <<CHANGELOG
nodus ($version) noble; urgency=medium

  * Nodus desktop release $version.

 -- Nodus contributors <noreply@github.com>  $(date -R)
CHANGELOG
mkdir -p "$stage/DEBIAN"
dpkg-shlibdeps "$stage/usr/bin/nodus"
dpkg-gencontrol -pnodus -P"$stage"
dpkg-deb --root-owner-group --build "$stage" "$out/Nodus-linux-$asset_arch.deb"
