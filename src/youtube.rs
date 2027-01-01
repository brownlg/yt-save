// Only the ID goes to the downloader. Discard tracking, timestamps and playlist IDs.
pub fn video_id(url: &str) -> Option<&str> {
    // Some chat apps copy a plain link as [link](link). Avoid ambiguous labels.
    let url = url.trim();
    let url = if let Some(markdown) = url.strip_prefix('[') {
        let (label, target) = markdown.strip_suffix(')')?.split_once("](")?;
        (label == target).then_some(target)?
    } else {
        url
    };
    let (host, rest) = url.strip_prefix("https://")?.split_once('/')?;
    let rest = rest.split('#').next()?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let path = path.strip_suffix('/').unwrap_or(path);

    let id = match host.to_ascii_lowercase().as_str() {
        "youtu.be" => path,
        "youtube.com" | "www.youtube.com" | "m.youtube.com" => {
            if path == "watch" {
                let mut ids = query.split('&').filter_map(|s| s.strip_prefix("v="));
                let first = ids.next()?;
                if ids.next().is_some() {
                    return None;
                }
                first
            } else {
                path.strip_prefix("shorts/")
                    .or_else(|| path.strip_prefix("embed/"))?
            }
        }
        _ => return None,
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then_some(id)
}

use crate::ResultBox;
use base64::prelude::*;
use sabr::proto::FormatId;
use serde_json::Value;

pub struct Video {
    pub title: String,
    pub seconds: u64,
    pub height: u32,
    pub source: Source,
}

pub enum Source {
    Playlist {
        video: String,
        audio: String,
    },
    Direct {
        video: String,
        audio: Option<String>,
    },
    Segmented {
        url: String,
        formats: [FormatId; 2],
        config: Vec<u8>,
        client: Option<(i32, String)>,
    },
}

pub fn media_url(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let Some(host) = uri.host() else { return false };
    uri.scheme_str() == Some("https")
        && uri.authority().is_some_and(|a| a.as_str() == host)
        && host.ends_with(".googlevideo.com")
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
        && uri.path() == "/videoplayback"
        && !url.contains(['\\', '#'])
}

fn direct(f: &Value) -> Option<&str> {
    f["url"].as_str().filter(|s| media_url(s))
}

fn format_id(f: &Value) -> Option<FormatId> {
    Some(FormatId {
        itag: Some(f["itag"].as_i64()?.try_into().ok()?),
        last_modified: f["lastModified"].as_str().and_then(|x| x.parse().ok()),
        xtags: f["xtags"].as_str().map(str::to_owned),
    })
}

fn available(f: &Value) -> bool {
    [
        "signatureCipher",
        "cipher",
        "drmFamilies",
        "licenseInfos",
        "drmTrackType",
    ]
    .iter()
    .all(|k| f[*k].is_null())
}

fn formats(data: &Value) -> impl Iterator<Item = &Value> + Clone {
    data.as_array()
        .into_iter()
        .flatten()
        .filter(|f| available(f))
}

pub fn parse_page(html: &str, id: &str, cap: Option<u32>) -> ResultBox<Video> {
    let p = html
        .match_indices("ytInitialPlayerResponse")
        .find_map(|(i, key)| {
            let tail = html[i + key.len()..]
                .trim_start()
                .strip_prefix('=')?
                .trim_start();
            serde_json::Deserializer::from_str(tail)
                .into_iter::<Value>()
                .next()?
                .ok()
        })
        .ok_or("No player data. This page may require a browser or consent.")?;
    let version = html
        .split_once("\"INNERTUBE_CLIENT_VERSION\":\"")
        .and_then(|(_, tail)| tail.split('"').next())
        .filter(|s| s.len() < 64 && s.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        .map(|v| (1, v));
    parse_player(&p, id, cap, version)
}

pub fn parse_player(
    p: &Value,
    id: &str,
    cap: Option<u32>,
    client: Option<(i32, &str)>,
) -> ResultBox<Video> {
    let details = &p["videoDetails"];
    let streams = &p["streamingData"];
    if p["playabilityStatus"]["status"] == "LOGIN_REQUIRED" {
        return Err("YouTube requires sign-in for playback. No media downloaded.".into());
    }
    if p["playabilityStatus"]["status"] != "OK"
        || details["videoId"] != id
        || details["isLive"] == true
        || !streams["licenseInfos"].is_null()
    {
        return Err("Unavailable, restricted, live or protected video.".into());
    }
    let seconds = details["lengthSeconds"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .ok_or("Expected a recorded video with a known duration.")?;
    let title = details["title"]
        .as_str()
        .unwrap_or(id)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let height = |f: &Value| {
        let h = u32::try_from(f["height"].as_u64()?).ok()?;
        let mime = f["mimeType"].as_str()?;
        (h > 0
            && h <= cap.unwrap_or(u32::MAX)
            && mime.starts_with("video/mp4")
            && mime.contains("avc1"))
        .then_some(h)
    };
    let adaptive = formats(&streams["adaptiveFormats"]);
    let audio = adaptive.clone().filter(|f| {
        let mime = f["mimeType"].as_str().unwrap_or("");
        mime.starts_with("audio/mp4")
            && mime.contains("mp4a")
            && f["audioTrack"]["audioIsDefault"] != false
            && f["isDrc"] != true
    });
    let best_audio = audio
        .clone()
        .filter(|a| direct(a).is_some())
        .max_by_key(|a| a["bitrate"].as_u64());
    let split = adaptive
        .clone()
        .filter_map(|f| Some((height(f)?, direct(f)?, Some(direct(best_audio?)?))));
    let combined = formats(&streams["formats"]).filter_map(|f| {
        if !f["mimeType"].as_str()?.contains("mp4a") {
            return None;
        }
        Some((height(f)?, direct(f)?, None))
    });
    if let Some((height, video, audio)) = split.chain(combined).max_by_key(|s| s.0) {
        return Ok(Video {
            title,
            seconds,
            height,
            source: Source::Direct {
                video: video.into(),
                audio: audio.map(str::to_owned),
            },
        });
    }
    let segmented = || {
        let url = streams["serverAbrStreamingUrl"]
            .as_str()
            .filter(|s| media_url(s))?
            .to_owned();
        let encoded=p.pointer("/playerConfig/mediaCommonConfig/mediaUstreamerRequestConfig/videoPlaybackUstreamerConfig")?.as_str()?.trim_end_matches('=');
        let config = BASE64_URL_SAFE_NO_PAD
            .decode(encoded)
            .or_else(|_| BASE64_STANDARD_NO_PAD.decode(encoded))
            .ok()?;
        if config.is_empty() {
            return None;
        }
        let (h, v) = adaptive
            .filter_map(|f| Some((height(f)?, format_id(f)?)))
            .max_by_key(|s| s.0)?;
        let a = audio
            .max_by_key(|f| f["bitrate"].as_u64())
            .and_then(format_id)?;

        Some((
            h,
            Source::Segmented {
                url,
                formats: [v, a],
                config,
                client: client.map(|(name, v)| (name, v.to_owned())),
            },
        ))
    };
    let (height,source)=segmented().ok_or("No compatible H.264/AAC streams within the height limit. For supported, authorized videos, 0.2.0 is available separately.")?;
    Ok(Video {
        title,
        seconds,
        height,
        source,
    })
}

pub fn visitor_id(page: &str) -> Option<&str> {
    let (_, tail) = page.split_once("\"VISITOR_DATA\":\"")?;
    let (value, _) = tail.split_once('"')?;
    (!value.is_empty()
        && value.len() < 1024
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"=%-_".contains(&b)))
    .then_some(value)
}
