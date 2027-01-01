# Building standalone releases

Run from the project root on an Apple Silicon Mac with Xcode command-line tools,
a recent stable Rust toolchain managed by rustup, pkg-config, zstd, curl, tar,
zip and shasum. On a Homebrew system, `brew install pkgconf zstd` supplies
the two additional build utilities. No Python packaging tools are required.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin x86_64-pc-windows-gnullvm
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
bash packaging/build.sh
```

The script downloads checksum-pinned FFmpeg, x264 and LLVM-MinGW archives,
using local FFmpeg and x264 archives in `upstream/` when present. Rust
dependencies are locked by Cargo.lock. Media builds use the platform TLS
implementation. The build embeds a compressed, platform-specific FFmpeg
executable and notices. Only a temporary copy of FFmpeg runs at execution time.

Use a fresh `YT_SAVE_WORK` directory when changing codec options, toolchains
or pinned sources. The default is `target/standalone`. To repackage after
Rust-only changes with the same media builds, use
`bash packaging/build.sh --reuse-media`. Set `JOBS` to control make parallelism.
Build paths without spaces are recommended for upstream configure scripts.

## Test the packages

```sh
export YT_SAVE_BUNDLE="${YT_SAVE_WORK:-$PWD/target/standalone}/aarch64-apple-darwin/payload"
cargo test --locked --features standalone -- --include-ignored
env PATH=/usr/bin:/bin dist/yt-save-macos-arm64 --check
(cd dist && shasum -a 256 -c *.sha256)
```

The additional tests use localhost and the synthetic three-second fixture.
They exercise HTTP downloads, segmented audio and video, clipping, corrupt
responses and MP4 verification. No YouTube media is needed. Test the Intel build
on Intel or under Rosetta and the Windows file on Windows with `--check`.

### Live playback check before publication

Keep a download fix in draft until the exact candidate executable has saved a
complete authorized video. Test a fresh output directory, full download and a
short clip. Confirm duration, resolution and both tracks with a media inspector,
decode the entire file and play the beginning, middle and end with a real player.
An offline test or successful metadata lookup alone cannot catch a media request
failing with HTTP 403. Keep test videos and session data out of Git and release assets.

## Artifacts

Each CLI must be at most 5,000,000 bytes after packaging. The release workflow
builds and verifies the binaries, checks the Windows package on a Windows runner
and creates a draft on version tags. Review the draft and include
`yt-save-sources.zip` with its corresponding binaries. Mac signatures are ad hoc.
If signing or notarizing separately, regenerate hashes and recheck file sizes.

## Publish a release

Update the version in Cargo.toml, Cargo.lock, both root launchers and the release notes.
Commit the changes, run the tests and push the branch. For a **draft**,
push a normal tag that matches the version, such as `v0.3.2`. Review it under
GitHub Releases and click **Publish release** when ready.

For **immediate publication after the package tests pass**, use an annotated
tag with the exact subject `Publish yt-save vX.Y.Z` instead of a normal tag.
The workflow checks the version, stages the assets, then publishes that draft
as the latest release. Never reuse an existing release tag.

After publication, verify the README download links while signed out. In a
fresh clone run `./yt-save --check` on macOS and `.\yt-save.cmd --check` on Windows.
The launchers must fetch the release files without a build toolchain.
