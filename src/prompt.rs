// Keep interactive input separate from flag parsing. Both paths produce one job.
use crate::{Download, ResultBox, timestamp, youtube};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

pub fn interactive() -> ResultBox<Option<Download>> {
    let output = std::env::home_dir()
        .ok_or("Cannot locate your home directory. Use --output with an explicit URL.")?
        .join("Downloads")
        .join("yt-video-downloads");
    ask(io::stdin().lock(), io::stdout().lock(), output)
}

fn ask(
    mut input: impl BufRead,
    mut out: impl Write,
    output: PathBuf,
) -> ResultBox<Option<Download>> {
    writeln!(out, "yt-save  •  {}", output.display())?;
    let mut read = |message: &str| -> io::Result<String> {
        write!(out, "{message} ")?;
        out.flush()?;
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Input closed. No download started.",
            ));
        }
        Ok(line.trim().to_owned())
    };

    let mut url = read("Paste a YouTube link (Enter to quit)")?;
    let id = loop {
        if url.is_empty() {
            return Ok(None);
        }
        if let Some(id) = youtube::video_id(&url) {
            break id.to_owned();
        }
        url = read("That link didn't work. Paste the full https:// link or press Enter to quit.")?;
    };

    let mut start = read("Press Enter for the whole video, or type a clip start time (MM:SS).")?;
    let clip = loop {
        if start.is_empty() {
            break None;
        }
        if let Some(from) = timestamp(&start) {
            let mut end = read("Clip end time (MM:SS)")?;
            let to = loop {
                if let Some(to) = timestamp(&end).filter(|to| *to > from) {
                    break to;
                }
                end = read("Enter a time later than the start, such as 2:45.")?;
            };
            break Some(from..to);
        }
        start = read("Use MM:SS or HH:MM:SS, or press Enter for the whole video.")?;
    };
    let answer =
        read("Do you have YouTube's permission and all required rights to save this? [y/N]")?;
    if !matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes") {
        return Ok(None);
    }
    Ok(Some(Download {
        id,
        output,
        max_height: None,
        clip,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn answers(text: &str) -> ResultBox<Option<Download>> {
        ask(text.as_bytes(), Vec::new(), PathBuf::from("out"))
    }
    #[test]
    fn full_video_needs_one_url_and_consent() {
        let job = answers("https://youtu.be/Test_ID-123?t=4&list=aa\n\nY\n")
            .unwrap()
            .unwrap();
        assert_eq!(job.id, "Test_ID-123");
        assert!(job.clip.is_none());
        assert_eq!(job.output, PathBuf::from("out"));
    }
    #[test]
    fn retry_timestamps_without_reentering_the_link() {
        let job = answers("invalid\nhttps://youtu.be/Test_ID-123\nbad\n1:30\n1:15\n2:45\nyes\n")
            .unwrap()
            .unwrap();
        assert_eq!(job.clip, Some(90..165));
    }
    #[test]
    fn blank_or_negative_confirmation_cancels() {
        for line in [
            "\n",
            "https://youtu.be/Test_ID-123\n\nn\n",
            "https://youtu.be/Test_ID-123\n\n\n",
        ] {
            assert!(answers(line).unwrap().is_none());
        }
        assert!(answers("https://youtu.be/Test_ID-123\n\n").is_err());
    }
}
