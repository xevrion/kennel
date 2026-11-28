# winget

`manifests/x/xevrion/kennel/VERSION/` is the folder that goes into
[winget-pkgs](https://github.com/microsoft/winget-pkgs) at the same path, for
the package `xevrion.kennel`: a portable install of the Windows zip, with
`kennel-desktop` on PATH. winget unpacks the whole zip and puts that folder on
PATH rather than linking the exe from another folder
(`ArchiveBinariesDependOnPath`), since kennel-desktop.exe loads the
`conpty.dll` beside it and that starts `x64\OpenConsole.exe`. winget makes no
Start menu entry for a portable package; `kennel-desktop` starts kennel from
any new terminal.

Nothing here is typed by hand at a release. `desktop/packaging/windows/channels.sh
dist/SHA256SUMS` writes the folder for the version in that SHA256SUMS, with the
zip's SHA-256 and the date from CHANGELOG.md, and removes the older one:
winget-pkgs keeps every version, this repository keeps only the newest.

Checked here against the official schemas (1.10.0, which winget 1.10 and
newer read):

```sh
uvx check-jsonschema --schemafile https://raw.githubusercontent.com/microsoft/winget-cli/master/schemas/JSON/manifests/v1.10.0/manifest.installer.1.10.0.json \
  manifests/x/xevrion/kennel/*/xevrion.kennel.installer.yaml
```

and on Windows, installed and removed for real, by
`desktop/packaging/windows/test-channels.ps1` (`winget validate`, then
`winget install --manifest`).

## The maintainer's step

Publishing is a pull request to microsoft/winget-pkgs that adds this folder,
once the release's files are on GitHub. With
[wingetcreate](https://github.com/microsoft/winget-create) that is
`wingetcreate submit manifests/x/xevrion/kennel/X.Y.Z`, or the folder can be
copied into a fork of winget-pkgs by hand. Their checks download the zip and
compare its SHA-256, so the PR goes in only after the release is published.
Until that PR is merged, `winget install --id xevrion.kennel -s winget`, the
command the README and the site print, finds nothing; the install-test
workflow's live mode reports it as not yet published.
