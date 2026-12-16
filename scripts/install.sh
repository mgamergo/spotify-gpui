#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
usage() {
    printf '%s\n' 'Usage: scripts/install.sh [--vulkan-icd /absolute/path/to/driver.json]' \
        'Build and install the app, launcher and icon for the current user.'
}

driver=''
case "$#" in
    0) ;;
    1) if [[ $1 == --help ]]; then usage; exit 0; fi
       usage >&2; exit 2 ;;
    2) if [[ $1 != --vulkan-icd || $2 != /*.json || $2 == *:* || ! -f $2 || ! -r $2 ]]; then
           usage >&2; exit 2
       fi
       driver=$2 ;;
    *) usage >&2; exit 2 ;;
esac

bin="$HOME/.local/bin/spotify-gpui"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
icon="$data/icons/hicolor/scalable/apps/spotify-gpui.svg"
desktop="$data/applications/spotify-gpui.desktop"
for path in "$bin" "$data" "$driver"; do
    if [[ -n $path && ! $path =~ ^/[-a-zA-Z0-9_./+\ @]+$ ]]; then
        echo 'Use absolute paths without shell or desktop entry expansion characters.' >&2
        exit 2
    fi
done

exec_arg="\"$bin\""
if [[ -n $driver ]]; then
    exec_arg+=" --vulkan-icd \"$driver\""
fi
cargo build --locked --profile dist
source_file="${CARGO_TARGET_DIR:-target}/dist/spotify-gpui"
test -x "$source_file"
stage=$(mktemp -d)
trap 'rm -f "$stage/spotify-gpui.desktop"; rmdir "$stage"' EXIT
cat >"$stage/spotify-gpui.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=spotify-gpui
Comment=Control Spotify playback and browse your music
Exec=$exec_arg
Icon=spotify-gpui
Terminal=false
Categories=AudioVideo;Audio;Music;Player;
Keywords=Spotify;Music;Controller;
StartupWMClass=spotify-gpui
Actions=Demo;DefaultGPU;

[Desktop Action Demo]
Name=Open offline demo
Exec=$exec_arg --demo

[Desktop Action DefaultGPU]
Name=Use automatic GPU selection
Exec="$bin"
DESKTOP
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$stage/spotify-gpui.desktop"
fi
install -D -m 755 "$source_file" "$bin"
install -D -m 644 assets/spotify-gpui.svg "$icon"
install -D -m 644 "$stage/spotify-gpui.desktop" "$desktop"
printf 'Installed %s\n%s\n%s\n' "$bin" "$icon" "$desktop"
