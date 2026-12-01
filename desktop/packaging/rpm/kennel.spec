# Repackages the release tarball (package.sh) as an .rpm for Fedora, RHEL
# and openSUSE. release.sh runs it as:
#   rpmbuild -bb --define "kennel_version 0.1.0" --define "kennel_license MIT AND ..." \
#       --define "_sourcedir dist" kennel.spec
# The binary inside is already built and stripped, so there is nothing to
# compile here. rpm works out the shared libraries it links from the binary;
# the ones GPUI opens at runtime are listed by hand below.

%global debug_package %{nil}
# package.sh stripped the binary already; stripping it again would change its
# bytes, and the .rpm should carry the same binary as the tarball and .deb.
%global __strip /bin/true
# No /usr/lib/.build-id links: there is no debuginfo package to pair with.
%global _build_id_links none
%global tarball kennel-desktop-%{kennel_version}-linux-%{_arch}
# Fedora's rpm defines this; the rpmbuild Ubuntu ships, which the release
# workflow builds with, doesn't.
%{!?_metainfodir:%global _metainfodir %{_datadir}/metainfo}

Name:           kennel
Version:        %{kennel_version}
Release:        1%{?dist}
Summary:        Named tabs for your Claude Code, Codex and shell sessions
# kennel is MIT and the bundled emoji font OFL-1.1; the Rust crates compiled
# into the binary add the rest. release.sh passes the whole SPDX expression
# from `scripts/licenses.sh --spdx`; the crates and their license texts are
# in THIRD_PARTY_LICENSES.md and THIRD_PARTY_NOTICES.txt.
License:        %{kennel_license}
URL:            https://github.com/xevrion/kennel
Source0:        https://github.com/xevrion/kennel/releases/download/v%{version}/%{tarball}.tar.xz
ExclusiveArch:  x86_64 aarch64

# Opened with dlopen, so rpm cannot see them in the binary. By soname, not
# package name, so the same .rpm resolves on Fedora and openSUSE.
Requires:       libvulkan.so.1()(64bit)
Requires:       libwayland-client.so.0()(64bit)
Requires:       hicolor-icon-theme
Recommends:     mesa-vulkan-drivers
# The terminal's font; without it the grid takes another monospace family.
Recommends:     jetbrains-mono-fonts

%description
Kennel keeps every coding agent you run in one window, as a sidebar of named
tabs. Each tab runs the real Claude Code, Codex CLI, your shell or another
agent CLI, and comes back after a restart in the same session, resumed by
its exact session id. Native, built with Rust and GPUI; it opens no network
connections of its own.

%prep
%setup -q -n %{tarball}

%build
# Nothing to build: the tarball carries the release binary.

%install
install -Dm755 kennel-desktop %{buildroot}%{_bindir}/kennel-desktop
install -Dm644 kennel.desktop %{buildroot}%{_datadir}/applications/kennel.desktop
install -Dm644 io.github.xevrion.kennel.metainfo.xml \
    %{buildroot}%{_metainfodir}/io.github.xevrion.kennel.metainfo.xml
install -Dm644 kennel.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/kennel.svg
install -Dm644 kennel-symbolic.svg \
    %{buildroot}%{_datadir}/icons/hicolor/symbolic/apps/kennel-symbolic.svg
for png in icons-png/kennel-*.png; do
    size=$(basename "$png" .png)
    size=${size#kennel-}
    install -Dm644 "$png" %{buildroot}%{_datadir}/icons/hicolor/${size}x${size}/apps/kennel.png
done

%files
%license LICENSE THIRD_PARTY_LICENSES.md THIRD_PARTY_NOTICES.txt NotoColorEmoji-OFL.txt
%{_bindir}/kennel-desktop
%{_datadir}/applications/kennel.desktop
%{_metainfodir}/io.github.xevrion.kennel.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/kennel.svg
%{_datadir}/icons/hicolor/symbolic/apps/kennel-symbolic.svg
%{_datadir}/icons/hicolor/*/apps/kennel.png
