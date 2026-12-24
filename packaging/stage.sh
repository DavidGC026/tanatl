#!/usr/bin/env bash
# Stage an existing production build into a fresh package root.
set -euo pipefail
dest=$(realpath -- "${1:?Falta el directorio temporal}")
[[ -d $dest && $dest != / && ! -e $dest/usr && ! -L $dest/usr ]] || exit 1
cd "$(dirname "$0")/.."
python3 -B packaging/production.py stage "$dest"
install -Dm644 packaging/com.dvguzman.tanatl.desktop "$dest/usr/share/applications/com.dvguzman.tanatl.desktop"
install -Dm644 frontend/assets/brand/app-icon.svg "$dest/usr/share/icons/hicolor/scalable/apps/com.dvguzman.tanatl.svg"
# Off by default. «Conectar celular» turns it on for one user.
install -Dm644 packaging/tanatl-escritorio.service "$dest/usr/lib/systemd/user/tanatl-escritorio.service"
install -Dm644 LICENSE "$dest/usr/share/licenses/tanatl/LICENSE"
