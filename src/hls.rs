// YouTube's recorded HLS profile: independent MPEG-TS video and packed AAC audio.
// The player owns the URLs. Never reconstruct or edit a signed path.
use crate::{ResultBox, youtube::Source};
use std::{
    fs::File,
    io::{Read, Write},
    ops::Range,
    path::Path,
    time::Instant,
};
use ureq::Agent;

fn allowed(url: &str, manifest: bool) -> bool {
    let Ok(u) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let Some(host) = u.host() else { return false };
    if u.scheme_str() != Some("https")
        || !u.authority().is_some_and(|a| a.as_str() == host)
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        || url.contains(['\\', '#'])
    {
        return false;
    }
    if manifest {
        host == "manifest.googlevideo.com" && u.path().starts_with("/api/manifest/")
    } else {
        host.ends_with(".googlevideo.com")
            && (u.path().starts_with("/videoplayback/") || u.path() == "/videoplayback")
    }
}

fn get(agent: &Agent, url: &str, manifest: bool) -> ResultBox<ureq::Body> {
    let mut url = url.to_owned();
    for _ in 0..=5 {
        if !allowed(&url, manifest) {
            return Err("Invalid playlist destination.".into());
        }
        let r = agent.get(&url).call().map_err(crate::network::http_error)?;
        match r.status().as_u16() {
            200 => return Ok(r.into_body()),
            301 | 302 | 303 | 307 | 308 => {
                url = r
                    .headers()
                    .get("location")
                    .and_then(|s| s.to_str().ok())
                    .ok_or("Missing redirect.")?
                    .into();
            }
            code => return Err(format!("Unexpected playlist HTTP status {code}.").into()),
        }
    }
    Err("Too many playlist redirects.".into())
}

fn playlist(agent: &Agent, url: &str) -> ResultBox<String> {
    let text = get(agent, url, true)?
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_string()?;
    if !text.starts_with("#EXTM3U")
        || text.contains("#EXT-X-KEY:")
        || text.contains("#EXT-X-SESSION-KEY:")
    {
        return Err("Unsupported or encrypted playlist.".into());
    }
    Ok(text)
}

fn quoted<'a>(line: &'a str, field: &str) -> Option<&'a str> {
    line.split_once(field)?
        .1
        .split_once('"')
        .map(|(value, _)| value)
}

fn select(master: &str, cap: u32) -> Option<(u32, Source)> {
    let mut lines = master.lines().peekable();
    let mut best = None;
    while let Some(l) = lines.next() {
        if !l.starts_with("#EXT-X-STREAM-INF:") || !l.contains("avc1.") || !l.contains("mp4a.") {
            continue;
        }
        let Some(height) = l
            .split_once("RESOLUTION=")
            .and_then(|(_, x)| x.split_once('x'))
            .and_then(|(_, y)| y.split(',').next()?.parse::<u32>().ok())
        else {
            continue;
        };
        if height == 0 || height > cap || best.as_ref().is_some_and(|(h, _)| *h >= height) {
            continue;
        }
        let Some(group) = quoted(l, "AUDIO=\"") else {
            continue;
        };
        let Some(audio) = master
            .lines()
            .filter(|s| {
                s.starts_with("#EXT-X-MEDIA:")
                    && s.contains("TYPE=AUDIO")
                    && s.contains("DEFAULT=YES")
                    && quoted(s, "GROUP-ID=\"") == Some(group)
            })
            .find_map(|s| quoted(s, "URI=\""))
        else {
            continue;
        };
        let Some(&video) = lines.peek() else { continue };
        if allowed(audio, true) && allowed(video, true) {
            best = Some((
                height,
                Source::Playlist {
                    video: video.into(),
                    audio: audio.into(),
                },
            ));
        }
    }
    best
}

pub fn resolve(agent: &Agent, url: &str, cap: u32) -> ResultBox<Option<(u32, Source)>> {
    Ok(select(&playlist(agent, url)?, cap))
}

struct Segment<'a> {
    start: f64,
    end: f64,
    url: &'a str,
}

fn segments(text: &str) -> ResultBox<Vec<Segment<'_>>> {
    if !text.contains("#EXT-X-ENDLIST") {
        return Err("Live playlists are unsupported.".into());
    }
    let mut list = Vec::new();
    let mut start = 0.0;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if [
            "#EXT-X-DISCONTINUITY",
            "#EXT-X-BYTERANGE",
            "#EXT-X-MAP",
            "#EXT-X-GAP",
            "#EXT-X-KEY",
        ]
        .iter()
        .any(|s| line.starts_with(s))
        {
            return Err("Unsupported media playlist.".into());
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let duration = rest
                .split(',')
                .next()
                .and_then(|x| x.parse::<f64>().ok())
                .filter(|x| *x > 0.0 && x.is_finite())
                .ok_or("Invalid segment length.")?;
            let url = lines
                .next()
                .filter(|s| allowed(s, false))
                .ok_or("Invalid segment address.")?;
            let end = start + duration;
            list.push(Segment { start, end, url });
            start = end;
        } else if !line.is_empty() && !line.starts_with('#') {
            return Err("Unexpected media playlist entry.".into());
        }
    }
    if list.is_empty() {
        return Err("Empty playlist.".into());
    }
    Ok(list)
}

fn write_segment(mut input: impl Read, mut file: impl Write, audio: bool) -> ResultBox<()> {
    let mut buf = [0u8; 10];
    input.read_exact(&mut buf)?;
    // Packed audio begins with a timed ID3 tag per segment. Only AAC frames
    // belong in the concatenated elementary stream.
    if audio && &buf[..3] == b"ID3" {
        if buf[6..].iter().any(|b| *b >= 128) {
            return Err("Invalid audio metadata.".into());
        }
        let size = buf[6..].iter().fold(0u64, |n, b| (n << 7) + u64::from(*b));
        if size > 1024 * 1024 {
            return Err("Oversized audio metadata.".into());
        }
        std::io::copy(&mut input.by_ref().take(size), &mut std::io::sink())?;
        input.read_exact(&mut buf)?;
    }
    if (audio && !(buf[0] == 0xff && buf[1] & 0xf6 == 0xf0)) || (!audio && buf[0] != 0x47) {
        return Err("Unexpected segment format.".into());
    }
    file.write_all(&buf)?;
    std::io::copy(&mut input, &mut file)?;
    Ok(())
}

fn track(agent: &Agent, items: &[Segment<'_>], path: &Path, audio: bool) -> ResultBox<()> {
    let mut f = File::create(path)?;
    let mut progress = Instant::now();
    for (i, s) in items.iter().enumerate() {
        let mut body = get(agent, s.url, false)?;
        write_segment(body.as_reader(), &mut f, audio)?;
        if !audio && progress.elapsed().as_secs() >= 5 {
            eprintln!("Received {} of {} video segments", i + 1, items.len());
            progress = Instant::now();
        }
    }
    Ok(())
}

pub fn download(
    agent: &Agent,
    urls: [&str; 2],
    paths: [&Path; 2],
    clip: Option<&Range<u32>>,
) -> ResultBox<f64> {
    let video = playlist(agent, urls[0])?;
    let sound = playlist(agent, urls[1])?;
    let v = segments(&video)?;
    let a = segments(&sound)?;
    if a.len() != v.len()
        || v.iter()
            .zip(&a)
            .any(|(v, a)| (v.start - a.start).abs() > 0.1 || (v.end - a.end).abs() > 0.1)
    {
        return Err("Audio and video playlists are out of sync.".into());
    }
    let first = clip.map_or(0, |r| v.partition_point(|s| s.end <= f64::from(r.start)));
    let last = clip.map_or(v.len(), |r| {
        v.partition_point(|s| s.start < f64::from(r.end))
    });
    if first >= last {
        return Err("Clip is outside the playlist.".into());
    }
    std::thread::scope(|scope| -> ResultBox<()> {
        let audio = scope.spawn(|| {
            track(agent, &a[first..last], paths[1], true)
                .map_err(|e| format!("Audio transfer failed. {e}"))
        });
        let picture = track(agent, &v[first..last], paths[0], false)
            .map_err(|e| format!("Video transfer failed. {e}"));
        let audio_result = audio.join().map_err(|_| "Audio transfer interrupted.")?;
        picture?;
        audio_result?;
        Ok(())
    })?;
    Ok(v[first].start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_matching_audio_and_best_h264_at_or_below_cap() {
        let master = r#"#EXTM3U
#EXT-X-MEDIA:URI="https://manifest.googlevideo.com/api/manifest/wrong",TYPE=AUDIO,GROUP-ID="other",DEFAULT=YES
#EXT-X-MEDIA:URI="https://manifest.googlevideo.com/api/manifest/sound",TYPE=AUDIO,GROUP-ID="default",DEFAULT=YES
#EXT-X-STREAM-INF:CODECS="avc1.4D,mp4a.40.2",RESOLUTION=1280x720,AUDIO="default"
https://manifest.googlevideo.com/api/manifest/small
#EXT-X-STREAM-INF:CODECS="avc1.64,mp4a.40.2",RESOLUTION=1920x1080,AUDIO="default"
https://manifest.googlevideo.com/api/manifest/large
#EXT-X-STREAM-INF:CODECS="vp09,mp4a.40.2",RESOLUTION=3840x2160,AUDIO="other"
https://manifest.googlevideo.com/api/manifest/unsupported"#;
        let (h, Source::Playlist { video, audio }) = select(master, 720).unwrap() else {
            panic!()
        };
        assert_eq!(h, 720);
        assert!(video.ends_with("/small") && audio.ends_with("/sound"));
        assert_eq!(select(master, 2160).unwrap().0, 1080);
        assert!(select(master, 480).is_none());
    }

    #[test]
    fn validates_media_hosts_and_playlist_completeness() {
        let text = "#EXTM3U\n#EXTINF:5.75,\nhttps://a.googlevideo.com/videoplayback/id/1\n#EXTINF:3.5,\nhttps://b.googlevideo.com/videoplayback/id/2\n#EXT-X-ENDLIST";
        let v = segments(text).unwrap();
        assert_eq!((v.len(), v[1].start, v[1].end), (2, 5.75, 9.25));
        for bad in [
            text.replace("#EXT-X-ENDLIST", ""),
            text.replace("#EXTM3U", "#EXT-X-KEY:METHOD=AES-128"),
            text.replace("https:", "http:"),
            text.replace("a.googlevideo.com", "a.googlevideo.com.evil.com"),
            text.replace("5.75", "NaN"),
        ] {
            assert!(segments(&bad).is_err());
        }
    }

    #[test]
    fn strips_id3_time_tag_without_losing_audio() {
        let mut segment = b"ID3\x03\0\0\0\0\0\x03tag".to_vec();
        let sound = b"\xff\xf1exampleaac";
        segment.extend(sound);
        let mut out = Vec::new();
        write_segment(&segment[..], &mut out, true).unwrap();
        assert_eq!(out, sound);
        assert!(write_segment(&segment[..12], &mut out, true).is_err());
        assert!(write_segment(&b"HTML error page"[..], &mut out, false).is_err());
    }
}
