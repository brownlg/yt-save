mod hls;
mod mp4;
mod prompt;
mod youtube;

use std::env;
use std::fs;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;
mod media;
mod network;
type ResultBox<T> = Result<T, Box<dyn std::error::Error>>;

const HELP: &str = "yt-save — save one authorized YouTube video

Usage:
  yt-save              Paste a link once and choose a whole video or a clip
  yt-save --authorized [--output DIR] [--max-height PIXELS] [--start MM:SS --end MM:SS] URL
  yt-save --info URL
  yt-save --check

  --authorized         Confirm YouTube permits this download and you have
                       all required rights. A public link alone is insufficient.
  -o, --output DIR     Destination directory (default: ./downloads)
  --max-height PIXELS  Cap video height, for example 720 or 1080
  --start MM:SS        Start a clip at this timestamp (also accepts HH:MM:SS)
  --end MM:SS          Stop at this timestamp. Supply both flags for a clip.
  --check              Run an offline clip test
  --info URL           Inspect available streams without fetching media
  --licenses           Show notices (standalone build)
  -h, --help           Show this help
  -V, --version        Show the version

Use a quoted HTTPS watch, youtu.be, Shorts or embed link. No playlists.";

struct Download {
    id: String,
    output: PathBuf,
    max_height: Option<u32>,
    clip: Option<std::ops::Range<u32>>,
}

fn timestamp(value: &str) -> Option<u32> {
    let (first, rest) = value.split_once(':')?;
    if !first.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let first = first.parse::<u32>().ok()?;
    let component = |s: &str| {
        if s.len() != 2 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok().filter(|&n| n < 60)
    };
    let (minutes, seconds) = match rest.split_once(':') {
        Some((mm, ss)) => (first.checked_mul(60)?.checked_add(component(mm)?)?, ss),
        None => (first, rest),
    };
    minutes.checked_mul(60)?.checked_add(component(seconds)?)
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Download, String> {
    let mut args = args.into_iter();
    let mut authorized = false;
    let mut output = PathBuf::from("downloads");
    let mut max_height = None;
    let (mut start, mut end) = (None, None);
    let mut id = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--authorized" => authorized = true,
            "--start" | "--end" => {
                let slot = if arg == "--start" {
                    &mut start
                } else {
                    &mut end
                };
                if slot.is_some() {
                    return Err(format!("Specify {arg} only once."));
                }
                *slot = Some(
                    args.next()
                        .as_deref()
                        .and_then(timestamp)
                        .ok_or_else(|| format!("Use MM:SS or HH:MM:SS after {arg}."))?,
                );
            }
            "-o" | "--output" => {
                let path = args
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with('-'))
                    .ok_or("Provide a directory after --output.")?;
                output = PathBuf::from(path);
            }
            "--max-height" => {
                let height = args
                    .next()
                    .and_then(|s| s.parse::<u32>().ok())
                    .filter(|&n| n > 0)
                    .ok_or("Provide a positive integer after --max-height.")?;
                max_height = Some(height);
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown option {flag}. See --help."));
            }
            url if id.is_none() => {
                id = Some(
                    youtube::video_id(url)
                        .ok_or("Expected an HTTPS YouTube video link. See --help.")?
                        .to_owned(),
                );
            }
            _ => return Err("Provide only one video URL.".into()),
        }
    }
    let id = id.ok_or("Missing YouTube video URL. See --help.")?;
    if !authorized {
        return Err("Only download when YouTube permits it and you have all required rights. Confirm with --authorized.".into());
    }
    let clip = match (start, end) {
        (None, None) => None,
        (Some(a), Some(b)) if a < b => Some(a..b),
        (Some(_), Some(_)) => return Err("--end must be later than --start.".into()),
        _ => return Err("Supply both --start and --end for a clip.".into()),
    };
    Ok(Download {
        id,
        output,
        max_height,
        clip,
    })
}

impl Download {
    fn filename(&self, title: &str) -> String {
        let mut name = String::new();
        for c in title.chars() {
            if name.len() + c.len_utf8() > 150 {
                break;
            }
            if c.is_control() || "<>:\"/\\|?*.".contains(c) {
                name.push('_')
            } else {
                name.push(c)
            }
        }
        let clip = self
            .clip
            .as_ref()
            .map(|r| format!(" [{}s-{}s]", r.start, r.end))
            .unwrap_or_default();
        format!("{} [{}]{clip}.mp4", name.trim(), self.id)
    }

    fn save(self, agent: &ureq::Agent, video: youtube::Video) -> ResultBox<()> {
        if self
            .clip
            .as_ref()
            .is_some_and(|r| u64::from(r.end) > video.seconds)
        {
            return Err("Clip ends after the video.".into());
        }
        fs::create_dir_all(&self.output)?;
        let dir = env::current_dir()?.join(&self.output);
        let dest = dir.join(self.filename(&video.title));
        if dest.try_exists()? {
            return Err("Output already exists. Choose another directory.".into());
        }
        let output = tempfile::NamedTempFile::new_in(&dir)?.into_temp_path();
        let tools = media::Tools::new()?;
        let v = tools.dir.path().join("video.mp4");
        let a = tools.dir.path().join("audio.m4a");
        use youtube::Source;
        match &video.source {
            Source::Playlist { video, audio } => {
                let v = v.with_extension("ts");
                let a = a.with_extension("aac");
                let base = hls::download(agent, [video, audio], [&v, &a], self.clip.as_ref())?;
                tools.render_tracks(&v, Some(&a), self.clip.as_ref(), &output, Some(base))?;
            }
            Source::Direct { video, audio } if self.clip.is_some() => {
                tools.render(
                    video.as_str().as_ref(),
                    audio.as_deref().map(std::path::Path::new),
                    self.clip.as_ref(),
                    &output,
                )?;
            }
            Source::Direct { video, audio } => {
                if let Some(url) = audio {
                    std::thread::scope(|scope| -> ResultBox<()> {
                        let sound = scope.spawn(|| {
                            network::direct(agent, url, &a)
                                .map_err(|e| format!("Audio transfer failed. {e}"))
                        });
                        let picture = network::direct(agent, video, &v)
                            .map_err(|e| format!("Video transfer failed. {e}"));
                        let audio_result =
                            sound.join().map_err(|_| "Audio transfer interrupted.")?;
                        picture?;
                        audio_result?;
                        Ok(())
                    })?;
                } else {
                    network::direct(agent, video, &v)?;
                }
                tools.render(&v, audio.as_ref().map(|_| a.as_path()), None, &output)?;
            }
            source @ Source::Segmented { .. } => {
                network::segmented(agent, source, [&v, &a], self.clip.as_ref().map(|r| r.end))?;
                tools.render(&v, Some(&a), self.clip.as_ref(), &output)?;
            }
        }
        let expected = self
            .clip
            .as_ref()
            .map(|r| f64::from(r.end - r.start))
            .unwrap_or(video.seconds as f64);
        let info = mp4::inspect_file(&output).ok_or("Incomplete MP4 metadata.")?;
        let tolerance = if self.clip.is_some() { 0.35 } else { 1.5 };
        if !info.video || !info.audio || (info.seconds - expected).abs() > tolerance {
            return Err(
                "Missing track or unexpected duration. Incomplete output discarded.".into(),
            );
        }
        output.persist_noclobber(&dest)?;
        println!("Saved {}", dest.display());
        Ok(())
    }
}

fn describe(v: &youtube::Video) {
    let kind = match v.source {
        youtube::Source::Playlist { .. } => "HLS",
        youtube::Source::Direct { .. } => "direct",
        youtube::Source::Segmented { .. } => "segmented (experimental)",
    };
    println!(
        "{} ({}s) · {}p H.264/AAC · {kind}",
        v.title, v.seconds, v.height
    );
}

fn run() -> ResultBox<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [] if !std::io::stdin().is_terminal() => println!("{HELP}"),
        [flag] if flag == "--help" || flag == "-h" => println!("{HELP}"),
        [flag] if flag == "--version" || flag == "-V" => {
            println!("yt-save {}", env!("CARGO_PKG_VERSION"))
        }
        [flag] if flag == "--check" => media::Tools::new()?.check()?,
        #[cfg(feature = "standalone")]
        [flag] if flag == "--licenses" => media::unpack(
            include_bytes!(concat!(env!("YT_SAVE_BUNDLE"), "/notices.zst")),
            std::io::stdout().lock(),
        )?,
        [flag, url] if flag == "--info" => {
            let id = youtube::video_id(url).ok_or("Expected one HTTPS YouTube video link.")?;
            describe(&network::inspect(&network::agent(), id, None)?);
        }
        _ => {
            let job = if args.is_empty() {
                let Some(job) = prompt::interactive()? else {
                    println!("Cancelled. No download started.");
                    return Ok(());
                };
                job
            } else {
                parse(args)?
            };
            println!("Checking available streams…");
            let agent = network::agent();
            let video = network::inspect(&agent, &job.id, job.max_height)?;
            describe(&video);
            job.save(&agent, video)?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let status = match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    };
    #[cfg(windows)]
    if env::args_os().len() == 1 && std::io::stdin().is_terminal() {
        println!("Press Enter to close.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    status
}

#[cfg(test)]
mod tests;

#[cfg(all(test, feature = "standalone"))]
mod standalone_tests;
