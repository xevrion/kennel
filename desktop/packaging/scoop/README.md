# Scoop

`bucket/kennel.json` is the manifest for a Scoop bucket at
`github.com/xevrion/scoop-bucket`, which holds it at the same path,
`bucket/kennel.json`. Once that repository exists, installing is

```powershell
scoop bucket add xevrion https://github.com/xevrion/scoop-bucket
scoop install xevrion/kennel
```

Scoop unpacks the Windows zip as it is, so `kennel-desktop.exe` keeps
`conpty.dll` and `x64\OpenConsole.exe` beside it. It puts a `kennel-desktop`
shim on PATH and a kennel entry in the Start menu (under Scoop Apps), which
`post_install` sets to start in your home folder, since kennel opens new tabs
in the folder it started in. Nothing is persisted: kennel keeps its tabs and
settings in `%LOCALAPPDATA%\kennel`, outside Scoop's folders, so
`scoop update` and `scoop uninstall` leave them alone.

`version`, the URL and the hash are written by
`desktop/packaging/windows/channels.sh dist/SHA256SUMS` at a release, never by
hand. The bucket can also update itself: `checkver` finds the newest GitHub
release and `autoupdate` reads the zip's hash from its SHA256SUMS, which
`desktop/packaging/windows/test-channels.ps1` checks gives the same manifest.

Checked here against Scoop's schema:

```sh
uvx check-jsonschema --schemafile https://raw.githubusercontent.com/ScoopInstaller/Scoop/master/schema.json bucket/kennel.json
```

and on Windows, installed, started with `--version` and removed for real, by
`desktop/packaging/windows/test-channels.ps1`.

## The maintainer's step

Make the `xevrion/scoop-bucket` repository and copy `bucket/kennel.json` into
it at each release. Until it exists, neither the README nor the site names
Scoop.
