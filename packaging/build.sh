#!/usr/bin/env bash
# Run on macOS from the project root.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
work=${YT_SAVE_WORK:-"$root/target/standalone"}
export MACOSX_DEPLOYMENT_TARGET=12.0
mkdir -p "$work" dist
work=$(cd "$work" && pwd)
fetch() {
    local file=$work/$1
    if [[ ! -f $file ]]; then
        if [[ -f upstream/$1 ]]; then
            cp "upstream/$1" "$file"
        else
            curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 "$3" -o "$file.tmp"
            mv "$file.tmp" "$file"
        fi
    fi
    echo "$2  $file" | shasum -a 256 -c -
}
fetch ffmpeg-8.1.4.tar.xz 8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac https://ffmpeg.org/releases/ffmpeg-8.1.4.tar.xz
fetch x264-pinned.tar.gz cd71a7515b0e9a012e1ac9b1f8415bebcaf6fc97d4db32286642ac4c0fbe24f9 https://code.videolan.org/videolan/x264/-/archive/b35605ace3ddf7c1a5d67a2eb553f034aef41d55/x264-b35605ace3ddf7c1a5d67a2eb553f034aef41d55.tar.gz
mingw=llvm-mingw-20261215-ucrt-macos-universal
fetch "$mingw.tar.xz" b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c "https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/$mingw.tar.xz"
[[ -d $work/$mingw/bin ]] || tar -C "$work" -xf "$work/$mingw.tar.xz"
export PATH="$PATH:$work/$mingw/bin"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
cargo fetch --locked
notices() {
    cat LICENSE
    echo "Embedded FFmpeg 8.1.4 with x264 b35605ac. See yt-save-sources.zip in the same release for corresponding source and build scripts."
    cat "$dir"/ffmpeg/{LICENSE.md,COPYING.GPLv2,COPYING.LGPLv2.1} "$dir"/x264/COPYING
    cargo tree --locked --features standalone --target "$target" --prefix none -f '{p} {l}' |
        awk '!seen[$1,$2]++ && $1 != "yt-save"' |
        while read -r crate ver license; do
            printf '\n%s %s %s\n' "$crate" "$ver" "$license"
            for file in "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$crate-${ver#v}"/{LICENSE*,COPYING*,NOTICE*}; do
                if [[ -f $file ]]; then cat "$file"; fi
            done
        done
}
for target in aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-gnullvm; do
    ext=""
    case "$target" in
        aarch64*) name=yt-save-macos-arm64 ;;
        *darwin) name=yt-save-macos-x64 ;;
        *windows*) name=yt-save-windows-x64.exe; ext=.exe ;;
    esac
    dir=$work/$target
    if [[ ${1:-} != --reuse-media ]]; then
        bash packaging/media.sh "$target" "$work" "$dir"
    fi
    export YT_SAVE_BUNDLE="$dir/payload"
    mkdir -p "$YT_SAVE_BUNDLE"
    notices > "$dir/notices.txt"
    zstd -19 -qf "$dir/notices.txt" -o "$YT_SAVE_BUNDLE/notices.zst"
    zstd -19 -qf "$dir/bin/ffmpeg$ext" -o "$YT_SAVE_BUNDLE/ffmpeg.zst"
    cargo build --release --locked --features standalone --target "$target"
    cp "${CARGO_TARGET_DIR:-target}/$target/release/yt-save$ext" "dist/$name"
    if [[ -z $ext ]]; then
        codesign -s - --force "dist/$name"
        codesign --verify --strict "dist/$name"
    fi
    (cd dist && shasum -a 256 "$name" > "$name.sha256")
    bytes=$(wc -c < "dist/$name")
    echo "$name $bytes bytes"
    if (( bytes > 5000000 )); then echo "Exceeded 5 MB" >&2; exit 1; fi
done
bash packaging/source.sh "$work"
