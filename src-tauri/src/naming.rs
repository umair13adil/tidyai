//! Names for documents, built from facts the AI model finds in their text.
//!
//! The model only fills in a form. Every fact has to be in the document's own text
//! before it is used, so a made-up date or company never ends up in a file name.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the model says about a document. Empty means it couldn't tell.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Form {
    pub kind: String,
    pub date: String,
    pub from: String,
    pub subject: String,
}

/// The parts of the form that are confirmed by the text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub date: Option<NaiveDate>,
    pub from: Option<String>,
    pub subject: String,
}

pub const KINDS: &[&str] = &[
    "invoice",
    "receipt",
    "bill",
    "bank statement",
    "payslip",
    "tax form",
    "contract",
    "letter",
    "report",
    "certificate",
    "ticket",
    "quote",
    "order",
    "insurance policy",
    "medical record",
    "resume",
    "manual",
    "article",
    "form",
    "other",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatePlace {
    First,
    Last,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Separator {
    Space,
    Dash,
    Underscore,
}

/// How the user likes file names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    pub date: DatePlace,
    pub separator: Separator,
    pub lowercase: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            date: DatePlace::First,
            separator: Separator::Space,
            lowercase: false,
        }
    }
}

impl Style {
    /// Follows the names already in the folder, until the user picks a style.
    pub fn like<'a>(names: impl Iterator<Item = &'a str>) -> Self {
        let (mut space, mut dash, mut underscore, mut lower, mut total) = (0, 0, 0, 0, 0);
        for name in names.filter(|n| !unclear(n)) {
            let stem = stem(name);
            total += 1;
            lower += usize::from(!stem.chars().any(char::is_uppercase));
            if stem.contains(' ') {
                space += 1;
            } else if stem.contains('_') {
                underscore += 1;
            } else if stem.contains('-') {
                dash += 1;
            }
        }
        let mut style = Self::default();
        // A few files say little about what someone prefers.
        if total >= 4 {
            style.lowercase = lower * 4 >= total * 3;
            style.separator = if underscore > space && underscore >= dash {
                Separator::Underscore
            } else if dash > space {
                Separator::Dash
            } else {
                Separator::Space
            };
        }
        style
    }
}

fn stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Names such as "scan0012.pdf" or "download (3).pdf" that say nothing about the
/// content.
pub fn unclear(name: &str) -> bool {
    const GENERIC: &[&str] = &[
        "scan",
        "scanned",
        "document",
        "documents",
        "doc",
        "untitled",
        "download",
        "file",
        "image",
        "img",
        "photo",
        "copy",
        "new",
        "final",
        "page",
        "print",
        "output",
        "attachment",
        "export",
        "pdf",
        "unnamed",
        "temp",
        "test",
        "receipt",
        "invoice",
        "bill",
        "letter",
        "whatsapp",
        "adobe",
        "camscanner",
        // What cameras, phones and drones call their pictures and videos.
        "dsc",
        "dscn",
        "dscf",
        "dsci",
        "cimg",
        "pict",
        "pxl",
        "vid",
        "mov",
        "mvi",
        "dji",
        "gopr",
    ];
    let stem = stem(name).to_lowercase();
    let hex = stem.chars().filter(|c| c.is_ascii_hexdigit()).count();
    let digits = stem.chars().filter(char::is_ascii_digit).count();
    if hex >= 12 && digits >= 3 && stem.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return true;
    }
    !stem
        .split(|c: char| !c.is_alphabetic())
        .any(|w| w.chars().count() >= 3 && !GENERIC.contains(&w))
}

/// Keeps what the text confirms. None if that isn't enough for a useful name.
pub fn verify(form: &Form, text: &str) -> Option<Facts> {
    let haystack = words(text);
    let date = NaiveDate::parse_from_str(form.date.trim(), "%Y-%m-%d")
        .ok()
        .filter(|d| dates_in(text).contains(d));
    let from = Some(form.from.trim())
        .filter(|f| (2..=50).contains(&f.chars().count()) && has_phrase(&haystack, f))
        .map(|f| tidy_case(&clean(f)))
        .filter(|f| !f.is_empty());
    let kind = Some(form.kind.trim())
        .filter(|k| *k != "other" && KINDS.contains(k))
        .map(capital);
    let subject = Some(form.subject.trim())
        .filter(|s| (3..=60).contains(&s.chars().count()) && has_words(&haystack, s))
        .map(|s| tidy_case(&clean(s)))
        .filter(|s| !s.is_empty())
        // "Acme" as the subject of a file from Acme adds nothing.
        .filter(|s| from.as_ref().is_none_or(|f| !f.eq_ignore_ascii_case(s)));
    let subject = subject.or(kind)?;
    Some(Facts {
        date,
        from,
        subject,
    })
}

/// The new name, without a check for other files with that name.
pub fn file_name(facts: &Facts, style: Style, extension: &str) -> String {
    let mut parts = Vec::new();
    let subject = facts.subject.to_lowercase();
    if let Some(from) = &facts.from
        && !subject.contains(&from.to_lowercase())
    {
        parts.push(from.clone());
    }
    parts.push(facts.subject.clone());
    let mut name = parts.join(" ");
    if style.lowercase {
        name = name.to_lowercase();
    }
    let separator = match style.separator {
        Separator::Space => " ",
        Separator::Dash => "-",
        Separator::Underscore => "_",
    };
    // Windows allows 255 characters, but long names are hard to read.
    let mut name = name.split_whitespace().fold(String::new(), |mut out, w| {
        if out.chars().count() + w.chars().count() < 80 {
            if !out.is_empty() {
                out.push_str(separator);
            }
            out.push_str(w);
        }
        out
    });
    if let Some(d) = facts.date {
        let d = d.format("%Y-%m-%d");
        name = match style.date {
            DatePlace::First => format!("{d}{separator}{name}"),
            DatePlace::Last => format!("{name}{separator}{d}"),
            DatePlace::None => name,
        };
    }
    if extension.is_empty() {
        name
    } else {
        format!("{name}.{extension}")
    }
}

/// Removes what Windows doesn't allow in names, and stray marks at the ends.
fn clean(s: &str) -> String {
    let s: String = s
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != ')' && c != '(')
        .to_string()
}

/// "ACME TRADING LTD" becomes "Acme Trading Ltd". Mixed case is left alone, and so
/// are short words such as "IBM" and codes such as "INV-204".
fn tidy_case(s: &str) -> String {
    if s.chars().any(char::is_lowercase) || s.chars().count() <= 4 {
        return s.to_string();
    }
    s.split(' ')
        .map(|w| {
            if w.chars().count() <= 2 || w.chars().any(|c| c.is_ascii_digit()) {
                w.to_string()
            } else {
                capital(&w.to_lowercase())
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The words of `phrase` are in the text, next to each other.
fn has_phrase(text: &[String], phrase: &str) -> bool {
    let p = words(phrase);
    !p.is_empty() && text.windows(p.len()).any(|w| w == p.as_slice())
}

/// Every word of `phrase` is somewhere in the text, except small linking words.
fn has_words(text: &[String], phrase: &str) -> bool {
    const LINKS: &[&str] = &[
        "a", "an", "and", "for", "from", "in", "of", "the", "to", "with",
    ];
    let p = words(phrase);
    !p.is_empty()
        && p.iter()
            .all(|w| LINKS.contains(&w.as_str()) || text.contains(w))
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Every date written in the text. "03/04/2026" counts as both 3 April and 4 March.
fn dates_in(text: &str) -> Vec<NaiveDate> {
    let tokens = words(text);
    let number = |s: &str| -> Option<u32> {
        let digits = ["st", "nd", "rd", "th"]
            .iter()
            .find_map(|e| s.strip_suffix(e))
            .unwrap_or(s);
        digits.parse().ok()
    };
    let month = |s: &str| -> Option<u32> {
        let i = MONTHS
            .iter()
            .position(|m| *m == s || (s.len() >= 3 && s.len() <= 4 && m.starts_with(s)))?;
        Some(i as u32 + 1)
    };
    let year = |s: &str| -> Option<i32> {
        let y: i32 = s.parse().ok()?;
        match s.len() {
            4 if (1900..2100).contains(&y) => Some(y),
            2 => Some(2000 + y),
            _ => None,
        }
    };
    let mut out = Vec::new();
    let mut add = |y: Option<i32>, m: Option<u32>, d: Option<u32>| {
        if let (Some(y), Some(m), Some(d)) = (y, m, d) {
            out.extend(NaiveDate::from_ymd_opt(y, m, d));
        }
    };
    for t in tokens.windows(3) {
        let [a, b, c] = [t[0].as_str(), t[1].as_str(), t[2].as_str()];
        if a.len() == 4 {
            add(year(a), number(b).or_else(|| month(b)), number(c));
        }
        add(year(c), number(b).or_else(|| month(b)), number(a));
        add(year(c), number(a).or_else(|| month(a)), number(b));
    }
    // "14Mar2026" and "20260314" have no separators.
    for t in &tokens {
        if t.len() == 8 && t.chars().all(|c| c.is_ascii_digit()) {
            add(year(&t[..4]), number(&t[4..6]), number(&t[6..]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn finds_dates_in_common_formats() {
        for text in [
            "Date: 2026-03-14",
            "14/03/2026",
            "03/14/2026",
            "14.03.26",
            "Issued on 14 March 2026.",
            "March 14, 2026",
            "14th Mar 2026",
            "14-MAR-2026",
            "ref 20260314",
        ] {
            assert!(dates_in(text).contains(&date(2026, 3, 14)), "{text}");
        }
        assert!(dates_in("Call 555 0199 today, room 12, 31 February 2026").is_empty());
    }

    #[test]
    fn drops_facts_that_are_not_in_the_text() {
        let text = "ACME TRADING LTD\nInvoice INV-204\nDate: 14 March 2026\nTotal 120.00";
        let form = |date: &str, from: &str, subject: &str| Form {
            kind: "invoice".into(),
            date: date.into(),
            from: from.into(),
            subject: subject.into(),
        };
        let good = verify(
            &form("2026-03-14", "Acme Trading Ltd", "Invoice INV-204"),
            text,
        );
        let good = good.unwrap();
        assert_eq!(
            file_name(&good, Style::default(), "pdf"),
            "2026-03-14 Acme Trading Ltd Invoice INV-204.pdf"
        );
        // A made-up date, company and subject leave only the kind.
        let bad = verify(&form("2025-01-01", "Globex", "Payment for Bob"), text).unwrap();
        assert_eq!(bad.date, None);
        assert_eq!(bad.from, None);
        assert_eq!(bad.subject, "Invoice");
        assert_eq!(verify(&Form::default(), text), None);
    }

    #[test]
    fn follows_the_style() {
        let facts = Facts {
            date: Some(date(2026, 3, 14)),
            from: Some("Acme".into()),
            subject: "Lease agreement".into(),
        };
        let name = |date, separator, lowercase| {
            let style = Style {
                date,
                separator,
                lowercase,
            };
            file_name(&facts, style, "pdf")
        };
        assert_eq!(
            name(DatePlace::Last, Separator::Underscore, true),
            "acme_lease_agreement_2026-03-14.pdf"
        );
        assert_eq!(
            name(DatePlace::None, Separator::Dash, false),
            "Acme-Lease-agreement.pdf"
        );
    }

    #[test]
    fn learns_the_style_of_a_folder() {
        let names = [
            "rent_march.pdf",
            "car_insurance.pdf",
            "tax_return.pdf",
            "gas_bill_april.pdf",
            "scan001.pdf",
        ];
        let s = Style::like(names.into_iter());
        assert_eq!(s.separator, Separator::Underscore);
        assert!(s.lowercase);
        assert_eq!(Style::like(["a_b.pdf"].into_iter()), Style::default());
    }

    #[test]
    fn knows_unclear_names() {
        for n in [
            "scan0012.pdf",
            "Document (3).pdf",
            "20260314_101112.pdf",
            "8f14e45f-ceea-467f-a0e6-1b2c3d4e5f60.pdf",
            "IMG_2041.pdf",
            "DSC_0042.jpg",
            "DSCN0010.jpg",
            "PXL_20260504_102030123.jpg",
            "VID_20260504_102030.mp4",
            "download.pdf",
        ] {
            assert!(unclear(n), "{n}");
        }
        for n in [
            "Lease agreement.pdf",
            "acme-invoice-204.pdf",
            "Rechnung Mai.pdf",
        ] {
            assert!(!unclear(n), "{n}");
        }
    }

    #[test]
    fn cleans_text_for_file_names() {
        assert_eq!(clean(" A/B: \"Test\"? "), "A B Test");
        assert_eq!(tidy_case("ACME TRADING LTD"), "Acme Trading Ltd");
        assert_eq!(tidy_case("INVOICE INV-204"), "Invoice INV-204");
        assert_eq!(tidy_case("IBM"), "IBM");
    }
}
