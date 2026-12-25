use super::*;
use crate::{agent::Step, policy::Policy};
use std::fs;

fn folder(name: &str, files: &[&str]) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tidy-videos-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    for (i, f) in files.iter().enumerate() {
        let p = d.join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![b'x'; i + 1]).unwrap();
    }
    d
}

fn listed(d: &Path) -> Listing {
    let scan = crate::skills::scan(d, |_| true).unwrap();
    list::list(&scan, true, &mut KnownVideos::new())
}

fn plan(d: &Path, picked: bool, action: Action) -> CmdResult<Vec<String>> {
    let videos = listed(d).videos;
    let plan = make_plan(d, videos, picked, action, Vec::new())?.built.plan;
    Policy::new(vec![d.to_path_buf()])
        .check_plan(&plan)
        .unwrap();
    let rel = |p: &Path| {
        let p = p.strip_prefix(d).unwrap().to_string_lossy();
        p.replace('\\', "/")
    };
    Ok(plan
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Move { to, .. } => Some(rel(to)),
            Step::Rename { path, new_name } => Some(rel(&path.with_file_name(new_name))),
            _ => None,
        })
        .collect())
}

#[test]
fn films_and_shows_are_sorted_with_their_subtitles() {
    let d = folder(
        "films",
        &[
            "Harbour.Lights.1998.1080p.x264.mkv",
            "Harbour.Lights.1998.1080p.x264.en.srt",
            "Old Coast (2021).mkv",
            "quiet.coast.s02e11.720p.mkv",
            "VID_20260504_102030.mp4",
            "notes.txt",
            "Trip/clip.mp4",
        ],
    );
    let decade = plan(&d, false, Action::FilmsByDecade).unwrap();
    let year = plan(&d, false, Action::FilmsByYear).unwrap();
    let shows = plan(&d, false, Action::SortEpisodes).unwrap();
    let names = plan(&d, false, Action::CleanNames).unwrap();
    let kinds = plan(&d, false, Action::ByKind).unwrap();
    let month = plan(&d, false, Action::ByMonth).unwrap();
    let genre = plan(&d, false, Action::FilmsByGenre);
    let l = listed(&d);
    fs::remove_dir_all(&d).unwrap();
    assert_eq!(
        decade,
        [
            "Films/1990s/Harbour.Lights.1998.1080p.x264.mkv",
            "Films/1990s/Harbour.Lights.1998.1080p.x264.en.srt",
            "Films/2020s/Old Coast (2021).mkv"
        ]
    );
    assert_eq!(year[2], "Films/2021/Old Coast (2021).mkv");
    assert_eq!(shows, ["Quiet Coast/Season 2/quiet.coast.s02e11.720p.mkv"]);
    assert_eq!(
        names,
        [
            "Harbour Lights (1998).mkv",
            "Harbour Lights (1998).en.srt",
            "Quiet Coast S02E11.mkv"
        ]
    );
    assert!(kinds.contains(&"TV shows/quiet.coast.s02e11.720p.mkv".to_string()));
    assert_eq!(kinds.len(), 5);
    assert!(month.contains(&"2026-05/VID_20260504_102030.mp4".to_string()));
    assert!(genre.is_err() || genre.is_ok_and(|g| !g.is_empty()));
    assert_eq!(l.videos.len(), 5);
    assert_eq!(l.groups[0].kind, Kind::Film);
}

#[test]
fn a_folder_of_films_is_not_nested_again() {
    let d = folder("only-films", &["One (1994).mkv", "Two (1996).mkv"]);
    let got = plan(&d, false, Action::FilmsByDecade).unwrap();
    fs::remove_dir_all(&d).unwrap();
    assert_eq!(got, ["1990s/One (1994).mkv", "1990s/Two (1996).mkv"]);
}

#[test]
fn subfolders_stay_unless_picked() {
    let d = folder("sub", &["Films/One (1994).mkv"]);
    let left = plan(&d, false, Action::FilmsByDecade);
    let picked = plan(&d, true, Action::FilmsByDecade).unwrap();
    fs::remove_dir_all(&d).unwrap();
    assert!(left.unwrap_err().contains("subfolders"));
    assert_eq!(picked, ["1990s/One (1994).mkv"]);
}

#[test]
fn suggestions_fit_the_folder() {
    let d = folder(
        "suggest",
        &[
            "One.1994.1080p.mkv",
            "Two.1996.1080p.mkv",
            "Three.2001.1080p.mkv",
            "show.s01e01.mkv",
            "show.s01e02.mkv",
        ],
    );
    let films = list::suggest(&listed(&d).videos, false);
    fs::remove_dir_all(&d).unwrap();
    let phone = folder(
        "suggest-phone",
        &[
            "VID_20260104_102030.mp4",
            "VID_20260204_102030.mp4",
            "VID_20260304_102030.mp4",
            "VID_20260404_102030.mp4",
            "VID_20260504_102030.mp4",
        ],
    );
    let videos = listed(&phone).videos;
    let (blind, seeing) = (list::suggest(&videos, false), list::suggest(&videos, true));
    fs::remove_dir_all(&phone).unwrap();
    let has = |l: &[list::Suggestion], a: Action| l.iter().any(|s| s.action == a);
    assert!(has(&films, Action::SortEpisodes) && has(&films, Action::CleanNames));
    assert!(has(&films, Action::FilmsByDecade) || has(&films, Action::FilmsByGenre));
    assert!(!has(&films, Action::ByMonth));
    let named = Action::RenameByContent { with_date: false };
    assert!(has(&blind, Action::ByMonth) && !has(&blind, named));
    assert!(has(&seeing, named));
    assert!(!has(&seeing, Action::SortEpisodes) && !has(&seeing, Action::ByKind));
}

#[test]
fn a_copy_without_details_stays_in_the_folder_and_overwrites_nothing() {
    let d = folder("clean", &["clip.mov"]);
    let from = d.join("clip.mov");
    let original = testing::Sample::phone().bytes();
    fs::write(&from, &original).unwrap();
    let policy = Policy::new(vec![d.clone()]);
    let save = |to: PathBuf| {
        let from = from.clone();
        crate::executor::apply(&policy, &Step::CleanVideo { from, to })
    };

    save(d.join("copy.mov")).unwrap();
    assert!(d.join("copy.mov").exists());
    assert!(save(d.join("copy.mov")).is_err());
    let outside = std::env::temp_dir().join(format!("tidy-outside-{}.mov", std::process::id()));
    assert!(save(outside.clone()).is_err());
    assert!(!outside.exists());
    assert_eq!(fs::read(&from).unwrap(), original);
    fs::remove_dir_all(&d).unwrap();
}

#[test]
fn reads_a_video_again_only_when_it_changed() {
    let d = folder("known", &[]);
    fs::create_dir_all(&d).unwrap();
    let clip = d.join("clip.mov");
    fs::write(&clip, testing::Sample::phone().bytes()).unwrap();
    let mut known = KnownVideos::new();
    let mut seconds = || {
        let scan = crate::skills::scan(&d, |_| true).unwrap();
        let file = list::list(&scan, true, &mut known).videos.remove(0);
        // As it comes back after a restart.
        known = serde_json::from_str(&serde_json::to_string(&known).unwrap()).unwrap();
        known
            .values_mut()
            .for_each(|k| k.facts.seconds = Some(99.0));
        file.facts.seconds
    };
    let first = seconds();
    assert!(first.is_some_and(|s| s != 99.0));
    assert_eq!(seconds(), Some(99.0), "not read again");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let file = fs::File::options().write(true).open(&clip).unwrap();
    file.set_modified(later).unwrap();
    assert_eq!(seconds(), first, "read again");
    fs::remove_dir_all(&d).unwrap();
}
