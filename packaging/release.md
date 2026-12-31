**Download one file** from Assets. No Git, Rust or Python installation required.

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
