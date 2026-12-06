cask "kennel" do
  version "0.2.0"
  sha256 "7dd5c771473eec87b0142c2a82962b8e6441ed21e695842858046a6440b4c5ae"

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
