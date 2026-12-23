//! Builds small video files for tests, with the details phones write.

pub fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32 + 8).to_be_bytes().to_vec();
    out.extend(kind);
    out.extend(body);
    out
}

fn words(list: &[u32]) -> Vec<u8> {
    list.iter().flat_map(|w| w.to_be_bytes()).collect()
}

fn join(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

pub struct Sample {
    gps_track: bool,
}

/// 4 May 2026, 05:20:30 UTC, counted from 1904.
const CREATED: u32 = 2_082_844_800 + 1_777_872_030;

impl Sample {
    /// An iPhone clip held upright, with a place, a date and a GPS track.
    pub fn phone() -> Self {
        Self { gps_track: true }
    }

    pub fn bytes(&self) -> Vec<u8> {
        let ftyp = atom(b"ftyp", b"qt  \0\0\0\0qt  ");
        let media: [&[u8]; 3] = [b"PICTURES", b"SOUNDS", b"GPSPATH"];
        let start = ftyp.len() as u32 + 8;
        let mdat = atom(b"mdat", &media.concat());
        let track = |handler: &[u8; 4], codec: &[u8; 4], at: u32, len: u32| {
            let mut tkhd = words(&[0, CREATED, CREATED, 1, 0, 7500, 0, 0, 0, 0]);
            // Turned by 90 degrees.
            tkhd.extend(words(&[
                0,
                0x10000,
                0,
                0xffff_0000,
                0,
                0,
                0,
                0,
                0x4000_0000,
            ]));
            tkhd.extend(words(&[1920 << 16, 1080 << 16]));
            let mut hdlr = words(&[0, 0]);
            hdlr.extend(handler);
            hdlr.extend([0; 13]);
            let mut stsd = words(&[0, 1, 16]);
            stsd.extend(codec);
            stsd.extend([0; 8]);
            let stbl = join(&[
                atom(b"stsd", &stsd),
                atom(b"stsz", &words(&[0, 0, 1, len])),
                atom(b"stsc", &words(&[0, 1, 1, 1, 1])),
                atom(b"stco", &words(&[0, 1, at])),
            ]);
            let minf = atom(b"minf", &atom(b"stbl", &stbl));
            let mdhd = atom(b"mdhd", &words(&[0, CREATED, CREATED, 600, 7500, 0]));
            let mdia = atom(b"mdia", &join(&[mdhd, atom(b"hdlr", &hdlr), minf]));
            atom(b"trak", &join(&[atom(b"tkhd", &tkhd), mdia]))
        };
        let mut mvhd = words(&[0, CREATED, CREATED, 600, 7500]);
        mvhd.extend([0; 80]);
        let mut parts = vec![
            atom(b"mvhd", &mvhd),
            track(b"vide", b"hvc1", start, 8),
            track(b"soun", b"mp4a", start + 8, 6),
        ];
        if self.gps_track {
            parts.push(track(b"meta", b"gpmd", start + 14, 7));
        }
        parts.push(meta(&[
            ("com.apple.quicktime.location.ISO6709", "+24.8600+067.0100/"),
            ("com.apple.quicktime.model", "iPhone 15"),
            (
                "com.apple.quicktime.creationdate",
                "2026-05-04T10:20:30+0500",
            ),
        ]));
        join(&[ftyp, mdat, atom(b"moov", &join(&parts))])
    }
}

fn meta(values: &[(&str, &str)]) -> Vec<u8> {
    let (mut keys, mut list) = (words(&[0, values.len() as u32]), Vec::new());
    for (i, (name, value)) in values.iter().enumerate() {
        keys.extend(atom(b"mdta", name.as_bytes()));
        let data = atom(b"data", &[&words(&[1, 0])[..], value.as_bytes()].concat());
        list.extend(atom(&(i as u32 + 1).to_be_bytes(), &data));
    }
    let hdlr = atom(b"hdlr", &[&words(&[0, 0])[..], b"mdta", &[0; 13]].concat());
    let body = join(&[hdlr, atom(b"keys", &keys), atom(b"ilst", &list)]);
    atom(b"meta", &body)
}
