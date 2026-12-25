//! Keeps what TidyAI found in a folder, so a large one opens at once the next time.
//!
//! Only what is shown comes from here. A plan always starts with a new scan, so a
//! saved one that is out of date never decides what happens to a file. When TidyAI
//! changes files itself, the saved scan of that folder goes. For changes by other
//! apps there is the Rescan button.

use crate::{
    llm,
    scan::{FileInfo, Scan},
    settings::write_file,
    videos::facts::Facts,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Smaller folders are scanned every time, unless that is slow, such as on a
/// network drive. It takes a moment and can't be out of date.
const MANY_FILES: usize = 5_000;
const SLOW: Duration = Duration::from_secs(1);
/// Scans of large folders take memory, so only the latest few stay in it.
const IN_MEMORY: usize = 3;
/// Goes up when the format of a file changes. Older files are then ignored.
const VERSION: u32 = 1;

const SCAN: &str = "scan.json";
const ADVICE: &str = "advice.json";
const VIDEOS: &str = "videos.json";

/// A scan and when it was made.
#[derive(Clone)]
pub struct FolderScan {
    pub scan: Arc<Scan>,
    pub at: SystemTime,
}

/// How old the scan behind a screen is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scanned {
    /// Milliseconds since 1970.
    scanned_at: u64,
    /// Something was added, removed or renamed at the top of the folder since.
    outdated: bool,
}

impl FolderScan {
    pub fn scanned(&self) -> Scanned {
        let changed = fs::metadata(&self.scan.dir).and_then(|m| m.modified());
        Scanned {
            scanned_at: self
                .at
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            outdated: changed.is_ok_and(|t| t > self.at),
        }
    }
}

#[derive(Default)]
struct Inner {
    /// The latest last.
    scans: Vec<FolderScan>,
    /// Counts the times saved scans were dropped.
    drops: u64,
}

pub struct Saved {
    root: PathBuf,
    inner: Mutex<Inner>,
}

impl Saved {
    /// Also removes what is left of folders that are not in `folders` anymore.
    pub fn new(root: PathBuf, folders: &[PathBuf]) -> Self {
        let known: Vec<String> = folders.iter().map(|f| id(f)).collect();
        for e in fs::read_dir(&root).into_iter().flatten().flatten() {
            if !known.contains(&e.file_name().to_string_lossy().into_owned()) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
        Self {
            root,
            inner: Mutex::default(),
        }
    }

    fn file(&self, dir: &Path, name: &str) -> PathBuf {
        self.root.join(id(dir)).join(name)
    }

    fn read<T: DeserializeOwned>(&self, dir: &Path, name: &str) -> Option<T> {
        serde_json::from_slice(&fs::read(self.file(dir, name)).ok()?).ok()
    }

    /// Never an error: losing it only means looking again.
    fn write(&self, dir: &Path, name: &str, value: &impl Serialize) {
        if let Ok(bytes) = serde_json::to_vec(value) {
            let _ = write_file(&bytes, &self.file(dir, name));
        }
    }

    // ---------------------------------------------------------------- scans ---

    /// To pass to [`Saved::keep`]. Take it before the scan starts.
    pub fn ticket(&self) -> u64 {
        self.inner.lock().unwrap().drops
    }

    /// Keeps the scan of a folder that is slow to look through. Not if files changed
    /// since the ticket, because the scan may have missed that.
    pub fn keep(&self, found: &FolderScan, took: Duration, ticket: u64) {
        let scan = &found.scan;
        let mut inner = self.inner.lock().unwrap();
        inner.scans.retain(|f| f.scan.dir != scan.dir);
        if inner.drops != ticket {
            return;
        }
        if scan.files.len() < MANY_FILES && took < SLOW {
            let _ = fs::remove_file(self.file(&scan.dir, SCAN));
            return;
        }
        self.write(&scan.dir, SCAN, &OnDisk::new(found));
        inner.scans.push(found.clone());
        if inner.scans.len() > IN_MEMORY {
            inner.scans.remove(0);
        }
    }

    pub fn get(&self, dir: &Path) -> Option<FolderScan> {
        // A drive that isn't connected has to show as an error, not as it was.
        if !dir.is_dir() {
            return None;
        }
        let mut inner = self.inner.lock().unwrap();
        let found = match inner.scans.iter().position(|f| f.scan.dir == dir) {
            Some(i) => inner.scans.remove(i),
            None => self.read::<OnDisk>(dir, SCAN)?.found(dir)?,
        };
        inner.scans.push(found.clone());
        if inner.scans.len() > IN_MEMORY {
            inner.scans.remove(0);
        }
        Some(found)
    }

    /// Drops the scans that files in `changed` are part of, out of `folders`.
    fn drop_scans(&self, changed: &Path, folders: &[PathBuf]) {
        let part = |dir: &Path| dir.starts_with(changed) || changed.starts_with(dir);
        let mut inner = self.inner.lock().unwrap();
        inner.drops += 1;
        inner.scans.retain(|f| !part(&f.scan.dir));
        for dir in folders.iter().filter(|f| part(f)) {
            let _ = fs::remove_file(self.file(dir, SCAN));
        }
    }

    /// Hold this while TidyAI changes files in `folder`. Scans go at the start, in
    /// case the app is closed halfway, and at the end, in case one was made meanwhile.
    pub fn changing(&self, folder: &Path, folders: Vec<PathBuf>) -> Changing<'_> {
        self.drop_scans(folder, &folders);
        Changing {
            saved: self,
            folder: folder.to_path_buf(),
            folders,
        }
    }

    /// Forgets the scan and the details of videos, to look at everything again. The
    /// model's advice stays, because it is only used while the facts are the same.
    pub fn rescan(&self, dir: &Path) {
        self.drop_scans(dir, &[dir.to_path_buf()]);
        let _ = fs::remove_file(self.file(dir, VIDEOS));
    }

    /// Removes everything about a folder that is no longer in TidyAI.
    pub fn forget(&self, dir: &Path) {
        self.drop_scans(dir, &[]);
        let _ = fs::remove_dir_all(self.root.join(id(dir)));
    }

    // --------------------------------------------------------------- advice ---

    /// What the model said when it was told the same before.
    pub fn advice(&self, dir: &Path, told: &str) -> Option<llm::Advice> {
        let (hash, said): (String, llm::Advice) = self.read(dir, ADVICE)?;
        (hash == sha(told)).then_some(said)
    }

    pub fn keep_advice(&self, dir: &Path, told: &str, said: &llm::Advice) {
        self.write(dir, ADVICE, &(sha(told), said));
    }

    // --------------------------------------------------------------- videos ---

    pub fn videos(&self, dir: &Path) -> KnownVideos {
        self.read(dir, VIDEOS).unwrap_or_default()
    }

    pub fn keep_videos(&self, dir: &Path, videos: &KnownVideos) {
        self.write(dir, VIDEOS, videos);
    }
}

pub struct Changing<'a> {
    saved: &'a Saved,
    folder: PathBuf,
    folders: Vec<PathBuf>,
}

impl Drop for Changing<'_> {
    fn drop(&mut self) {
        self.saved.drop_scans(&self.folder, &self.folders);
    }
}

fn sha(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

/// The name of the folder where TidyAI keeps what it knows about `dir`.
fn id(dir: &Path) -> String {
    hex(&Sha256::digest(dir.as_os_str().as_encoded_bytes())[..16])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn nanos(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

fn time(nanos: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_nanos(nanos)
}

/// What a video file said about itself, as long as its size and date are the same.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KnownVideo {
    size: u64,
    modified: u64,
    pub facts: Facts,
    /// Its [`fingerprint`](crate::pictures::vision::fingerprint), once needed.
    pub key: Option<String>,
}

pub type KnownVideos = HashMap<PathBuf, KnownVideo>;

impl KnownVideo {
    pub fn new(size: u64, modified: SystemTime, facts: Facts) -> Self {
        Self {
            size,
            modified: nanos(modified),
            facts,
            key: None,
        }
    }

    pub fn is(&self, size: u64, modified: SystemTime) -> bool {
        self.size == size && self.modified == nanos(modified)
    }
}

/// A scan as it is stored. Each folder is written once, because its path would
/// otherwise repeat for every file.
#[derive(Serialize, Deserialize)]
struct OnDisk {
    version: u32,
    dir: PathBuf,
    at: u64,
    folders: u64,
    programs: Vec<PathBuf>,
    unreadable: u64,
    cut_off: bool,
    /// Path inside `dir`, depth and whether the files are fixed.
    places: Vec<(PathBuf, usize, bool)>,
    /// Position in `places`, name, size, created and modified.
    files: Vec<(usize, String, u64, u64, u64)>,
}

impl OnDisk {
    fn new(found: &FolderScan) -> Self {
        let scan = &found.scan;
        let mut places = Vec::new();
        let mut at: HashMap<&Path, usize> = HashMap::new();
        let files = scan
            .files
            .iter()
            .map(|f| {
                let parent = f.path.parent().unwrap_or(&scan.dir);
                let place = *at.entry(parent).or_insert_with(|| {
                    let inside = parent.strip_prefix(&scan.dir).unwrap_or(parent);
                    places.push((inside.to_path_buf(), f.depth, f.fixed));
                    places.len() - 1
                });
                let (created, modified) = (nanos(f.created), nanos(f.modified));
                (place, f.name.clone(), f.size, created, modified)
            })
            .collect();
        Self {
            version: VERSION,
            dir: scan.dir.clone(),
            at: nanos(found.at),
            folders: scan.folders,
            programs: scan.programs.clone(),
            unreadable: scan.unreadable,
            cut_off: scan.cut_off,
            places,
            files,
        }
    }

    /// None if the file is from another version, or damaged.
    fn found(self, dir: &Path) -> Option<FolderScan> {
        if self.version != VERSION || self.dir != dir {
            return None;
        }
        let places: Vec<_> = self
            .places
            .into_iter()
            .map(|(inside, depth, fixed)| {
                // Joining an empty path would add a separator at the end.
                let at = if inside.as_os_str().is_empty() {
                    dir.to_path_buf()
                } else {
                    dir.join(inside)
                };
                (at, depth, fixed)
            })
            .collect();
        let files = self
            .files
            .into_iter()
            .map(|(place, name, size, created, modified)| {
                let (parent, depth, fixed) = places.get(place)?;
                Some(FileInfo {
                    path: parent.join(&name),
                    name,
                    size,
                    created: time(created),
                    modified: time(modified),
                    depth: *depth,
                    fixed: *fixed,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(FolderScan {
            at: time(self.at),
            scan: Arc::new(Scan {
                dir: self.dir,
                files,
                folders: self.folders,
                programs: self.programs,
                unreadable: self.unreadable,
                cut_off: self.cut_off,
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills;

    struct Fixture {
        base: PathBuf,
        dir: PathBuf,
        folders: Vec<PathBuf>,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn fixture(name: &str) -> Fixture {
        let base = std::env::temp_dir().join(format!("tidy-saved-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dir = base.join("files");
        for f in ["a.pdf", "trip/b.jpg", "app/package.json", "app/src/c.png"] {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, f).unwrap();
        }
        let folders = vec![dir.clone()];
        Fixture { base, dir, folders }
    }

    impl Fixture {
        fn saved(&self) -> Saved {
            Saved::new(self.base.join("scans"), &self.folders)
        }

        fn scan(&self) -> FolderScan {
            FolderScan {
                at: SystemTime::now(),
                scan: Arc::new(skills::scan(&self.dir, |_| true).unwrap()),
            }
        }

        fn keep(&self, saved: &Saved) {
            saved.keep(&self.scan(), SLOW, saved.ticket());
        }
    }

    #[test]
    fn comes_back_the_same_after_a_restart() {
        let f = fixture("restart");
        let found = f.scan();
        let saved = f.saved();
        saved.keep(&found, SLOW, saved.ticket());
        let again = f.saved().get(&f.dir).unwrap();
        assert_eq!(format!("{:?}", again.scan), format!("{:?}", found.scan));
        assert_eq!(again.at, found.at);
    }

    #[test]
    fn small_folders_are_scanned_every_time() {
        let f = fixture("small");
        let saved = f.saved();
        saved.keep(&f.scan(), Duration::ZERO, saved.ticket());
        assert!(saved.get(&f.dir).is_none());
        // One that was large before doesn't leave its old scan behind.
        f.keep(&saved);
        saved.keep(&f.scan(), Duration::ZERO, saved.ticket());
        assert!(saved.get(&f.dir).is_none() && f.saved().get(&f.dir).is_none());
    }

    #[test]
    fn changes_by_tidyai_drop_the_scan() {
        let f = fixture("changes");
        for changed in [f.dir.clone(), f.dir.join("trip"), f.base.clone()] {
            let saved = f.saved();
            f.keep(&saved);
            let changing = saved.changing(&changed, f.folders.clone());
            assert!(saved.get(&f.dir).is_none());
            // Made while files were still moving.
            let ticket = saved.ticket();
            let early = f.scan();
            f.keep(&saved);
            drop(changing);
            saved.keep(&early, SLOW, ticket);
            assert!(saved.get(&f.dir).is_none() && f.saved().get(&f.dir).is_none());
        }
        let saved = f.saved();
        f.keep(&saved);
        drop(saved.changing(&f.base.join("other"), f.folders.clone()));
        assert!(saved.get(&f.dir).is_some());
    }

    #[test]
    fn notices_changes_by_others_at_the_top() {
        let f = fixture("outdated");
        let mut found = f.scan();
        assert!(!found.scanned().outdated);
        found.at -= Duration::from_secs(3600);
        assert!(found.scanned().outdated);
    }

    #[test]
    fn a_missing_folder_is_not_shown_from_memory() {
        let f = fixture("missing");
        let saved = f.saved();
        f.keep(&saved);
        fs::remove_dir_all(&f.dir).unwrap();
        assert!(saved.get(&f.dir).is_none());
    }

    #[test]
    fn a_damaged_file_means_scanning_again() {
        let f = fixture("damaged");
        let saved = f.saved();
        f.keep(&saved);
        fs::write(saved.file(&f.dir, SCAN), b"{\"version\":1,").unwrap();
        assert!(f.saved().get(&f.dir).is_none());
    }

    #[test]
    fn advice_counts_only_for_the_same_facts() {
        let f = fixture("advice");
        let said = llm::Advice {
            overview: "Mostly trips.".into(),
            actions: Vec::new(),
        };
        f.saved().keep_advice(&f.dir, "facts", &said);
        let saved = f.saved();
        saved.rescan(&f.dir);
        let known = saved.advice(&f.dir, "facts").unwrap();
        assert_eq!(known.overview, said.overview);
        assert!(saved.advice(&f.dir, "other facts").is_none());
    }

    #[test]
    fn nothing_stays_of_a_removed_folder() {
        let f = fixture("removed");
        let saved = f.saved();
        let place = saved.root.join(id(&f.dir));
        f.keep(&saved);
        saved.forget(&f.dir);
        assert!(!place.exists() && saved.get(&f.dir).is_none());
        f.keep(&saved);
        Saved::new(saved.root.clone(), &[]);
        assert!(!place.exists());
    }
}
