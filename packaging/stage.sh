#!/usr/bin/env bash
# Stage an existing production build into a fresh package root.
set -euo pipefail
dest=$(realpath -- "${1:?Falta el directorio temporal}")
[[ -d $dest && $dest != / && ! -e $dest/usr && ! -L $dest/usr ]] || exit 1
cd "$(dirname "$0")/.."
binary=src-tauri/target/release/tanatl
[[ -x $binary ]]
if LC_ALL=C grep -aEq 'FLUENT_SMOKE_ROOT|smoke_report|qa-duration' "$binary"; then
    echo 'El binario contiene el arnés QA' >&2
    exit 1
fi
install -Dm755 "$binary" "$dest/usr/bin/tanatl"
install -Dm644 packaging/com.dvguzman.tanatl.desktop "$dest/usr/share/applications/com.dvguzman.tanatl.desktop"
install -Dm644 frontend/assets/brand/app-icon.svg "$dest/usr/share/icons/hicolor/scalable/apps/com.dvguzman.tanatl.svg"
install -Dm644 LICENSE "$dest/usr/share/licenses/tanatl/LICENSE"
