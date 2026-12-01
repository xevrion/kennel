#!/usr/bin/env bash
# Points the Scoop manifest and the winget manifests at a release's Windows
# zip, with the version and SHA-256 taken from that release's SHA256SUMS and
# the date from its heading in CHANGELOG.md, so neither is typed by hand.
#
#   desktop/packaging/windows/channels.sh dist/SHA256SUMS
#
# The version is read from the name of the Windows zip SHA256SUMS lists.
# desktop/packaging/windows/test-channels.ps1 installs Kennel from what this
# writes.
#
# Writes:
#   desktop/packaging/scoop/bucket/kennel.json
#   desktop/packaging/winget/manifests/x/Xevrion/Kennel/VERSION/ (three files),
#     removing the folder of any older version: winget-pkgs keeps those, this
#     repository keeps only the newest.
#
# Needs jq. Runs with the bash that comes with Git for Windows too.
set -euo pipefail

sums=${1:?usage: channels.sh SHA256SUMS}
packaging=$(cd "$(dirname "$0")/.." && pwd)
repo=$(cd "$packaging/../.." && pwd)

# sha256sum's lines, with Windows line endings or its binary-mode "*" too.
line=$(tr -d '\r' <"$sums" |
    grep -E '^[0-9a-f]{64} [ *]kennel-[0-9]+\.[0-9]+\.[0-9]+-windows-x86_64\.zip$' | head -n 1 || true)
if [ -z "$line" ]; then
    echo "channels.sh: $sums lists no kennel-X.Y.Z-windows-x86_64.zip" >&2
    exit 1
fi
sha=${line%% *}
zip=${line##* }
zip=${zip#\*}
version=${zip#kennel-}
version=${version%-windows-x86_64.zip}

date=$(sed -n "s/^## $version - \([0-9]\{4\}-[0-9]\{2\}-[0-9]\{2\}\)\$/\1/p" "$repo/CHANGELOG.md")
if [ -z "$date" ]; then
    echo "channels.sh: CHANGELOG.md has no \"## $version - YYYY-MM-DD\" heading" >&2
    exit 1
fi

url="https://github.com/xevrion/kennel/releases/download/v$version/$zip"

# Scoop: only the fields that change with a release; the rest of the
# manifest is written by hand.
scoop="$packaging/scoop/bucket/kennel.json"
jq --indent 4 --arg v "$version" --arg u "$url" --arg h "$sha" \
    '.version = $v | .architecture."64bit".url = $u | .architecture."64bit".hash = $h' \
    "$scoop" >"$scoop.new"
mv "$scoop.new" "$scoop"

# winget: the whole folder, since a new version is a new folder.
root="$packaging/winget/manifests/x/Xevrion/Kennel"
for old in "$root"/*/; do
    [ -d "$old" ] || continue
    [ "$(basename "$old")" = "$version" ] || rm -r "$old"
done
out="$root/$version"
mkdir -p "$out"
id=Xevrion.Kennel
# The newest schema the winget of a year ago reads (1.10 and later): a
# manifest with a newer one makes an older winget warn, and winget validate
# fail. Nothing Kennel's manifests use is newer than 1.10.
schema=1.10.0
upper=$(printf '%s' "$sha" | tr 'a-f' 'A-F')

cat >"$out/$id.yaml" <<EOF
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.version.$schema.schema.json
# Written by desktop/packaging/windows/channels.sh.

PackageIdentifier: $id
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $schema
EOF

cat >"$out/$id.installer.yaml" <<EOF
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.installer.$schema.schema.json
# Written by desktop/packaging/windows/channels.sh.

PackageIdentifier: $id
PackageVersion: $version
# ConPTY, which every tab runs in, arrived in Windows 10 1809.
MinimumOSVersion: 10.0.17763.0
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: kennel-desktop.exe
  PortableCommandAlias: kennel-desktop
# kennel-desktop.exe loads the conpty.dll beside it and that starts
# x64\\OpenConsole.exe, so the command runs from the folder the zip unpacked
# to, put on PATH, rather than through a link in another folder.
ArchiveBinariesDependOnPath: true
Commands:
- kennel-desktop
ReleaseDate: $date
Installers:
- Architecture: x64
  InstallerUrl: $url
  InstallerSha256: $upper
ManifestType: installer
ManifestVersion: $schema
EOF

cat >"$out/$id.locale.en-US.yaml" <<EOF
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.defaultLocale.$schema.schema.json
# Written by desktop/packaging/windows/channels.sh.

PackageIdentifier: $id
PackageVersion: $version
PackageLocale: en-US
Publisher: Yash Bavadiya
PublisherUrl: https://github.com/xevrion
PublisherSupportUrl: https://github.com/xevrion/kennel/issues
PrivacyUrl: https://github.com/xevrion/kennel/blob/main/PRIVACY.md
Author: Yash Bavadiya
PackageName: Kennel
PackageUrl: https://github.com/xevrion/kennel
License: MIT
LicenseUrl: https://github.com/xevrion/kennel/blob/main/LICENSE
Copyright: Copyright (c) 2026 Yash Bavadiya
ShortDescription: Named tabs for your Claude Code, Codex and shell sessions, restored after every restart
Description: |-
  Kennel keeps every coding agent you run in one window, as a sidebar of named tabs. Each tab
  runs the real Claude Code, Codex CLI, your shell or another agent CLI, exactly as it ships.
  Quit, reboot or crash, and every tab comes back with its name and folder, resumed by its
  exact session id. Kennel writes nothing to your Claude or Codex config, never reads login
  tokens, and opens no network connections of its own.
Moniker: kennel
Tags:
- ai
- claude-code
- codex
- coding-agent
- developer-tools
- tabs
- terminal
ReleaseNotesUrl: https://github.com/xevrion/kennel/releases/tag/v$version
InstallationNotes: |-
  Start kennel with kennel-desktop from a new terminal. kennel-desktop.exe isn't code-signed
  yet, so Windows SmartScreen may warn the first time; choose More info, then Run anyway.
ManifestType: defaultLocale
ManifestVersion: $schema
EOF

echo "scoop:  $scoop ($version)"
echo "winget: $out"
