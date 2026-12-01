#!/usr/bin/env bash
# Points the Homebrew cask and formula at a release: the version from
# desktop/Cargo.toml, and each file's SHA-256 from that release's SHA256SUMS,
# so neither is ever typed by hand.
#
#   desktop/packaging/homebrew/update.sh                 SHA256SUMS of the release
#                                                        vX.Y.Z on GitHub, a draft too (needs gh)
#   desktop/packaging/homebrew/update.sh dist/SHA256SUMS a SHA256SUMS you have
#
# Then copy Casks/ and Formula/ into the tap; docs/RELEASING.md says how.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
desktop=$(cd "$here/../.." && pwd)
version=$(grep -m1 '^version' "$desktop/Cargo.toml" | cut -d'"' -f2)

die() {
    echo "update.sh: $*" >&2
    exit 1
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

sums=${1:-}
if [ -z "$sums" ]; then
    command -v gh >/dev/null || die "needs gh to fetch SHA256SUMS, or pass the file"
    gh release download "v$version" --repo xevrion/kennel --pattern SHA256SUMS --dir "$work"
    sums=$work/SHA256SUMS
fi
[ -f "$sums" ] || die "$sums is not a file"

# The SHA-256 SHA256SUMS lists for one file name (sha256sum marks a binary
# read with a *).
sha() {
    local sum
    sum=$(awk -v f="$1" '$2 == f || $2 == "*" f { print $1 }' "$sums")
    [[ $sum =~ ^[0-9a-f]{64}$ ]] || die "SHA256SUMS has no SHA-256 for $1"
    echo "$sum"
}

mac=kennel-$version-macos-universal.zip
linux=kennel-desktop-$version-linux-x86_64.tar.xz
mac_sha=$(sha "$mac")
linux_sha=$(sha "$linux")

# Writes sed's output back over the file, the same with GNU and BSD sed.
edit() {
    local file=$1
    shift
    sed -E "$@" "$file" >"$work/edited"
    cat "$work/edited" >"$file"
}

cask=$here/Casks/kennel.rb
formula=$here/Formula/kennel.rb
edit "$cask" \
    -e "s/^  version \"[^\"]*\"/  version \"$version\"/" \
    -e "s/^  sha256 \"[0-9a-f]*\"/  sha256 \"$mac_sha\"/"
edit "$formula" \
    -e "s#^  url \"[^\"]*\"#  url \"https://github.com/xevrion/kennel/releases/download/v$version/$linux\"#" \
    -e "s/^  sha256 \"[0-9a-f]*\"/  sha256 \"$linux_sha\"/"

# A stanza that moved or changed its spelling would be skipped silently.
grep -q "^  version \"$version\"$" "$cask" || die "no version line in $cask"
grep -q "^  sha256 \"$mac_sha\"$" "$cask" || die "no sha256 line in $cask"
grep -q "/v$version/$linux\"$" "$formula" || die "no url line in $formula"
grep -q "^  sha256 \"$linux_sha\"$" "$formula" || die "no sha256 line in $formula"

echo "Homebrew cask and formula now point at Kennel $version"
