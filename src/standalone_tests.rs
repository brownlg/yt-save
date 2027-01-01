// Local HTTP transport is only used by the test harness. No third-party media.
use super::*;
use crate::youtube::{Source, Video};
use prost::Message;
use sabr::{
    proto::{FormatId, FormatInitializationMetadata, MediaHeader},
    ump::{PartType, write_part},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
    time::Duration,
};

fn serve(data: Vec<u8>, method: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.starts_with(method));
        let mut size = 0usize;
        loop {
            line.clear();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
            if let Some(s) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                size = s.trim().parse().unwrap();
            }
        }
        reader.read_exact(&mut vec![0; size]).unwrap();
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            data.len()
        )
        .unwrap();
        socket.write_all(&data).unwrap();
    });
    format!("http://{addr}/media")
}

fn save(source: Source, clip: Option<std::ops::Range<u32>>) -> ResultBox<mp4::Info> {
    let tmp = tempfile::tempdir()?;
    let job = Download {
        id: "Test_ID-123".into(),
        output: tmp.path().to_owned(),
        max_height: None,
        clip,
    };
    let dest = job.output.join(job.filename("demo"));
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent();
    job.save(
        &agent,
        Video {
            source,
            title: "demo".into(),
            seconds: 3,
            height: 64,
        },
    )?;
    Ok(mp4::inspect(&fs::read(dest)?).unwrap())
}

#[test]
#[ignore = "requires localhost sockets"]
fn direct_mp4_and_invalid_response() {
    let direct = |bytes| Source::Direct {
        video: serve(bytes, "GET "),
        audio: None,
    };
    let info = save(
        direct(include_bytes!("../fixtures/test.mp4").to_vec()),
        None,
    )
    .unwrap();
    assert!(info.audio && info.video && (info.seconds - 3.0).abs() < 0.1);
    assert!(save(direct(b"<html>Blocked</html>".to_vec()), None).is_err());
}

#[test]
#[ignore = "requires localhost sockets"]
fn segmented_download_and_clip() {
    let tools = media::Tools::new().unwrap();
    let input = tools.dir.path().join("fixture.mp4");
    fs::write(&input, include_bytes!("../fixtures/test.mp4")).unwrap();
    let formats = [134, 140].map(|itag| FormatId {
        itag: Some(itag),
        ..Default::default()
    });
    let mut data = Vec::new();
    for (index, format) in formats.iter().enumerate() {
        let track = tools.dir.path().join(format!("{index}.mp4"));
        assert!(
            Command::new(&tools.ffmpeg)
                .arg("-i")
                .arg(&input)
                .args([
                    "-v",
                    "error",
                    "-c",
                    "copy",
                    if index == 0 { "-an" } else { "-vn" },
                    "-movflags",
                    "frag_keyframe+empty_moov"
                ])
                .arg(&track)
                .status()
                .unwrap()
                .success()
        );
        let bytes = fs::read(track).unwrap();
        let split = bytes.windows(4).position(|s| s == b"moof").unwrap() - 4;
        let meta = FormatInitializationMetadata {
            format_id: Some(format.clone()),
            end_segment_num: Some(1),
            ..Default::default()
        };
        write_part(
            PartType::FORMAT_INITIALIZATION_METADATA,
            &meta.encode_to_vec(),
            &mut data,
        )
        .unwrap();
        for (i, chunk) in [&bytes[..split], &bytes[split..]].into_iter().enumerate() {
            let id = (index * 2 + i) as u8;
            let header = MediaHeader {
                header_id: Some(id.into()),
                format_id: Some(format.clone()),
                is_initialization_segment: Some(i == 0),
                segment_num: Some(i as i32),
                duration_ms: Some(3000),
                ..Default::default()
            };
            write_part(PartType::MEDIA_HEADER, &header.encode_to_vec(), &mut data).unwrap();
            write_part(PartType::MEDIA, &[&[id][..], chunk].concat(), &mut data).unwrap();
            write_part(PartType::MEDIA_END, &[id], &mut data).unwrap();
        }
    }
    let make = |bytes| Source::Segmented {
        url: serve(bytes, "POST "),
        formats: formats.clone(),
        config: vec![1],
        client: None,
    };
    let info = save(make(data.clone()), Some(1..2)).unwrap();
    assert!(info.audio && info.video && (info.seconds - 1.0).abs() < 0.1);
    data.pop();
    assert!(save(make(data), None).is_err());
}

#[test]
#[ignore = "requires localhost sockets"]
fn range_download_checks_each_chunk_and_rejects_changed_totals() {
    for second in ["bytes 3-5/6", "bytes 3-5/7", "bytes 2-4/6"] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/media", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for (start, range, body) in [(0, "bytes 0-2/6", "abc"), (3, second, "def")] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let headers = BufReader::new(&socket)
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|s| !s.is_empty())
                    .collect::<Vec<_>>();
                assert!(headers.iter().any(|s| {
                    s.to_ascii_lowercase()
                        .starts_with(&format!("range: bytes={start}-"))
                }));
                write!(socket,"HTTP/1.1 206 Partial Content\r\nContent-Range: {range}\r\nContent-Length: 3\r\nConnection: close\r\n\r\n{body}").unwrap();
            }
        });
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test");
        let agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .new_agent();
        let result = network::direct(&agent, &url, &path);
        if second == "bytes 3-5/6" {
            result.unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"abcdef");
        } else {
            assert!(result.is_err());
        }
        server.join().unwrap();
    }
}
