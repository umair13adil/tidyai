//! The videos in a folder: what TidyAI knows about each one, and what it suggests
//! to do with them.

use super::{
    Action,
    facts::{self, Facts},
    films,
    kinds::{self, Film, Kind},
    strip,
};
use crate::{
    pictures::{
        edit,
        plan::{self as pictures, PictureFile, Taken},
        vision::Look,
    },
    report::is_online_only,
    saved::{KnownVideo, KnownVideos, Scanned},
    scan::Scan,
    skills::count_of,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const MAX_VIDEOS: usize = 10_000;
/// Shorter ones are mostly started by accident.
pub const SHORT_SECONDS: f64 = 2.5;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoFile {
    #[serde(flatten)]
    pub file: PictureFile,
    #[serde(flatten)]
    pub facts: Facts,
    pub kind: Kind,
    /// "YYYY-MM-DD HH.MM.SS"
    pub taken: String,
    /// The date is only that of the file.
    pub date_unsure: bool,
    pub film: Option<FilmInfo>,
    /// What the AI model said about it before.
    pub look: Option<Look>,
    /// Subtitles with the same name. They move and change name with the video.
    #[serde(skip)]
    pub subtitles: Vec<PictureFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilmInfo {
    pub title: String,
    pub year: Option<i32>,
    /// From the list of films in TidyAI. Empty if the film isn't in it.
    pub genres: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub kind: Kind,
    pub label: &'static str,
    pub count: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub title: String,
    pub reason: String,
    pub action: Action,
    /// The videos it is about. Empty means all of them.
    pub only: Vec<PathBuf>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub videos: Vec<VideoFile>,
    pub groups: Vec<Group>,
    pub suggestions: Vec<Suggestion>,
    /// Only in the cloud. Opening them would download them.
    pub online_only: usize,
    pub cut_off: bool,
    #[serde(flatten)]
    pub scanned: Scanned,
}

pub fn is_video(name: &str) -> bool {
    matches!(
        edit::extension(Path::new(name)).as_str(),
        "mp4"
            | "mov"
            | "m4v"
            | "3gp"
            | "mkv"
            | "webm"
            | "avi"
            | "wmv"
            | "mpg"
            | "mpeg"
            | "mts"
            | "m2ts"
            | "flv"
    )
}

fn is_subtitle(name: &str) -> bool {
    matches!(
        edit::extension(Path::new(name)).as_str(),
        "srt" | "ass" | "ssa" | "sub" | "idx" | "vtt"
    )
}

/// `known` holds what the files said before, and gets what they say now.
pub fn list(scan: &Scan, subfolders: bool, known: &mut KnownVideos) -> Listing {
    let mut out = Listing {
        cut_off: scan.cut_off,
        ..Listing::default()
    };
    let mut files = Vec::new();
    let mut subtitles: HashMap<PathBuf, Vec<PictureFile>> = HashMap::new();
    for f in scan.movable() {
        let (video, subtitle) = (is_video(&f.name), is_subtitle(&f.name));
        if !(video || subtitle) || (f.depth > 0 && !subfolders) {
            continue;
        }
        let folder = f.path.parent().unwrap_or(&scan.dir);
        let file = PictureFile {
            path: f.path.clone(),
            name: f.name.clone(),
            folder: scan.relative(folder),
            size_bytes: f.size,
            modified: f.modified,
        };
        if subtitle {
            subtitles.entry(folder.into()).or_default().push(file);
            continue;
        }
        match f.path.symlink_metadata() {
            Ok(m) if is_online_only(&m) => out.online_only += 1,
            // Opening a link could lead out of the folder.
            Ok(m) if m.is_symlink() => {}
            _ if files.len() == MAX_VIDEOS => out.cut_off = true,
            _ => files.push(file),
        }
    }
    let facts = read_all(&files, known);
    out.videos = files
        .into_iter()
        .zip(facts)
        .map(|(file, facts)| {
            let same = |s: &&PictureFile| {
                s.name
                    .strip_prefix(kinds::stem(&file.name))
                    .is_some_and(|rest| rest.starts_with('.'))
            };
            let subtitles = file
                .path
                .parent()
                .and_then(|p| subtitles.get(p))
                .map(|list| list.iter().filter(same).cloned().collect())
                .unwrap_or_default();
            let kind = kinds::kind(&file.name, &facts);
            // Chat apps write the time of sending to the name only.
            let recorded = facts.recorded.clone().filter(|_| kind != Kind::Chat);
            let (taken, date_unsure) = match pictures::taken(&file, recorded) {
                Taken::Known(t) => (t, false),
                Taken::File(t) => match facts.created.clone() {
                    Some(c) if kind != Kind::Film && kind != Kind::Episode => (c, false),
                    _ => (t, true),
                },
            };
            VideoFile {
                file,
                facts,
                kind,
                taken,
                date_unsure,
                film: None,
                look: None,
                subtitles,
            }
        })
        .collect();
    find_films(&mut out.videos);
    out.groups = groups(&out.videos);
    out
}

/// Reads the headers of new and changed files, a few at a time.
fn read_all(files: &[PictureFile], known: &mut KnownVideos) -> Vec<Facts> {
    let next = AtomicUsize::new(0);
    let mut out: Vec<Option<Facts>> = files
        .iter()
        .map(|f| {
            let known = known.get(&f.path)?;
            known
                .is(f.size_bytes, f.modified)
                .then(|| known.facts.clone())
        })
        .collect();
    let known_facts = &out;
    let read: Vec<(usize, Facts)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    while let Some((i, f)) = {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        files.get(i).map(|f| (i, f))
                    } {
                        if known_facts[i].is_none() {
                            out.push((i, facts::read(&f.path)));
                        }
                    }
                    out
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|t| t.join().unwrap_or_default())
            .collect()
    });
    for (i, facts) in read {
        // Nothing can also mean that the file couldn't be opened this time.
        if facts != Facts::default() {
            let f = &files[i];
            let video = KnownVideo::new(f.size_bytes, f.modified, facts.clone());
            known.insert(f.path.clone(), video);
        }
        out[i] = Some(facts);
    }
    out.into_iter().map(Option::unwrap_or_default).collect()
}

fn find_films(videos: &mut [VideoFile]) {
    let at: Vec<usize> = (0..videos.len())
        .filter(|&i| videos[i].kind == Kind::Film)
        .collect();
    let names: Vec<Film> = at
        .iter()
        .map(|&i| kinds::film(&videos[i].file.name))
        .collect();
    for ((i, name), entry) in at.into_iter().zip(&names).zip(films::look_up(&names)) {
        videos[i].film = Some(match entry {
            Some(e) => FilmInfo {
                genres: e.genres(),
                year: name.year.or(Some(e.year)),
                title: e.title,
            },
            None => FilmInfo {
                title: name.title.clone(),
                year: name.year,
                genres: Vec::new(),
            },
        });
    }
}

fn groups(videos: &[VideoFile]) -> Vec<Group> {
    let mut out: Vec<Group> = Kind::ALL
        .into_iter()
        .map(|kind| {
            let of = videos.iter().filter(|v| v.kind == kind);
            Group {
                kind,
                label: kind.folder(),
                count: of.clone().count(),
                bytes: of.map(|v| v.file.size_bytes).sum(),
            }
        })
        .filter(|g| g.count > 0)
        .collect();
    out.sort_by_key(|g| std::cmp::Reverse(g.count));
    out
}

/// A name for a folder or file that works on every system.
pub fn safe(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    clean.trim_matches(['.', ' ']).chars().take(100).collect()
}

/// The clean name for a film or an episode, without the ending. None if TidyAI
/// can't tell, or if the name is fine already.
pub fn clean_name(v: &VideoFile) -> Option<String> {
    let name = match v.kind {
        Kind::Film => {
            let f = v.film.as_ref()?;
            // Without a year there is too little to go on.
            format!("{} ({})", f.title, f.year?)
        }
        Kind::Episode => {
            let e = kinds::episode(&v.file.name)?;
            format!("{} S{:02}E{:02}", e.show, e.season, e.episode)
        }
        _ => return None,
    };
    let name = safe(&name);
    let old = kinds::stem(&v.file.name);
    // An episode can have its own title after the number.
    let fine = old == name || v.kind == Kind::Episode && old.starts_with(&format!("{name} "));
    (!fine && !name.is_empty()).then_some(name)
}

/// What fits the videos in this folder, the most useful first.
pub fn suggest(videos: &[VideoFile], can_see: bool) -> Vec<Suggestion> {
    let mut out: Vec<(usize, Suggestion)> = Vec::new();
    let pick = |f: &dyn Fn(&VideoFile) -> bool| -> Vec<PathBuf> {
        videos
            .iter()
            .filter(|v| f(v))
            .map(|v| v.file.path.clone())
            .collect()
    };
    let mut add = |weight: usize, title: &str, reason: String, action, only: Vec<PathBuf>| {
        out.push((
            weight,
            Suggestion {
                title: title.into(),
                reason,
                action,
                only,
            },
        ));
    };
    let loose = |v: &VideoFile| v.file.folder.is_empty();
    let n = |list: &[PathBuf], noun: &str| count_of(list.len() as u64, noun);

    let films = pick(&|v| v.kind == Kind::Film && loose(v));
    let known = videos
        .iter()
        .filter(|v| loose(v) && v.film.as_ref().is_some_and(|f| !f.genres.is_empty()))
        .count();
    if films.len() >= 3 && known >= 2 {
        let reason = format!(
            "TidyAI knows the genre of {known} of the {}",
            n(&films, "film")
        );
        add(
            400 + films.len(),
            "Sort films by genre",
            reason,
            Action::FilmsByGenre,
            films,
        );
    } else if films.len() >= 3 {
        let reason = format!("There are {} here", n(&films, "film"));
        add(
            395 + films.len(),
            "Sort films by decade",
            reason,
            Action::FilmsByDecade,
            films,
        );
    }
    let episodes = pick(&|v| v.kind == Kind::Episode && loose(v));
    if episodes.len() >= 2 {
        let reason = format!(
            "{}, one folder for each show and season",
            n(&episodes, "episode")
        );
        add(
            390 + episodes.len(),
            "Sort TV shows",
            reason,
            Action::SortEpisodes,
            episodes,
        );
    }
    let messy = pick(&|v| clean_name(v).is_some());
    if messy.len() >= 2 {
        let reason = format!(
            "{} have extra words such as \u{201c}1080p.x264\u{201d}",
            n(&messy, "file")
        );
        add(
            200,
            "Clean up film and show names",
            reason,
            Action::CleanNames,
            messy,
        );
    }
    let own = pick(&|v| matches!(v.kind, Kind::Camera | Kind::Chat) && loose(v));
    let months: std::collections::HashSet<_> = videos
        .iter()
        .filter(|v| matches!(v.kind, Kind::Camera | Kind::Chat) && loose(v))
        .filter_map(|v| v.taken.get(..7))
        .collect();
    if own.len() >= 5 && months.len() >= 2 {
        let reason = format!(
            "{} from {} different months",
            n(&own, "video"),
            months.len()
        );
        add(
            250 + own.len(),
            "Sort by month recorded",
            reason,
            Action::ByMonth,
            own,
        );
    }
    let kinds: std::collections::HashSet<_> = videos
        .iter()
        .filter(|v| loose(v) && v.kind != Kind::Other)
        .map(|v| v.kind)
        .collect();
    // Films and shows have better suggestions of their own.
    let mixed_up = kinds
        .iter()
        .any(|k| !matches!(k, Kind::Film | Kind::Episode));
    if kinds.len() >= 2 && mixed_up {
        let mixed = pick(&|v| loose(v) && v.kind != Kind::Other);
        let reason = format!("This folder mixes {} kinds of video", kinds.len());
        add(350, "Sort by kind of video", reason, Action::ByKind, mixed);
    }
    let unnamed = pick(&wants_name);
    if can_see && !unnamed.is_empty() {
        let reason = format!("{} with a name that says nothing", n(&unnamed, "video"));
        add(
            220 + unnamed.len(),
            "Name videos by what they show",
            reason,
            Action::RenameByContent { with_date: false },
            unnamed,
        );
    }
    let short = pick(&|v| v.facts.seconds.is_some_and(|s| s < SHORT_SECONDS));
    if !short.is_empty() {
        let reason = format!("{} under 3 seconds long", n(&short, "video"));
        add(
            120,
            "Set very short videos aside",
            reason,
            Action::Short,
            short,
        );
    }
    let mut sizes: HashMap<u64, usize> = HashMap::new();
    for v in videos {
        *sizes.entry(v.file.size_bytes).or_default() += 1;
    }
    let twins = pick(&|v| v.file.size_bytes > 0 && sizes[&v.file.size_bytes] > 1);
    if !twins.is_empty() {
        let reason = format!("{} have the same size as another one", n(&twins, "video"));
        add(320, "Find identical copies", reason, Action::Copies, twins);
    }
    let placed = pick(&|v| v.facts.has_location && strip::supports(&v.file.path));
    if !placed.is_empty() {
        let reason = format!("{} with the place stored inside", n(&placed, "video"));
        add(
            110,
            "Make copies without the location",
            reason,
            Action::StripDetails,
            placed,
        );
    }
    out.sort_by_key(|(w, _)| std::cmp::Reverse(*w));
    out.into_iter().map(|(_, s)| s).take(5).collect()
}

/// Names such as "VID_20260504_102030" say nothing about what happens.
pub fn wants_name(v: &VideoFile) -> bool {
    let name = &v.file.name;
    let unclear =
        crate::naming::unclear(name) || kinds::is_camera_name(&kinds::stem(name).to_lowercase());
    match v.kind {
        Kind::Film | Kind::Episode => false,
        Kind::Chat | Kind::Screen => true,
        _ => unclear,
    }
}
