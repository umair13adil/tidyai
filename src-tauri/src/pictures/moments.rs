//! Picks photos worth looking back at: this week in earlier years, trips, days with
//! many photos and the best of a year. It only suggests. The window turns a moment
//! into a collage or a video when the user asks for it.

use super::{
    edit::BLURRY,
    faces::{Face, Portrait},
    plan::{PictureFile, Taken},
};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

/// Photos in one moment. More makes a video nobody watches to the end.
const MOST: usize = 12;
const FEWEST: usize = 3;
const MOST_MOMENTS: usize = 24;
/// A pause this long ends a trip or an event.
const PAUSE: Duration = Duration::hours(36);

/// A photo the window can use.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Photo {
    pub path: PathBuf,
    pub name: String,
    /// "YYYY-MM-DD", if the camera or the file name says so.
    pub date: Option<String>,
    pub width: u32,
    pub height: u32,
    pub faces: Vec<Face>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ThisWeek,
    Trip,
    Day,
    Year,
    Years,
    People,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    pub kind: Kind,
    pub title: String,
    pub subtitle: String,
    pub photos: Vec<Photo>,
}

/// A photo with everything needed to choose.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub file: PictureFile,
    pub taken: Option<NaiveDateTime>,
    pub portrait: Portrait,
}

impl Candidate {
    pub fn new(file: PictureFile, taken: &Taken, portrait: Portrait) -> Self {
        let taken = match taken {
            Taken::Known(t) => NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H.%M.%S")
                .or_else(|_| {
                    NaiveDate::parse_from_str(t, "%Y-%m-%d").map(|d| d.and_time(NaiveTime::MIN))
                })
                .ok(),
            // The date of the file is often the day it was copied.
            Taken::File(_) => None,
        };
        Self {
            file,
            taken,
            portrait,
        }
    }

    pub fn photo(&self) -> Photo {
        Photo {
            path: self.file.path.clone(),
            name: self.file.name.clone(),
            date: self.taken.map(|t| t.format("%Y-%m-%d").to_string()),
            width: self.portrait.measure.width,
            height: self.portrait.measure.height,
            faces: self.portrait.faces.clone(),
        }
    }

    fn has_people(&self) -> bool {
        !self.portrait.faces.is_empty()
    }

    /// Higher for sharp photos where people are easy to see.
    fn worth(&self) -> f32 {
        let largest = self.portrait.faces.first().map_or(0.0, |f| f.w * f.h);
        let people = self.portrait.faces.len().min(5) as f32;
        let crisp = (self.portrait.measure.sharpness / 1000.0).min(1.0);
        people * 0.6 + (largest * 12.0).min(1.5) + crisp
    }
}

/// Photos, not screenshots, scans of text or tiny pictures.
pub fn may_be_photo(name: &str) -> bool {
    let lower = name.to_lowercase();
    let kind = lower.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(kind, "jpg" | "jpeg" | "heic" | "heif" | "webp" | "png")
        && !["screenshot", "screen shot", "scan", "receipt"]
            .iter()
            .any(|w| lower.contains(w))
}

fn usable(c: &Candidate) -> bool {
    let m = &c.portrait.measure;
    m.sharpness >= BLURRY && m.width.min(m.height) >= 400
}

/// The best photos of a set in the order they were taken, without near copies.
/// None if there are too few, or hardly any people in them.
fn choose(set: &[&Candidate]) -> Option<Vec<Photo>> {
    let mut best: Vec<&Candidate> = set.to_vec();
    best.sort_by(|a, b| b.worth().total_cmp(&a.worth()));
    let mut picked: Vec<&Candidate> = Vec::new();
    // Not more than a few from one hour, so a burst can't fill the whole moment.
    let hour = |c: &Candidate| c.taken.map(|t| t.and_utc().timestamp() / 3600);
    let crowded = |picked: &[&Candidate], c: &Candidate| {
        hour(c).is_some() && picked.iter().filter(|p| hour(p) == hour(c)).count() >= 4
    };
    for strict in [true, false] {
        for c in &best {
            let near_copy = picked
                .iter()
                .any(|p| p.portrait.measure.similar(&c.portrait.measure));
            if picked.len() < MOST && !near_copy && !(strict && crowded(&picked, c)) {
                picked.push(c);
            }
        }
        if picked.len() >= FEWEST {
            break;
        }
    }
    let people = picked.iter().filter(|c| c.has_people()).count();
    if picked.len() < FEWEST || people < 2 || people * 4 < picked.len() {
        return None;
    }
    picked.sort_by_key(|c| (c.taken, c.file.name.to_lowercase()));
    Some(picked.into_iter().map(Candidate::photo).collect())
}

fn years_ago(n: i32) -> String {
    match n {
        1 => "1 year ago".into(),
        n => format!("{n} years ago"),
    }
}

/// "14 June 2019", "14–17 June 2019", "30 June – 2 July 2019".
fn dates(from: NaiveDate, to: NaiveDate) -> String {
    let day = |d: NaiveDate, f: &str| d.format(f).to_string();
    let end = day(to, "%-d %B %Y");
    if from == to {
        end
    } else if (from.year(), from.month()) == (to.year(), to.month()) {
        format!("{}\u{2013}{end}", from.day())
    } else if from.year() == to.year() {
        format!("{} \u{2013} {end}", day(from, "%-d %B"))
    } else {
        format!("{} \u{2013} {end}", day(from, "%-d %B %Y"))
    }
}

/// The name of the folder most photos are in, if a person chose it.
fn folder_name(set: &[&Candidate]) -> Option<String> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for c in set {
        let last = c.file.folder.rsplit(['/', '\\']).next().unwrap_or_default();
        *count.entry(last).or_default() += 1;
    }
    let (name, n) = count.into_iter().max_by_key(|(_, n)| *n)?;
    let lower = name.to_lowercase();
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    let generic = [
        "dcim",
        "camera",
        "photo",
        "picture",
        "image",
        "apple",
        "whatsapp",
        "download",
        "backup",
        "import",
        "new folder",
        "iphone",
        "android",
        "sent",
    ];
    let months = [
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
    let own = letters >= 3
        && letters * 2 > name.chars().count()
        && !generic.iter().any(|g| lower.contains(g))
        && !months.iter().any(|m| lower.split(' ').any(|w| w == *m));
    (own && n * 10 >= set.len() * 7 && name.chars().count() <= 40).then(|| name.to_string())
}

/// Moments, the most nostalgic first.
pub fn find(all: &[Candidate], today: NaiveDate) -> Vec<Moment> {
    let good: Vec<&Candidate> = all.iter().filter(|c| usable(c)).collect();
    let mut dated: Vec<(NaiveDateTime, &Candidate)> = good
        .iter()
        .filter_map(|c| Some((c.taken?, *c)))
        .filter(|(t, _)| t.date() <= today)
        .collect();
    dated.sort_by_key(|(t, _)| *t);
    let mut out: Vec<(i64, Moment)> = Vec::new();

    // This week in earlier years.
    let mut weeks: BTreeMap<i32, Vec<&Candidate>> = BTreeMap::new();
    for (t, c) in &dated {
        let near = (-1..=1).find_map(|shift| {
            // Around New Year the day can belong to the year next to it.
            let day = same_day(today, t.year() + shift);
            ((t.date() - day).num_days().abs() <= 3).then_some(today.year() - day.year())
        });
        if let Some(ago) = near.filter(|a| *a > 0) {
            weeks.entry(ago).or_default().push(c);
        }
    }
    for (ago, set) in weeks {
        if let Some(photos) = choose(&set) {
            let (from, to) = span(&set);
            out.push((
                1000 + i64::from(ago),
                Moment {
                    kind: Kind::ThisWeek,
                    title: format!("{} this week", years_ago(ago)),
                    subtitle: dates(from, to),
                    photos,
                },
            ));
        }
    }

    // Trips and days with many photos.
    let mut start = 0;
    for i in 1..=dated.len() {
        if i < dated.len() && dated[i].0 - dated[i - 1].0 <= PAUSE {
            continue;
        }
        let set: Vec<&Candidate> = dated[start..i].iter().map(|(_, c)| *c).collect();
        start = i;
        if set.len() < 5 {
            continue;
        }
        let (from, to) = span(&set);
        let days = (to - from).num_days() + 1;
        // Someone who takes photos every day never pauses. That isn't one event.
        if days > 21 {
            continue;
        }
        let Some(photos) = choose(&set) else { continue };
        let named = folder_name(&set);
        let title = named.clone().unwrap_or_else(|| match days {
            1 => format!("A day in {}", from.format("%B %Y")),
            n => format!("{n} days in {}", from.format("%B %Y")),
        });
        let age = i64::from(today.year() - to.year()).clamp(0, 20);
        out.push((
            400 + age * 15 + set.len().min(60) as i64 + if named.is_some() { 60 } else { 0 },
            Moment {
                kind: if days > 1 { Kind::Trip } else { Kind::Day },
                title,
                subtitle: dates(from, to),
                photos,
            },
        ));
    }

    // The best of each earlier year, and one photo from each year.
    let mut years: BTreeMap<i32, Vec<&Candidate>> = BTreeMap::new();
    for (t, c) in &dated {
        years.entry(t.year()).or_default().push(c);
    }
    let mut each: Vec<Photo> = Vec::new();
    for (year, set) in &years {
        let people = set.iter().copied().filter(|c| c.has_people());
        if let Some(best) = people.max_by(|a, b| a.worth().total_cmp(&b.worth())) {
            each.push(best.photo());
        }
        if *year == today.year() && today.month() < 12 || set.len() < 10 {
            continue;
        }
        if let Some(photos) = choose(set) {
            out.push((
                380 + i64::from(today.year() - year).min(20) * 5,
                Moment {
                    kind: Kind::Year,
                    title: format!("The best of {year}"),
                    subtitle: format!("Chosen from {} photos", set.len()),
                    photos,
                },
            ));
        }
    }
    if each.len() >= 4 {
        let (first, last) = (years.keys().next(), years.keys().last());
        if let (Some(first), Some(last)) = (first, last) {
            let n = each.len().min(MOST);
            // Spread over all years when there are more than fit.
            let photos = (0..n).map(|i| each[i * (each.len() - 1) / (n - 1)].clone());
            out.push((
                700,
                Moment {
                    kind: Kind::Years,
                    title: "Through the years".into(),
                    subtitle: format!("{first} to {last}"),
                    photos: photos.collect(),
                },
            ));
        }
    }

    // Always something to start from, also when no photo has a date.
    let people: Vec<&Candidate> = good.iter().copied().filter(|c| c.has_people()).collect();
    if let Some(photos) = choose(&people) {
        out.push((
            300,
            Moment {
                kind: Kind::People,
                title: "Favorite faces".into(),
                subtitle: "Clear photos of people in this folder".into(),
                photos,
            },
        ));
    }

    out.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let mut moments: Vec<Moment> = Vec::new();
    for (_, m) in out {
        // The best of a year can be the same photos as a trip in that year.
        let same = |k: &Moment| {
            let shared = m.photos.iter().filter(|p| k.photos.contains(p)).count();
            shared * 10 >= m.photos.len() * 8
        };
        if moments.len() < MOST_MOMENTS && !moments.iter().any(same) {
            moments.push(m);
        }
    }
    moments
}

fn same_day(today: NaiveDate, year: i32) -> NaiveDate {
    // 29 February has no match in most years.
    today
        .with_year(year)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(year, 2, 28).unwrap_or(today))
}

fn span(set: &[&Candidate]) -> (NaiveDate, NaiveDate) {
    let days = || set.iter().filter_map(|c| c.taken).map(|t| t.date());
    let first = days().min().unwrap_or_default();
    (first, days().max().unwrap_or(first))
}

#[cfg(test)]
mod tests {
    use super::super::edit::Measure;
    use super::*;
    use std::time::SystemTime;

    fn photo(n: u64, folder: &str, taken: Option<&str>, faces: usize) -> Candidate {
        let file = PictureFile {
            path: format!("/p/{folder}/{n}.jpg").into(),
            name: format!("{n}.jpg"),
            folder: folder.into(),
            size_bytes: 1,
            modified: SystemTime::UNIX_EPOCH,
        };
        let face = Face {
            x: 0.4,
            y: 0.3,
            w: 0.1,
            h: 0.15,
        };
        // Patterns that are far apart, so no two photos look alike.
        let mix = |k: u64| (n + 1).wrapping_mul(k).rotate_left(17) ^ (n + 7).wrapping_mul(!k);
        let measure = Measure {
            print: [mix(0x9E37_79B9_7F4A_7C15), mix(0xD1B5_4A32_D192_ED03)],
            width: 4000,
            height: 3000,
            sharpness: 700.0,
        };
        let taken = match taken {
            Some(t) => Taken::Known(t.into()),
            None => Taken::File("2026-12-23 10.00.00".into()),
        };
        Candidate::new(
            file,
            &taken,
            Portrait {
                faces: vec![face; faces],
                measure,
            },
        )
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()
    }

    #[test]
    fn finds_this_week_trips_and_years() {
        let mut all = Vec::new();
        for i in 0..4 {
            all.push(photo(i, "", Some(&format!("2019-12-2{i} 1{i}.00.00")), 1));
        }
        for i in 0..8 {
            let day = 14 + i / 3;
            let t = format!("2021-06-{day} 1{i}.00.00");
            all.push(photo(10 + i, "Trip to Rome", Some(&t), (i % 2) as usize));
        }
        for (i, y) in [2015, 2017, 2023].iter().enumerate() {
            let t = format!("{y}-03-01 10.00.00");
            all.push(photo(30 + i as u64, "", Some(&t), 2));
        }
        let m = find(&all, today());
        let names: Vec<_> = m.iter().map(|m| (m.kind, m.title.as_str())).collect();
        assert_eq!(names[0], (Kind::ThisWeek, "7 years ago this week"));
        assert_eq!(m[0].subtitle, "20\u{2013}23 December 2019");
        assert!(
            names.contains(&(Kind::Years, "Through the years")),
            "{names:?}"
        );
        let trip = m.iter().find(|m| m.kind == Kind::Trip).unwrap();
        assert_eq!(trip.title, "Trip to Rome");
        assert_eq!(trip.subtitle, "14\u{2013}16 June 2021");
        assert!(trip.photos.is_sorted_by_key(|p| p.date.clone()));
    }

    #[test]
    fn needs_people_and_ignores_the_date_of_the_file() {
        let nobody: Vec<_> = (0..9)
            .map(|i| photo(i, "", Some("2019-12-23 10.00.00"), 0))
            .collect();
        assert_eq!(find(&nobody, today()), []);
        let undated: Vec<_> = (0..5).map(|i| photo(i, "", None, 1)).collect();
        let m = find(&undated, today());
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].kind, m[0].photos.len()), (Kind::People, 5));
        assert_eq!(m[0].photos[0].date, None);
        assert_eq!(find(&undated[..2], today()), []);
    }

    #[test]
    fn leaves_out_near_copies_and_blurry_photos() {
        let mut all: Vec<_> = (0..4).map(|i| photo(i, "", None, 1)).collect();
        let mut copy = photo(9, "", None, 1);
        copy.portrait.measure.print = all[0].portrait.measure.print;
        all.push(copy);
        all[3].portrait.measure.sharpness = 10.0;
        let m = find(&all, today());
        assert_eq!(m[0].photos.len(), 3);
    }

    #[test]
    fn knows_folders_people_named() {
        let set = |folder: &str| {
            let all: Vec<_> = (0..4).map(|i| photo(i, folder, None, 1)).collect();
            folder_name(&all.iter().collect::<Vec<_>>())
        };
        assert_eq!(
            set("2019/Sara's wedding").as_deref(),
            Some("Sara's wedding")
        );
        for f in [
            "",
            "DCIM/100APPLE",
            "2019-06",
            "WhatsApp Images",
            "June 2019",
        ] {
            assert_eq!(set(f), None, "{f}");
        }
    }

    #[test]
    fn works_around_new_year_and_leap_days() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let all: Vec<_> = (0..4)
            .map(|i| photo(i, "", Some(&format!("2019-12-30 1{i}.00.00")), 1))
            .collect();
        assert_eq!(
            find(&all, day(2026, 1, 1))[0].title,
            "6 years ago this week"
        );
        assert_eq!(same_day(day(2024, 2, 29), 2023), day(2023, 2, 28));
        assert_eq!(
            dates(day(2020, 6, 30), day(2020, 7, 2)),
            "30 June \u{2013} 2 July 2020"
        );
    }
}
