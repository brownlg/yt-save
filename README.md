# yt-save

Save a YouTube video or a clip as an MP4 from your terminal. **Paste the link once.**
No video ID to find, no installer, no Python or separate FFmpeg download.

> [!WARNING]
> Only save content when YouTube permits the download and you have all required rights.
> A public link alone doesn't grant permission. Review [YouTube's terms](https://www.youtube.com/static?template=terms).
> Never bypass DRM, paywalls or access restrictions.

## Get started

**Already ran `git clone`?** [Run the launcher in your clone](#already-cloned-the-repo).
Everyone else can download one file below. You don't need Git or Rust.

### Mac

Choose **Apple menu → About This Mac**. If you see **Chip**, use Apple Silicon.
If you see **Processor** and Intel, use Intel. Save the file in **Downloads**.

**[Download for Apple Silicon](https://github.com/brownlg/yt-save/releases/latest/download/yt-save-macos-arm64)** · macOS 12 or later

Open Terminal, paste this line and press Enter.

```sh
cd ~/Downloads && chmod +x yt-save-macos-arm64 && ./yt-save-macos-arm64
```

<details>
<summary>Intel Mac instructions</summary>

[Download for Intel](https://github.com/brownlg/yt-save/releases/latest/download/yt-save-macos-x64) · macOS 12 or later

Open Terminal, paste this line and press Enter.

```sh
cd ~/Downloads && chmod +x yt-save-macos-x64 && ./yt-save-macos-x64
```
</details>

**If macOS says “Not Opened” and Apple could not verify the file**, click **Done**.
These Mac builds are ad hoc signed and haven’t been notarized by Apple.

1. Check that you downloaded the file from [this project's releases](https://github.com/brownlg/yt-save/releases/latest).
   To compare its SHA-256 with the release, type `shasum -a 256` followed by a space in Terminal,
   drag the downloaded file into Terminal and press Enter. Stop if the values differ.
2. Only if you trust the release, open **System Settings → Privacy & Security**.
   Scroll down to **Security**, find the exact yt-save filename and choose **Open Anyway**.
   Confirm when prompted. This approves that file only.
3. If the terminal prompt doesn't appear, run the same Mac command above again.

If macOS reports malware or a damaged file, stop. [Apple's guide to Mac security alerts](https://support.apple.com/en-us/102445)
explains the different warnings.

### Windows

[Download for Windows 10 or 11 (x64)](https://github.com/brownlg/yt-save/releases/latest/download/yt-save-windows-x64.exe).
Double-click **yt-save-windows-x64.exe** in Downloads. A terminal opens.

### Save a video or clip

1. Paste the full YouTube link from your browser and press Enter.
2. For the **whole video**, press Enter again. For a **clip**, enter the start time, then the end time. For example, `1:30` to `2:45` saves 75 seconds.
3. If you have permission, type `y` and press Enter. To cancel, just press Enter.

Find your MP4 in **Downloads → yt-video-downloads**. The app creates the folder and prints the saved path.
You can close the terminal when it finishes. Existing files are preserved.

## Already cloned the repo?

A clone contains the source code and launchers. Use the block for your OS
**inside the yt-save folder**. The first run gets the matching executable from
GitHub, checks its SHA-256 checksum and caches it under `dist/`.

**Mac** · Terminal

```sh
git pull --ff-only && ./yt-save
```

**Windows** · PowerShell

```powershell
git pull --ff-only
if ($LASTEXITCODE -eq 0) { .\yt-save.cmd }
```

After that, just run `./yt-save` or `.\yt-save.cmd`. [Follow the prompts above](#save-a-video-or-clip).

## Troubleshooting

- **No such file or directory** — If you cloned the project, use the launcher above. If you downloaded a file, check that the name and Downloads folder match the command. GitHub's **Source code** ZIP contains source, not a built executable.
- **The OS warns about the file** — The Mac builds have ad hoc signatures and are not notarized. Windows builds are unsigned. Check the [release files and SHA-256 checksums](https://github.com/brownlg/yt-save/releases/latest) and only run software you trust.
- **The server refused playback** — If you have v0.3.2, replace it with the [latest release](https://github.com/brownlg/yt-save/releases/latest). Starting with v0.3.6, the CLI checks for recorded HLS playlists and direct MP4 tracks when the watch page lists only segmented streams. This uses the page's anonymous visitor ID, never your browser cookies. YouTube can still decline playback. Login, live and protected streams are unsupported.
- **A short clip takes a long time** — HLS clips fetch the segments that overlap the requested time. Some other streams must be read from the beginning through the clip's end. For a full HLS download, allow roughly three times the video size for temporary tracks, indexing and the final file. Full videos are remuxed and clips are re-encoded.

## Optional flags for scripts

Skip this section if you're using the prompts. Pass one quoted HTTPS watch, Shorts, embed or youtu.be URL.
A link's `t=` parameter is ignored. No playlists.

| Option | What it does |
| --- | --- |
| `--authorized` | Confirms permission for one noninteractive download |
| `--start` and `--end` | Select a clip using MM:SS or HH:MM:SS |
| `--max-height 720` | Limits the video height to 720 pixels |
| `-o DIR` | Sets the destination folder for scripts (default `./downloads`) |
| `--info URL` | Optional metadata lookup, no download |
| `--check` | Optional offline test with a synthetic one-second clip |
| `--help`, `--version`, `--licenses` | Show help, version or bundled notices |

## Developers

[Build, test and publish](packaging/README.md). A plain Rust build uses FFmpeg on PATH.
Standalone releases include the native helper and run it from a temporary directory.
The older Python-based 0.2.0 fallback runs separately if you kept a copy.

The Rust code is [MIT licensed](LICENSE). FFmpeg includes x264 and GPL components.
Distribute the matching `yt-save-sources.zip` with the binaries. It includes the
application, build scripts and pinned FFmpeg and x264 sources.
