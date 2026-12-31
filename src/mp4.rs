// Read the MP4 container metadata without loading the video payload into RAM.
use std::io::{Read, Seek, SeekFrom};
#[derive(Debug, PartialEq)]
pub struct Info {
    pub seconds: f64,
    pub audio: bool,
    pub video: bool,
}

fn u32_at(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(pos..pos + 4)?.try_into().ok()?))
}

fn next_box<'a>(data: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let kind = data.get(4..8)?;
    let (header, size) = match u32_at(data, 0)? {
        0 => (8, data.len()),
        1 => (
            16,
            usize::try_from(u64::from_be_bytes(data.get(8..16)?.try_into().ok()?)).ok()?,
        ),
        n => (8, n as usize),
    };
    let body = data.get(header..size)?;
    *data = data.get(size..)?;
    Some((kind, body))
}

fn child<'a>(mut data: &'a [u8], wanted: &[u8; 4]) -> Option<&'a [u8]> {
    while !data.is_empty() {
        let (kind, body) = next_box(&mut data)?;
        if kind == wanted {
            return Some(body);
        }
    }
    None
}

pub fn inspect(data: &[u8]) -> Option<Info> {
    if child(data, b"mdat")?.is_empty() {
        return None;
    }
    metadata(child(data, b"moov")?)
}

pub fn inspect_file(path: &std::path::Path) -> Option<Info> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut offset = 0;
    let mut media = false;
    let mut info = None;
    while offset < len {
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut header = [0; 8];
        file.read_exact(&mut header).ok()?;
        let (size, prefix) = match u32_at(&header, 0)? {
            0 => (len - offset, 8),
            1 => {
                let mut wide = [0; 8];
                file.read_exact(&mut wide).ok()?;
                (u64::from_be_bytes(wide), 16)
            }
            n => (u64::from(n), 8),
        };
        if size < prefix || size > len - offset {
            return None;
        }
        match &header[4..] {
            b"mdat" if size > prefix => media = true,
            b"moov" if size - prefix <= 64 * 1024 * 1024 => {
                let mut buf = vec![0; (size - prefix) as usize];
                file.read_exact(&mut buf).ok()?;
                info = metadata(&buf);
            }
            _ => (),
        }
        offset += size;
    }
    info.filter(|_| media)
}

fn metadata(mut movie: &[u8]) -> Option<Info> {
    let head = child(movie, b"mvhd")?;
    let (scale, duration) = match head.first()? {
        0 => (u32_at(head, 12)?, u32_at(head, 16)? as u64),
        1 => (
            u32_at(head, 20)?,
            u64::from_be_bytes(head.get(24..32)?.try_into().ok()?),
        ),
        _ => return None,
    };
    if scale == 0 || duration == 0 {
        return None;
    }
    let mut result = Info {
        seconds: duration as f64 / scale as f64,
        video: false,
        audio: false,
    };
    while !movie.is_empty() {
        let (kind, track) = next_box(&mut movie)?;
        if kind == b"trak" {
            let handler = child(child(track, b"mdia")?, b"hdlr")?;
            match handler.get(8..12)? {
                b"vide" => result.video = true,
                b"soun" => result.audio = true,
                _ => (),
            }
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &[u8] = include_bytes!("../fixtures/test.mp4");

    #[test]
    fn finds_both_tracks_and_movie_duration() {
        assert_eq!(
            inspect(SAMPLE),
            Some(Info {
                seconds: 3.0,
                video: true,
                audio: true
            })
        );
    }

    #[test]
    fn rejects_invalid_sizes_and_truncated_media() {
        for bytes in [
            &SAMPLE[..7],
            &SAMPLE[..SAMPLE.len() - 1],
            b"\0\0\0\x04moov",
            b"\0\0\0\x01moov",
        ] {
            assert_eq!(inspect(bytes), None);
        }
    }
}
