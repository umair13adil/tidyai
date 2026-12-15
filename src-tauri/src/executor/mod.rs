//! Applies approved, policy-checked steps to the file system.

use crate::agent::Step;
use std::{fs, io};

/// Apply a single step. Never overwrites an existing file.
pub fn apply(step: &Step) -> io::Result<()> {
    match step {
        Step::CreateFolder { path } => fs::create_dir_all(path),
        Step::Move { from, to } => {
            refuse_if_exists(to)?;
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            // TODO: fall back to copy + remove for moves across drives.
            fs::rename(from, to)
        }
        Step::Rename { path, new_name } => {
            let to = path.with_file_name(new_name);
            refuse_if_exists(&to)?;
            fs::rename(path, to)
        }
    }
}

fn refuse_if_exists(path: &std::path::Path) -> io::Result<()> {
    if path.exists() {
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", path.display()),
        ))
    } else {
        Ok(())
    }
}
