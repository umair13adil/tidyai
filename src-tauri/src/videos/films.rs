//! The list of films that ships with TidyAI, made from Wikidata by
//! `scripts/film-list.py`. Looking a film up happens on this computer, so no film
//! name goes online.
//!
//! One film per line, gzipped: title, year and genres, with tabs between. Genres are
//! a number with one bit for each entry of [`GENRES`].

use super::kinds::Film;
use flate2::read::GzDecoder;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
};

const LIST: &[u8] = include_bytes!("films.tsv.gz");

/// In the order of the bits in the list. A film goes to the folder of the first
/// genre it has, so the ones that say most about a film come first.
/// Musical is late because most Indian films have it.
pub const GENRES: [&str; 17] = [
    "Animation",
    "Documentary",
    "Horror",
    "Science fiction",
    "Western",
    "War",
    "Fantasy",
    "Mystery",
    "Crime",
    "Thriller",
    "Action",
    "Adventure",
    "Comedy",
    "Romance",
    "Family",
    "Musical",
    "Drama",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub year: i32,
    genres: u32,
}

impl Entry {
    pub fn genres(&self) -> Vec<&'static str> {
        (0..GENRES.len())
            .filter(|i| self.genres & (1 << i) != 0)
            .map(|i| GENRES[i])
            .collect()
    }
}

/// A title without capitals, accents, punctuation and a leading "the", so small
/// differences in writing don't matter.
fn key(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for c in title.chars().flat_map(char::to_lowercase) {
        match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'è'..='ë' | 'ē' | 'ę' | 'ě' => out.push('e'),
            'ì'..='ï' | 'ī' => out.push('i'),
            'ñ' | 'ń' => out.push('n'),
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => out.push('o'),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => out.push('u'),
            'š' | 'ś' => out.push('s'),
            'ž' | 'ź' | 'ż' => out.push('z'),
            '&' => out.push_str("and"),
            // Spelled one after the other, "Spider-Man" is "Spider Man".
            c if c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    let the = title
        .get(..4)
        .is_some_and(|s| s.eq_ignore_ascii_case("the "));
    if the { out.split_off(3) } else { out }
}

/// Finds each film in the list. The list is read once per call and not kept,
/// because it takes much more memory than it is worth between folders.
pub fn look_up(films: &[Film]) -> Vec<Option<Entry>> {
    search(LIST, films)
}

fn search(list: &[u8], films: &[Film]) -> Vec<Option<Entry>> {
    let keys: Vec<String> = films.iter().map(|f| key(&f.title)).collect();
    let mut found: HashMap<&str, Vec<Entry>> = keys
        .iter()
        .filter(|k| !k.is_empty())
        .map(|k| (k.as_str(), Vec::new()))
        .collect();
    if found.is_empty() {
        return vec![None; films.len()];
    }
    for line in BufReader::new(GzDecoder::new(list))
        .lines()
        .map_while(Result::ok)
    {
        let mut parts = line.split('\t');
        let (Some(title), Some(year), Some(genres)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if let Some(same) = found.get_mut(key(title).as_str())
            && let (Ok(year), Ok(genres)) = (year.parse(), genres.parse())
        {
            same.push(Entry {
                title: title.into(),
                year,
                genres,
            });
        }
    }
    films
        .iter()
        .zip(&keys)
        .map(|(f, k)| pick(f.year, found.get(k.as_str())?))
        .collect()
}

fn pick(year: Option<i32>, same: &[Entry]) -> Option<Entry> {
    match year {
        // Release years differ by one between countries.
        Some(y) => same
            .iter()
            .filter(|e| (e.year - y).abs() <= 1)
            .min_by_key(|e| (e.year - y).abs())
            .cloned(),
        // Films often share a title. Without a year, only a title that is the only
        // one of its kind is safe.
        None => match same {
            [one] => Some(one.clone()),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    fn film(title: &str, year: Option<i32>) -> Film {
        Film {
            title: title.into(),
            year,
        }
    }

    #[test]
    fn finds_films_by_title_and_year() {
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(
            "The Long Night\t2021\t4\nThe Long Night\t1947\t65536\nAmélie & Co\t2001\t12288\n"
                .as_bytes(),
        )
        .unwrap();
        let list = gz.finish().unwrap();
        let got = search(
            &list,
            &[
                film("Long Night", Some(2022)),
                film("the long night", Some(1947)),
                film("The Long Night", None),
                film("The Long Night", Some(1990)),
                film("Amelie and Co", None),
                film("", None),
            ],
        );
        let years: Vec<_> = got.iter().map(|e| e.as_ref().map(|e| e.year)).collect();
        assert_eq!(
            years,
            [Some(2021), Some(1947), None, None, Some(2001), None]
        );
        assert_eq!(got[0].as_ref().unwrap().genres(), ["Horror"]);
        assert_eq!(got[4].as_ref().unwrap().genres(), ["Comedy", "Romance"]);
    }

    #[test]
    fn the_list_in_the_app_can_be_read() {
        let lines = BufReader::new(GzDecoder::new(LIST)).lines();
        for line in lines {
            let line = line.unwrap();
            let parts: Vec<&str> = line.split('\t').collect();
            assert_eq!(parts.len(), 3, "{line}");
            assert!(
                (1870..2100).contains(&parts[1].parse::<i32>().unwrap()),
                "{line}"
            );
            assert!(
                parts[2].parse::<u32>().unwrap() < 1 << GENRES.len(),
                "{line}"
            );
        }
    }
}
