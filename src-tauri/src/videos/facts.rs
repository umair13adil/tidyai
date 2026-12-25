//! Reads what a video file says about itself: length, size in pixels, when and with
//! what it was recorded. Only the headers are read, so a folder of large videos is
//! quick, and nothing is decoded.

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    pub seconds: Option<f64>,
    /// As shown, so a phone video held upright is taller than wide.
    pub width: u32,
    pub height: u32,
    /// "h264", "hevc", "av1", "vp9" or "other". None if it isn't known.
    pub codec: Option<String>,
    /// Local time as "YYYY-MM-DD HH.MM.SS", written by the recording app with its
    /// time zone.
    pub recorded: Option<String>,
    /// When the file was first written. For downloads that is when it was converted.
    pub created: Option<String>,
    pub camera: Option<String>,
    pub has_location: bool,
}

/// The index of a long 4K video is a few MB. Anything larger is damaged.
const MAX_INDEX: u64 = 64 << 20;

/// What the file says. A damaged or unknown file only gives fewer facts.
pub fn read(path: &Path) -> Facts {
    let go = || -> io::Result<Facts> {
        let mut f = fs::File::open(path)?;
        let mut head = [0u8; 12];
        f.read_exact(&mut head)?;
        f.rewind()?;
        Ok(if head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
            matroska(&start_of(&mut f)?)
        } else if head.starts_with(b"RIFF") && &head[8..] == b"AVI " {
            avi(&start_of(&mut f)?)
        } else {
            match find_moov(&mut f)? {
                Some((_, moov)) => mp4(&moov),
                None => Facts::default(),
            }
        })
    };
    go().unwrap_or_default()
}

fn start_of(f: &mut fs::File) -> io::Result<Vec<u8>> {
    let mut b = Vec::new();
    f.take(1 << 20).read_to_end(&mut b)?;
    Ok(b)
}

fn local(unix: i64) -> Option<String> {
    let t = DateTime::from_timestamp(unix, 0)?;
    // 1990. Cameras without a clock write 1904 or 1970.
    (unix > 631_152_000 && unix < Local::now().timestamp() + 86_400).then(|| {
        t.with_timezone(&Local)
            .format("%Y-%m-%d %H.%M.%S")
            .to_string()
    })
}

// --------------------------------------------------------------- MP4 and MOV ---

pub type Kind = [u8; 4];

/// A box in `b`: its type, where it starts and where its content is.
#[derive(Debug, Clone, Copy)]
pub struct Atom {
    pub kind: Kind,
    pub start: usize,
    pub body: usize,
    pub end: usize,
}

pub fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

pub fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The boxes in `b[from..to]`. Stops at the first one that doesn't fit.
pub fn atoms(b: &[u8], from: usize, to: usize) -> Vec<Atom> {
    let to = to.min(b.len());
    let mut out = Vec::new();
    let mut i = from;
    while i + 8 <= to {
        let (Some(size), Some(kind)) = (be32(b, i), b.get(i + 4..i + 8)) else {
            break;
        };
        let (header, size) = match size {
            0 => (8, to - i),
            1 => match be64(b, i + 8).map(usize::try_from) {
                Some(Ok(n)) => (16, n),
                _ => break,
            },
            n => (8, n as usize),
        };
        if size < header || size > to - i {
            break;
        }
        out.push(Atom {
            kind: kind.try_into().unwrap(),
            start: i,
            body: i + header,
            end: i + size,
        });
        i += size;
    }
    out
}

pub fn child(b: &[u8], parent: Atom, kind: &Kind) -> Option<Atom> {
    atoms(b, parent.body, parent.end)
        .into_iter()
        .find(|a| a.kind == *kind)
}

/// One box at the top of a file, without its content.
#[derive(Debug, Clone, Copy)]
pub struct Top {
    pub kind: Kind,
    pub start: u64,
    pub header: u64,
    pub size: u64,
}

pub fn top_boxes(f: &mut fs::File) -> io::Result<Vec<Top>> {
    let len = f.metadata()?.len();
    let mut out = Vec::new();
    let mut at = 0;
    while at < len.saturating_sub(7) && out.len() < 100_000 {
        f.seek(SeekFrom::Start(at))?;
        let mut h = [0u8; 16];
        let n = if len - at >= 16 { 16 } else { 8 };
        f.read_exact(&mut h[..n])?;
        let kind: Kind = h[4..8].try_into().unwrap();
        let (header, size) = match be32(&h, 0).unwrap_or(0) {
            0 => (8, len - at),
            1 => (16, be64(&h, 8).unwrap_or(0)),
            n => (8, u64::from(n)),
        };
        let known = kind.iter().all(|c| (0x20..0x7f).contains(c) || *c == 0xa9);
        if size < header || !known {
            break;
        }
        out.push(Top {
            kind,
            start: at,
            header,
            size: size.min(len - at),
        });
        at = at.saturating_add(size);
    }
    Ok(out)
}

/// The index of an MP4 or MOV: where it is and its bytes, with its own header.
pub fn find_moov(f: &mut fs::File) -> io::Result<Option<(u64, Vec<u8>)>> {
    let Some(top) = top_boxes(f)?.into_iter().find(|t| &t.kind == b"moov") else {
        return Ok(None);
    };
    if top.size > MAX_INDEX {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(top.start))?;
    let mut b = vec![0; top.size as usize];
    f.read_exact(&mut b)?;
    Ok(Some((top.start, b)))
}

/// "vide" for the picture, "soun" for the sound.
pub fn handler(b: &[u8], trak: Atom) -> Option<Kind> {
    let hdlr = child(b, child(b, trak, b"mdia")?, b"hdlr")?;
    b.get(hdlr.body + 8..hdlr.body + 12)?.try_into().ok()
}

fn mp4(b: &[u8]) -> Facts {
    let mut out = Facts::default();
    let Some(moov) = atoms(b, 0, b.len()).first().copied() else {
        return out;
    };
    for a in atoms(b, moov.body, moov.end) {
        match &a.kind {
            b"mvhd" => {
                let long = b.get(a.body) == Some(&1);
                let (created, scale, length) = if long {
                    (
                        be64(b, a.body + 4),
                        be32(b, a.body + 20),
                        be64(b, a.body + 24),
                    )
                } else {
                    (
                        be32(b, a.body + 4).map(u64::from),
                        be32(b, a.body + 12),
                        be32(b, a.body + 16).map(u64::from),
                    )
                };
                // Counted from 1904.
                out.created = created
                    .and_then(|t| i64::try_from(t).ok())
                    .and_then(|t| local(t - 2_082_844_800));
                if let (Some(scale @ 1..), Some(length @ 1..)) = (scale, length) {
                    out.seconds = Some(length as f64 / f64::from(scale));
                }
            }
            b"trak" if out.width == 0 && handler(b, a) == Some(*b"vide") => {
                if let Some(size) = child(b, a, b"tkhd").and_then(|t| shown_size(b, t)) {
                    (out.width, out.height) = size;
                }
                out.codec = codec(b, a).map(Into::into);
            }
            b"udta" => user_data(b, a, &mut out),
            b"meta" => apple_meta(b, a, &mut out),
            _ => {}
        }
    }
    out
}

fn shown_size(b: &[u8], tkhd: Atom) -> Option<(u32, u32)> {
    let matrix = tkhd.body + if b.get(tkhd.body)? == &1 { 52 } else { 40 };
    let (w, h) = (be32(b, matrix + 36)? >> 16, be32(b, matrix + 40)? >> 16);
    let turned = be32(b, matrix)? == 0 && be32(b, matrix + 16)? == 0;
    Some(if turned { (h, w) } else { (w, h) })
}

fn codec(b: &[u8], trak: Atom) -> Option<&'static str> {
    let minf = child(b, child(b, trak, b"mdia")?, b"minf")?;
    let stsd = child(b, child(b, minf, b"stbl")?, b"stsd")?;
    Some(match b.get(stsd.body + 12..stsd.body + 16)? {
        b"avc1" | b"avc3" => "h264",
        b"hvc1" | b"hev1" | b"dvh1" | b"dvhe" => "hevc",
        b"av01" => "av1",
        b"vp09" => "vp9",
        _ => "other",
    })
}

fn user_data(b: &[u8], udta: Atom, out: &mut Facts) {
    for a in atoms(b, udta.body, udta.end) {
        match &a.kind {
            b"\xa9xyz" | b"loci" => out.has_location = true,
            b"\xa9mod" => {
                let text = b.get(a.body + 4..a.end).map(clean).unwrap_or_default();
                if !text.is_empty() {
                    out.camera = Some(text);
                }
            }
            b"meta" => apple_meta(b, a, out),
            _ => {}
        }
    }
}

fn clean(b: &[u8]) -> String {
    String::from_utf8_lossy(b)
        .trim_matches(['\0', ' '])
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect()
}

/// Named values, as iPhones and many Android phones write them.
fn apple_meta(b: &[u8], meta: Atom, out: &mut Facts) {
    // In MP4 there are four more bytes before the content, in MOV there aren't.
    let mut parts = atoms(b, meta.body, meta.end);
    if !parts.iter().any(|a| &a.kind == b"hdlr") {
        parts = atoms(b, meta.body + 4, meta.end);
    }
    let part = |k: &Kind| parts.iter().find(|a| a.kind == *k).copied();
    let (Some(keys), Some(list)) = (part(b"keys"), part(b"ilst")) else {
        return;
    };
    // Each name is a box whose type is its namespace.
    let names = atoms(b, keys.body + 8, keys.end);
    for item in atoms(b, list.body, list.end) {
        let name = (u32::from_be_bytes(item.kind) as usize)
            .checked_sub(1)
            .and_then(|n| names.get(n));
        let (Some(name), Some(data)) = (name, child(b, item, b"data")) else {
            continue;
        };
        let value = b.get(data.body + 8..data.end).map(clean);
        let value = value.unwrap_or_default();
        match b.get(name.body..name.end).unwrap_or_default() {
            b"com.apple.quicktime.location.ISO6709" => out.has_location = true,
            b"com.apple.quicktime.model" | b"com.android.model" if !value.is_empty() => {
                out.camera = Some(value);
            }
            b"com.android.version" => {
                out.camera.get_or_insert_with(|| "Android phone".into());
            }
            b"com.apple.quicktime.creationdate" => {
                // The clock where it was recorded, whatever this computer's zone is.
                out.recorded = DateTime::parse_from_str(&value, "%Y-%m-%dT%H:%M:%S%z")
                    .ok()
                    .map(|t| t.format("%Y-%m-%d %H.%M.%S").to_string());
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------- MKV and WebM ---

/// A number of 1 to 8 bytes whose first byte says how long it is.
fn vint(b: &[u8], at: usize, keep_marker: bool) -> Option<(u64, usize)> {
    let first = *b.get(at)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 {
        return None;
    }
    let mut v = u64::from(first);
    if !keep_marker {
        v &= (1u64 << (8 - len)) - 1;
    }
    for x in b.get(at + 1..at + len)? {
        v = v << 8 | u64::from(*x);
    }
    Some((v, len))
}

/// Calls `each` with the ID and content of every element. The last one may be cut
/// off, because only the start of the file is read.
fn elements<'a>(b: &'a [u8], mut each: impl FnMut(u64, &'a [u8])) {
    let mut i = 0;
    while let Some((id, n)) = vint(b, i, true) {
        let Some((size, m)) = vint(b, i + n, false) else {
            return;
        };
        let body = i + n + m;
        let unknown = size == (1u64 << (7 * m)) - 1;
        let end = usize::try_from(size)
            .ok()
            .filter(|_| !unknown)
            .and_then(|s| body.checked_add(s))
            .unwrap_or(b.len())
            .min(b.len());
        each(id, b.get(body..end).unwrap_or_default());
        i = end.max(body);
    }
}

fn uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |v, x| v << 8 | u64::from(*x))
}

fn matroska(b: &[u8]) -> Facts {
    let mut out = Facts::default();
    let (mut scale, mut length) = (1_000_000u64, None);
    let mut segment: &[u8] = &[];
    elements(b, |id, body| {
        if id == 0x1853_8067 {
            segment = body;
        }
    });
    elements(segment, |id, body| match id {
        // Info
        0x1549_a966 => elements(body, |id, v| match id {
            0x2a_d7b1 => scale = uint(v),
            0x4489 => {
                length = match v.len() {
                    4 => be32(v, 0).map(|x| f64::from(f32::from_bits(x))),
                    8 => be64(v, 0).map(f64::from_bits),
                    _ => None,
                }
            }
            // Billionths of a second since 2001.
            0x4461 if v.len() == 8 => {
                let t = uint(v) as i64 / 1_000_000_000;
                out.created = t.checked_add(978_307_200).and_then(local);
            }
            _ => {}
        }),
        // Tracks
        0x1654_ae6b => elements(body, |id, track| {
            if id != 0xae {
                return;
            }
            let (mut size, mut name) = ((0, 0), &[][..]);
            elements(track, |id, v| match id {
                0x86 => name = v,
                0xe0 => elements(v, |id, v| match id {
                    0xb0 => size.0 = uint(v) as u32,
                    0xba => size.1 = uint(v) as u32,
                    _ => {}
                }),
                _ => {}
            });
            if size.0 > 0 && out.width == 0 {
                (out.width, out.height) = size;
                out.codec = Some(
                    match name {
                        b"V_MPEG4/ISO/AVC" => "h264",
                        b"V_MPEGH/ISO/HEVC" => "hevc",
                        b"V_AV1" => "av1",
                        b"V_VP9" => "vp9",
                        _ => "other",
                    }
                    .into(),
                );
            }
        }),
        _ => {}
    });
    out.seconds = length
        .map(|l| l * scale as f64 / 1e9)
        .filter(|s| s.is_finite() && *s > 0.0);
    out
}

// --------------------------------------------------------------------- AVI ---

fn avi(b: &[u8]) -> Facts {
    let mut out = Facts::default();
    let le = |at: usize| {
        b.get(at..at + 4)
            .map(|x| u32::from_le_bytes(x.try_into().unwrap()))
    };
    let Some(i) = b.windows(4).take(4096).position(|w| w == b"avih") else {
        return out;
    };
    let body = i + 8;
    if let (Some(per_frame @ 1..), Some(frames @ 1..)) = (le(body), le(body + 16)) {
        out.seconds = Some(f64::from(per_frame) * f64::from(frames) / 1e6);
    }
    out.width = le(body + 32).unwrap_or(0);
    out.height = le(body + 36).unwrap_or(0);
    out.codec = Some("other".into());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::videos::testing::{Sample, atom};

    fn of(name: &str, bytes: &[u8]) -> Facts {
        let p = std::env::temp_dir().join(format!("tidy-facts-{name}-{}", std::process::id()));
        fs::write(&p, bytes).unwrap();
        let f = read(&p);
        fs::remove_file(&p).unwrap();
        f
    }

    #[test]
    fn reads_a_phone_video() {
        let f = of("phone", &Sample::phone().bytes());
        assert_eq!((f.width, f.height), (1080, 1920), "it was held upright");
        assert_eq!(f.seconds, Some(12.5));
        assert_eq!(f.codec.as_deref(), Some("hevc"));
        assert_eq!(f.camera.as_deref(), Some("iPhone 15"));
        assert_eq!(f.recorded.as_deref(), Some("2026-05-04 10.20.30"));
        assert!(f.created.is_some_and(|t| t.starts_with("2026-05-0")));
        assert!(f.has_location);
    }

    #[test]
    fn reads_real_files() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for (name, codec) in [("clip.webm", "vp9"), ("clip.mp4", "h264")] {
            let f = read(&dir.join(name));
            assert_eq!((f.width, f.height), (160, 90), "{name}");
            assert!((f.seconds.unwrap() - 2.0).abs() < 0.2, "{name}: {f:?}");
            assert_eq!(f.codec.as_deref(), Some(codec));
            assert!(!f.has_location);
        }
    }

    #[test]
    fn damaged_files_give_no_facts_and_no_crash() {
        assert_eq!(of("empty", b""), Facts::default());
        assert_eq!(of("text", b"not a video at all, really"), Facts::default());
        let good = Sample::phone().bytes();
        for cut in (0..good.len()).step_by(7) {
            of("cut", &good[..cut]);
            let mut bad = good.clone();
            bad[cut] = 0xff;
            of("bad", &bad);
        }
        let webm = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/clip.webm"))
            .unwrap();
        for cut in 0..webm.len().min(600) {
            matroska(&webm[..cut]);
            let mut bad = webm.clone();
            bad[cut] = 0xff;
            matroska(&bad);
        }
        // A box that claims to be larger than the file.
        let mut huge = atom(b"ftyp", b"isom");
        huge.extend(1u32.to_be_bytes());
        huge.extend(b"moov");
        huge.extend(u64::MAX.to_be_bytes());
        assert_eq!(of("huge", &huge), Facts::default());
    }
}
