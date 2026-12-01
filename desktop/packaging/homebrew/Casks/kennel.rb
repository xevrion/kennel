cask "kennel" do
  version "0.1.0"
  sha256 "b7843dfcc2845096562b3518bf1f32118349aede01432930ada0b4f74595630e"

  url "https://github.com/xevrion/kennel/releases/download/v#{version}/kennel-#{version}-macos-universal.zip"
  name "Kennel"
  desc "Named tabs for your Claude Code, Codex and shell sessions"
  homepage "https://getkennel.dev/"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: :monterey

  # Kennel.app since the rename. An upgrade from a version that installed
  # kennel.app removes that one first, under the name it was installed
  # with, so one bundle is left.
  app "Kennel.app"
  binary "#{appdir}/Kennel.app/Contents/MacOS/kennel-desktop"

  # Kennel is signed ad hoc, not yet with a Developer ID, and macOS kills an
  # ad hoc signed app that carries the quarantine mark, from Finder and from
  # a terminal alike. The one-line install never gets the mark; this gives
  # the cask the same app, after Homebrew has checked its SHA-256.
  postflight_steps do
    run "/usr/bin/xattr",
        args:           ["-dr", "com.apple.quarantine", "{{appdir}}/Kennel.app"],
        writable_paths: ["{{appdir}}/Kennel.app"]
  end

  # Only Kennel's own files: its state folder (tabs, settings, undo's copies)
  # and the preferences macOS keeps under its bundle id. Claude and Codex
  # sessions live in their own folders and are never touched.
  zap trash: [
    "~/Library/Application Support/kennel",
    "~/Library/Preferences/io.github.xevrion.kennel.plist",
  ]

  caveats <<~EOS
    Kennel is not signed with an Apple Developer ID or notarized yet. This
    cask removed the quarantine mark from Kennel.app so macOS opens it.
  EOS
end
