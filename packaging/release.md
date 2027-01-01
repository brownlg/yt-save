**v0.3.6 fixes a download failure on watch pages that only listed segmented streams.**
The CLI can use a recorded HLS playlist to download matching video and audio
segments. Full videos keep their original quality and get a seek index for QuickTime. For clips, it fetches just the overlapping segments and trims them
to the requested times. Direct MP4 transfers now check each byte range.
YouTube can still decline individual streams.

**Download one file** from Assets. No Git, Rust or Python installation required.
If upgrading, replace the older executable. Checkouts can use `git pull --ff-only`
and run the launcher again.

- **Apple Silicon Mac** — Save `yt-save-macos-arm64` in Downloads and run the Terminal command below.
- **Intel Mac** — Use `yt-save-macos-x64` in place of `yt-save-macos-arm64`.
- **Windows x64** — Double-click `yt-save-windows-x64.exe`.

```sh
cd ~/Downloads && chmod +x yt-save-macos-arm64 && ./yt-save-macos-arm64
```

Paste a link once. Press Enter for a full video or enter start and end times for a clip.
Only confirm when YouTube permits the download and you have the necessary rights.
Output goes to **Downloads → yt-video-downloads**.

Segmented streaming is experimental. Mac builds are ad hoc signed and unnotarized. Windows builds are unsigned.
Checksums are provided alongside each file. The corresponding source archive is `yt-save-sources.zip`.
