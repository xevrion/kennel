# Releasing kennel

For the maintainer. What a version means, what never breaks and what a
release updates are in [AGENTS.md](../AGENTS.md) ("Versions and releases");
this page has the commands. A release is a git tag `vX.Y.Z` and a GitHub
release carrying the files `desktop/packaging/release.sh` makes. Release
versions are plain `X.Y.Z`: rpm and pacman have no room for a `-beta`.

1. **Bump the version** in `desktop/Cargo.toml` and the root `Cargo.toml`
   (the core library keeps the same number), then run `cargo build` from `desktop/`
   so `Cargo.lock` follows. Add a `<release version="X.Y.Z" date="...">`
   with a line or two of notes at the top of `<releases>` in
   `desktop/packaging/io.github.xevrion.kennel.metainfo.xml`, and turn
   "Unreleased" in `CHANGELOG.md` into `## X.Y.Z - YYYY-MM-DD` with a new
   empty "Unreleased" above it. If dependencies changed, run
   `scripts/licenses.sh`. Run `scripts/check.sh --all` and commit.
2. **Build the packages** from a clean checkout of that commit:
   `desktop/packaging/release.sh`. It refuses to run with uncommitted
   changes, while `THIRD_PARTY_LICENSES.md` or `THIRD_PARTY_NOTICES.txt` is
   out of date, or when the binary reports another version, and leaves in
   `dist/`:
   - `kennel-desktop-X.Y.Z-linux-x86_64.tar.xz`
   - `kennel_X.Y.Z_amd64.deb`
   - `kennel-X.Y.Z-1.x86_64.rpm`
   - `SHA256SUMS`

   It needs `rpmbuild`, `jq`, `ar` and `xz`, but not dpkg. The binary runs
   on the glibc it was built against or newer (2.39 from Fedora 43); the
   script prints it. Building inside an older distro reaches more people.
   Before uploading, try the `.deb` in a throwaway container:

   ```sh
   podman run --rm -it -v ./dist:/d:ro,Z ubuntu:24.04 bash
   # then, inside it:
   apt-get update && apt-get install -y /d/kennel_X.Y.Z_amd64.deb && kennel-desktop --version
   ```
3. **Commit the AUR update.** `release.sh` set `pkgver` and the tarball's
   checksum in `desktop/packaging/aur/kennel-bin/PKGBUILD` and rewrote its
   `.SRCINFO`. Commit both as "Release X.Y.Z". For a release built by
   `release.yml` instead, run `desktop/packaging/aur/update.sh SHA256SUMS` on
   that release's `SHA256SUMS` once it is published, which does the same.
4. **Tag and publish**, with the changelog section as the notes:

   ```sh
   git tag -a vX.Y.Z -m "kennel X.Y.Z"
   git push origin main vX.Y.Z
   gh release create vX.Y.Z dist/kennel-desktop-X.Y.Z-linux-x86_64.tar.xz \
     dist/kennel_X.Y.Z_amd64.deb dist/kennel-X.Y.Z-1.x86_64.rpm dist/SHA256SUMS \
     --title "kennel X.Y.Z" --notes-file <the changelog section>
   ```

   Upload exactly the files from that run: the AUR checksum is for that
   tarball, and a second build produces a different binary.

   The AppImage is made from that same tarball, on Linux x86_64:

   ```sh
   desktop/packaging/appimage/build.sh dist/kennel-desktop-X.Y.Z-linux-x86_64.tar.xz
   (cd dist && sha256sum -- *.tar.xz *.deb *.rpm *.AppImage > SHA256SUMS)
   ```

   and goes up with the others, `dist/kennel-X.Y.Z-linux-x86_64.AppImage`.
   The script fetches appimagetool and the AppImage runtime at the versions
   and checksums written at its top, and checks the AppImage's `--version`.
   A release made by `release.yml` builds it in the Linux job and lists it
   in `SHA256SUMS` itself. For a release made before the AppImage existed,
   run the `linux-packages` workflow by hand with its version: the AppImage
   is in the run's artifacts.
5. **Update the AUR.** On an Arch machine or container, for `kennel-bin`
   every release, and for `kennel-git` only when its PKGBUILD changes:

   ```sh
   git clone ssh://aur@aur.archlinux.org/kennel-bin.git
   cp desktop/packaging/aur/kennel-bin/PKGBUILD kennel-bin/
   cd kennel-bin
   makepkg --printsrcinfo > .SRCINFO   # trust this over the generated one
   makepkg -si && namcap PKGBUILD *.pkg.tar.zst
   git add PKGBUILD .SRCINFO && git commit -m "Update to X.Y.Z" && git push
   ```

   Off Arch, `desktop/packaging/aur/srcinfo.sh` writes a `.SRCINFO` from a
   PKGBUILD the same way.
6. **Update the Homebrew tap** (`xevrion/homebrew-tap`: the macOS cask and
   the Linux formula), once the release carries its `SHA256SUMS` (a draft
   is enough for `gh`):

   ```sh
   desktop/packaging/homebrew/update.sh     # or update.sh path/to/SHA256SUMS
   git commit -am "Homebrew installs X.Y.Z"
   git clone git@github.com:xevrion/homebrew-tap.git
   cp -R desktop/packaging/homebrew/Casks desktop/packaging/homebrew/Formula \
     desktop/packaging/homebrew/README.md homebrew-tap/
   cd homebrew-tap && git add -A && git commit -m "kennel X.Y.Z" && git push
   ```

   Push it only once the release is published: the cask and formula
   download from its public URL. Then check it on a Mac
   (`brew update && brew upgrade --cask kennel && kennel-desktop --version`,
   `brew audit --cask --strict --online xevrion/tap/kennel`) and on Linux
   (`brew upgrade kennel && brew test kennel`).
7. **Update Scoop and winget**, once the release is published (both download
   the zip from it). From the release's own `SHA256SUMS`:

   ```sh
   gh release download vX.Y.Z -p SHA256SUMS -D /tmp/kennel-X.Y.Z
   desktop/packaging/windows/channels.sh /tmp/kennel-X.Y.Z/SHA256SUMS
   ```

   That sets the version, URL and SHA-256 in
   `desktop/packaging/scoop/bucket/kennel.json` and writes
   `desktop/packaging/winget/manifests/x/Xevrion/Kennel/X.Y.Z/`, with the date
   from CHANGELOG.md. Commit them as "Scoop and winget point at X.Y.Z". On a
   Windows machine you can throw away, `pwsh
   desktop/packaging/windows/test-channels.ps1` installs Scoop and winget if
   they are missing, turns on winget's local manifests, installs kennel
   through both from these manifests, starts it with `--version`, checks
   Scoop's autoupdate finds the same release, and uninstalls it; the release
   workflow's `windows-channels` job runs it against the build before it is
   published. Then copy `bucket/kennel.json` into the `xevrion/scoop-bucket`
   repository, and open a pull request to microsoft/winget-pkgs that adds the
   version's folder (`desktop/packaging/winget/README.md`).
8. **Point the Nix package at it**, once the release is published (the flake
   on `main` downloads the tarball from the release page, so before that
   `nix run github:xevrion/kennel` would fail):

   ```sh
   gh release download vX.Y.Z -p SHA256SUMS -D /tmp/kennel-X.Y.Z
   desktop/packaging/nix/update.sh /tmp/kennel-X.Y.Z/SHA256SUMS
   git commit -m "The Nix package installs X.Y.Z" desktop/packaging/nix/release.json
   ```

   The `linux-packages` workflow builds and starts it on the push. Now and
   then, `nix flake update` moves `flake.lock` to a newer nixpkgs; that
   workflow checks it the same way.

9. **Check every way to install it.** Run the `install-test` workflow by hand
   with the new version (Actions > install-test > Run workflow). Each job
   installs kennel one way from the published release (the one-line installers,
   every release file, the AppImage, Homebrew on macOS and Linux, Scoop, winget,
   Nix, makepkg on kennel-bin) and checks `kennel-desktop --version`. The
   Homebrew, Scoop, winget and Nix jobs install from the files in this
   repository, so run it after steps 3 and 6 to 8 are committed and pushed.

## Signing the Mac build

The release workflow's `macos` job signs `Kennel.app` with a Developer ID
Application certificate under the hardened runtime, has Apple notarize the
zip (`xcrun notarytool submit --wait`), staples the ticket to the app and
zips it again, then checks it with `codesign --verify --deep --strict`,
`stapler validate` and `spctl -a -vv`. A notarization that ends in any
status but Accepted fails the job, with Apple's log printed. It signs only
when every secret and the variable below are set; without them the app is
signed ad hoc, as 0.1.0 was, and the run carries a warning saying so.

These are the names HatchZip's workflow uses, so the same values can be
copied over. Add them under Settings > Secrets and variables > Actions:

| Kind | Name | Value |
|---|---|---|
| Secret | `MACOS_CERT_P12` | The Developer ID Application certificate and its private key, as a base64 `.p12` |
| Secret | `MACOS_CERT_PASSWORD` | The `.p12` export password |
| Secret | `APPLE_API_KEY_P8` | The App Store Connect API key, the contents of `AuthKey_<id>.p8` |
| Secret | `APPLE_API_KEY_ID` | The API key's Key ID |
| Secret | `APPLE_API_ISSUER_ID` | The API key's Issuer ID |
| Variable | `APPLE_TEAM_ID` | The 10-character Team ID (`YUM7LHFL47`) |

The certificate goes into a keychain the job creates with a random password
and deletes when it ends, pass or fail; the `.p12` and `.p8` are written to
the runner's temporary folder, readable only by the job, and removed after
use. The identity is picked by the Team ID, so a certificate of another team
fails the job. Run the workflow by hand on a branch once the secrets are in,
and check that the Mac job says "Signing with the Developer ID certificate
and notarizing" and passes "Check the signature".

On a Mac, `desktop/packaging/macos/build.sh` signs with the first Developer
ID Application identity in the keychain on its own (`KENNEL_SIGN_IDENTITY`
names another, `-` asks for ad hoc), but doesn't notarize.

`latest.json` is still to come (TODO.md, "Ready to install"); this page grows
with it.
