class Kennel < Formula
  desc "Named tabs for your Claude Code, Codex and shell sessions"
  homepage "https://getkennel.dev/"
  url "https://github.com/xevrion/kennel/releases/download/v0.1.0/kennel-desktop-0.1.0-linux-x86_64.tar.xz"
  sha256 "7ea3a385338b73d4155b7e873e3232fc9723bb10187ac3cb1e296445713de1b3"
  # The binary also carries the Rust crates and the emoji font listed in
  # THIRD_PARTY_LICENSES.md; this is scripts/licenses.sh --spdx.
  license all_of: [
    "MIT", "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "CC0-1.0", "ISC",
    "MPL-2.0", "Unicode-3.0", "Unlicense", "Zlib", "OFL-1.1"
  ]

  livecheck do
    url :stable
    strategy :github_latest
  end

  # The prebuilt release, linked against the system's own glibc, libxcb and
  # libxkbcommon, which every Linux desktop has.
  depends_on arch: :x86_64
  depends_on :linux

  def install
    bin.install "kennel-desktop"
    # A desktop session's PATH seldom has Homebrew on it.
    inreplace "kennel.desktop", "Exec=kennel-desktop", "Exec=#{opt_bin}/kennel-desktop"
    (share/"applications").install "kennel.desktop"
    (share/"metainfo").install "io.github.xevrion.kennel.metainfo.xml"
    (share/"icons/hicolor/scalable/apps").install "kennel.svg"
    (share/"icons/hicolor/symbolic/apps").install "kennel-symbolic.svg"
    Dir["icons-png/kennel-*.png"].each do |png|
      size = File.basename(png, ".png").delete_prefix("kennel-")
      (share/"icons/hicolor/#{size}x#{size}/apps").install png => "kennel.png"
    end
  end

  def caveats
    <<~EOS
      Your desktop's app menu doesn't look in Homebrew's folders. To find
      kennel there, link its launcher and icon into your own:
        mkdir -p ~/.local/share/applications ~/.local/share/icons/hicolor/scalable/apps
        ln -sf #{opt_share}/applications/kennel.desktop ~/.local/share/applications/
        ln -sf #{opt_share}/icons/hicolor/scalable/apps/kennel.svg ~/.local/share/icons/hicolor/scalable/apps/
      Or start it from a terminal with: kennel-desktop
    EOS
  end

  test do
    assert_equal "kennel-desktop #{version}", shell_output("#{bin}/kennel-desktop --version").strip
  end
end
