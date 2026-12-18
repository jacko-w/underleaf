#!/bin/bash
set -euo pipefail

[[ $(uname -s) == Darwin ]] || { echo "This installer requires macOS." >&2; exit 1; }
cd "$(dirname "$0")/.."
bundle=target/release/bundle/macos/Underleaf.app
destination=${UNDERLEAF_INSTALL_DIR:-}
if [[ -z "$destination" ]]; then
    destination=/Applications
    if [[ ! -w /Applications || -e "$HOME/Applications/Underleaf.app" ]]; then
        destination="$HOME/Applications"
        mkdir -p "$destination"
    fi
fi
app="$destination/Underleaf.app"

is_underleaf() {
    [[ -d "$1" && ! -L "$1" && -x "$1/Contents/MacOS/underleaf" ]] &&
        [[ $(plutil -extract CFBundleIdentifier raw "$1/Contents/Info.plist") == io.github.jacko-w.underleaf ]]
}

if [[ -e "$app" || -L "$app" ]] && ! is_underleaf "$app"; then
    echo "Refusing to replace an unrecognised app or link at $app" >&2
    exit 1
fi

case "${1:-}" in
    "") (cd desktop && npm ci && npm run tauri -- build --bundles app) ;;
    --skip-build) ;;
    *) echo "Usage: scripts/install.sh [--skip-build]" >&2; exit 1 ;;
esac
is_underleaf "$bundle" || { echo "Missing or invalid release bundle." >&2; exit 1; }

# Verify a local copy before touching an existing installation.
stage=$(mktemp -d "$destination/.underleaf.XXXXXXXX")
cleanup() {
    if [[ -d "$stage/previous.app" && ! -e "$app" ]]; then
        mv "$stage/previous.app" "$app" || return
    fi
    rm -rf "$stage"
}
trap cleanup EXIT
ditto "$bundle" "$stage/Underleaf.app"
codesign --force --sign - "$stage/Underleaf.app"
codesign --verify --deep --strict "$stage/Underleaf.app"
if [[ -d "$app" ]]; then
    mv "$app" "$stage/previous.app"
fi
mv "$stage/Underleaf.app" "$app"
echo "Installed $app"
