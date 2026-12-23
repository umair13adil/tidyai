//! Reads the text of a document: the text in a PDF, or, on Windows, text that
//! Windows recognizes in a scan or photo.
//!
//! Documents can come from anywhere, and a damaged one can crash or hang a parser.
//! So each file is read by a second copy of TidyAI (`tidy --read-document <file>`)
//! that has a time limit and can only print text.

use std::{
    fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const FLAG: &str = "--read-document";
/// The first part of a document says what it is, and the model reads it faster.
const MAX_CHARS: usize = 2_400;
const MAX_BYTES: u64 = 60_000_000;
const TIME_LIMIT: Duration = Duration::from_secs(45);

/// Text from the start of the document. None if there is none to read.
pub fn read(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_BYTES || only_in_cloud(&meta) {
        return None;
    }
    let mut cmd = Command::new(std::env::current_exe().ok()?);
    cmd.arg(FLAG)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::llm::server::hide_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let start = Instant::now();
    // The reader prints less than a pipe holds, so it never waits for us.
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > TIME_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut text = String::new();
    child.stdout.take()?.read_to_string(&mut text).ok()?;
    enough(&text).then_some(text)
}

/// The other side of `read`, run in its own process.
pub fn print_document(path: &Path) {
    let text = extract(path).unwrap_or_default();
    let _ = std::io::stdout().write_all(shorten(&text).as_bytes());
}

/// True for files this computer can read text from.
pub fn readable(name: &str) -> bool {
    match extension(Path::new(name)).as_str() {
        "pdf" => true,
        // A folder can hold thousands of photos. Only names that sound like paper
        // are worth the time.
        "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" => {
            let lower = name.to_lowercase();
            cfg!(windows)
                && ["scan", "receipt", "invoice", "document", "bill", "letter"]
                    .iter()
                    .any(|w| lower.contains(w))
        }
        _ => false,
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn extract(path: &Path) -> Option<String> {
    if extension(path) == "pdf" {
        let text = pdf_text(path).unwrap_or_default();
        if enough(&text) {
            return Some(text);
        }
    }
    recognize(path)
}

/// Only the first pages, so a long book takes no longer than a letter.
fn pdf_text(path: &Path) -> Option<String> {
    let doc = pdf_extract::Document::load(path).ok()?;
    let mut text = String::new();
    for page in 1..=doc.get_pages().len().min(3) as u32 {
        let mut out = String::new();
        let mut writer = pdf_extract::PlainTextOutput::new(&mut out);
        if pdf_extract::output_doc_page(&doc, &mut writer, page).is_err() {
            break;
        }
        text.push_str(&out);
        if text.len() > MAX_CHARS * 2 {
            break;
        }
    }
    Some(text)
}

fn enough(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).count() >= 20
}

/// Joins runs of spaces and empty lines, and keeps the start.
fn shorten(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n").chars().take(MAX_CHARS).collect()
}

/// OneDrive shows files that are not on this computer. Reading one downloads it.
#[cfg(windows)]
pub fn only_in_cloud(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(not(windows))]
pub fn only_in_cloud(_: &fs::Metadata) -> bool {
    false
}

#[cfg(not(windows))]
fn recognize(_: &Path) -> Option<String> {
    None
}

/// Text recognition built into Windows. Nothing leaves the computer.
#[cfg(windows)]
fn recognize(path: &Path) -> Option<String> {
    ocr::recognize(path).ok().filter(|t| !t.is_empty())
}

#[cfg(windows)]
mod ocr {
    use std::path::Path;
    use windows::{
        Data::Pdf::{PdfDocument, PdfPageRenderOptions},
        Graphics::Imaging::{
            BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform,
            ColorManagementMode, ExifOrientationMode,
        },
        Media::Ocr::OcrEngine,
        Storage::{
            FileAccessMode, StorageFile,
            Streams::{IRandomAccessStream, InMemoryRandomAccessStream},
        },
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        core::{HSTRING, Interface, Result},
    };

    pub fn recognize(path: &Path) -> Result<String> {
        // SAFETY: called once, at the start of the process's only thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(full.as_path()))?.join()?;
        if super::extension(path) == "pdf" {
            // A scanned PDF is a picture of a page, so draw the page first.
            let page = PdfDocument::LoadFromFileAsync(&file)?.join()?.GetPage(0)?;
            let options = PdfPageRenderOptions::new()?;
            options.SetDestinationWidth(1600)?;
            let stream = InMemoryRandomAccessStream::new()?;
            page.RenderWithOptionsToStreamAsync(&stream, &options)?
                .join()?;
            stream.Seek(0)?;
            text_in(&stream.cast()?)
        } else {
            text_in(&file.OpenAsync(FileAccessMode::Read)?.join()?)
        }
    }

    fn text_in(stream: &IRandomAccessStream) -> Result<String> {
        let decoder = BitmapDecoder::CreateAsync(stream)?.join()?;
        let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        // The engine refuses larger pictures, such as photos from a phone.
        let max = OcrEngine::MaxImageDimension()?.min(3000);
        let scale = (f64::from(max) / f64::from(w.max(h))).min(1.0);
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth((f64::from(w) * scale) as u32)?;
        transform.SetScaledHeight((f64::from(h) * scale) as u32)?;
        let bitmap = decoder
            .GetSoftwareBitmapTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
        let mut text = String::new();
        for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
            text.push_str(&line.Text()?.to_string_lossy());
            text.push('\n');
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_documents_and_shortens_text() {
        assert!(readable("Scan 001.PDF"));
        assert!(!readable("holiday.jpg"));
        assert_eq!(readable("receipt-3.jpg"), cfg!(windows));
        assert_eq!(shorten("  a   b \n\n\n c\n"), "a b\nc");
        assert_eq!(shorten(&"word ".repeat(5000)).len(), MAX_CHARS);
        assert!(!enough("Page 1"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_reads_text_in_a_picture() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/receipt.png");
        let text = ocr::recognize(&file).unwrap();
        assert!(text.contains("Greenleaf Market"), "{text}");
        assert!(text.contains("18 February 2026"), "{text}");
    }

    #[test]
    fn a_damaged_pdf_gives_no_text() {
        let f = std::env::temp_dir().join(format!("tidy-broken-{}.pdf", std::process::id()));
        fs::write(&f, b"%PDF-1.7\nnot really").unwrap();
        assert_eq!(pdf_text(&f), None);
        fs::remove_file(&f).unwrap();
    }
}
