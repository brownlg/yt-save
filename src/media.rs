use crate::{ResultBox, mp4};
use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[cfg(feature = "standalone")]
pub fn unpack(input: &[u8], mut out: impl std::io::Write) -> ResultBox<()> {
    let mut reader = ruzstd::decoding::StreamingDecoder::new(input)?;
    std::io::copy(&mut reader, &mut out)?;
    Ok(())
}

pub struct Tools {
    pub dir: tempfile::TempDir,
    pub ffmpeg: PathBuf,
}

impl Tools {
    pub fn new() -> ResultBox<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("yt-save-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir()?;
        #[cfg(feature = "standalone")]
        let ffmpeg = {
            let path = dir.path().join(if cfg!(windows) {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            });
            let mut opts = fs::OpenOptions::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o700);
            }
            let file = opts.create_new(true).write(true).open(&path)?;
            unpack(
                include_bytes!(concat!(env!("YT_SAVE_BUNDLE"), "/ffmpeg.zst")),
                file,
            )?;
            path
        };
        #[cfg(not(feature = "standalone"))]
        let ffmpeg = PathBuf::from("ffmpeg");
        Ok(Self { dir, ffmpeg })
    }

    pub fn render(
        &self,
        video: &Path,
        audio: Option<&Path>,
        clip: Option<&Range<u32>>,
        output: &Path,
    ) -> ResultBox<()> {
        self.render_tracks(video, audio, clip, output, None)
    }

    pub fn render_tracks(
        &self,
        video: &Path,
        audio: Option<&Path>,
        clip: Option<&Range<u32>>,
        output: &Path,
        playlist_start: Option<f64>,
    ) -> ResultBox<()> {
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-nostdin", "-v", "error", "-xerror", "-y"]);
        for input in [Some(video), audio].into_iter().flatten() {
            if let Some(span) = clip
                && playlist_start.is_none()
            {
                cmd.arg("-ss").arg(span.start.to_string());
            }
            if input
                .as_os_str()
                .to_str()
                .is_some_and(|s| s.starts_with("https://"))
            {
                cmd.args([
                    "-protocol_whitelist",
                    "https,tls,tcp",
                    "-tls_verify",
                    "1",
                    "-rw_timeout",
                    "45000000",
                ]);
            } else {
                cmd.args(["-protocol_whitelist", "file"]);
            }
            // The TS already carries access units and their presentation times.
            // Re-parsing H.264 can move SEI bytes to the next frame, losing its
            // timestamp and making AVPlayer skip the first group of pictures.
            if playlist_start.is_some() && input == video && clip.is_none() {
                cmd.args(["-fflags", "+noparse"]);
            }
            let format = if playlist_start.is_some() {
                if input == video { "mpegts" } else { "aac" }
            } else {
                "mov"
            };
            cmd.args(["-f", format, "-i"]).arg(input);
        }
        cmd.args([
            "-map",
            "0:v:0",
            "-map",
            if audio.is_some() { "1:a:0" } else { "0:a:0" },
        ]);
        if let Some(span) = clip {
            if let Some(start) = playlist_start {
                cmd.arg("-ss")
                    .arg(format!("{:.6}", f64::from(span.start) - start));
            }
            cmd.arg("-t")
                .arg((span.end - span.start).to_string())
                .args([
                    "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac",
                ]);
        } else {
            cmd.args(["-c", "copy"]);
            if playlist_start.is_some() {
                // Without the parser FFmpeg identifies keyframes at mux time.
                cmd.arg("-copyinkf");
            }
        }
        // FFmpeg diagnostics can contain temporary signed URLs.
        let status = cmd
            .args(["-map_metadata", "-1", "-f", "mp4"])
            .arg(output)
            .env_remove("FFREPORT")
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("Cannot start FFmpeg ({e})"))?;
        if !status.success() || fs::metadata(output)?.len() == 0 {
            return Err(
                "Unable to read or process the media. Check stream availability and disk space."
                    .into(),
            );
        }
        Ok(())
    }

    pub fn check(&self) -> ResultBox<()> {
        let input = self.dir.path().join("test.mp4");
        let output = self.dir.path().join("clip.mp4");
        fs::write(&input, include_bytes!("../fixtures/test.mp4"))?;
        self.render(&input, None, Some(&(1..2)), &output)?;
        let info = mp4::inspect(&fs::read(output)?).ok_or("Invalid test MP4.")?;
        if !info.video || !info.audio || (info.seconds - 1.0).abs() > 0.05 {
            return Err("Clip verification failed.".into());
        }
        println!("Offline check passed. One-second MP4 with video and audio.");
        Ok(())
    }
}
