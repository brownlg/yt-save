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

fn response(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> ResultBox<ureq::Body> {
    match result {
        Ok(r) if r.status() == 200 => Ok(r.into_body()),
        Ok(r) => Err(format!("Unexpected HTTP status {}.", r.status()).into()),
        Err(ureq::Error::StatusCode(code)) => {
            Err(format!("Server refused the request (HTTP {code}).").into())
        }
        Err(_) => Err("Connection failed. Check the network and system TLS certificates.".into()),
    }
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
    youtube::parse_page(&page, id, cap)
}

pub fn direct(agent: &Agent, url: &str, dest: &Path) -> ResultBox<()> {
    let mut body = response(agent.get(url).call())?;
    let expected = body.content_length();
    let mut input = body.as_reader();
    let mut file = File::create(dest)?;
    let mut buf = [0; 65536];
    let mut written = 0u64;
    let mut progress = Instant::now();
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        written += n as u64;
        if progress.elapsed() >= Duration::from_secs(5) {
            eprintln!(
                "Received {} MB of {}",
                written / 1_000_000,
                dest.file_name().unwrap_or_default().to_string_lossy()
            );
            progress = Instant::now();
        }
    }
    if written == 0 || expected.is_some_and(|n| n != written) {
        return Err("Incomplete media response.".into());
    }
    Ok(())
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
            match session.handle(&part)? {
                Some(Event::Data { track, bytes }) => {
                    open[track.index()] = true;
                    files[track.index()].write_all(bytes)?;
                }
                Some(Event::SegmentEnd { track }) => open[track.index()] = false,
                Some(Event::Redirect(url)) if youtube::media_url(&url) => redirect = Some(url),
                None => (),
                _ => return Err("The server declined or ended this streaming session.".into()),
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
        version,
    } = source
    else {
        unreachable!()
    };
    let request = VideoPlaybackAbrRequest {
        video_playback_ustreamer_config: Some(config.clone()),
        streamer_context: Some(StreamerContext {
            client_info: version.as_ref().map(|v| ClientInfo {
                client_name: Some(1),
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
