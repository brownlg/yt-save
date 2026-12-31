# yt-save

Save a single authorized YouTube video or a timed clip as an MP4. Version 0.3.0 is a
standalone Rust CLI for macOS and Windows. Each executable is under 5 MB and
includes a small native FFmpeg helper for merging and cutting media. There is
no Python, yt-dlp, JavaScript engine, installer or first-run dependency download.


> [!WARNING]
> **Only download content you are allowed to save using this tool.**
> Check [YouTube’s Terms of Service](https://www.youtube.com/static?template=terms)
> and applicable law. Proceed only when YouTube expressly permits this use or
> you have the required written permissions from YouTube and any applicable
> rights holders. A public link, a purchase or a rental alone doesn’t give you
> permission to download a movie with this app.
>
> Never bypass DRM, paywalls or access restrictions. Don’t redistribute files
> without permission. The `--authorized` flag confirms permission for
> the current command. The app cannot verify your rights.

## Choose an executable

| System | File |
| --- | --- |
| macOS 12+ on Apple Silicon | `yt-save-macos-arm64` |
| macOS 12+ on Intel | `yt-save-macos-x64` |
| Windows 10/11 x64 | `yt-save-windows-x64.exe` |

Get the matching file and its `.sha256` from the release. Check the hash against a
trusted copy before running. Mac builds have an ad hoc signature and are
not notarized. The Windows build is unsigned. Your OS may display a warning.
Only run software from a source you trust.

### macOS Terminal

From the folder containing the downloaded files, use the following commands.
On Intel, change `arm64` to `x64`. Replace `VIDEO_ID` with the ID of an authorized video.

```sh
file=yt-save-macos-arm64
shasum -a 256 -c "$file.sha256"
chmod +x "$file"
./"$file" --check
./"$file" --info "https://youtu.be/VIDEO_ID"
./"$file" --authorized "https://youtu.be/VIDEO_ID"
./"$file" --authorized --start 1:30 --end 2:45 --max-height 720 -o clips "https://youtu.be/VIDEO_ID"
```

### Windows PowerShell

In the download folder, compare the two printed hashes, ignoring case.
Replace `VIDEO_ID` before using a URL.

```powershell
(Get-FileHash .\yt-save-windows-x64.exe -Algorithm SHA256).Hash
Get-Content .\yt-save-windows-x64.exe.sha256
.\yt-save-windows-x64.exe --check
.\yt-save-windows-x64.exe --info "https://youtu.be/VIDEO_ID"
.\yt-save-windows-x64.exe --authorized "https://youtu.be/VIDEO_ID"
.\yt-save-windows-x64.exe --authorized --start 1:30 --end 2:45 --max-height 720 -o clips "https://youtu.be/VIDEO_ID"
```

The clip examples save 75 seconds, starting 90 seconds into the video.
Use `MM:SS` or `HH:MM:SS` for both timestamps. A link's `t=` parameter is ignored.
Quote URLs. HTTPS watch, Shorts, embed and youtu.be links are accepted.

- `--check` makes and verifies a one-second clip offline.
- `--info URL` reads public metadata and reports a candidate stream. The server may still decline playback.
- `--authorized` is required for every download.
- `--max-height N` caps the video height in pixels. The default is the highest compatible direct stream, or a compatible segmented stream when no direct option is available.
- `-o DIR` or `--output DIR` changes the destination from `./downloads`. Existing files are preserved.
- `--licenses` prints the standalone software notices. `--help` lists commands.

## Compatibility and fallback

This release supports recorded H.264/AAC MP4 streams. Full videos are remuxed
without re-encoding. Clips are re-encoded. Direct clips request a seek where
supported. **Segmented streaming is experimental** and can read from the
beginning through the requested end, including extra segments. A short clip
can still require a large transfer. Leave space for temporary tracks and the
output file. FFmpeg runs from a private temporary directory that is removed
on normal exit.

Some pages require browser interaction, login, signed stream processing or
other playback checks. These may fail even when metadata is visible. No
playlist, live, DRM or access-control bypass support is included.

Keep **0.2.0** in a separate directory if you need its older format support
for authorized content. Invoke its executable explicitly with the same download
flags. It includes the older Python-based engine. The new CLI never installs,
loads or launches it. The local backup folder `fallback-0.2.0/` is excluded
from Git and new release archives.

## Development and distribution

With a recent stable Rust toolchain, run `cargo test --locked` and
`cargo run --locked -- --help`. A plain Cargo build uses FFmpeg from PATH
for media operations. See [standalone build instructions](packaging/README.md)
for the single-file releases and integration tests.

The Rust application is [MIT licensed](LICENSE). The separate FFmpeg executable
includes x264 and is built with GPL components. Distribute the matching
`yt-save-sources.zip` alongside standalone binaries. It contains the application,
build scripts and pinned FFmpeg and x264 sources. The smaller `yt-save-source.zip`
is for working on the project and omits those upstream archives.
