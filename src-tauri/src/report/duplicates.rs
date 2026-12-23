//! Finds files with identical contents. Sizes are compared first, then the first
//! 64 KB, and only files that still match are read in full.

use super::{Candidate, cancelled};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

/// Smaller files are ignored: there are many, and they take almost no space.
pub const MIN_BYTES: u64 = 4096;
/// Stop comparing after reading this much, so a slow disk doesn't hold up the report.
pub const READ_BUDGET: u64 = 20_000_000_000;
const HEAD_BYTES: u64 = 65_536;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Duplicates {
    /// Groups of identical files.
    pub sets: u64,
    /// Copies beyond the first one in each group.
    pub extra_files: u64,
    /// Space those extra copies use.
    pub extra_bytes: u64,
    /// Files left out because of the read budget.
    pub unchecked: u64,
}

/// Counts identical files. `on_read` gets the total number of bytes read so far.
pub(super) fn find(
    files: Vec<Candidate>,
    budget: u64,
    cancel: &AtomicBool,
    on_read: impl FnMut(u64),
) -> io::Result<Duplicates> {
    let (sets, unchecked) = find_sets(files, budget, cancel, on_read)?;
    let mut out = Duplicates {
        unchecked,
        ..Duplicates::default()
    };
    for set in sets {
        let extra = set.len() as u64 - 1;
        out.sets += 1;
        out.extra_files += extra;
        out.extra_bytes += set[0].size * extra;
    }
    Ok(out)
}

/// Groups of files with identical contents, and how many files the budget left out.
pub(crate) fn find_sets(
    files: Vec<Candidate>,
    budget: u64,
    cancel: &AtomicBool,
    mut on_read: impl FnMut(u64),
) -> io::Result<(Vec<Vec<Candidate>>, u64)> {
    let mut by_size: HashMap<u64, Vec<Candidate>> = HashMap::new();
    for f in files {
        by_size.entry(f.size).or_default().push(f);
    }
    let mut groups: Vec<(u64, Vec<Candidate>)> =
        by_size.into_iter().filter(|(_, g)| g.len() > 1).collect();
    // Largest first, so the budget goes to the copies that waste the most.
    groups.sort_by_key(|(size, _)| std::cmp::Reverse(*size));

    let mut sets = Vec::new();
    let mut unchecked = 0;
    let mut read = 0;
    for (size, group) in groups {
        let mut by_head: HashMap<[u8; 32], Vec<Candidate>> = HashMap::new();
        for f in group {
            if read >= budget {
                unchecked += 1;
                continue;
            }
            // A file that can't be read is not reported as a duplicate.
            if let Some(h) = hash(&f.path, HEAD_BYTES, cancel, &mut read, &mut on_read)? {
                by_head.entry(h).or_default().push(f);
            }
        }
        for same_head in by_head.into_values().filter(|g| g.len() > 1) {
            let mut copies: HashMap<[u8; 32], Vec<Candidate>> = HashMap::new();
            if size <= HEAD_BYTES {
                sets.push(same_head);
            } else if read.saturating_add(size.saturating_mul(same_head.len() as u64)) > budget {
                unchecked += same_head.len() as u64;
            } else {
                for f in same_head {
                    if let Some(h) = hash(&f.path, u64::MAX, cancel, &mut read, &mut on_read)? {
                        copies.entry(h).or_default().push(f);
                    }
                }
            }
            sets.extend(copies.into_values().filter(|c| c.len() > 1));
        }
    }
    Ok((sets, unchecked))
}

fn hash(
    path: &Path,
    limit: u64,
    cancel: &AtomicBool,
    read: &mut u64,
    on_read: &mut impl FnMut(u64),
) -> io::Result<Option<[u8; 32]>> {
    let Ok(file) = File::open(path) else {
        return Ok(None);
    };
    let mut file = file.take(limit);
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 65_536];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        match file.read(&mut buf) {
            Ok(0) => return Ok(Some(hasher.finalize().into())),
            Ok(n) => {
                hasher.update(&buf[..n]);
                *read += n as u64;
                on_read(*read);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::Temp, *};

    fn candidates(t: &Temp, names: &[&str]) -> Vec<Candidate> {
        names
            .iter()
            .map(|n| {
                let path = t.0.join(n);
                let size = path.metadata().unwrap().len();
                Candidate { path, size }
            })
            .collect()
    }

    #[test]
    fn finds_exact_copies_only() {
        let t = Temp::new("dupes");
        let big = vec![1; 100_000];
        let mut late_change = big.clone();
        *late_change.last_mut().unwrap() = 2;
        t.file("a", &big);
        t.file("b", &big);
        t.file("c", &big);
        t.file("same-start", &late_change);
        t.file("small-1", &[5; 5000]);
        t.file("small-2", &[5; 5000]);
        t.file("small-3", &[6; 5000]);
        let files = candidates(
            &t,
            &["a", "b", "c", "same-start", "small-1", "small-2", "small-3"],
        );
        let d = find(files, u64::MAX, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(
            d,
            Duplicates {
                sets: 2,
                extra_files: 3,
                extra_bytes: 205_000,
                unchecked: 0
            }
        );
    }

    #[test]
    fn says_what_the_budget_left_out() {
        let t = Temp::new("budget");
        t.file("a", &[1; 100_000]);
        t.file("b", &[1; 100_000]);
        let files = candidates(&t, &["a", "b"]);
        let d = find(files, 150_000, &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!((d.sets, d.unchecked), (0, 2));
    }
}
