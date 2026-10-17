#!/usr/bin/env bash
# Writes .SRCINFO next to a PKGBUILD, in the order makepkg --printsrcinfo
# uses, for machines without makepkg. On Arch, `makepkg --printsrcinfo >
# .SRCINFO` gives the same file and is the one to trust.
#
#   desktop/packaging/aur/srcinfo.sh desktop/packaging/aur/kennel-bin

# pkgver, arch and the rest come from the PKGBUILD this sources.
# shellcheck disable=SC2154
set -euo pipefail

dir=${1:?usage: srcinfo.sh PKGBUILD-folder}
cd "$dir"

(
    # Only kennel's own PKGBUILDs come through here; sourcing one runs no
    # commands, it only sets variables and defines functions.
    # shellcheck disable=SC1091
    source ./PKGBUILD

    attr() {
        local key=$1
        shift
        local value
        for value in "$@"; do
            [ -n "$value" ] && printf '\t%s = %s\n' "$key" "$value"
        done
        return 0
    }
    # Prints KEY = value for each element of the array named KEY, if set.
    list() {
        local key=$1
        declare -p "$key" >/dev/null 2>&1 || return 0
        local -n values=$key
        attr "$key" "${values[@]}"
    }

    sums=(cksums md5sums sha1sums sha224sums sha256sums sha384sums sha512sums b2sums)

    printf 'pkgbase = %s\n' "${pkgbase:-$pkgname}"
    attr pkgdesc "${pkgdesc:-}"
    attr pkgver "$pkgver"
    attr pkgrel "$pkgrel"
    attr epoch "${epoch:-}"
    attr url "${url:-}"
    attr install "${install:-}"
    attr changelog "${changelog:-}"
    for key in arch groups license checkdepends makedepends depends optdepends \
        provides conflicts replaces noextract options backup source validpgpkeys \
        "${sums[@]}"; do
        list "$key"
    done
    for a in "${arch[@]}"; do
        [ "$a" = any ] && continue
        for key in source provides conflicts depends replaces optdepends \
            makedepends checkdepends "${sums[@]}"; do
            list "${key}_$a"
        done
    done
    printf '\npkgname = %s\n' "$pkgname"
) >.SRCINFO

echo "wrote $dir/.SRCINFO"
