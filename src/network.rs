use crate::{
    ResultBox,
    youtube::{self, Source, Video},
};
use prost::Message;
use sabr::{
    proto::{ClientInfo, StreamerContext, VideoPlaybackAbrRequest},
    session::{Event, Position, Session, Track},
    ump::UmpReader,
};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

pub fn agent() -> Agent {
    Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .https_only(true)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(45)))
        .user_agent(concat!("yt-save/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent()
}

// yt-save never includes temporary media URLs or visitor identifiers in diagnostics.
pub fn http_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(code) => format!("Server refused the request (HTTP {code})."),
        _ => "Connection failed. Check the network and system TLS certificates.".into(),
    }
}

fn response(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> ResultBox<ureq::Body> {
    let r = result.map_err(http_error)?;
    if r.status() != 200 {
        return Err(format!("Unexpected HTTP status {}.", r.status()).into());
    }
    Ok(r.into_body())
}

pub fn inspect(agent: &Agent, id: &str, cap: Option<u32>) -> ResultBox<Video> {
    let page = response(
        agent
            .get(format!("https://www.youtube.com/watch?v={id}"))
            .call(),
    )?
    .with_config()
    .limit(8 * 1024 * 1024)
    .read_to_string()?;
    let page_video = youtube::parse_page(&page, id, cap)?;
    // Keep a direct watch-page result. For segmented-only pages, ask the
    // player for MP4 tracks in the same anonymous visitor session.
    let Some(visitor) = youtube::visitor_id(&page) else {
        return Ok(page_video);
    };
    if matches!(page_video.source, Source::Direct { .. }) {
        return Ok(page_video);
    }

    const PLAYER_VERSION: &str = "1.02";
    let request = serde_json::json!({
        "videoId": id,
        "context": {"client": {
            "clientName": "VISIONOS",
            "clientVersion": PLAYER_VERSION,
            "visitorData": visitor
        }}
    });
    let data = response(
        agent
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("Content-Type", "application/json")
            .header("X-Goog-Visitor-Id", visitor)
            .send(request.to_string().as_str()),
    )?
    .with_config()
    .limit(4 * 1024 * 1024)
    .read_to_vec()?;
    let p = serde_json::from_slice(&data)?;
    let tracks = youtube::parse_player(&p, id, cap, Some((101, PLAYER_VERSION)))?;
    if tracks.seconds != page_video.seconds {
        return Err("Player and watch page disagree on the video duration.".into());
    }
    if let Some(url) = p["streamingData"]["hlsManifestUrl"].as_str()
        && let Some((height, source)) = crate::hls::resolve(agent, url, cap.unwrap_or(u32::MAX))?
    {
        return Ok(Video {
            height,
            source,
            ..page_video
        });
    }
    Ok(Video {
        title: page_video.title,
        ..tracks
    })
}

const RANGE_SIZE: u64 = 1024 * 1024;

fn media_request(
    agent: &Agent,
    url: &mut String,
    range: &str,
) -> ResultBox<ureq::http::Response<ureq::Body>> {
    for _ in 0..=5 {
        let r = agent
            .get(url.as_str())
            .header("Range", range)
            .call()
            .map_err(http_error)?;
        match r.status().as_u16() {
            200 | 206 => return Ok(r),
            301 | 302 | 303 | 307 | 308 => {
                *url = r
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| youtube::media_url(s))
                    .ok_or("Invalid media redirect.")?
                    .to_owned();
            }
            code => return Err(format!("Unexpected HTTP status {code} for a media track.").into()),
        }
    }
    Err("Too many media redirects.".into())
}

fn content_range(header: &str, offset: u64, end: u64) -> Option<(u64, u64)> {
    let (range, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let total = total.parse::<u64>().ok()?;
    let (first, last) = range.split_once('-')?;
    let first = first.parse::<u64>().ok()?;
    let last = last.parse::<u64>().ok()?;
    if first != offset || last < first || last > end || last >= total {
        return None;
    }
    Some((last - first + 1, total))
}

pub fn direct(agent: &Agent, url: &str, dest: &Path) -> ResultBox<()> {
    let mut endpoint = url.to_owned();
    let mut file = File::create(dest)?;
    let mut offset = 0u64;
    let mut total = None;
    let mut progress = Instant::now();
    loop {
        let end = offset.saturating_add(RANGE_SIZE - 1);
        let mut r = media_request(agent, &mut endpoint, &format!("bytes={offset}-{end}"))
            .map_err(|e| format!("{e} Received {offset} bytes."))?;
        let expected = if r.status() == 206 {
            let (length, size) = r
                .headers()
                .get("content-range")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| content_range(s, offset, end))
                .ok_or("Missing or invalid media byte range.")?;
            if total.is_some_and(|previous| previous != size) {
                return Err("Media size changed during download.".into());
            }
            total = Some(size);
            Some(length)
        } else if offset == 0 {
            r.body().content_length()
        } else {
            return Err("Media server ignored a continuation range.".into());
        };
        let mut input = r.body_mut().as_reader();
        let bytes = std::io::copy(
            &mut input
                .by_ref()
                .take(expected.unwrap_or(u64::MAX).saturating_add(1)),
            &mut file,
        )?;
        if bytes == 0 || expected.is_some_and(|n| n != bytes) {
            return Err("Incomplete media response.".into());
        }
        offset += bytes;
        if total.is_none_or(|n| offset == n) {
            return Ok(());
        }
        if progress.elapsed() >= Duration::from_secs(5) {
            eprintln!(
                "Received {} MB of {}",
                offset / 1_000_000,
                dest.file_name().unwrap_or_default().to_string_lossy()
            );
            progress = Instant::now();
        }
    }
}

fn receive(
    mut input: impl Read,
    session: &mut Session,
    files: &mut [impl Write; 2],
) -> ResultBox<Option<String>> {
    let mut reader = UmpReader::new();
    let mut buf = [0; 65536];
    let mut open = [false; 2];
    let mut redirect = None;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        reader.push(&buf[..n]);
        while let Some(part) = reader.next_part()? {
            let part = normalize_time(part)?;
            match session.handle(&part)? {
                Some(Event::Data { track, bytes }) => {
                    open[track.index()] = true;
                    files[track.index()].write_all(bytes)?;
                }
                Some(Event::SegmentEnd { track }) => open[track.index()] = false,
                Some(Event::Redirect(url)) if youtube::media_url(&url) => redirect = Some(url),
                None => (),
                Some(Event::Rejected) => {
                    return Err("YouTube declined the playback session.".into());
                }
                Some(Event::Reload) => return Err("Player requested fresh metadata.".into()),
                Some(Event::Failed) => {
                    return Err("Media server reported a playback failure.".into());
                }
                _ => return Err("Invalid streaming redirect.".into()),
            }
        }
    }
    if open.contains(&true) || reader.pending_len() != 0 {
        return Err("Truncated stream segment.".into());
    }
    Ok(redirect)
}

pub fn segmented(
    agent: &Agent,
    source: &Source,
    paths: [&Path; 2],
    end: Option<u32>,
) -> ResultBox<()> {
    let Source::Segmented {
        url,
        formats,
        config,
        client,
    } = source
    else {
        unreachable!()
    };
    let request = VideoPlaybackAbrRequest {
        video_playback_ustreamer_config: Some(config.clone()),
        streamer_context: Some(StreamerContext {
            client_info: client.as_ref().map(|(name, v)| ClientInfo {
                client_name: Some(*name),
                client_version: Some(v.clone()),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    let [v, a] = formats.clone();
    let mut session = Session::new(&request.encode_to_vec(), v, a, [Position::default(); 2])?;
    let mut files = [File::create(paths[0])?, File::create(paths[1])?];
    let mut endpoint = url.clone();
    let mut stalls = 0;
    let mut progress = Instant::now();
    loop {
        let before = Track::ALL.map(|t| session.position(t));
        let mut body = response(
            agent
                .post(&endpoint)
                .header("Content-Type", "application/x-protobuf")
                .send(session.request_body().as_slice()),
        )?;
        if let Some(next) = receive(body.as_reader(), &mut session, &mut files)? {
            endpoint = next
        }
        let positions = Track::ALL.map(|t| session.position(t));
        if progress.elapsed() >= Duration::from_secs(5) {
            eprintln!(
                "Received {} seconds of video and audio",
                positions[0].end_ms.min(positions[1].end_ms) / 1000
            );
            progress = Instant::now();
        }
        if session.is_finished()
            || end.is_some_and(|s| positions.iter().all(|p| p.end_ms >= i64::from(s) * 1000))
        {
            return Ok(());
        }
        stalls = if before == positions { stalls + 1 } else { 0 };
        if stalls >= 3 || session.backoff_ms() > 60_000 {
            return Err("No further media available in this session.".into());
        }
        std::thread::sleep(Duration::from_millis(session.backoff_ms().into()));
    }
}

// Some players send only timescale ticks. The session library consumes milliseconds.
fn normalize_time(part: sabr::ump::Part) -> ResultBox<sabr::ump::Part> {
    use sabr::ump::{PartType, write_part};
    if part.kind() != PartType::MEDIA_HEADER {
        return Ok(part);
    }
    let mut h = sabr::proto::MediaHeader::decode(part.payload())?;
    if h.is_initialization_segment == Some(true) || h.duration_ms.unwrap_or(0) > 0 {
        return Ok(part);
    }
    let Some(t) = &h.time_range else {
        return Ok(part);
    };
    let scale = i64::from(t.timescale.filter(|s| *s > 0).ok_or("Invalid timescale.")?);
    let start = t.start_ticks.unwrap_or(0);
    if start < 0 {
        return Err("Negative start time.".into());
    }
    let length = t
        .duration_ticks
        .filter(|x| *x > 0)
        .ok_or("Missing duration.")?;
    let ms = |x: i64| {
        x.checked_mul(1000)
            .map(|v| v / scale)
            .ok_or("Invalid time.")
    };
    let first = ms(start)?;
    let end = ms(start.checked_add(length).ok_or("Invalid end.")?)?;
    h.start_ms = Some(first);
    h.duration_ms = Some(end - first);
    let mut bytes = Vec::new();
    write_part(part.kind(), &h.encode_to_vec(), &mut bytes)?;
    let mut reader = UmpReader::new();
    reader.push(&bytes);
    Ok(reader.next_part()?.ok_or("Invalid header.")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sabr::proto::{MediaHeader, TimeRange};
    use sabr::ump::{PartType, write_part};

    #[test]
    fn byte_ranges_cannot_overlap_skip_or_overrun() {
        assert_eq!(content_range("bytes 4-6/7", 4, 8), Some((3, 7)));
        for invalid in [
            "bytes 3-5/8",
            "bytes 5-6/7",
            "bytes 4-3/7",
            "bytes 4-7/7",
            "bytes 4-9/14",
            "bytes */7",
            "bytes 4-5/*",
        ] {
            assert_eq!(content_range(invalid, 4, 8), None, "{invalid}");
        }
    }

    #[test]
    fn converts_segment_ticks_before_advancing_playback() {
        let header = MediaHeader {
            time_range: Some(TimeRange {
                start_ticks: Some(70656),
                duration_ticks: Some(70656),
                timescale: Some(12288),
            }),
            ..Default::default()
        };
        let mut wire = Vec::new();
        write_part(PartType::MEDIA_HEADER, &header.encode_to_vec(), &mut wire).unwrap();
        let mut reader = UmpReader::new();
        reader.push(&wire);
        let part = normalize_time(reader.next_part().unwrap().unwrap()).unwrap();
        let converted = MediaHeader::decode(part.payload()).unwrap();
        assert_eq!(converted.start_ms, Some(5750));
        assert_eq!(converted.duration_ms, Some(5750));
    }
}
