// SPDX-License-Identifier: Apache-2.0
//! Jot reads and writes plain text inside the user's home directory.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use surfos_common::confine::{self, ConfineError};
use thiserror::Error;

const MAX_BYTES: usize = 2_000_000;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum JotError {
    #[error("path is outside the editor root")]
    Path,
    #[error("document is too large")]
    Size,
    #[error("document is not valid text")]
    Encoding,
    #[error("could not read or write the document")]
    Io,
}

pub fn read_text(root: &Path, relative: &Path) -> Result<String, JotError> {
    let path = confine::confine(root, relative).map_err(map_err)?;
    let bytes = fs::read(&path).map_err(|_| JotError::Io)?;
    if bytes.len() > MAX_BYTES {
        return Err(JotError::Size);
    }
    String::from_utf8(bytes).map_err(|_| JotError::Encoding)
}

pub fn write_text(root: &Path, relative: &Path, text: &str) -> Result<PathBuf, JotError> {
    if text.len() > MAX_BYTES {
        return Err(JotError::Size);
    }
    let path = confine::confine(root, relative).map_err(map_err)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| JotError::Io)?;
    }
    fs::write(&path, text).map_err(|_| JotError::Io)?;
    Ok(path)
}

fn map_err(err: ConfineError) -> JotError {
    match err {
        ConfineError::Io => JotError::Io,
        ConfineError::Escape | ConfineError::Symlink | ConfineError::Root => JotError::Path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_inside_home_and_rejects_escape() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        fs::create_dir(&home).unwrap();
        write_text(&home, Path::new("Documents/note.txt"), "hello").unwrap();
        assert_eq!(
            read_text(&home, Path::new("Documents/note.txt")).unwrap(),
            "hello"
        );
        assert!(write_text(&home, Path::new("../outside.txt"), "no").is_err());
        assert!(write_text(&home, Path::new("big.txt"), &"x".repeat(MAX_BYTES + 1)).is_err());
    }
}
