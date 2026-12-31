#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
stage=$(mktemp -d "$1/source.XXXXXXXX")
mkdir -p "$stage/yt-save"
cp -R .github .gitignore Cargo.lock Cargo.toml LICENSE README.md fixtures src packaging yt-save yt-save.cmd "$stage/yt-save/"
cd "$stage"
zip -q -X -r "$root/dist/yt-save-source-new.zip" yt-save -x '*/.DS_Store'
mv "$root/dist/yt-save-source-new.zip" "$root/dist/yt-save-source.zip"
mkdir -p yt-save/upstream
cp "$1/ffmpeg-8.1.4.tar.xz" "$1/x264-pinned.tar.gz" yt-save/upstream/
zip -q -X -r sources.zip yt-save -x '*/.DS_Store'
mv sources.zip "$root/dist/yt-save-sources.zip"
cd "$root/dist"
for file in yt-save-source{,s}.zip; do shasum -a 256 "$file" > "$file.sha256"; done
