use super::*;

const URL: &str = "https://youtu.be/Test_ID-123";
const CANONICAL: &str = "https://www.youtube.com/watch?v=Test_ID-123";

fn options(args: &[&str]) -> Result<Download, String> {
    parse(args.iter().map(|s| s.to_string()))
}

#[test]
fn recognizes_video_links() {
    assert_eq!(
        youtube::video_id(&format!("[{URL}]({URL})")),
        Some("Test_ID-123")
    );
    assert_eq!(youtube::video_id(&format!("[other]({URL})")), None);
    for url in [
        CANONICAL,
        URL,
        "https://youtu.be/Test_ID-123?si=tracking",
        "https://m.youtube.com/watch?t=42&v=Test_ID-123&list=abc",
        "https://youtube.com/shorts/Test_ID-123/",
        "https://www.youtube.com/embed/Test_ID-123#fragment",
    ] {
        assert_eq!(youtube::video_id(url), Some("Test_ID-123"), "{url}");
    }
}

#[test]
fn rejects_ambiguous_or_unsupported_links() {
    for url in [
        "https://youtube.com.evil.example/watch?v=Test_ID-123",
        "https://youtube.com@example.org/watch?v=Test_ID-123",
        "http://youtu.be/Test_ID-123",
        "https://youtube.com/playlist?list=Test_ID-123",
        "https://youtube.com/watch?v=Test_ID-123&v=Test_ID-456",
        "https://youtu.be/Test_ID-123/extra",
        "https://youtu.be/short",
        "https://youtu.be/Test_ID-12;",
        "file:///video.mp4",
    ] {
        assert_eq!(youtube::video_id(url), None, "{url}");
    }
}

#[test]
fn requires_confirmation() {
    let result = options(&[URL]);
    assert!(matches!(result, Err(message) if message.contains("--authorized")));
}

#[test]
fn rejects_invalid_arguments() {
    for args in [
        vec!["--authorized"],
        vec!["--authorized", URL, URL],
        vec!["--authorized", URL, "--output"],
        vec!["--authorized", URL, "--max-height", "0"],
        vec!["--authorized", URL, "--max-height", "720p"],
        vec!["--authorized", URL, "--exec", "command"],
    ] {
        assert!(options(&args).is_err(), "{args:?}");
    }
}

#[test]
fn defaults_to_one_video_and_discards_unrelated_parameters() {
    let download = options(&["--authorized", "https://youtu.be/Test_ID-123?list=abc&t=7"]).unwrap();
    assert_eq!(download.output, PathBuf::from("downloads"));
    assert_eq!(download.id, "Test_ID-123");
    assert!(download.clip.is_none());
    assert!(download.max_height.is_none());
}

#[test]
fn timestamps_support_long_movies_and_zero() {
    assert_eq!(timestamp("0:00"), Some(0));
    assert_eq!(timestamp("90:05"), Some(5405));
    assert_eq!(timestamp("01:30:05"), Some(5405));
    for bad in ["-1:00", "0:60", "01:60:00", "1:2", "abc", "4294967295:00"] {
        assert_eq!(timestamp(bad), None);
    }
}

#[test]
fn selects_a_named_clip() {
    let download = options(&["--authorized", URL, "--start", "1:30", "--end", "02:45"]).unwrap();
    assert_eq!(download.clip, Some(90..165));
}

#[test]
fn rejects_incomplete_or_invalid_clips() {
    for flags in [
        vec!["--start", "0:00"],
        vec!["--end", "1:00"],
        vec!["--start", "1:00", "--end", "1:00"],
        vec!["--start", "2:00", "--end", "1:00"],
        vec!["--start", "0:00", "--end", "0:99"],
        vec!["--start", "0:00", "--start", "0:01", "--end", "0:02"],
    ] {
        let mut args = vec!["--authorized", URL];
        args.extend(flags);
        assert!(options(&args).is_err(), "{args:?}");
    }
}
use serde_json::json;
use youtube::{Source, parse_page};
const ID: &str = "Test_ID-123";
fn page(streams: serde_json::Value) -> String {
    let player = json!({
        "videoDetails":{"videoId":ID,"lengthSeconds":"3","title":"Test clip"},
        "playabilityStatus":{"status":"OK"},
        "streamingData":streams,
        "playerConfig":{"mediaCommonConfig":{"mediaUstreamerRequestConfig":{"videoPlaybackUstreamerConfig":"AQI="}}}
    });
    format!("<script>var ytInitialPlayerResponse = {player};</script>")
}

#[test]
fn selects_highest_compatible_pair_under_cap() {
    let html = page(json!({
        "formats":[{"height":360,"mimeType":"video/mp4; codecs=\"avc1, mp4a\"","url":"https://v.googlevideo.com/videoplayback?a"}],
        "adaptiveFormats":[
           {"height":720,"mimeType":"video/mp4; codecs=\"avc1\"","url":"https://v.googlevideo.com/videoplayback?b"},
           {"height":1080,"mimeType":"video/mp4; codecs=\"avc1\"","url":"https://v.googlevideo.com/videoplayback?c"},
           {"mimeType":"audio/mp4; codecs=\"mp4a\"","url":"https://v.googlevideo.com/videoplayback?d"}
        ]
    }));
    assert!(matches!(
        parse_page(&html, ID, Some(480)).unwrap().source,
        Source::Direct { audio: None, .. }
    ));
    let v = parse_page(&html, ID, Some(720)).unwrap();
    assert_eq!(v.height, 720);
    assert!(
        matches!(v.source,Source::Direct{video,audio:Some(audio)} if video.ends_with("?b")&&audio.ends_with("?d"))
    );
    assert_eq!(parse_page(&html, ID, None).unwrap().height, 1080);
    assert!(parse_page(&html, ID, Some(120)).is_err());
    assert!(parse_page(&html, "wrong", None).is_err());
    assert!(parse_page(&html.replace("\"OK\"", "\"LOGIN_REQUIRED\""), ID, None).is_err());
}

#[test]
fn rejects_unsafe_media_urls() {
    for url in [
        "http://v.googlevideo.com/videoplayback",
        "https://googlevideo.com.evil.com/videoplayback",
        "https://a@v.googlevideo.com/videoplayback",
        "https://v.googlevideo.com:443/videoplayback",
        "https://x.googlevideo.com/other",
        "file:///test",
    ] {
        assert!(!youtube::media_url(url), "{url}");
    }
}

#[test]
fn parses_segmented_config_and_skips_protected_streams() {
    let html = page(json!({
        "serverAbrStreamingUrl":"https://v.googlevideo.com/videoplayback?t",
        "adaptiveFormats":[
            {"itag":134,"height":360,"mimeType":"video/mp4; codecs=\"avc1\"","lastModified":"123"},
            {"itag":140,"mimeType":"audio/mp4; codecs=\"mp4a\""}
        ]
    }));
    let Source::Segmented {
        formats, config, ..
    } = parse_page(&html, ID, None).unwrap().source
    else {
        panic!()
    };
    assert_eq!(formats[0].last_modified, Some(123));
    assert_eq!(formats[1].itag, Some(140));
    assert_eq!(config, [1, 2]);
    for field in ["signatureCipher", "drmFamilies", "cipher"] {
        assert!(
            parse_page(
                &html.replace("\"height\"", &format!("\"{field}\":true,\"height\"")),
                ID,
                None
            )
            .is_err()
        );
    }
}

#[test]
fn safe_filename_includes_id_and_clip() {
    let job = options(&["--authorized", URL, "--start", "0:01", "--end", "0:03"]).unwrap();
    let file = job.filename("../C:\\foo:bar?");
    assert!(!file.contains(['/', '\\', ':', '?']));
    assert!(file.ends_with("[Test_ID-123] [1s-3s].mp4"));
}

#[test]
fn visitor_is_scoped_to_an_anonymous_watch_page() {
    assert_eq!(
        youtube::visitor_id(r#"{"VISITOR_DATA":"abc%3D_123-"}"#),
        Some("abc%3D_123-")
    );
    for invalid in [
        "",
        r#"{"VISITOR_DATA":""}"#,
        r#"{"VISITOR_DATA":"foo\r\nHost: bad"}"#,
    ] {
        assert_eq!(youtube::visitor_id(invalid), None);
    }
}

#[test]
fn supplemental_tracks_require_the_same_public_video() {
    let mut player = json!({
        "videoDetails":{"videoId":ID,"lengthSeconds":"130","title":"Demo"},
        "playabilityStatus":{"status":"OK"},
        "streamingData":{"adaptiveFormats":[
            {"height":1080,"mimeType":"video/mp4; codecs=\"avc1.640028\"","url":"https://a.googlevideo.com/videoplayback?video"},
            {"mimeType":"audio/mp4; codecs=\"mp4a.40.2\"","url":"https://a.googlevideo.com/videoplayback?audio"}
        ]}
    });
    assert!(matches!(
        youtube::parse_player(&player, ID, None, None)
            .unwrap()
            .source,
        Source::Direct { audio: Some(_), .. }
    ));
    assert!(youtube::parse_player(&player, "wrong", None, None).is_err());
    assert!(youtube::parse_player(&player, ID, Some(720), None).is_err());
    player["playabilityStatus"]["status"] = json!("LOGIN_REQUIRED");
    assert!(youtube::parse_player(&player, ID, None, None).is_err());
}
