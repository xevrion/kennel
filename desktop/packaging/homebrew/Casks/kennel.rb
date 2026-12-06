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

  # Only Kennel's own files: its state folder (tabs, settings, undo's copies)
  # and the preferences macOS keeps under its bundle id. Claude and Codex
  # sessions live in their own folders and are never touched.
  zap trash: [
    "~/Library/Application Support/kennel",
    "~/Library/Preferences/io.github.xevrion.kennel.plist",
  ]
end
