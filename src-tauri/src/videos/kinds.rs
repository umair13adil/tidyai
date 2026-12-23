//! Works out what kind of video a file is from its name, its length and what the
//! camera wrote into it. This is quick and needs no AI model.

use super::facts::Facts;
use chrono::{Datelike, Local};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Camera,
    Chat,
    Screen,
    Meeting,
    Episode,
    Film,
    Lesson,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::Camera,
        Kind::Chat,
        Kind::Screen,
        Kind::Meeting,
        Kind::Episode,
        Kind::Film,
        Kind::Lesson,
        Kind::Other,
    ];

    /// The folder this kind goes to, and its name on screen.
    pub fn folder(self) -> &'static str {
        match self {
            Kind::Camera => "Phone and camera videos",
            Kind::Chat => "Videos from chats",
            Kind::Screen => "Screen recordings",
            Kind::Meeting => "Meetings",
            Kind::Episode => "TV shows",
            Kind::Film => "Films",
            Kind::Lesson => "Lessons and courses",
            Kind::Other => "Other videos",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    pub show: String,
    pub season: u32,
    pub episode: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Film {
    pub title: String,
    pub year: Option<i32>,
}

pub fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// Letters and digits as separate lower-case words, without dots and brackets.
fn words(stem: &str) -> Vec<String> {
    stem.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '\u{2019}')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub fn kind(name: &str, facts: &Facts) -> Kind {
    let stem = stem(name);
    let lower = stem.to_lowercase();
    let starts = |list: &[&str]| list.iter().any(|p| lower.starts_with(p));
    let holds = |list: &[&str]| list.iter().any(|p| lower.contains(p));
    let minutes = facts.seconds.map(|s| s / 60.0);

    if holds(&["whatsapp video", "-wa0", "telegram", "snapchat", "signal-"])
        || starts(&["received_", "video_20"]) && facts.camera.is_none()
    {
        return Kind::Chat;
    }
    if holds(&["meeting recording", "meeting in ", "zoom_"])
        || starts(&["gmt20", "video-conference"])
        || holds(&[" meeting", "webinar"]) && minutes.is_none_or(|m| m > 5.0)
    {
        return Kind::Meeting;
    }
    let squashed: String = lower.chars().filter(|c| c.is_alphanumeric()).collect();
    if [
        "screenrecord",
        "screencast",
        "screencapture",
        "rpreplay",
        "bandicam",
        "xrecorder",
    ]
    .iter()
    .any(|p| squashed.contains(p))
        || starts(&["screen-20", "recording 20", "simplescreenrecorder"])
        || is_obs_name(stem)
    {
        return Kind::Screen;
    }
    if episode(name).is_some() {
        return Kind::Episode;
    }
    if facts.camera.is_some() || facts.has_location || is_camera_name(&lower) {
        return Kind::Camera;
    }
    let w = words(stem);
    let has = |list: &[&str]| w.iter().any(|x| list.contains(&x.as_str()));
    let lesson = has(&[
        "lecture", "lectures", "lesson", "tutorial", "course", "chapter", "module", "class",
        "exercise", "workshop", "howto",
    ]);
    let release = has(RELEASE);
    let long = minutes.is_some_and(|m| m >= 65.0);
    if release && !lesson && minutes.is_none_or(|m| m >= 40.0) {
        return Kind::Film;
    }
    if lesson {
        return Kind::Lesson;
    }
    let f = film(name);
    let titled = f.year.is_some_and(|y| {
        // "Title (2021)" is how film collections write it. A plain year isn't enough
        // without knowing the length: it could be "Birthday 2021".
        minutes.map_or(stem.contains(&format!("({y})")), |m| m >= 40.0)
    });
    if long || titled {
        return Kind::Film;
    }
    Kind::Other
}

/// OBS and the Xbox Game Bar: "2026-05-04 10-20-30", with a name in front or not.
fn is_obs_name(stem: &str) -> bool {
    let tail: String = stem
        .chars()
        .rev()
        .take(19)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|c| match c {
            '0'..='9' => '0',
            '_' => ' ',
            c => c,
        })
        .collect();
    tail == "0000-00-00 00-00-00"
}

pub fn is_camera_name(lower: &str) -> bool {
    const CAMERAS: &[&str] = &[
        "vid_", "vid-", "vid20", "mov_", "mvi_", "img_", "dsc", "pxl_", "dji_", "gopr", "gh0",
        "gx0", "cimg", "mah0", "clip0", "p10",
    ];
    let digits = lower.chars().filter(char::is_ascii_digit).count();
    let letters = lower.chars().filter(|c| c.is_alphabetic()).count();
    if digits >= 4 && letters <= 6 && CAMERAS.iter().any(|c| lower.starts_with(c)) {
        return true;
    }
    // Samsung: 20260504_102030.
    let b = lower.as_bytes();
    b.len() >= 15
        && lower.starts_with("20")
        && b[..8].iter().all(u8::is_ascii_digit)
        && matches!(b[8], b'_' | b'-')
        && b[9..15].iter().all(u8::is_ascii_digit)
}

// ------------------------------------------------------- films and episodes ---

/// Words people who share films add after the title.
const RELEASE: &[&str] = &[
    "480p", "576p", "720p", "1080p", "1440p", "2160p", "4320p", "4k", "uhd", "hdr", "hdr10",
    "bluray", "bdrip", "brrip", "bdremux", "remux", "webrip", "webdl", "hdrip", "dvdrip", "dvdscr",
    "hdtv", "hdcam", "x264", "x265", "h264", "h265", "xvid", "divx", "yify", "yts",
];

/// Notes that end a title too, but don't make something a film on their own.
const NOTES: &[&str] = &[
    "extended",
    "unrated",
    "remastered",
    "proper",
    "repack",
    "hevc",
    "10bit",
    "8bit",
    "aac",
    "ac3",
    "dts",
    "web",
    "dl",
    "blu",
    "multi",
    "dubbed",
    "subbed",
    "theatrical",
    "imax",
];

/// Turns "The.Long.Night" into words with single spaces.
fn tidy_title(raw: &str) -> String {
    let dotted = !raw.contains(' ');
    let text: String = raw
        .chars()
        .map(|c| match c {
            '_' => ' ',
            '.' if dotted => ' ',
            '[' | ']' | '(' | ')' | '{' | '}' => ' ',
            c => c,
        })
        .collect();
    let list: Vec<&str> = text.split_whitespace().collect();
    let joined = list.join(" ");
    let joined = joined.trim_matches(['-', ' ', ',', '.']);
    // Names in one case only are easier to read with capitals.
    if joined.chars().any(char::is_uppercase) && joined.chars().any(char::is_lowercase) {
        return joined.to_string();
    }
    joined
        .to_lowercase()
        .split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Each word with where it starts.
fn spans(stem: &str) -> Vec<(usize, &str)> {
    let mut out: Vec<(usize, &str)> = Vec::new();
    let mut from = None;
    for (i, c) in stem.char_indices().chain([(stem.len(), ' ')]) {
        match (from, c.is_alphanumeric()) {
            (None, true) => from = Some(i),
            (Some(f), false) => {
                out.push((f, &stem[f..i]));
                from = None;
            }
            _ => {}
        }
    }
    out
}

/// "Show.Name.S01E02.720p" and "Show Name - 1x02".
pub fn episode(name: &str) -> Option<Episode> {
    let stem = stem(name);
    for (at, word) in spans(stem) {
        let w = word.to_ascii_lowercase();
        let numbers = if let Some(rest) = w.strip_prefix('s') {
            rest.split_once('e')
                .filter(|(s, _)| (1..=2).contains(&s.len()))
                // A double episode is "s01e01e02".
                .map(|(s, e)| (s, e.split('e').next().unwrap_or(e)))
                .filter(|(_, e)| (1..=3).contains(&e.len()))
        } else {
            w.split_once('x')
                .filter(|(s, e)| (1..=2).contains(&s.len()) && e.len() == 2)
        };
        let Some((s, e)) = numbers else { continue };
        let (Ok(season), Ok(number)) = (s.parse(), e.parse()) else {
            continue;
        };
        let show = tidy_title(&stem[..at]);
        if show.chars().any(char::is_alphanumeric) {
            return Some(Episode {
                show,
                season,
                episode: number,
            });
        }
    }
    None
}

/// The title and year in the name of a film.
pub fn film(name: &str) -> Film {
    let stem = stem(name);
    // "[Group] Title": what comes first in brackets isn't the title.
    let body = stem
        .strip_prefix('[')
        .and_then(|s| s.split_once(']'))
        .map_or(stem, |(_, rest)| rest);
    let list = spans(body);
    let next_year = Local::now().year() + 1;
    let year = |w: &str| {
        (w.len() == 4)
            .then(|| w.parse::<i32>().ok())
            .flatten()
            .filter(|y| (1900..=next_year).contains(y))
    };
    let note = |w: &str| {
        let w = w.to_lowercase();
        RELEASE.contains(&w.as_str()) || NOTES.contains(&w.as_str())
    };
    // The title ends where the notes start. The last year before that is the year
    // of the film, unless it is the title itself, as in "1917".
    let end = (1..list.len())
        .find(|&i| RELEASE.contains(&list[i].1.to_lowercase().as_str()))
        .unwrap_or(list.len());
    let at = (1..end).rev().find(|&i| year(list[i].1).is_some());
    let cut = at.unwrap_or_else(|| {
        // Without a year, notes right before the quality belong to it.
        let mut e = end;
        while e > 1 && e < list.len() && note(list[e - 1].1) {
            e -= 1;
        }
        e
    });
    let title = match list.get(cut) {
        Some((i, _)) => &body[..*i],
        None => body,
    };
    Film {
        title: tidy_title(title),
        year: at.and_then(|i| year(list[i].1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minutes(m: f64) -> Facts {
        Facts {
            seconds: Some(m * 60.0),
            ..Facts::default()
        }
    }

    #[test]
    fn tells_kinds_apart() {
        for (name, length, want) in [
            ("VID_20260504_102030.mp4", 0.5, Kind::Camera),
            ("20260504_102030.mp4", 0.5, Kind::Camera),
            ("IMG_2041.MOV", 0.2, Kind::Camera),
            ("GX010042.MP4", 9.0, Kind::Camera),
            ("VID-20260504-WA0003.mp4", 0.5, Kind::Chat),
            ("WhatsApp Video 2026-05-04 at 10.20.30.mp4", 1.0, Kind::Chat),
            ("video_2026-05-04_10-20-30.mp4", 1.0, Kind::Chat),
            (
                "Screen Recording 2026-05-04 at 10.20.30.mov",
                3.0,
                Kind::Screen,
            ),
            ("Screenrecorder-2026-05-04.mp4", 3.0, Kind::Screen),
            ("2026-05-04 10-20-30.mkv", 20.0, Kind::Screen),
            (
                "Team sync-20260504_100000-Meeting Recording.mp4",
                45.0,
                Kind::Meeting,
            ),
            ("The.Quiet.Coast.S02E11.720p.mkv", 42.0, Kind::Episode),
            (
                "The.Long.Night.2021.1080p.BluRay.x264.mkv",
                121.0,
                Kind::Film,
            ),
            ("Harbour Lights (1998).avi", 95.0, Kind::Film),
            ("something.mkv", 100.0, Kind::Film),
            ("Lecture 04 - Matrices.mp4", 80.0, Kind::Lesson),
            ("03 Rust tutorial 1080p.mp4", 12.0, Kind::Lesson),
            ("Birthday 2021.mp4", 3.0, Kind::Other),
            ("funny cat.mp4", 0.5, Kind::Other),
        ] {
            assert_eq!(kind(name, &minutes(length)), want, "{name}");
        }
        let phone = Facts {
            camera: Some("iPhone 15".into()),
            ..minutes(90.0)
        };
        assert_eq!(kind("school play.mov", &phone), Kind::Camera);
    }

    #[test]
    fn reads_film_names() {
        let f = |n| {
            let f = film(n);
            (f.title, f.year)
        };
        let is = |t: &str, y| (t.to_string(), y);
        assert_eq!(
            f("The.Long.Night.2021.1080p.BluRay.x264-GRP.mkv"),
            is("The Long Night", Some(2021))
        );
        assert_eq!(
            f("harbour_lights_(1998).avi"),
            is("Harbour Lights", Some(1998))
        );
        assert_eq!(f("1917.2019.720p.mkv"), is("1917", Some(2019)));
        assert_eq!(f("1917.mkv"), is("1917", None));
        assert_eq!(
            f("Blade Runner 2049 (2017).mkv"),
            is("Blade Runner 2049", Some(2017))
        );
        assert_eq!(f("[abc] Mr. Stone 2010.mp4"), is("Mr. Stone", Some(2010)));
        assert_eq!(f("Old.Film.EXTENDED.1080p.mkv"), is("Old Film", None));
        assert_eq!(f("Spider-Man.2002.mkv"), is("Spider-Man", Some(2002)));
    }

    #[test]
    fn reads_episode_names() {
        let e = |n| episode(n).map(|e| (e.show, e.season, e.episode));
        assert_eq!(
            e("the.quiet.coast.s02e11.720p.mkv"),
            Some(("The Quiet Coast".into(), 2, 11))
        );
        assert_eq!(
            e("Quiet Coast - 1x02 - Pilot.avi"),
            Some(("Quiet Coast".into(), 1, 2))
        );
        assert_eq!(e("Show.S01E01E02.mkv"), Some(("Show".into(), 1, 1)));
        assert_eq!(e("S01E02.mkv"), None, "no name of a show");
        assert_eq!(e("wallpaper 1920x1080.mp4"), None);
        assert_eq!(e("sale2023.mp4"), None);
    }
}
