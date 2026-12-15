// SPDX-License-Identifier: Apache-2.0
//! Drydock plans encrypted backups of the user's own documents.
//! The archive password is never accepted on the command line.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use surfos_common::confine::{self, ConfineError};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DrydockError {
    #[error("backup destination is not allowed")]
    Destination,
    #[error("backup source escapes the home directory")]
    Source,
    #[error("archive password is missing from the environment")]
    Password,
}

pub fn default_excludes() -> Vec<String> {
    vec![
        "**/.ssh/**".into(),
        "**/.gnupg/**".into(),
        "**/*.priv".into(),
        "**/keys/**".into(),
        "**/.local/share/surfos/quarantine/**".into(),
    ]
}

pub fn default_sources(home: &Path) -> Vec<PathBuf> {
    ["Documents", "Pictures", "Videos", "Music", "Desktop"]
        .into_iter()
        .map(|name| home.join(name))
        .collect()
}

pub fn accept_destination(home: &Path, dest: &Path) -> Result<PathBuf, DrydockError> {
    if let Ok(path) = confine::confine(home, dest) {
        let backups = home.join("Backups");
        let internal = home.join(".local/share/surfos/drydock");
        if path.starts_with(&backups) || path.starts_with(&internal) {
            return Ok(path);
        }
        return Err(DrydockError::Destination);
    }
    let text = dest.to_string_lossy();
    if text.starts_with("/run/media/") || text.starts_with("/mnt/") {
        if text.contains("..") {
            return Err(DrydockError::Destination);
        }
        return Ok(dest.to_path_buf());
    }
    Err(DrydockError::Destination)
}

pub fn backup_argv(
    bin: &str,
    archive: &Path,
    sources: &[PathBuf],
    excludes: &[String],
) -> Result<Vec<String>, DrydockError> {
    for source in sources {
        if archive.starts_with(source) {
            return Err(DrydockError::Source);
        }
    }
    let mut argv = vec![
        bin.to_string(),
        "backup".into(),
        "--one-file-system".into(),
        archive.display().to_string(),
    ];
    for exclude in excludes {
        if exclude.contains('\n') {
            return Err(DrydockError::Source);
        }
        argv.push("--exclude".into());
        argv.push(exclude.clone());
    }
    for source in sources {
        argv.push(source.display().to_string());
    }
    Ok(argv)
}

pub fn require_password(value: Option<&str>) -> Result<(), DrydockError> {
    match value {
        Some(text) if !text.is_empty() => Ok(()),
        _ => Err(DrydockError::Password),
    }
}

pub fn map_confine(err: ConfineError) -> DrydockError {
    match err {
        ConfineError::Escape | ConfineError::Symlink | ConfineError::Root | ConfineError::Io => {
            DrydockError::Source
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn destination_must_be_a_backup_folder_and_not_inside_a_source() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        fs::create_dir_all(home.join("Backups")).unwrap();
        fs::create_dir_all(home.join("Documents")).unwrap();
        let dest = accept_destination(&home, &home.join("Backups/repo")).unwrap();
        assert!(dest.ends_with("repo"));
        assert!(accept_destination(&home, &home.join("Documents/repo")).is_err());
        assert!(accept_destination(&home, Path::new("/etc/passwd")).is_err());
        let sources = default_sources(&home);
        let argv = backup_argv("restic", &dest, &sources, &default_excludes()).unwrap();
        assert!(argv.iter().any(|arg| arg == "--one-file-system"));
        assert!(argv.iter().any(|arg| arg.contains(".ssh")));
        assert!(backup_argv("restic", &home.join("Documents/repo"), &sources, &[]).is_err());
        assert!(require_password(None).is_err());
        assert!(require_password(Some("correct horse")).is_ok());
    }
}
