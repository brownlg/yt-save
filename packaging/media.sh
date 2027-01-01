#!/usr/bin/env bash
# Build static, target-specific FFmpeg tools with OS TLS and a small codec set.
set -euo pipefail
target=$1
sources=$2
work=$3
mkdir -p "$work"/{x264,ffmpeg,bin}
prefix="$work/local"
case "$target" in
    aarch64-apple-darwin|x86_64-apple-darwin)
        arch=${target%%-*}
        export MACOSX_DEPLOYMENT_TARGET=12.0
        export CC="/usr/bin/clang -target $arch-apple-macos12"
        xflags=(--host="$target")
        fflags=(--arch="$arch" --target-os=darwin --enable-securetransport
                --cc="$CC" --extra-ldflags=-Wl,-dead_strip)
        if [[ $arch == x86_64 ]]; then
            xflags+=(--disable-asm)
            fflags+=(--disable-x86asm)
        fi
        ;;
    x86_64-pc-windows-gnullvm)
        xflags=(--host=x86_64-w64-mingw32 --cross-prefix=x86_64-w64-mingw32- --disable-asm)
        fflags=(--arch=x86_64 --target-os=mingw32 --cross-prefix=x86_64-w64-mingw32-
                --disable-x86asm --enable-schannel --extra-ldflags=-Wl,--gc-sections)
        ;;
    *) echo "Unsupported target $target" >&2; exit 1 ;;
esac
cd "$work/x264"
tar xf "$sources/x264-pinned.tar.gz" --strip-components=1
./configure "${xflags[@]}" --prefix="$prefix" --enable-static --disable-cli \
    --bit-depth=8 --chroma-format=420 --disable-opencl --disable-avs --disable-lavf
make -j"${JOBS:-4}" install-lib-static
cd "$work/ffmpeg"
tar xf "$sources/ffmpeg-8.1.4.tar.xz" --strip-components=1
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
export PKG_CONFIG_PATH=""
./configure "${fflags[@]}" --enable-cross-compile --pkg-config=pkg-config \
    --pkg-config-flags=--static --disable-autodetect --enable-static --disable-shared \
    --disable-doc --disable-debug --disable-ffplay --disable-ffprobe --disable-avdevice --disable-everything \
    --enable-small --enable-gpl --enable-libx264 --enable-network \
    --enable-protocol=file,pipe,http,https,tcp,tls,httpproxy \
    --enable-demuxer=mov,mpegts,aac \
    --enable-muxer=mp4,ipod \
    --enable-parser=h264,aac \
    --enable-decoder=h264,aac \
    --enable-encoder=libx264,aac --enable-filter=aresample,scale,format,fps,setpts,asetpts \
    --enable-bsf=aac_adtstoasc,h264_mp4toannexb,extract_extradata
grep -q '^#define CONFIG_HTTPS_PROTOCOL 1' config_components.h
grep -q '^#define CONFIG_LIBX264_ENCODER 1' config_components.h
make -j"${JOBS:-4}"
for tool in ffmpeg; do
    if [[ $target == *windows* ]]; then
        cp "$tool.exe" "$work/bin/"
    else
        cp "$tool" "$work/bin/"
        codesign -s - --force "$work/bin/$tool"
    fi
done
