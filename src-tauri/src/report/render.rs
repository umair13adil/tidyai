//! Turns a [`Report`] into what the user shares: one HTML file with no scripts
//! and no external resources, and a short text version for chats and email.
//!
//! The full path of the folder is never included. Names of files and folders
//! are included only with [`Names::Shown`].

use super::{FileRow, Report, Row, Tally};
use crate::skills::{human_bytes, thousands};
use chrono::{DateTime, Local};
use std::{fmt::Write, time::SystemTime};

const PROJECT_URL: &str = "https://github.com/umair13adil/tidyai";
const TOP_FOLDERS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    Shown,
    Hidden,
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn count(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", thousands(n), if n == 1 { one } else { many })
}

fn files(n: u64) -> String {
    count(n, "file", "files")
}

fn date(t: SystemTime) -> String {
    DateTime::<Local>::from(t).format("%-d %B %Y").to_string()
}

fn percent(part: u64, whole: u64) -> String {
    let p = if whole == 0 {
        0.0
    } else {
        part as f64 / whole as f64 * 100.0
    };
    if p > 0.0 && p < 1.0 {
        "<1%".into()
    } else {
        format!("{p:.0}%")
    }
}

fn title(r: &Report, names: Names) -> String {
    match names {
        Names::Shown => format!("{} folder report", r.folder_name),
        Names::Hidden => "Folder report".into(),
    }
}

/// A file name for the save dialog.
pub fn file_name(r: &Report, names: Names) -> String {
    let base: String = title(r, names)
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let day = DateTime::<Local>::from(r.created).format("%Y-%m-%d");
    format!("{} {day}.html", base.trim())
}

/// The findings worth reading first, as plain sentences.
fn findings(r: &Report) -> Vec<String> {
    let mut out = Vec::new();
    if r.total.files == 0 {
        return vec!["There are no files in this folder.".into()];
    }
    if let Some(t) = r.types.first().filter(|t| t.tally.bytes > 0) {
        out.push(format!(
            "{} take the most space: {} in {}, {} of the total.",
            if t.label == "Other" {
                "Files of other types"
            } else {
                &t.label
            },
            human_bytes(t.tally.bytes),
            files(t.tally.files),
            percent(t.tally.bytes, r.total.bytes),
        ));
    }
    let top: u64 = r.largest.iter().map(|f| f.bytes).sum();
    if r.total.files > 20 && top > 0 {
        out.push(format!(
            "The {} largest files use {}, {} of the total.",
            r.largest.len(),
            human_bytes(top),
            percent(top, r.total.bytes),
        ));
    }
    // The last two age groups are "2 to 5 years" and "more than 5 years".
    let old = r.ages.iter().rev().take(2).fold((0, 0), |a, row| {
        (a.0 + row.tally.files, a.1 + row.tally.bytes)
    });
    if old.0 > 0 {
        out.push(format!(
            "{} using {} {} changed in over 2 years.",
            files(old.0),
            human_bytes(old.1),
            if old.0 == 1 {
                "hasn't been"
            } else {
                "haven't been"
            },
        ));
    }
    out.push(duplicate_text(r));
    out
}

fn duplicate_text(r: &Report) -> String {
    let d = &r.duplicates;
    let mut s = if d.sets == 0 {
        "No identical copies of files over 4 KB were found.".to_string()
    } else {
        format!(
            "{} of other files {} {}.",
            count(d.extra_files, "identical copy", "identical copies"),
            if d.extra_files == 1 { "uses" } else { "use" },
            human_bytes(d.extra_bytes),
        )
    };
    if d.unchecked > 0 {
        let _ = write!(
            s,
            " {} too large to compare in time {} not checked.",
            files(d.unchecked),
            if d.unchecked == 1 { "was" } else { "were" }
        );
    }
    s
}

pub fn text(r: &Report, names: Names) -> String {
    let mut s = format!(
        "{} ({})\n{} in {}, {}\n",
        title(r, names),
        date(r.created),
        files(r.total.files),
        count(r.folders, "subfolder", "subfolders"),
        human_bytes(r.total.bytes),
    );
    for f in findings(r) {
        let _ = write!(s, "\n- {f}");
    }
    let _ = write!(s, "\n\nMade with TidyAI: {PROJECT_URL}");
    s
}

/// A table whose rows carry a bar, so each number is readable without hovering.
fn bar_table<'a>(
    heading: &str,
    first: &str,
    rows: impl Iterator<Item = (String, &'a Tally)>,
    total: u64,
) -> String {
    let rows: Vec<_> = rows.collect();
    let max = rows.iter().map(|(_, t)| t.bytes).max().unwrap_or(0);
    let mut s = format!(
        "<section><h2>{}</h2><table><thead><tr><th>{}</th><th class=\"bar\">Share of size</th>\
         <th class=\"n\">Size</th><th class=\"n\">Files</th></tr></thead><tbody>",
        escape(heading),
        escape(first)
    );
    for (label, t) in rows {
        let width = if max == 0 {
            0.0
        } else {
            // Keep a sliver visible for anything that isn't empty.
            (t.bytes as f64 / max as f64 * 100.0).max(if t.bytes > 0 { 1.0 } else { 0.0 })
        };
        let _ = write!(
            s,
            "<tr><td class=\"name\">{}</td><td class=\"bar\"><div><i style=\"width:{width:.1}%\"></i>\
             <span>{}</span></div></td><td class=\"n\">{}</td><td class=\"n\">{}</td></tr>",
            escape(&label),
            escape(&percent(t.bytes, total)),
            human_bytes(t.bytes),
            thousands(t.files),
        );
    }
    s.push_str("</tbody></table></section>");
    s
}

fn folder_rows(r: &Report, names: Names) -> Vec<Row> {
    let mut rows: Vec<Row> = r
        .subfolders
        .iter()
        .take(TOP_FOLDERS)
        .enumerate()
        .map(|(i, f)| Row {
            label: match names {
                Names::Shown => f.label.clone(),
                Names::Hidden => format!("Folder {}", i + 1),
            },
            tally: f.tally,
        })
        .collect();
    let rest = r.subfolders.get(TOP_FOLDERS..).unwrap_or_default();
    if !rest.is_empty() {
        rows.push(Row {
            label: count(rest.len() as u64, "other subfolder", "other subfolders"),
            tally: rest.iter().fold(Tally::default(), |a, f| Tally {
                files: a.files + f.tally.files,
                bytes: a.bytes + f.tally.bytes,
            }),
        });
    }
    if r.loose.files > 0 {
        rows.push(Row {
            label: "Not in a subfolder".into(),
            tally: r.loose,
        });
    }
    rows
}

fn file_label(f: &FileRow, names: Names, i: usize) -> String {
    match names {
        Names::Shown => f.relative.display().to_string(),
        Names::Hidden => format!("File {}", i + 1),
    }
}

const STYLE: &str = "\
:root{color-scheme:light;font-family:Inter,system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;\
font-size:15px;line-height:1.5;color:#0f1f1d;background:#f6f8f7}\
*{box-sizing:border-box}body{margin:0}main{max-width:860px;margin:0 auto;padding:36px 24px;\
display:grid;gap:18px}h1,h2,p,ul{margin:0}h1{font-size:28px;line-height:36px;letter-spacing:-.015em;\
overflow-wrap:anywhere}h2{font-size:17px;margin-bottom:10px}.muted,footer{color:#52615f;font-size:13px}\
section{background:#fff;border:1px solid #e2e8e7;border-radius:14px;padding:20px 24px}\
.stats{display:grid;grid-template-columns:repeat(4,1fr);gap:12px}.stats div{background:#fff;\
border:1px solid #e2e8e7;border-radius:12px;padding:14px 18px}.stats b{display:block;font-size:22px;\
line-height:30px}.stats span{color:#52615f;font-size:13px}ul{padding-left:20px;display:grid;gap:6px}\
table{width:100%;border-collapse:collapse;font-size:14px}th{text-align:left;font-size:12px;\
font-weight:600;color:#52615f;padding:0 0 6px}td{border-top:1px solid #e2e8e7;padding:8px 0;\
vertical-align:middle}.n{text-align:right;white-space:nowrap;padding-left:16px;\
font-variant-numeric:tabular-nums}.name{overflow-wrap:anywhere;padding-right:16px}\
.bar{width:38%}.bar div{display:flex;align-items:center;gap:8px;padding-right:44px;position:relative}\
.bar i{display:block;height:10px;border-radius:0 4px 4px 0;background:#0f766e;\
-webkit-print-color-adjust:exact;print-color-adjust:exact}.bar span{color:#52615f;font-size:12px;\
margin-right:-44px}a{color:#0f766e}\
@media(max-width:620px){main{padding:20px 12px}section{padding:16px}.stats{grid-template-columns:\
repeat(2,1fr)}.bar{width:26%}.wide{display:none}}\
@media print{:root{background:#fff}main{padding:0;max-width:none}section,.stats div,tr\
{break-inside:avoid}}";

pub fn html(r: &Report, names: Names) -> String {
    let title = escape(&title(r, names));
    let mut s = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\
         <title>{title}</title><style>{STYLE}</style></head><body><main>\
         <header><h1>{title}</h1><p class=\"muted\">Created on {}. Includes everything in its subfolders.</p></header>",
        date(r.created),
    );

    s.push_str("<div class=\"stats\">");
    for (value, label) in [
        (thousands(r.total.files), "Files"),
        (human_bytes(r.total.bytes), "Total size"),
        (thousands(r.folders), "Subfolders"),
        (human_bytes(r.duplicates.extra_bytes), "In identical copies"),
    ] {
        let _ = write!(s, "<div><span>{label}</span><b>{value}</b></div>");
    }
    s.push_str("</div><section><h2>At a glance</h2><ul>");
    for f in findings(r) {
        let _ = write!(s, "<li>{}</li>", escape(&f));
    }
    s.push_str("</ul></section>");

    if r.total.files > 0 {
        s.push_str(&bar_table(
            "What takes up the space",
            "Type",
            r.types.iter().map(|t| (t.label.clone(), &t.tally)),
            r.total.bytes,
        ));
        if !r.subfolders.is_empty() {
            let rows = folder_rows(r, names);
            s.push_str(&bar_table(
                "Largest subfolders",
                "Folder",
                rows.iter().map(|f| (f.label.clone(), &f.tally)),
                r.total.bytes,
            ));
        }
        s.push_str(&bar_table(
            "When files were last changed",
            "Last changed",
            r.ages.iter().map(|a| (a.label.clone(), &a.tally)),
            r.total.bytes,
        ));
    }

    if !r.largest.is_empty() {
        s.push_str(
            "<section><h2>Largest files</h2><table><thead><tr><th>File</th><th>Type</th>\
             <th class=\"n wide\">Last changed</th><th class=\"n\">Size</th></tr></thead><tbody>",
        );
        for (i, f) in r.largest.iter().enumerate() {
            let _ = write!(
                s,
                "<tr><td class=\"name\">{}</td><td>{}</td><td class=\"n wide\">{}</td><td class=\"n\">{}</td></tr>",
                escape(&file_label(f, names, i)),
                escape(f.kind),
                f.modified.map(date).unwrap_or_else(|| "Unknown".into()),
                human_bytes(f.bytes),
            );
        }
        s.push_str("</tbody></table></section>");
    }

    s.push_str("<section><h2>More details</h2><table><tbody>");
    let average = r.total.bytes.checked_div(r.total.files).unwrap_or(0);
    let mut details = vec![
        ("Average file size", human_bytes(average)),
        ("Levels of subfolders", thousands(r.depth as u64)),
        ("Hidden files", thousands(r.hidden_files)),
        ("Empty files", thousands(r.empty_files)),
        ("Empty folders", thousands(r.empty_folders)),
    ];
    if let Some(m) = r.oldest.as_ref().and_then(|o| o.modified) {
        details.insert(1, ("Oldest file last changed", date(m)));
    }
    if r.unreadable > 0 {
        details.push((
            "Items that couldn't be read and aren't counted",
            thousands(r.unreadable),
        ));
    }
    for (label, value) in details {
        let _ = write!(
            s,
            "<tr><td>{}</td><td class=\"n\">{}</td></tr>",
            escape(label),
            escape(&value)
        );
    }
    let _ = writeln!(
        s,
        "</tbody></table></section><footer>Made with <a href=\"{PROJECT_URL}\">TidyAI</a>, a free, \
         open-source app. The analysis ran on the owner's computer and no files were changed.{}\
         </footer></main></body></html>",
        match names {
            Names::Shown => "",
            Names::Hidden => " File and folder names were left out.",
        }
    );
    s
}

#[cfg(test)]
mod tests {
    use super::{
        super::{analyze, tests::Temp},
        *,
    };
    use std::sync::atomic::AtomicBool;

    fn report(name: &str, files: &[(&str, &[u8])]) -> Report {
        let t = Temp::new(name);
        for (path, data) in files {
            t.file(path, data);
        }
        analyze(&t.0, &AtomicBool::new(false), |_| {}).unwrap()
    }

    #[test]
    fn hidden_names_leave_no_name_or_path_in_what_is_shared() {
        let r = report(
            "private",
            &[
                ("secret-project/salary.xlsx", &[1; 5000]),
                ("diary.johnsmith", &[2; 100]),
            ],
        );
        for out in [
            html(&r, Names::Hidden),
            text(&r, Names::Hidden),
            file_name(&r, Names::Hidden),
        ] {
            for leak in [
                "secret-project",
                "salary",
                "xlsx",
                "diary",
                "johnsmith",
                "tidy-report-private",
            ] {
                assert!(!out.contains(leak), "{leak} leaked: {out}");
            }
        }
    }

    #[test]
    fn shown_names_are_relative_to_the_folder() {
        let r = report("shown", &[("sub/a.txt", b"hello")]);
        let out = html(&r, Names::Shown);
        assert!(out.contains("a.txt") && out.contains(">sub<"));
        let parent = std::env::temp_dir().display().to_string();
        assert!(!out.contains(parent.trim_end_matches(['/', '\\'])));
    }

    #[test]
    fn names_cannot_add_markup() {
        let mut r = report("markup", &[("a.txt", b"hello")]);
        r.folder_name = "<script>\"x\"</script>".into();
        r.largest[0].relative = "<img src=x>.txt".into();
        let out = html(&r, Names::Shown);
        assert!(!out.contains("<script") && !out.contains("<img"));
        assert!(!file_name(&r, Names::Shown).contains(['<', '>', '"', '/']));
    }

    #[test]
    fn an_empty_folder_still_gives_a_report() {
        let r = report("empty", &[]);
        assert!(html(&r, Names::Shown).contains("There are no files"));
        assert!(text(&r, Names::Shown).contains("0 files"));
    }

    #[test]
    fn counts_every_subfolder_when_the_list_is_cut() {
        let many: Vec<String> = (0..13).map(|i| format!("d{i}/f")).collect();
        let files: Vec<(&str, &[u8])> = many.iter().map(|p| (p.as_str(), &b"x"[..])).collect();
        let rows = folder_rows(&report("many", &files), Names::Shown);
        assert_eq!(rows.len(), 11);
        assert_eq!(rows[10].label, "3 other subfolders");
        assert_eq!(rows.iter().map(|r| r.tally.files).sum::<u64>(), 13);
    }
}
