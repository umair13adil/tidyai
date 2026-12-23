//! When files were last opened, from the list the system itself keeps.
//!
//! The "last accessed" date of a file is no use for this. Windows stops updating it
//! on most PCs, and where it is updated, a virus scan or a thumbnail counts as well.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Files the system remembers being opened, with the last time.
#[derive(Debug, Default)]
pub struct Opened(HashMap<PathBuf, SystemTime>);

impl Opened {
    /// `data` is the user's folder for app data: Roaming on Windows and
    /// ~/.local/share on Linux. `dir` is the folder the files are in. An unreadable
    /// list, or one that is turned off, is an empty one.
    pub fn load(data: &Path, dir: &Path) -> Self {
        system::load(data, dir).into_iter().collect()
    }

    pub fn get(&self, path: &Path) -> Option<SystemTime> {
        self.0.get(&key(path)).copied()
    }
}

impl FromIterator<(PathBuf, SystemTime)> for Opened {
    fn from_iter<I: IntoIterator<Item = (PathBuf, SystemTime)>>(list: I) -> Self {
        let mut out = HashMap::new();
        for (path, time) in list {
            let last = out.entry(key(&path)).or_insert(time);
            *last = time.max(*last);
        }
        Self(out)
    }
}

/// Windows ignores case in paths.
fn key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        path.to_string_lossy().to_lowercase().into()
    } else {
        path.to_path_buf()
    }
}

/// Windows keeps a shortcut to each file opened lately, and writes it again each
/// time the file is opened.
#[cfg(windows)]
mod system {
    use std::{
        fs,
        path::{Path, PathBuf},
        time::SystemTime,
    };
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IPersistFile, STGM_READ,
            },
            UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink},
        },
        core::{HSTRING, Interface, Result},
    };

    pub fn load(data: &Path, _: &Path) -> Vec<(PathBuf, SystemTime)> {
        let recent = data.join(r"Microsoft\Windows\Recent");
        // Shortcuts are read by a COM object, which needs a thread set up for it.
        std::thread::spawn(move || {
            // SAFETY: paired with CoUninitialize below, after the last COM object
            // of this thread is gone.
            if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                return Vec::new();
            }
            let found = fs::read_dir(recent)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    path.extension().filter(|e| e.eq_ignore_ascii_case("lnk"))?;
                    let time = entry.metadata().ok()?.modified().ok()?;
                    Some((target(&path).ok()?, time))
                })
                .collect();
            // SAFETY: see above.
            unsafe { CoUninitialize() };
            found
        })
        .join()
        .unwrap_or_default()
    }

    /// Where a shortcut points, as it was saved. Nothing is looked up on the disk
    /// or the network.
    fn target(shortcut: &Path) -> Result<PathBuf> {
        let mut path = [0u16; 1024];
        // SAFETY: COM is set up on this thread, and the buffer outlives the call.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?
                .Load(&HSTRING::from(shortcut), STGM_READ)?;
            link.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        }
        let end = path.iter().position(|c| *c == 0).unwrap_or(path.len());
        Ok(String::from_utf16_lossy(&path[..end]).into())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::recent::Opened;

        fn make_shortcut(at: &Path, to: &Path) -> Result<()> {
            // SAFETY: COM is set up and torn down on this thread, around its objects.
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
                {
                    let link: IShellLinkW =
                        CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                    link.SetPath(&HSTRING::from(to))?;
                    link.cast::<IPersistFile>()?
                        .Save(&HSTRING::from(at), true)?;
                }
                CoUninitialize();
            }
            Ok(())
        }

        #[test]
        fn reads_the_shortcuts_windows_keeps() {
            let base = std::env::temp_dir().join(format!("tidy-recent-{}", std::process::id()));
            let recent = base.join(r"Microsoft\Windows\Recent");
            fs::create_dir_all(&recent).unwrap();
            // The runner's temporary folder can be in the short 8.3 form.
            let file = fs::canonicalize(&base).unwrap().join("Übersicht 報告.pdf");
            let file = PathBuf::from(file.to_string_lossy().trim_start_matches(r"\\?\"));
            fs::write(&file, b"x").unwrap();
            fs::write(recent.join("broken.lnk"), b"not a shortcut").unwrap();
            let (at, to) = (recent.join("report.lnk"), file.clone());
            std::thread::spawn(move || make_shortcut(&at, &to))
                .join()
                .unwrap()
                .unwrap();
            let opened = Opened::load(&base, &base);
            fs::remove_dir_all(&base).unwrap();
            assert!(opened.get(&file).is_some(), "{file:?} is not in {opened:?}");
        }
    }
}

/// Spotlight knows when each file was last opened.
#[cfg(target_os = "macos")]
mod system {
    use std::{
        path::{Path, PathBuf},
        process::Command,
        time::SystemTime,
    };

    pub fn load(_: &Path, dir: &Path) -> Vec<(PathBuf, SystemTime)> {
        Command::new("/usr/bin/mdfind")
            .arg("-onlyin")
            .arg(dir)
            .args(["-attr", "kMDItemLastUsedDate", "kMDItemLastUsedDate == *"])
            .output()
            .map(|out| super::spotlight(&String::from_utf8_lossy(&out.stdout)))
            .unwrap_or_default()
    }
}

/// Lines such as "/Users/a/b.pdf   kMDItemLastUsedDate = 2026-05-04 10:20:30 +0000".
#[cfg(any(target_os = "macos", test))]
fn spotlight(text: &str) -> Vec<(PathBuf, SystemTime)> {
    text.lines()
        .filter_map(|line| {
            let (path, date) = line.rsplit_once("kMDItemLastUsedDate = ")?;
            let date = chrono::DateTime::parse_from_str(date.trim(), "%Y-%m-%d %H:%M:%S %z");
            Some((path.trim_end().into(), date.ok()?.into()))
        })
        .collect()
}

/// Linux desktops share one list, in the XBEL format.
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use std::{
        path::{Path, PathBuf},
        time::SystemTime,
    };

    pub fn load(data: &Path, _: &Path) -> Vec<(PathBuf, SystemTime)> {
        std::fs::read_to_string(data.join("recently-used.xbel"))
            .map(|text| super::xbel(&text))
            .unwrap_or_default()
    }
}

#[cfg(any(not(any(windows, target_os = "macos")), test))]
fn xbel(text: &str) -> Vec<(PathBuf, SystemTime)> {
    text.split("<bookmark ")
        .skip(1)
        .filter_map(|entry| {
            let tag = entry.split('>').next()?;
            let value = |name: &str| {
                let (_, rest) = tag.split_once(&format!("{name}=\""))?;
                rest.split('"').next()
            };
            let path = percent_decode(value("href")?.strip_prefix("file://")?)?;
            let time = chrono::DateTime::parse_from_rfc3339(value("visited")?).ok()?;
            Some((path.into(), time.into()))
        })
        .collect()
}

/// The path in a file URL that was written into XML.
#[cfg(any(not(any(windows, target_os = "macos")), test))]
fn percent_decode(url: &str) -> Option<String> {
    let url = url.replace("&apos;", "'").replace("&amp;", "&");
    let mut out = Vec::new();
    let mut bytes = url.bytes();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?
        } else {
            b
        });
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};

    fn text(list: Vec<(PathBuf, SystemTime)>) -> Vec<String> {
        list.into_iter()
            .map(|(p, t)| {
                let t = DateTime::<Utc>::from(t).format("%Y-%m-%d %H:%M");
                format!("{} {t}", p.display())
            })
            .collect()
    }

    #[test]
    fn reads_the_list_of_linux_desktops() {
        let list = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0">
  <bookmark href="file:///home/a/Caf%C3%A9%20&amp;%20bar.pdf" added="2026-01-01T08:00:00Z" modified="2026-01-02T08:00:00Z" visited="2026-05-04T10:20:30.123456Z">
    <info><metadata owner="http://freedesktop.org"></metadata></info>
  </bookmark>
  <bookmark href="https://example.com/x" visited="2026-05-04T10:20:30Z"></bookmark>
  <bookmark href="file:///home/a/no-date.pdf"></bookmark>
</xbel>"#;
        assert_eq!(
            text(xbel(list)),
            ["/home/a/Café & bar.pdf 2026-05-04 10:20"]
        );
        assert!(xbel("").is_empty());
    }

    #[test]
    fn reads_what_spotlight_prints() {
        let out = "/Users/a/My file.pdf   kMDItemLastUsedDate = 2026-05-04 10:20:30 +0000\n\
                   /Users/a/never.pdf   kMDItemLastUsedDate = (null)\n";
        assert_eq!(
            text(spotlight(out)),
            ["/Users/a/My file.pdf 2026-05-04 10:20"]
        );
    }

    #[test]
    fn keeps_the_latest_time() {
        let (early, late) = (SystemTime::UNIX_EPOCH, SystemTime::now());
        let path = || PathBuf::from("/d/A.pdf");
        let opened: Opened = [(path(), late), (path(), early)].into_iter().collect();
        assert_eq!(opened.get(&path()), Some(late));
        assert_eq!(opened.get(Path::new("/d/a.pdf")).is_some(), cfg!(windows));
    }
}
