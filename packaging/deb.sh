#!/usr/bin/env bash
# Native build on Debian 13. These revisions are for local validation only.
set -euo pipefail
output=$(realpath -- "${1:?Indica un directorio de salida existente}")
[[ -d $output ]]
revision=${2:-1}
[[ $revision =~ ^[1-9][0-9]*$ ]]
cd "$(dirname "$0")/.."
upstream=$(node -p 'require("./package.json").version')
# Debian sorts a tilde before the corresponding final version.
version="${upstream/-rc./~rc.}-0~qa$revision"
arch=$(dpkg --print-architecture)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
chmod 755 "$stage"
bash packaging/stage.sh "$stage"
install -Dm644 LICENSE "$stage/usr/share/doc/tanatl/copyright"
mkdir -m755 "$stage/DEBIAN"
cat >"$stage/DEBIAN/control" <<CONTROL
Package: tanatl
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: Tanatl <tanatl@localhost.invalid>
Homepage: https://github.com/DavidGC026/tanatl
Depends: bubblewrap, libc6 (>= 2.39), libgcc-s1, libarchive13t64, libgtk-3-0t64, libglib2.0-0t64, libgdk-pixbuf-2.0-0, libcairo2, libdbus-1-3, libwebkit2gtk-4.1-0, libjavascriptcoregtk-4.1-0, libsoup-3.0-0, libvte-2.91-0, libsqlite3-0, tmux
Recommends: gstreamer1.0-plugins-good, gstreamer1.0-libav
Suggests: gvfs-backends, gvfs-fuse, smbclient, sshfs, openssh-client, openssh-server, wayvnc, fuse3, libsecret-tools, ffmpeg, poppler-utils, ark, rclone, wl-clipboard
Description: Explorador de archivos de DVG OS (validación local)
 Gestor de archivos para Linux con pestañas, dos paneles y conexiones de red.
CONTROL
chmod 644 "$stage/DEBIAN/control"
dpkg-deb --root-owner-group --build "$stage" "$output/tanatl_${version}_${arch}.deb"
