#!/bin/sh
# Writes the PKGBUILD and .SRCINFO of the Arch package symphh-bin for a release.
#
#   packaging/aur/render.sh v0.0.6-beta <sha256 of its Linux .tar.gz> <folder>
set -eu

here=$(cd "$(dirname "$0")" && pwd)
version="${1#v}"
sha256=$2
folder=$3

if [ "${#sha256}" -ne 64 ]; then
    echo "render.sh: '$sha256' is not a SHA-256 checksum" >&2
    exit 1
fi
# Arch versions have no hyphens. 0.0.6beta sorts before 0.0.6; 0.0.6_beta would not.
pkgver=$(printf %s "$version" | tr -d -)

for file in PKGBUILD:PKGBUILD SRCINFO:.SRCINFO; do
    sed -e "s/@PKGVER@/$pkgver/g" -e "s/@VERSION@/$version/g" -e "s/@SHA256@/$sha256/g" \
        "$here/${file%%:*}.in" > "$folder/${file##*:}"
done
