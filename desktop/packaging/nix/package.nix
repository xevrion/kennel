# The released Linux tarball, made to run on Nix: flake.nix at the root of
# the repository builds it, so `nix run github:xevrion/kennel` starts kennel.
# The version and the tarball's checksum come from release.json, which
# update.sh writes from a release's SHA256SUMS.
{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  libxcb,
  libxkbcommon,
  libGL,
  vulkan-loader,
  wayland,
}: let
  release = lib.importJSON ./release.json;
in
  stdenv.mkDerivation (finalAttrs: {
    pname = "kennel";
    inherit (release) version;

    src = fetchurl {
      url = "https://github.com/xevrion/kennel/releases/download/v${finalAttrs.version}/kennel-desktop-${finalAttrs.version}-linux-x86_64.tar.xz";
      inherit (release) sha256;
    };

    nativeBuildInputs = [autoPatchelfHook];

    # What the binary links: libgcc_s, xcb and xkbcommon (with its x11 part).
    buildInputs = [
      stdenv.cc.cc.lib
      libxcb
      libxkbcommon
    ];

    # What it opens with dlopen, which autoPatchelfHook can't see: Vulkan
    # draws the window, on Wayland or X11, and EGL is a fallback. These go in
    # the binary's own search path rather than LD_LIBRARY_PATH, which every
    # shell and agent in kennel's tabs would inherit.
    runtimeDependencies = [
      libGL
      vulkan-loader
      wayland
    ];

    dontConfigure = true;
    dontBuild = true;

    installPhase = ''
      runHook preInstall

      install -Dm755 kennel-desktop $out/bin/kennel-desktop
      install -Dm644 kennel.desktop $out/share/applications/kennel.desktop
      install -Dm644 io.github.xevrion.kennel.metainfo.xml \
        $out/share/metainfo/io.github.xevrion.kennel.metainfo.xml
      install -Dm644 kennel.svg $out/share/icons/hicolor/scalable/apps/kennel.svg
      install -Dm644 kennel-symbolic.svg \
        $out/share/icons/hicolor/symbolic/apps/kennel-symbolic.svg
      for png in icons-png/kennel-*.png; do
        size=$(basename "$png" .png)
        size=''${size#kennel-}
        install -Dm644 "$png" "$out/share/icons/hicolor/''${size}x''${size}/apps/kennel.png"
      done
      install -Dm644 -t $out/share/doc/kennel \
        LICENSE THIRD_PARTY_LICENSES.md THIRD_PARTY_NOTICES.txt NotoColorEmoji-OFL.txt

      runHook postInstall
    '';

    meta = {
      description = "Named tabs for your Claude Code, Codex and shell sessions, restored after every restart";
      homepage = "https://github.com/xevrion/kennel";
      changelog = "https://github.com/xevrion/kennel/blob/v${finalAttrs.version}/CHANGELOG.md";
      # scripts/licenses.sh --spdx: kennel is MIT, the binary also carries
      # the crates' licenses and the emoji font's OFL.
      license = with lib.licenses; [
        mit
        bsd0
        asl20
        bsd2
        bsd3
        cc0
        isc
        mpl20
        unicode-30
        unlicense
        zlib
        ofl
      ];
      sourceProvenance = [lib.sourceTypes.binaryNativeCode];
      platforms = ["x86_64-linux"];
      mainProgram = "kennel-desktop";
    };
  })
