//! Turns what TidyAI found out about pictures into plans for the usual preview,
//! approval and undo.

use super::{
    edit::{self, Edit, Measure},
    vision::{self, Look},
};
use crate::{
    agent::{Plan, Step},
    report::is_online_only,
    scan::Scan,
    skills::{self, BeforeFile, Built, Item, PlanGroup, Planner, Skill, count_of},
};
use chrono::{DateTime, Local, NaiveDate};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Everything TidyAI makes goes in here, so copies never mix with the originals.
/// The list of pictures leaves it out.
pub const COPIES: &str = "TidyAI copies";
pub const SIMILAR: &str = "Similar pictures to review";
pub const BLURRY: &str = "Blurry pictures to review";
const MAX_PICTURES: usize = 20_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureFile {
    pub path: PathBuf,
    pub name: String,
    /// The subfolder it is in. Empty at the top.
    pub folder: String,
    pub size_bytes: u64,
    #[serde(skip)]
    pub modified: SystemTime,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub pictures: Vec<PictureFile>,
    /// Only in the cloud. Opening them would download them.
    pub online_only: usize,
    /// There are more than TidyAI lists.
    pub cut_off: bool,
}

pub fn is_picture(name: &str) -> bool {
    matches!(
        edit::extension(Path::new(name)).as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "heic" | "heif"
    )
}

pub fn list(scan: &Scan, subfolders: bool) -> Listing {
    let mut out = Listing {
        pictures: Vec::new(),
        online_only: 0,
        cut_off: scan.cut_off,
    };
    for f in scan.movable() {
        if !is_picture(&f.name) || (f.depth > 0 && !subfolders) {
            continue;
        }
        if f.path.symlink_metadata().is_ok_and(|m| is_online_only(&m)) {
            out.online_only += 1;
            continue;
        }
        if out.pictures.len() == MAX_PICTURES {
            out.cut_off = true;
            break;
        }
        let folder = f.path.parent().unwrap_or(&scan.dir);
        out.pictures.push(PictureFile {
            path: f.path.clone(),
            name: f.name.clone(),
            folder: scan.relative(folder),
            size_bytes: f.size,
            modified: f.modified,
        });
    }
    out
}

/// A plan and the picture behind each of its steps.
pub struct PicturePlan {
    pub built: Built,
    pub sources: Vec<(usize, PathBuf)>,
}

/// Collects the changes of one plan.
pub struct Draft<'a> {
    root: &'a Path,
    skill: Skill,
    planner: Planner,
    groups: Vec<PlanGroup>,
    sources: Vec<(usize, PathBuf)>,
}

impl<'a> Draft<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self::for_skill(root, Skill::Pictures)
    }

    pub fn for_skill(root: &'a Path, skill: Skill) -> Self {
        Self {
            root,
            skill,
            planner: Planner::new(root),
            groups: Vec::new(),
            sources: Vec::new(),
        }
    }

    fn add(&mut self, group: &str, source: &PictureFile, item: Item, step: Step) {
        let n = self.planner.steps.len();
        self.planner.steps.push(step);
        self.sources.push((n, source.path.clone()));
        let item = Item {
            step: Some(n),
            ..item
        };
        match self.groups.iter_mut().find(|g| g.folder == group) {
            Some(g) => {
                g.items.push(item);
                g.count += 1;
            }
            None => self.groups.push(PlanGroup {
                folder: group.to_string(),
                count: 1,
                items: vec![item],
            }),
        }
    }

    /// Moves a picture to a folder. Does nothing if it is there already.
    pub fn send_to(&mut self, p: &PictureFile, folder: &str, note: Option<String>) {
        let target = self.root.join(folder);
        if p.path.parent() == Some(&target) {
            return;
        }
        self.planner.ensure_folder(&target);
        let to = self.planner.free_name(&target, &p.name);
        let name = file_name(&to);
        let item = Item {
            step: None,
            clash: name != p.name,
            note: note.or_else(|| (name != p.name).then(|| format!("was {}", p.name))),
            name,
        };
        let from = p.path.clone();
        self.add(folder, p, item, Step::Move { from, to });
    }

    /// Renames a picture where it is. Does nothing if it has that name already.
    pub fn rename(&mut self, p: &PictureFile, stem: &str) {
        let ext = p
            .path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let wanted = format!("{stem}{ext}");
        let dir = p.path.parent().unwrap_or(self.root).to_path_buf();
        // "Beach (2).jpg" is fine as it is when another picture is called "Beach.jpg".
        let numbered = p
            .name
            .strip_suffix(&ext)
            .and_then(|s| s.strip_prefix(stem))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(" (") && rest.ends_with(')'));
        if numbered {
            return;
        }
        let new_name = file_name(&self.planner.free_name(&dir, &wanted));
        let item = Item {
            step: None,
            name: new_name.clone(),
            note: Some(format!("was {}", p.name)),
            // Many pictures show the same thing, so a number is normal here.
            clash: false,
        };
        let path = p.path.clone();
        self.add("New names", p, item, Step::Rename { path, new_name });
    }

    /// A free path in the folder for copies.
    fn place(&mut self, folder: Option<&str>, name: &str) -> PathBuf {
        let mut dir = self.root.join(COPIES);
        if let Some(f) = folder {
            dir.push(f);
        }
        self.planner.ensure_folder(&dir);
        self.planner.free_name(&dir, name)
    }

    pub fn copy(&mut self, p: &PictureFile, edit: Edit) {
        let wanted = edit::output_name(edit, &p.path);
        let to = self.place(Some(edit.folder()), &wanted);
        let name = file_name(&to);
        let item = Item {
            step: None,
            note: (name != p.name).then(|| format!("from {}", p.name)),
            name,
            clash: false,
        };
        let from = p.path.clone();
        let group = format!("{COPIES}/{}", edit.folder());
        self.add(&group, p, item, Step::SaveCopy { from, to, edit });
    }

    /// A copy of a video without its private details.
    pub fn clean_video(&mut self, v: &PictureFile) {
        let folder = Edit::StripDetails.folder();
        let to = self.place(Some(folder), &v.name);
        let name = file_name(&to);
        let item = Item {
            step: None,
            note: (name != v.name).then(|| format!("from {}", v.name)),
            name,
            clash: false,
        };
        let from = v.path.clone();
        let step = Step::CleanVideo { from, to };
        self.add(&format!("{COPIES}/{folder}"), v, item, step);
    }

    /// Shows the last change next to `main`, for a file that goes along with it.
    pub fn belongs_to(&mut self, main: &PictureFile) {
        if let Some((_, source)) = self.sources.last_mut() {
            source.clone_from(&main.path);
        }
    }

    pub fn pdf(&mut self, pictures: &[PictureFile]) {
        let Some(first) = pictures.first() else {
            return;
        };
        let to = self.place(None, &format!("{}.pdf", skills::folder_name(self.root)));
        let pages = pictures.iter().map(|p| p.path.clone()).collect();
        let item = Item {
            step: None,
            name: file_name(&to),
            note: Some(count_of(pictures.len() as u64, "page")),
            clash: false,
        };
        self.add(COPIES, first, item, Step::SavePdf { pages, to });
    }

    pub fn text(&mut self, name: &str, source: &PictureFile, text: String, note: String) {
        let to = self.place(None, name);
        let item = Item {
            step: None,
            name: file_name(&to),
            note: Some(note),
            clash: false,
        };
        self.add(COPIES, source, item, Step::SaveText { to, text });
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    /// `title` says what the plan does, here and in History.
    pub fn finish(self, title: String, total: usize, note: Option<String>) -> PicturePlan {
        let moves = self.planner.moves();
        PicturePlan {
            built: Built {
                skill: self.skill,
                label: self.skill.label().into(),
                folder_name: skills::folder_name(self.root),
                moves,
                new_folders: self.planner.new_folders,
                unchanged: (total as u64).saturating_sub(moves),
                before: Vec::<BeforeFile>::new(),
                before_total: total as u64,
                groups: self.groups,
                plan: Plan {
                    summary: title.clone(),
                    steps: self.planner.steps,
                },
                title,
                note,
                naming: None,
            },
            sources: self.sources,
        }
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

// ------------------------------------------------------------------- dates ---

/// When a picture was taken, and how TidyAI knows.
#[derive(Debug, Clone, PartialEq)]
pub enum Taken {
    /// Stored by the camera, or part of the file name.
    Known(String),
    /// Only the date of the file, which changes when it is edited or copied.
    File(String),
}

impl Taken {
    pub fn text(&self) -> &str {
        match self {
            Taken::Known(t) | Taken::File(t) => t,
        }
    }
}

pub fn taken(p: &PictureFile, camera: Option<String>) -> Taken {
    if let Some(t) = camera.or_else(|| date_in_name(&p.name)) {
        return Taken::Known(t);
    }
    let local = DateTime::<Local>::from(p.modified);
    Taken::File(local.format("%Y-%m-%d %H.%M.%S").to_string())
}

/// "IMG_20260504_102030.jpg", "IMG-20260504-WA0001.jpg" or "2026-05-04 10.20.30.png".
fn date_in_name(name: &str) -> Option<String> {
    let runs: Vec<&str> = name
        .split(|c: char| !c.is_ascii_digit())
        .filter(|r| !r.is_empty())
        .collect();
    let (date, rest) = (0..runs.len()).find_map(|i| match runs[i..] {
        [d, ref rest @ ..] if d.len() == 8 => Some((d.to_string(), rest)),
        [y, m, d, ref rest @ ..] if y.len() == 4 && m.len() == 2 && d.len() == 2 => {
            Some((format!("{y}{m}{d}"), rest))
        }
        _ => None,
    })?;
    let date = NaiveDate::parse_from_str(&date, "%Y%m%d").ok()?;
    let today = Local::now().date_naive();
    if date < NaiveDate::from_ymd_opt(1990, 1, 1)? || date > today.succ_opt()? {
        return None;
    }
    let digits: String = match rest {
        [t, ..] if t.len() == 6 => (*t).to_string(),
        [h, m, s, ..] if [h, m, s].iter().all(|p| p.len() == 2) => format!("{h}{m}{s}"),
        _ => String::new(),
    };
    let time = chrono::NaiveTime::parse_from_str(&digits, "%H%M%S");
    Some(match time {
        Ok(t) => format!("{date} {}", t.format("%H.%M.%S")),
        Err(_) => date.to_string(),
    })
}

// ----------------------------------------------------------------- similar ---

/// Groups of pictures that look alike, each with the best one first.
pub fn similar(measured: Vec<(PictureFile, Measure)>) -> Vec<Vec<PictureFile>> {
    let mut sets: Vec<Vec<(PictureFile, Measure)>> = Vec::new();
    for m in measured {
        // Compared with the first only, so a series can't drift into another scene.
        match sets.iter_mut().find(|s| s[0].1.similar(&m.1)) {
            Some(s) => s.push(m),
            None => sets.push(vec![m]),
        }
    }
    sets.retain(|s| s.len() > 1);
    sets.into_iter()
        .map(|mut s| {
            s.sort_by_key(|(p, m)| {
                let pixels = u64::from(m.width) * u64::from(m.height);
                std::cmp::Reverse((pixels, p.size_bytes))
            });
            s.into_iter().map(|(p, _)| p).collect()
        })
        .collect()
}

// ------------------------------------------------------------ descriptions ---

pub fn descriptions(seen: &[(PictureFile, Look)]) -> String {
    let mut out = String::new();
    for (p, l) in seen {
        let place = Path::new(&p.folder).join(&p.name);
        out.push_str(&format!(
            "{}\r\n{}\r\nTags: {}\r\n\r\n",
            place.display(),
            l.description.trim(),
            l.tags.join(", ")
        ));
    }
    out
}

/// Folders by subject, the fullest first.
pub fn by_subject(seen: &[(PictureFile, Look)]) -> Vec<(&'static str, Vec<&PictureFile>)> {
    let mut groups: BTreeMap<&str, Vec<&PictureFile>> = BTreeMap::new();
    for (p, l) in seen {
        groups
            .entry(vision::folder_for(&l.kind))
            .or_default()
            .push(p);
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(_, p)| std::cmp::Reverse(p.len()));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{history, policy::Policy};
    use std::fs;

    fn folder(name: &str, files: &[&str]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tidy-pics-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        for (i, f) in files.iter().enumerate() {
            let p = d.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            if is_picture(f) && !f.contains("broken") {
                let v = 40 + i as u8 * 20;
                image::RgbImage::from_fn(64, 48, |x, _| image::Rgb([v, x as u8, 9]))
                    .save(p)
                    .unwrap();
            } else {
                fs::write(p, b"x").unwrap();
            }
        }
        d
    }

    #[test]
    fn lists_pictures_in_subfolders_but_not_copies() {
        let d = folder(
            "list",
            &[
                "a.jpg",
                "b.txt",
                "trip/c.png",
                "TidyAI copies/Resized/a.jpg",
                "code/.git",
                "code/d.png",
            ],
        );
        let names = |sub| -> Vec<String> {
            let l = list(&skills::scan(&d, |_| true).unwrap(), sub);
            l.pictures.into_iter().map(|p| p.name).collect()
        };
        let got = (names(true), names(false));
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(got.0, ["a.jpg", "c.png"]);
        assert_eq!(got.1, ["a.jpg"]);
    }

    #[test]
    fn copies_leave_originals_alone_and_undo_removes_them() {
        let d = folder("copies", &["a.jpg", "sub/a.jpg", "broken.jpg"]);
        let journal = d.with_extension("journal");
        let before = fs::read(d.join("a.jpg")).unwrap();
        let pictures = list(&skills::scan(&d, |_| true).unwrap(), true).pictures;
        let mut draft = Draft::new(&d);
        for p in &pictures {
            draft.copy(p, Edit::Gray);
        }
        draft.pdf(&pictures[..1]);
        draft.text("Notes.txt", &pictures[0], "hi".into(), String::new());
        let plan = draft.finish("Black and white".into(), pictures.len(), None);
        assert_eq!((plan.built.moves, plan.sources.len()), (5, 5));
        let policy = Policy::new(vec![d.clone()]);
        policy.check_plan(&plan.built.plan).unwrap();

        let store = history::Store::new(journal.clone());
        let meta = history::RunMeta {
            id: String::new(),
            title: plan.built.title.clone(),
            kind: Skill::Pictures,
            folder: d.clone(),
            folder_name: "p".into(),
            started_at: 1,
            finished_at: None,
            undone_at: None,
            request: None,
            status: history::RunStatus::Running,
            moved: 0,
            skipped: 0,
            new_folders: 0,
            trace: Vec::new(),
        };
        let run = store
            .apply(&policy, meta, &plan.built.plan.steps, |_| true)
            .unwrap();
        let gray = d.join(COPIES).join("Black and white");
        let made = |n: &str| gray.join(n).exists();
        // The damaged picture is skipped, and leaves nothing behind.
        assert_eq!((run.moved, run.skipped_in_use), (4, 1));
        assert!(made("a.jpg") && made("a (2).jpg") && !made("broken.jpg"));
        assert_eq!(fs::read_dir(&gray).unwrap().count(), 2);
        assert_eq!(fs::read(d.join("a.jpg")).unwrap(), before);

        // One copy was deleted by hand. The others go to the recycle bin.
        fs::remove_file(gray.join("a (2).jpg")).unwrap();
        let undone = store.undo(&run.run_id).unwrap();
        let left = fs::read_dir(&gray).unwrap().count();
        let pdf_left = d.join(COPIES).join("Notes.txt").exists();
        let original = fs::read(d.join("a.jpg")).unwrap();
        fs::remove_dir_all(&d).unwrap();
        fs::remove_dir_all(&journal).unwrap();
        assert_eq!((undone.restored, undone.failed), (3, 0));
        assert_eq!((left, pdf_left), (0, false));
        assert_eq!(original, before);
    }

    #[test]
    fn plans_renames_and_moves() {
        let d = folder(
            "plan",
            &["IMG_1.jpg", "IMG_2.jpg", "Beach.jpg", "People/x.jpg"],
        );
        let l = list(&skills::scan(&d, |_| true).unwrap(), true).pictures;
        let find = |n: &str| l.iter().find(|p| p.name == n).unwrap();
        let mut draft = Draft::new(&d);
        draft.rename(find("Beach.jpg"), "Beach");
        draft.rename(find("IMG_1.jpg"), "Beach");
        draft.rename(find("IMG_2.jpg"), "Beach");
        draft.send_to(find("x.jpg"), "People", None);
        let plan = draft.finish("t".into(), l.len(), None);
        fs::remove_dir_all(&d).unwrap();
        let names: Vec<&str> = plan.built.groups[0]
            .items
            .iter()
            .map(|i| &*i.name)
            .collect();
        assert_eq!(names, ["Beach (2).jpg", "Beach (3).jpg"]);
        assert_eq!(plan.built.groups.len(), 1, "x.jpg is in the right folder");
    }

    #[cfg(unix)]
    #[test]
    fn never_reads_through_a_link_out_of_the_folder() {
        let d = folder("link", &["in/a.jpg", "out/secret.jpg"]);
        let (inside, link) = (d.join("in"), d.join("in/link.jpg"));
        std::os::unix::fs::symlink(d.join("out/secret.jpg"), &link).unwrap();
        let listed = list(&skills::scan(&inside, |_| true).unwrap(), true)
            .pictures
            .len();
        let step = Step::SaveCopy {
            from: link.clone(),
            to: inside.join("copy.jpg"),
            edit: Edit::Gray,
        };
        let policy = Policy::new(vec![inside.clone()]);
        let refused = policy.check_step(&step).is_err() && policy.check_source(&link).is_err();
        fs::remove_dir_all(&d).unwrap();
        assert_eq!(listed, 1);
        assert!(refused);
    }

    #[test]
    fn reads_dates_in_names() {
        let d = |n| date_in_name(n);
        assert_eq!(
            d("IMG_20260504_102030.jpg").as_deref(),
            Some("2026-05-04 10.20.30")
        );
        assert_eq!(d("IMG-20260504-WA0001.jpg").as_deref(), Some("2026-05-04"));
        assert_eq!(
            d("Screenshot 2026-05-04 at 10.20.30.png").as_deref(),
            Some("2026-05-04 10.20.30")
        );
        assert_eq!(d("DSC_0042.jpg"), None);
        assert_eq!(d("12345678.jpg"), None);
    }

    #[test]
    fn similar_sets_keep_the_largest() {
        let pic = |name: &str, size| PictureFile {
            path: name.into(),
            name: name.into(),
            folder: String::new(),
            size_bytes: size,
            modified: SystemTime::UNIX_EPOCH,
        };
        let m = |print, width| Measure {
            print: [print, 0x0f0f_f0f0_1234_5678],
            width,
            height: width / 2,
            sharpness: 100.0,
        };
        let sets = similar(vec![
            (pic("small", 1), m(0xffff_0000, 200)),
            (pic("other", 1), m(0x0000_ffff, 200)),
            (pic("large", 9), m(0xffff_0001, 800)),
        ]);
        assert_eq!(sets.len(), 1);
        assert_eq!((&*sets[0][0].name, &*sets[0][1].name), ("large", "small"));
    }
}
