//! Decides what to do first in a folder.
//!
//! [`crate::skills::suggestions`] lists everything that would do something, from
//! the types of files found. [`rank`] puts that list in order with fixed rules, at
//! once and without a model. The AI model then gets [`facts`] and picks the few
//! that matter most, and [`apply`] checks its answer.

use crate::{
    llm,
    scan::{FileInfo, Scan},
    skills::{self, Skill, Suggestion, TypeCount, count_of, human_bytes, thousands},
};
use serde::Serialize;
use std::{collections::BTreeMap, fmt::Write};

/// How many suggestions to start with.
const TOP: usize = 3;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recommendations {
    /// What the model says about the folder.
    pub overview: Option<String>,
    /// The recommended ones first.
    pub suggestions: Vec<Suggestion>,
}

/// Two skills that file the same files in different ways. Only one of them can be
/// recommended.
fn alternatives(a: Skill, b: Skill) -> bool {
    let sorts = |s| {
        matches!(
            s,
            Skill::SortByType | Skill::SortAllByType | Skill::GroupByMonth | Skill::GroupAllByMonth
        )
    };
    let by_month = |s| matches!(s, Skill::GroupByMonth | Skill::GroupAllByMonth);
    (sorts(a) && sorts(b))
        || (a == Skill::PhotosByMonth && by_month(b))
        || (b == Skill::PhotosByMonth && by_month(a))
}

/// Names people give a folder when they don't decide what it is for.
fn is_generic(folder: &str) -> bool {
    const NAMES: &[&str] = &[
        "new folder",
        "untitled folder",
        "untitled",
        "folder",
        "misc",
        "miscellaneous",
        "stuff",
        "random",
        "other",
        "others",
        "temp",
        "tmp",
        "old",
        "old stuff",
        "unsorted",
        "to sort",
        "sort",
        "various",
        "downloads",
        "download",
        "files",
        "new",
        "desktop",
        "copy",
    ];
    let lower = folder.to_lowercase();
    // "New folder (2)", "misc 3", "Stuff - Copy"
    let base = lower
        .trim_end_matches(" - copy")
        .trim_end_matches(|c: char| c.is_ascii_digit() || " ()_-".contains(c));
    NAMES.contains(&base)
}

/// True if most files in subfolders are in folders without a real name. Only then
/// may files be taken out of them without the user asking for it.
fn subfolders_are_messy(scan: &Scan) -> bool {
    let (mut generic, mut all) = (0, 0);
    for f in scan.movable() {
        if let Some(top) = scan.top_folder(f)
            && !skills::sorted_folder(top)
        {
            all += 1;
            generic += usize::from(is_generic(top));
        }
    }
    generic * 2 > all
}

/// Whether TidyAI may bring this up itself. Everything else stays in the list, for
/// people who want it.
fn worth_recommending(scan: &Scan, s: &Suggestion, messy: bool) -> bool {
    const LARGE: u64 = 1_000_000_000;
    s.habit
        || match s.id {
            Skill::SortAllByType | Skill::GroupAllByMonth => messy,
            Skill::LargestFiles => scan.files.iter().map(|f| f.size).sum::<u64>() >= LARGE,
            _ => true,
        }
}

/// Puts the suggestions in order and marks the first few as recommended.
pub fn rank(scan: &Scan, list: &mut [Suggestion], habits: &[Skill]) {
    let messy = subfolders_are_messy(scan);
    let movable = scan.movable().count().max(1);
    let share = |n: usize| (n * 40 / movable) as i64;
    let photos = scan.movable().filter(|f| skills::is_photo(&f.name)).count();
    let documents = scan
        .movable()
        .filter(|f| matches!(skills::category(&f.name), Some("PDFs" | "Documents")))
        .count();
    let installers = skills::targets(scan, Skill::InstallersAside).len();
    let copies = skills::possible_copies(scan);
    let score = |s: &Suggestion| -> i64 {
        let base = match s.id {
            Skill::FindDuplicates if copies.bytes > 50_000_000 => 70,
            Skill::FindDuplicates => 45 + share(copies.files as usize),
            Skill::SortByType if scan.loose().count() >= 5 => 60,
            Skill::SortByType => 30,
            Skill::PhotosByMonth => 40 + share(photos),
            Skill::RenameByContent => 35 + share(documents),
            Skill::InstallersAside => 48 + share(installers),
            Skill::RenameScreenshots => 42,
            Skill::SortAllByType if messy => 65,
            Skill::GroupAllByMonth if messy => 34,
            Skill::GroupByMonth => 32,
            Skill::LargestFiles => 20,
            Skill::OldestFiles => 15,
            Skill::SortAllByType | Skill::GroupAllByMonth => 10,
        };
        // What the user does often comes first, most used on top.
        let habit = habits.iter().position(|h| *h == s.id);
        base + habit.map_or(0, |i| 1000 - i as i64)
    };
    for s in list.iter_mut() {
        s.habit = habits.contains(&s.id);
    }
    list.sort_by_cached_key(|s| std::cmp::Reverse(score(s)));
    let mut picked: Vec<Skill> = Vec::new();
    for s in list.iter_mut() {
        s.recommended = picked.len() < TOP
            && worth_recommending(scan, s, messy)
            && !picked.iter().any(|p| alternatives(*p, s.id));
        if s.recommended {
            picked.push(s.id);
        }
    }
    list.sort_by_key(|s| !s.recommended);
}

/// The skills the model may recommend.
pub fn choices(scan: &Scan, list: &[Suggestion]) -> Vec<Skill> {
    let messy = subfolders_are_messy(scan);
    list.iter()
        .filter(|s| worth_recommending(scan, s, messy))
        .map(|s| s.id)
        .collect()
}

/// A name for the model: short, on one line and in quotes.
fn quoted(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() || c == '"' { ' ' } else { c })
        .take(40)
        .collect();
    format!("\"{clean}\"")
}

fn types(list: &[TypeCount]) -> String {
    let parts: Vec<String> = list
        .iter()
        .map(|t| format!("{} {}", thousands(t.count), t.label))
        .collect();
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join(", ")
    }
}

/// What is in the folder, for the model: counts, folder names and a few file
/// names. Never what is inside a file. Kept short, because the model on an
/// ordinary laptop reads slowly.
pub fn describe(scan: &Scan) -> String {
    const FOLDERS: usize = 12;
    const NAMES: usize = 8;
    let mut out = String::new();
    let bytes: u64 = scan.files.iter().map(|f| f.size).sum();
    let loose = scan.loose().count();
    let _ = writeln!(
        out,
        "Folder: {}\nTotal: {}, {}, in {}\nLoose files, not in a subfolder: {} ({})\nAll files: {}",
        quoted(&skills::folder_name(&scan.dir)),
        count_of(scan.files.len() as u64, "file"),
        human_bytes(bytes),
        count_of(scan.folders, "subfolder"),
        thousands(loose as u64),
        types(&skills::count_types(scan.loose())),
        types(&skills::count_types(scan.files.iter())),
    );

    let mut tops: BTreeMap<&str, Vec<&FileInfo>> = BTreeMap::new();
    for f in &scan.files {
        if let Some(top) = scan.top_folder(f) {
            tops.entry(top).or_default().push(f);
        }
    }
    let mut tops: Vec<_> = tops.into_iter().collect();
    tops.sort_by_key(|(_, files)| std::cmp::Reverse(files.len()));
    if !tops.is_empty() {
        out.push_str("Subfolders:\n");
        for (name, files) in tops.iter().take(FOLDERS) {
            let kind = if files.iter().all(|f| f.fixed) {
                "never changed: an app, a code project or files set aside".to_string()
            } else {
                types(&skills::count_types(files.iter().copied()))
            };
            let _ = writeln!(out, "- {}: {kind}", quoted(name));
        }
        if tops.len() > FOLDERS {
            let _ = writeln!(out, "- and {} more", tops.len() - FOLDERS);
        }
    }

    // Spread over the list, so they are not all from one place.
    let movable: Vec<&FileInfo> = scan.movable().collect();
    let step = movable.len().div_ceil(NAMES).max(1);
    let names: Vec<String> = movable
        .iter()
        .step_by(step)
        .map(|f| quoted(&f.name))
        .collect();
    if !names.is_empty() {
        let _ = writeln!(out, "Some file names: {}", names.join(", "));
    }
    out.trim_end().to_string()
}

/// [`describe`] plus what can be done, for [`llm::advise`].
pub fn facts(scan: &Scan, list: &[Suggestion], choices: &[Skill], habits: &[Skill]) -> String {
    let mut out = describe(scan);
    let old = scan.movable().filter(|f| skills::is_old(f)).count();
    let _ = write!(
        out,
        "\nNot changed for 2 years: {}\n\nPossible actions:",
        count_of(old as u64, "file")
    );
    // Small models prefer what they read first, so this order must not depend on
    // the fixed rules.
    for skill in Skill::ALL.iter().filter(|s| choices.contains(s)) {
        if let Some(s) = list.iter().find(|s| s.id == *skill) {
            let _ = write!(out, "\n- {}: {}", skill.id(), s.detail);
            if habits.contains(skill) {
                out.push_str(". The user does this often here");
            }
        }
    }
    out
}

/// Puts what the model picked first. Its answer is not trusted: a skill that is not
/// in `choices` is dropped, and so is a text with a number that is not in `facts`.
pub fn apply(
    mut list: Vec<Suggestion>,
    said: &llm::Advice,
    choices: &[Skill],
    facts: &str,
) -> Recommendations {
    let mut picked: Vec<(Skill, &str)> = Vec::new();
    for a in &said.actions {
        let Some(skill) = Skill::from_id(&a.action).filter(|s| choices.contains(s)) else {
            continue;
        };
        let again = picked
            .iter()
            .any(|(p, _)| *p == skill || alternatives(*p, skill));
        if !again && picked.len() < TOP {
            // Small models sometimes repeat one reason for every action.
            let repeated = picked.iter().any(|(_, r)| *r == a.reason);
            picked.push((skill, if repeated { "" } else { &a.reason }));
        }
    }
    if picked.is_empty() {
        return Recommendations {
            overview: None,
            suggestions: list,
        };
    }
    let place = |s: &Suggestion| picked.iter().position(|(p, _)| *p == s.id);
    for s in &mut list {
        s.recommended = place(s).is_some();
        s.reason = place(s).and_then(|i| checked(picked[i].1, llm::MAX_REASON, facts));
    }
    list.sort_by_key(|s| place(s).unwrap_or(TOP));
    Recommendations {
        overview: checked(&said.overview, llm::MAX_OVERVIEW, facts),
        suggestions: list,
    }
}

/// The text as one line, or None if it can't be right.
fn checked(text: &str, max: usize, facts: &str) -> Option<String> {
    let cut_off = text.chars().count() >= max && !text.ends_with(['.', '!']);
    let mut text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if cut_off {
        text.truncate(text.rfind(". ")? + 1);
    } else if text.is_empty() {
        return None;
    } else if !text.ends_with(['.', '!']) {
        text.push('.');
    }
    let lower = text.to_lowercase();
    // Nothing is ever deleted, so a text that promises it would mislead. The others
    // are copied from the question.
    if ["delet", "_", "\u{b7}"].iter().any(|w| lower.contains(w)) {
        return None;
    }
    let known = numbers(facts);
    numbers(&text)
        .iter()
        .all(|n| known.contains(n))
        .then_some(text)
}

/// The numbers in a text, without thousands separators.
fn numbers(text: &str) -> Vec<String> {
    let digits = |c: char| c.is_ascii_digit() || c == ',' || c == '.';
    text.split(|c: char| !digits(c))
        .map(|n| n.trim_matches(['.', ',']).replace(',', ""))
        .filter(|n| !n.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn folder(name: &str, files: &[&str]) -> (PathBuf, Scan) {
        let dir = std::env::temp_dir().join(format!("tidy-advice-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for f in files {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        let scan = skills::scan(&dir, |_| true).unwrap();
        (dir, scan)
    }

    fn ranked(scan: &Scan, habits: &[Skill]) -> Vec<Suggestion> {
        let mut list = skills::suggestions(scan);
        rank(scan, &mut list, habits);
        list
    }

    fn top(list: &[Suggestion]) -> Vec<Skill> {
        list.iter()
            .filter(|s| s.recommended)
            .map(|s| s.id)
            .collect()
    }

    fn say(overview: &str, actions: &[(&str, &str)]) -> llm::Advice {
        llm::Advice {
            overview: overview.into(),
            actions: actions
                .iter()
                .map(|(a, r)| llm::AdvisedAction {
                    action: (*a).into(),
                    reason: (*r).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn keeps_named_folders_together_unless_asked() {
        let (dir, s) = folder("named", &["Taxes/a.pdf", "Rome/b.jpg", "New folder/c.pdf"]);
        let list = ranked(&s, &[]);
        assert!(list.iter().any(|s| s.id == Skill::SortAllByType));
        assert!(!top(&list).contains(&Skill::SortAllByType));
        assert!(!choices(&s, &list).contains(&Skill::SortAllByType));
        let list = ranked(&s, &[Skill::SortAllByType]);
        assert_eq!(top(&list)[0], Skill::SortAllByType, "a habit");
        fs::remove_dir_all(dir).unwrap();

        let (dir, s) = folder(
            "messy",
            &["New folder (2)/a.pdf", "misc/b.jpg", "Rome/c.jpg"],
        );
        let list = ranked(&s, &[]);
        assert_eq!(top(&list)[0], Skill::SortAllByType);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn describes_the_folder_with_its_subfolders() {
        let (dir, s) = folder(
            "facts",
            &[
                "a.pdf",
                "Trip/x/1.jpg",
                "Trip/2.jpg",
                "app/package.json",
                "app/i.png",
            ],
        );
        let list = ranked(&s, &[]);
        let text = facts(&s, &list, &choices(&s, &list), &[]);
        fs::remove_dir_all(dir).unwrap();
        assert!(text.contains("5 files, 5 B, in 3 subfolders"), "{text}");
        assert!(text.contains("not in a subfolder: 1 (1 PDFs)"), "{text}");
        assert!(text.contains("- \"Trip\": 2 Images"), "{text}");
        assert!(text.contains("- \"app\": never changed"), "{text}");
        assert!(
            text.contains("- sort_by_type: 1 file into 1 folder"),
            "{text}"
        );
    }

    #[test]
    fn checks_what_the_model_says() {
        let (dir, s) = folder("check", &["a.pdf", "b.jpg", "Setup.exe"]);
        fs::remove_dir_all(dir).unwrap();
        let list = ranked(&s, &[]);
        let all = choices(&s, &list);
        let facts = facts(&s, &list, &all, &[]);
        let said = say(
            "A folder with 3 loose files.",
            &[
                ("installers_aside", "Setup files are rarely needed again."),
                ("installers_aside", "Twice."),
                ("find_duplicates", "Not possible here."),
                ("sort_by_type", "Sorts 99 files."),
            ],
        );
        let r = apply(list.clone(), &said, &all, &facts);
        assert_eq!(
            top(&r.suggestions),
            [Skill::InstallersAside, Skill::SortByType]
        );
        assert_eq!(r.overview.as_deref(), Some("A folder with 3 loose files."));
        assert!(r.suggestions[0].reason.is_some());
        assert_eq!(r.suggestions[1].reason, None, "99 is made up");
        assert_eq!(r.suggestions.len(), list.len(), "the rest stays available");

        let r = apply(list.clone(), &say("", &[("nonsense", "")]), &all, &facts);
        assert_eq!(top(&r.suggestions), top(&list), "falls back to the rules");
    }

    #[test]
    fn drops_misleading_texts() {
        assert_eq!(checked("This will delete old files.", 99, ""), None);
        assert_eq!(checked("Use sort_by_type first.", 99, ""), None);
        assert_eq!(checked("", 99, ""), None);
        assert_eq!(checked("This was cut o", 14, ""), None);
        let ok = |text, max, facts| checked(text, max, facts).unwrap();
        assert_eq!(ok("Whole. This was cut o", 21, ""), "Whole.");
        assert_eq!(
            ok("Finds  1200 files", 99, "1,200 files"),
            "Finds 1200 files."
        );
    }
}
