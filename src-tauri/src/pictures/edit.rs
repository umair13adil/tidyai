//! Opens pictures and makes edited copies. The original file is only ever read.

use image::{
    DynamicImage, ExtendedColorType, GenericImageView, ImageDecoder, ImageEncoder, ImageReader,
    Limits,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
    imageops::FilterType,
    metadata::Orientation,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufWriter, Write},
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Edit {
    /// Longest side in pixels. Smaller pictures keep their size.
    Resize {
        max: u32,
    },
    Convert {
        format: Format,
    },
    /// Smaller file for email or the web.
    Compress,
    Rotate {
        turn: Turn,
    },
    Mirror,
    /// Cuts the longer sides off, around the middle.
    Square,
    Gray,
    /// Spreads the brightness over the full range, for flat or dark photos.
    Enhance,
    /// Removes the place, camera and other details stored inside the file.
    StripDetails,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Jpg,
    Png,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    Right,
    Left,
    Half,
}

impl Edit {
    /// The folder its copies go to.
    pub fn folder(self) -> &'static str {
        match self {
            Edit::Resize { .. } => "Resized",
            Edit::Convert {
                format: Format::Jpg,
            } => "As JPG",
            Edit::Convert {
                format: Format::Png,
            } => "As PNG",
            Edit::Compress => "Smaller files",
            Edit::Rotate { .. } => "Turned",
            Edit::Mirror => "Mirrored",
            Edit::Square => "Square",
            Edit::Gray => "Black and white",
            Edit::Enhance => "Enhanced",
            Edit::StripDetails => "Private details removed",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Edit::Resize { .. } => "Resize",
            Edit::Convert { .. } => "Convert",
            Edit::Compress => "Make files smaller",
            Edit::Rotate { .. } => "Turn",
            Edit::Mirror => "Mirror",
            Edit::Square => "Crop to square",
            Edit::Gray => "Black and white",
            Edit::Enhance => "Improve light and contrast",
            Edit::StripDetails => "Remove private details",
        }
    }
}

pub fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The type of the copy, from the type of the original. TidyAI writes JPG and PNG.
/// Types that can be see-through become PNG, and photo types become JPG.
pub fn output_format(edit: Edit, source: &Path) -> Format {
    match (edit, extension(source).as_str()) {
        (Edit::Convert { format }, _) => format,
        (Edit::Compress, _) => Format::Jpg,
        (_, "png" | "gif" | "webp") => Format::Png,
        _ => Format::Jpg,
    }
}

/// The file name of the copy.
pub fn output_name(edit: Edit, source: &Path) -> String {
    let same = match output_format(edit, source) {
        Format::Jpg => ["jpg", "jpeg"].contains(&extension(source).as_str()),
        Format::Png => extension(source) == "png",
    };
    let name = if same {
        source.file_name().unwrap_or_default().to_os_string()
    } else {
        let ext = match output_format(edit, source) {
            Format::Jpg => "jpg",
            Format::Png => "png",
        };
        source
            .with_extension(ext)
            .file_name()
            .unwrap_or_default()
            .to_os_string()
    };
    name.to_string_lossy().into_owned()
}

/// A picture the right way up, with what was stored next to the pixels.
pub struct Picture {
    pub image: DynamicImage,
    exif: Option<Vec<u8>>,
    /// The color profile. Without it, photos from many phones look dull.
    icc: Option<Vec<u8>>,
}

fn bad(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("can't open it: {e}"))
}

pub fn open(path: &Path) -> io::Result<Picture> {
    if matches!(extension(path).as_str(), "heic" | "heif") {
        return Ok(Picture {
            image: system::open(path)?,
            exif: None,
            icc: None,
        });
    }
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    // A small file can claim to be a huge picture and use up the memory.
    let mut limits = Limits::default();
    limits.max_image_width = Some(40_000);
    limits.max_image_height = Some(40_000);
    limits.max_alloc = Some(800_000_000);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(bad)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut exif = decoder.exif_metadata().ok().flatten();
    let icc = decoder.icc_profile().ok().flatten();
    let mut image = DynamicImage::from_decoder(decoder).map_err(bad)?;
    image.apply_orientation(orientation);
    if let Some(exif) = &mut exif {
        // The pixels are turned now, so viewers must not turn them again.
        let _ = Orientation::remove_from_exif_chunk(exif);
    }
    Ok(Picture { image, exif, icc })
}

/// Fits the picture in a square of `max` pixels. Never makes it larger.
pub fn shrink(image: &DynamicImage, max: u32) -> DynamicImage {
    if image.width().max(image.height()) <= max {
        image.clone()
    } else {
        image.resize(max, max, FilterType::CatmullRom)
    }
}

/// Puts see-through parts on white, because JPG has no transparency.
fn on_white(image: &DynamicImage) -> image::RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let rgba = image.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

pub fn jpeg(image: &DynamicImage, quality: u8) -> io::Result<Vec<u8>> {
    let rgb = on_white(image);
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(&rgb, rgb.width(), rgb.height(), ExtendedColorType::Rgb8)
        .map_err(io::Error::other)?;
    Ok(out)
}

fn encode(p: &Picture, format: Format, quality: u8) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    match format {
        Format::Jpg => {
            let rgb = on_white(&p.image);
            let mut enc = JpegEncoder::new_with_quality(&mut out, quality);
            keep_details(&mut enc, p);
            enc.write_image(&rgb, rgb.width(), rgb.height(), ExtendedColorType::Rgb8)
        }
        Format::Png => {
            let mut enc = PngEncoder::new(&mut out);
            keep_details(&mut enc, p);
            if p.image.color().has_alpha() {
                let px = p.image.to_rgba8();
                enc.write_image(&px, px.width(), px.height(), ExtendedColorType::Rgba8)
            } else {
                let px = p.image.to_rgb8();
                enc.write_image(&px, px.width(), px.height(), ExtendedColorType::Rgb8)
            }
        }
    }
    .map_err(io::Error::other)?;
    Ok(out)
}

fn keep_details(enc: &mut impl ImageEncoder, p: &Picture) {
    if let Some(icc) = &p.icc {
        let _ = enc.set_icc_profile(icc.clone());
    }
    if let Some(exif) = &p.exif {
        let _ = enc.set_exif_metadata(exif.clone());
    }
}

/// Writes an edited copy of `from` to `to`, with the same date as the original.
pub fn save_copy(from: &Path, to: &Path, edit: Edit) -> io::Result<()> {
    let format = output_format(edit, from);
    let original = fs::metadata(from)?;
    let bytes = if edit == Edit::StripDetails {
        strip(from, format)?
    } else {
        let mut p = open(from)?;
        p.image = apply(p.image, edit);
        encode(&p, format, if edit == Edit::Compress { 78 } else { 92 })?
    };
    if edit == Edit::Compress && bytes.len() as u64 >= original.len() {
        return Err(io::Error::other("it is already small"));
    }
    write_new(to, &bytes)?;
    if let Ok(modified) = original.modified() {
        let _ = fs::File::options()
            .write(true)
            .open(to)
            .and_then(|f| f.set_modified(modified));
    }
    Ok(())
}

/// Fails if there already is a file.
fn write_new(to: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = fs::File::options().write(true).create_new(true).open(to)?;
    f.write_all(bytes)
}

fn apply(image: DynamicImage, edit: Edit) -> DynamicImage {
    match edit {
        Edit::Resize { max } => shrink(&image, max.max(16)),
        Edit::Compress => shrink(&image, 2048),
        Edit::Rotate { turn: Turn::Right } => image.rotate90(),
        Edit::Rotate { turn: Turn::Left } => image.rotate270(),
        Edit::Rotate { turn: Turn::Half } => image.rotate180(),
        Edit::Mirror => image.fliph(),
        Edit::Square => {
            let (w, h) = image.dimensions();
            let side = w.min(h);
            image.crop_imm((w - side) / 2, (h - side) / 2, side, side)
        }
        // `encode` writes RGB, so the color profile still fits the pixels.
        Edit::Gray => image.grayscale(),
        Edit::Enhance => enhance(image),
        Edit::Convert { .. } | Edit::StripDetails => image,
    }
}

/// Stretches the brightness so the darkest and lightest half percent become black
/// and white, and lifts pictures that are dark overall. All channels change alike,
/// so colors don't shift.
fn enhance(image: DynamicImage) -> DynamicImage {
    let alpha = image.color().has_alpha();
    let mut px = image.into_rgba8();
    let light = |p: &image::Rgba<u8>| {
        (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000
    };
    let mut histogram = [0u64; 256];
    for p in px.pixels().filter(|p| p[3] > 0) {
        histogram[light(p) as usize] += 1;
    }
    let total: u64 = histogram.iter().sum();
    let at = |share: f64| {
        let mut seen = 0;
        histogram
            .iter()
            .position(|n| {
                seen += n;
                seen as f64 >= total as f64 * share
            })
            .unwrap_or(255) as f64
    };
    // Never more than this, or noise and flat pictures would be blown up.
    let low = at(0.005).min(60.0);
    let high = at(0.995).max(150.0);
    let middle = ((at(0.5) - low) / (high - low)).clamp(0.05, 0.95);
    let gamma = (0.45f64.ln() / middle.ln()).clamp(0.7, 1.0);
    let table: Vec<u8> = (0..256)
        .map(|v| {
            let x = ((f64::from(v) - low) / (high - low)).clamp(0.0, 1.0);
            (x.powf(gamma) * 255.0).round() as u8
        })
        .collect();
    for p in px.pixels_mut() {
        for c in 0..3 {
            p[c] = table[p[c] as usize];
        }
    }
    let out = DynamicImage::ImageRgba8(px);
    if alpha { out } else { out.to_rgb8().into() }
}

// ------------------------------------------------------- private details ---

/// The file without anything but the picture and its color profile. JPG and PNG
/// files that are already the right way up keep their exact pixels.
fn strip(from: &Path, format: Format) -> io::Result<Vec<u8>> {
    let bytes = fs::read(from)?;
    let upright = || {
        let reader = ImageReader::new(io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()?;
        let orientation = reader.into_decoder().ok()?.orientation().ok()?;
        (orientation == Orientation::NoTransforms).then_some(())
    };
    let exact = match extension(from).as_str() {
        "jpg" | "jpeg" if upright().is_some() => strip_jpeg(&bytes),
        "png" if upright().is_some() => strip_png(&bytes),
        _ => None,
    };
    if let Some(clean) = exact {
        return Ok(clean);
    }
    let mut p = open(from)?;
    p.exif = None;
    encode(&p, format, 95)
}

/// Copies the parts of a JPG that make up the picture. None if it isn't a clean JPG.
fn strip_jpeg(b: &[u8]) -> Option<Vec<u8>> {
    if !b.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut out = vec![0xff, 0xd8];
    let mut i = 2;
    loop {
        if *b.get(i)? != 0xff {
            return None;
        }
        while *b.get(i + 1)? == 0xff {
            i += 1;
        }
        let marker = b[i + 1];
        if marker == 0xd9 {
            // Phones add more pictures and videos after the end. Leave them out.
            out.extend([0xff, 0xd9]);
            return Some(out);
        }
        let len = usize::from(u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]));
        let mut end = i + 2 + len;
        let body = b.get(i + 4..end)?;
        if marker == 0xda {
            // The pixels run until the next real marker.
            while !(*b.get(end)? == 0xff && !matches!(*b.get(end + 1)?, 0x00 | 0xff | 0xd0..=0xd7))
            {
                end += 1;
            }
        }
        let keep = match marker {
            0xe0 => body.starts_with(b"JFIF"),
            0xe2 => body.starts_with(b"ICC_PROFILE"),
            // Says how the colors are stored.
            0xee => body.starts_with(b"Adobe"),
            0xe1..=0xef | 0xfe => false,
            _ => true,
        };
        if keep {
            out.extend(&b[i..end]);
        }
        i = end;
    }
}

fn strip_png(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = b.get(..8)?.to_vec();
    if out != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let mut i = 8;
    loop {
        let len = u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize;
        let kind = b.get(i + 4..i + 8)?;
        let end = i.checked_add(len)?.checked_add(12)?;
        let chunk = b.get(i..end)?;
        const KEEP: &[&[u8]] = &[
            b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP",
            b"cICP", b"sBIT", b"pHYs", b"acTL", b"fcTL", b"fdAT",
        ];
        if KEEP.contains(&kind) {
            out.extend(chunk);
        }
        if kind == b"IEND" {
            return Some(out);
        }
        i = end;
    }
}

// ------------------------------------------------------------------- PDF ---

/// One A4 page for each picture, with a narrow margin. Pictures are stored again,
/// so the PDF carries no location or camera details.
pub fn save_pdf(pages: &[std::path::PathBuf], to: &Path) -> io::Result<()> {
    let mut out = BufWriter::new(fs::File::options().write(true).create_new(true).open(to)?);
    let mut offsets: Vec<usize> = Vec::new();
    let mut at = 0;
    let mut put = |bytes: &[u8]| -> io::Result<usize> {
        out.write_all(bytes)?;
        at += bytes.len();
        Ok(at)
    };
    let mut start = put(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")?;
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 3 + i * 3))
        .collect();
    let mut object = |head: String, stream: Option<&[u8]>| -> io::Result<()> {
        offsets.push(start);
        put(format!("{} 0 obj\n{head}\n", offsets.len()).as_bytes())?;
        if let Some(s) = stream {
            put(b"stream\n")?;
            put(s)?;
            put(b"\nendstream\n")?;
        }
        start = put(b"endobj\n")?;
        Ok(())
    };
    object("<< /Type /Catalog /Pages 2 0 R >>".into(), None)?;
    object(
        format!(
            "<< /Type /Pages /Count {} /Kids [{}] >>",
            pages.len(),
            kids.join(" ")
        ),
        None,
    )?;
    for (i, page) in pages.iter().enumerate() {
        let name = page.file_name().unwrap_or_default().to_string_lossy();
        let image = open(page)
            .map_err(|e| io::Error::new(e.kind(), format!("{name}: {e}")))?
            .image;
        let image = shrink(&image, 2400);
        let (w, h) = (f64::from(image.width()), f64::from(image.height()));
        let (pw, ph) = if w > h {
            (842.0, 595.0)
        } else {
            (595.0, 842.0)
        };
        let margin = 24.0;
        let scale = ((pw - 2.0 * margin) / w).min((ph - 2.0 * margin) / h);
        let (dw, dh) = (w * scale, h * scale);
        let (x, y) = ((pw - dw) / 2.0, (ph - dh) / 2.0);
        let n = 3 + i * 3;
        object(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw} {ph}] /Contents {} 0 R /Resources << /XObject << /P {} 0 R >> >> >>",
                n + 1,
                n + 2
            ),
            None,
        )?;
        let draw = format!("q {dw:.2} 0 0 {dh:.2} {x:.2} {y:.2} cm /P Do Q");
        object(
            format!("<< /Length {} >>", draw.len()),
            Some(draw.as_bytes()),
        )?;
        let data = jpeg(&image, 88)?;
        object(
            format!(
                "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
                data.len()
            ),
            Some(&data),
        )?;
    }
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for o in &offsets {
        tail.push_str(&format!("{o:010} 00000 n \n"));
    }
    tail.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n",
        offsets.len() + 1
    ));
    out.write_all(tail.as_bytes())?;
    out.flush()
}

// ------------------------------------------------------------------ HEIC ---

/// iPhone photos. Windows and macOS can open them, so TidyAI asks the system.
#[cfg(windows)]
mod system {
    use super::*;
    use windows::{
        Graphics::Imaging::{
            BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform,
            ColorManagementMode, ExifOrientationMode,
        },
        Storage::{FileAccessMode, StorageFile},
        core::HSTRING,
    };

    pub fn open(path: &Path) -> io::Result<DynamicImage> {
        decode(path).map_err(|e| {
            io::Error::other(format!(
                "Windows can't open this type of picture. Installing \u{201c}HEIF Image Extensions\u{201d} from the Microsoft Store can help ({})",
                e.message()
            ))
        })?
        .ok_or_else(|| bad("the picture is damaged"))
    }

    fn decode(path: &Path) -> windows::core::Result<Option<DynamicImage>> {
        let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(full.as_path()))?.join()?;
        let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Rgba8,
                BitmapAlphaMode::Straight,
                &BitmapTransform::new()?,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::ColorManageToSRgb,
            )?
            .join()?
            .DetachPixelData()?;
        let (w, h) = (
            decoder.OrientedPixelWidth()?,
            decoder.OrientedPixelHeight()?,
        );
        Ok(image::RgbaImage::from_raw(w, h, pixels.to_vec())
            .map(|px| DynamicImage::ImageRgba8(px).to_rgb8().into()))
    }

    #[cfg(test)]
    #[test]
    fn windows_opens_a_picture() {
        use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
        // SAFETY: called once, on the thread of this test.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/receipt.png");
        assert_eq!(open(&file).unwrap().dimensions(), (900, 420));
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;

    pub fn open(path: &Path) -> io::Result<DynamicImage> {
        let out = std::env::temp_dir().join(format!("tidyai-{}.jpg", std::process::id()));
        let done = std::process::Command::new("/usr/bin/sips")
            .args(["-s", "format", "jpeg", "-s", "formatOptions", "95"])
            .arg(path)
            .arg("--out")
            .arg(&out)
            .output()?;
        let picture = if done.status.success() {
            super::open(&out).map(|p| p.image)
        } else {
            Err(bad("macOS doesn't know this type"))
        };
        let _ = fs::remove_file(&out);
        picture
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;

    pub fn open(_: &Path) -> io::Result<DynamicImage> {
        Err(io::Error::other("TidyAI can't open HEIC pictures on Linux"))
    }
}

// ------------------------------------------------- likeness and sharpness ---

/// What TidyAI compares pictures by.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    /// 128 bits: whether each spot is lighter than the one next to and below it.
    pub print: [u64; 2],
    pub width: u32,
    pub height: u32,
    /// How crisp the sharpest part is. Blurry pictures score low.
    pub sharpness: f32,
}

pub fn measure(path: &Path) -> io::Result<Measure> {
    Ok(measure_image(&open(path)?.image))
}

pub fn measure_image(image: &DynamicImage) -> Measure {
    let small = image.resize_exact(9, 9, FilterType::Triangle).to_luma8();
    let at = |x, y| small.get_pixel(x, y)[0];
    let mut print = [0u64; 2];
    for y in 0..8 {
        for x in 0..8 {
            let bit = 1u64 << (y * 8 + x);
            if at(x, y) > at(x + 1, y) {
                print[0] |= bit;
            }
            if at(x, y) > at(x, y + 1) {
                print[1] |= bit;
            }
        }
    }
    Measure {
        print,
        width: image.width(),
        height: image.height(),
        sharpness: sharpness(image),
    }
}

impl Measure {
    /// True for the same shot in another size, format or edit, and for burst photos.
    pub fn similar(&self, other: &Measure) -> bool {
        let ratio = |m: &Measure| f64::from(m.width) / f64::from(m.height.max(1));
        let bits: u32 = (0..2)
            .map(|i| (self.print[i] ^ other.print[i]).count_ones())
            .sum();
        // An empty page has almost no pattern, so it would match every other one.
        let plain = |m: &Measure| m.print.iter().map(|p| p.count_ones()).sum::<u32>() < 12;
        !plain(self)
            && !plain(other)
            && bits <= 10
            && (ratio(self) / ratio(other) - 1.0).abs() < 0.05
    }
}

/// Variation of the edges in the sharpest of 4 by 4 tiles, so a sharp subject on a
/// soft background counts as sharp.
fn sharpness(image: &DynamicImage) -> f32 {
    let g = shrink(image, 800).to_luma8();
    let (w, h) = g.dimensions();
    if w < 32 || h < 32 {
        return f32::MAX;
    }
    let at = |x: u32, y: u32| f32::from(g.get_pixel(x, y)[0]);
    let mut best: f32 = 0.0;
    for ty in 0..4 {
        for tx in 0..4 {
            let (mut n, mut sum, mut squares) = (0.0, 0.0, 0.0);
            for y in (ty * h / 4).max(1)..((ty + 1) * h / 4).min(h - 1) {
                for x in (tx * w / 4).max(1)..((tx + 1) * w / 4).min(w - 1) {
                    let v =
                        at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1) - 4.0 * at(x, y);
                    n += 1.0;
                    sum += v;
                    squares += v * v;
                }
            }
            let mean = sum / n;
            best = best.max(squares / n - mean * mean);
        }
    }
    best
}

/// Below this, nothing in the picture is crisp.
pub const BLURRY: f32 = 60.0;

// --------------------------------------------------------------- details ---

/// Facts stored inside a picture file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    /// As "YYYY-MM-DD HH.MM.SS".
    pub taken: Option<String>,
    pub camera: Option<String>,
    pub has_location: bool,
}

pub fn details(path: &Path) -> Details {
    use exif::{In, Tag, Value};
    let read = || {
        let mut file = io::BufReader::new(fs::File::open(path).ok()?);
        exif::Reader::new().read_from_container(&mut file).ok()
    };
    let Some(data) = read() else {
        return Details::default();
    };
    let text = |tag| match &data.get_field(tag, In::PRIMARY)?.value {
        Value::Ascii(v) => {
            let s = String::from_utf8_lossy(v.first()?).trim().to_string();
            (!s.is_empty()).then_some(s)
        }
        _ => None,
    };
    let taken = [Tag::DateTimeOriginal, Tag::DateTimeDigitized]
        .into_iter()
        .find_map(|t| {
            let t = text(t)?;
            let t = chrono::NaiveDateTime::parse_from_str(&t, "%Y:%m:%d %H:%M:%S").ok()?;
            Some(t.format("%Y-%m-%d %H.%M.%S").to_string())
        });
    Details {
        taken,
        camera: text(Tag::Model),
        has_location: data.get_field(Tag::GPSLatitude, In::PRIMARY).is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::path::PathBuf;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tidy-edit-{name}-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// A picture with a pattern, 120 by 80.
    fn sample() -> DynamicImage {
        RgbImage::from_fn(120, 80, |x, y| {
            let v = ((x * 7) ^ (y * 5)) as u8;
            Rgb([v, (x * 2) as u8, 255 - v])
        })
        .into()
    }

    /// A small EXIF block with a date, a place and "turn right to view".
    fn exif_block() -> Vec<u8> {
        use exif::{Field, In, Rational, Tag, Value, experimental::Writer};
        let ascii = |s: &str| Value::Ascii(vec![s.as_bytes().to_vec()]);
        let field = |tag, value| Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        };
        let r = |num| Rational { num, denom: 1 };
        let fields = [
            field(Tag::Orientation, Value::Short(vec![6])),
            field(Tag::Model, ascii("Test Phone")),
            field(Tag::DateTimeOriginal, ascii("2026:05:04 10:20:30")),
            field(Tag::GPSLatitudeRef, ascii("N")),
            field(Tag::GPSLatitude, Value::Rational(vec![r(24), r(51), r(0)])),
        ];
        let mut w = Writer::new();
        fields.iter().for_each(|f| w.push_field(f));
        let mut out = io::Cursor::new(Vec::new());
        w.write(&mut out, false).unwrap();
        out.into_inner()
    }

    fn photo(path: &Path, exif: Option<Vec<u8>>) {
        let p = Picture {
            image: sample(),
            exif,
            icc: Some(vec![7; 200]),
        };
        fs::write(path, encode(&p, Format::Jpg, 92).unwrap()).unwrap();
    }

    #[test]
    fn copies_are_upright_and_keep_the_date() {
        let d = dir("upright");
        let from = d.join("a.jpg");
        photo(&from, Some(exif_block()));
        let before = fs::read(&from).unwrap();
        let to = d.join("b.jpg");
        save_copy(&from, &to, Edit::Resize { max: 60 }).unwrap();
        let (p, facts) = (open(&to).unwrap(), details(&to));
        let same = fs::read(&from).unwrap() == before;
        let again = save_copy(&from, &to, Edit::Gray);
        fs::remove_dir_all(&d).unwrap();
        assert!(same, "the original changed");
        assert!(again.is_err(), "a file was overwritten");
        assert_eq!(p.image.dimensions(), (40, 60));
        assert_eq!(p.icc.unwrap().len(), 200);
        assert_eq!(facts.taken.as_deref(), Some("2026-05-04 10.20.30"));
    }

    #[test]
    fn removes_private_details() {
        let d = dir("strip");
        for (name, exif) in [
            ("turned.jpg", exif_block()),
            ("upright.jpg", {
                let mut e = exif_block();
                let _ = Orientation::remove_from_exif_chunk(&mut e);
                e
            }),
        ] {
            let (from, to) = (d.join(name), d.join(format!("clean-{name}")));
            photo(&from, Some(exif));
            // What phones add after the picture must go as well.
            let mut f = fs::File::options().append(true).open(&from).unwrap();
            f.write_all(b"secret video").unwrap();
            assert!(details(&from).has_location);
            save_copy(&from, &to, Edit::StripDetails).unwrap();
            let clean = fs::read(&to).unwrap();
            let facts = details(&to);
            assert!(!facts.has_location && facts.taken.is_none() && facts.camera.is_none());
            for word in [&b"Test Phone"[..], b"secret", b"Exif"] {
                assert!(!clean.windows(word.len()).any(|w| w == word));
            }
            let (a, b) = (open(&from).unwrap(), open(&to).unwrap());
            assert_eq!(a.image.dimensions(), b.image.dimensions());
            assert_eq!(b.icc.unwrap().len(), 200);
            if name == "upright.jpg" {
                assert_eq!(a.image, b.image, "the pixels changed");
            }
        }
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn strips_png_text() {
        let mut png = Vec::new();
        sample()
            .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut with_text = png[..33].to_vec();
        with_text.extend(9u32.to_be_bytes());
        with_text.extend(b"tEXtAuthor\0Me");
        with_text.extend([0; 4]);
        with_text.extend(&png[33..]);
        assert_eq!(strip_png(&with_text).unwrap(), png);
        assert_eq!(strip_png(&with_text[..60]), None);
    }

    #[test]
    fn every_edit_gives_a_picture() {
        let d = dir("edits");
        let from = d.join("a.png");
        let clear = image::RgbaImage::from_fn(200, 100, |x, _| {
            image::Rgba([90, 100, 110, if x < 100 { 0 } else { 255 }])
        });
        clear.save(&from).unwrap();
        let sizes = [
            (
                Edit::Convert {
                    format: Format::Jpg,
                },
                (200, 100),
            ),
            (Edit::Rotate { turn: Turn::Left }, (100, 200)),
            (Edit::Rotate { turn: Turn::Half }, (200, 100)),
            (Edit::Mirror, (200, 100)),
            (Edit::Square, (100, 100)),
            (Edit::Gray, (200, 100)),
            (Edit::Enhance, (200, 100)),
        ];
        for (i, (edit, size)) in sizes.into_iter().enumerate() {
            let to = d.join(format!("{i}-{}", output_name(edit, &from)));
            save_copy(&from, &to, edit).unwrap();
            assert_eq!(open(&to).unwrap().image.dimensions(), size, "{edit:?}");
        }
        // See-through parts turn white in a JPG, not black.
        let jpg = open(&d.join("0-a.jpg")).unwrap().image.to_rgb8();
        assert!(jpg.get_pixel(10, 50)[0] > 250);
        let mirrored = open(&d.join("3-a.png")).unwrap().image.to_rgba8();
        assert_eq!(mirrored.get_pixel(190, 50)[3], 0);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn names_copies_by_type() {
        let name = |e, p: &str| output_name(e, Path::new(p));
        assert_eq!(name(Edit::Gray, "a.JPG"), "a.JPG");
        assert_eq!(name(Edit::Gray, "a.b.heic"), "a.b.jpg");
        assert_eq!(name(Edit::Compress, "shot.png"), "shot.jpg");
        assert_eq!(name(Edit::Square, "shot.webp"), "shot.png");
    }

    #[test]
    fn tells_similar_and_blurry_pictures() {
        let d = dir("measure");
        // Uneven tiles with hard edges.
        let sharp: DynamicImage = RgbImage::from_fn(600, 400, |x, y| {
            let (tx, ty) = (x / 50, y / 50);
            Rgb([((tx * 73 + ty * 151 + tx * ty * 31) % 256) as u8; 3])
        })
        .into();
        sharp.save(d.join("a.png")).unwrap();
        sharp
            .resize(300, 200, FilterType::Triangle)
            .to_rgb8()
            .save(d.join("b.jpg"))
            .unwrap();
        sharp.fliph().save(d.join("c.png")).unwrap();
        sharp.blur(8.0).save(d.join("d.png")).unwrap();
        let m = |n: &str| measure(&d.join(n)).unwrap();
        let (a, b, c, blurred) = (m("a.png"), m("b.jpg"), m("c.png"), m("d.png"));
        fs::remove_dir_all(&d).unwrap();
        assert!(a.similar(&b) && !a.similar(&c));
        assert!(
            a.sharpness > BLURRY && blurred.sharpness < BLURRY,
            "{a:?} {blurred:?}"
        );
    }

    #[test]
    fn makes_a_pdf_that_opens() {
        let d = dir("pdf");
        photo(&d.join("a.jpg"), Some(exif_block()));
        photo(&d.join("b.jpg"), None);
        let to = d.join("out.pdf");
        save_pdf(&[d.join("a.jpg"), d.join("b.jpg")], &to).unwrap();
        let bytes = fs::read(&to).unwrap();
        let doc = pdf_extract::Document::load(&to).unwrap();
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(doc.get_pages().len(), 2);
        assert!(!bytes.windows(10).any(|w| w == b"Test Phone"));
    }

    #[test]
    fn damaged_pictures_are_refused() {
        let d = dir("damaged");
        let f = d.join("x.jpg");
        fs::write(&f, b"\xff\xd8\xff\xe1\x00").unwrap();
        let (opened, copied) = (
            open(&f).is_err(),
            save_copy(&f, &d.join("y.jpg"), Edit::StripDetails),
        );
        let left = d.join("y.jpg").exists();
        fs::remove_dir_all(&d).unwrap();
        assert!(opened && copied.is_err() && !left);
    }
}
