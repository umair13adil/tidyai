//! Makes a copy of an MP4 or MOV without its private details: the place, the date,
//! the phone or camera, and data tracks such as the GPS path of an action camera.
//! Picture and sound are copied as they are, so nothing gets worse.
//!
//! Details are blanked where they are and marked as free space. Nothing moves, so
//! the index, which stores positions in the file, stays right.

use super::facts::{self, Atom, atoms, be32, be64, child};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

pub fn supports(path: &Path) -> bool {
    matches!(
        crate::pictures::edit::extension(path).as_str(),
        "mp4" | "mov" | "m4v" | "3gp"
    )
}

/// Writes the clean copy to `to`, which must not exist yet.
pub fn save(from: &Path, to: &Path) -> io::Result<()> {
    let mut source = fs::File::open(from)?;
    let tops = facts::top_boxes(&mut source)?;
    let (at, mut index) = facts::find_moov(&mut source)?
        .ok_or_else(|| bad("TidyAI can't read how this video is put together"))?;
    // What the index doesn't cover can't be checked, so such a file is refused.
    let size = source.metadata()?.len();
    let covered = tops.last().is_some_and(|t| t.start + t.size == size);
    if !covered || tops.iter().filter(|t| &t.kind == b"moov").count() != 1 {
        return Err(bad("the video is damaged or cut off"));
    }
    let dropped = clean_index(&mut index)?;
    if !dropped.is_empty() && tops.iter().any(|t| &t.kind == b"moof") {
        return Err(bad("this type of video isn't supported yet"));
    }

    source.rewind()?;
    let mut out = fs::File::options().write(true).create_new(true).open(to)?;
    io::copy(&mut source, &mut out)?;
    out.seek(SeekFrom::Start(at))?;
    out.write_all(&index)?;
    for t in &tops {
        const KEEP: [&[u8; 4]; 9] = [
            b"ftyp", b"moov", b"mdat", b"moof", b"mfra", b"sidx", b"styp", b"wide", b"pdin",
        ];
        if !KEEP.contains(&&t.kind) {
            out.seek(SeekFrom::Start(t.start + 4))?;
            out.write_all(b"free")?;
            blank(&mut out, t.start + t.header, t.size - t.header)?;
        }
    }
    for (start, len) in dropped {
        // Only inside the part for picture and sound data, never over the index.
        let inside = tops.iter().any(|t| {
            &t.kind == b"mdat"
                && start >= t.start + t.header
                && start.saturating_add(len) <= t.start + t.size
        });
        if !inside {
            return Err(bad("the video is damaged"));
        }
        blank(&mut out, start, len)?;
    }
    out.flush()
}

fn blank(out: &mut fs::File, start: u64, len: u64) -> io::Result<()> {
    out.seek(SeekFrom::Start(start))?;
    io::copy(&mut io::repeat(0).take(len), out)?;
    Ok(())
}

/// Cleans the index in place. Gives back where the data of removed tracks is.
fn clean_index(b: &mut [u8]) -> io::Result<Vec<(u64, u64)>> {
    let moov = *atoms(b, 0, b.len())
        .first()
        .ok_or_else(|| bad("no index"))?;
    let parts = atoms(b, moov.body, moov.end);
    let is_shown = |b: &[u8], t: Atom| {
        matches!(
            facts::handler(b, t).as_ref(),
            Some(b"vide" | b"soun" | b"text" | b"sbtl" | b"subt" | b"clcp")
        )
    };
    let mut dropped = Vec::new();
    let any_dropped = parts.iter().any(|a| &a.kind == b"trak" && !is_shown(b, *a));
    for a in parts {
        match &a.kind {
            b"mvhd" => forget_dates(b, a),
            b"trak" if is_shown(b, a) => clean_track(b, a, any_dropped),
            b"trak" => {
                dropped.extend(samples(b, a).ok_or_else(|| bad("a data track is damaged"))?);
                free(b, a);
            }
            b"mvex" | b"iods" => {}
            // User data, named values, and anything unknown.
            _ => free(b, a),
        }
    }
    Ok(dropped)
}

fn clean_track(b: &mut [u8], trak: Atom, any_dropped: bool) {
    for a in atoms(b, trak.body, trak.end) {
        match &a.kind {
            b"tkhd" => forget_dates(b, a),
            b"mdia" => {
                for m in atoms(b, a.body, a.end) {
                    match &m.kind {
                        b"mdhd" => forget_dates(b, m),
                        b"udta" | b"meta" | b"uuid" => free(b, m),
                        _ => {}
                    }
                }
            }
            b"udta" | b"meta" | b"uuid" => free(b, a),
            // Points to other tracks, which may be gone.
            b"tref" if any_dropped => free(b, a),
            _ => {}
        }
    }
}

fn free(b: &mut [u8], a: Atom) {
    b[a.start + 4..a.start + 8].copy_from_slice(b"free");
    b[a.body..a.end].fill(0);
}

/// Both dates come right after the version, in `mvhd`, `tkhd` and `mdhd` alike.
fn forget_dates(b: &mut [u8], a: Atom) {
    let len = if b.get(a.body) == Some(&1) { 16 } else { 8 };
    if let Some(dates) = b[..a.end].get_mut(a.body + 4..a.body + 4 + len) {
        dates.fill(0);
    }
}

/// Where the data of a track is in the file: start and length of each piece.
fn samples(b: &[u8], trak: Atom) -> Option<Vec<(u64, u64)>> {
    let mdia = child(b, trak, b"mdia")?;
    let stbl = child(b, child(b, mdia, b"minf")?, b"stbl")?;
    let (stsz, stsc) = (child(b, stbl, b"stsz")?, child(b, stbl, b"stsc")?);
    let chunks: Vec<u64> = if let Some(t) = child(b, stbl, b"stco") {
        entries(b, t, 4)?
            .map(|i| be32(b, i).map(u64::from))
            .collect::<Option<_>>()?
    } else {
        entries(b, child(b, stbl, b"co64")?, 8)?
            .map(|i| be64(b, i))
            .collect::<Option<_>>()?
    };
    let same_size = be32(b, stsz.body + 4)?;
    let count = be32(b, stsz.body + 8)? as usize;
    let size = |n: usize| {
        if same_size > 0 {
            Some(same_size)
        } else {
            be32(&b[..stsz.end], stsz.body + 12 + n * 4)
        }
    };
    // Each entry says how many samples the chunks have from that chunk on.
    let runs: Vec<(usize, usize)> = entries(b, stsc, 12)?
        .map(|i| Some((be32(b, i)? as usize, be32(b, i + 4)? as usize)))
        .collect::<Option<_>>()?;
    let mut out = Vec::new();
    let (mut n, mut run) = (0, 0);
    for (c, start) in chunks.iter().enumerate() {
        while runs.get(run + 1).is_some_and(|r| r.0 <= c + 1) {
            run += 1;
        }
        let mut len = 0u64;
        for _ in 0..runs.get(run)?.1 {
            if n == count {
                break;
            }
            len += u64::from(size(n)?);
            n += 1;
        }
        out.push((*start, len));
    }
    (n == count).then_some(out)
}

/// Positions of the entries of a table that starts with its length.
fn entries(b: &[u8], a: Atom, each: usize) -> Option<impl Iterator<Item = usize> + use<>> {
    let n = be32(b, a.body + 4)? as usize;
    let first = a.body + 8;
    (n.checked_mul(each)? <= a.end.checked_sub(first)?)
        .then(|| (0..n).map(move |i| first + i * each))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::videos::testing::Sample;

    fn has(b: &[u8], word: &[u8]) -> bool {
        b.windows(word.len()).any(|w| w == word)
    }

    #[test]
    fn removes_details_and_keeps_picture_and_sound() {
        let d = std::env::temp_dir().join(format!("tidy-strip-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let (from, to) = (d.join("a.mov"), d.join("b.mov"));
        let original = Sample::phone().bytes();
        fs::write(&from, &original).unwrap();
        save(&from, &to).unwrap();
        let clean = fs::read(&to).unwrap();
        let facts = facts::read(&to);
        let before = facts::read(&from);
        let again = save(&from, &to).is_err();
        fs::remove_dir_all(&d).unwrap();
        for word in [&b"iPhone"[..], b"+24.86", b"2026-05", b"GPSPATH"] {
            assert!(has(&original, word) && !has(&clean, word), "{word:?}");
        }
        assert!(has(&clean, b"PICTURES") && has(&clean, b"SOUNDS"));
        assert_eq!(clean.len(), original.len());
        assert!(!facts.has_location && facts.camera.is_none());
        assert!(facts.recorded.is_none() && facts.created.is_none());
        assert_eq!(
            (facts.width, facts.height, facts.seconds, facts.codec),
            (before.width, before.height, before.seconds, before.codec)
        );
        assert!(again, "a file was overwritten");
    }

    #[test]
    fn refuses_what_it_cannot_check() {
        let d = std::env::temp_dir().join(format!("tidy-strip-bad-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let good = Sample::phone().bytes();
        for (i, bytes) in [&good[..good.len() - 5], b"nothing here", &good[..40]]
            .into_iter()
            .enumerate()
        {
            let (from, to) = (d.join(format!("{i}.mp4")), d.join(format!("{i}-out.mp4")));
            fs::write(&from, bytes).unwrap();
            assert!(save(&from, &to).is_err(), "{i}");
        }
        fs::remove_dir_all(&d).unwrap();
    }
}
