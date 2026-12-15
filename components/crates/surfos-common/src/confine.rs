// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Component, Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfineError {
    #[error("confine root is missing or too broad")]
    Root,
    #[error("path escapes the confine root")]
    Escape,
    #[error("symlinks are not followed")]
    Symlink,
    #[error("io error while confining a path")]
    Io,
}

fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolve `candidate` so the result stays inside `root`.
///
/// Absolute candidates are allowed only when they already live under `root`.
/// Symlinks are rejected rather than followed, including a final symlink whose
/// target would leave the root.
pub fn confine(root: &Path, candidate: &Path) -> Result<PathBuf, ConfineError> {
    let root_canon = root.canonicalize().map_err(|_| ConfineError::Root)?;
    if root_canon.parent().is_none() {
        return Err(ConfineError::Root);
    }
    let root_lex = lexical(root);
    let candidate_abs = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    };
    let candidate_lex = lexical(&candidate_abs);
    let remainder = if let Ok(rel) = candidate_lex.strip_prefix(&root_lex) {
        rel.to_path_buf()
    } else if let Ok(rel) = candidate_lex.strip_prefix(&root_canon) {
        rel.to_path_buf()
    } else {
        return Err(ConfineError::Escape);
    };
    let mut current = root_canon.clone();
    let mut pending = PathBuf::new();
    for component in remainder.components() {
        let Component::Normal(name) = component else {
            return Err(ConfineError::Escape);
        };
        if !pending.as_os_str().is_empty() {
            pending.push(name);
            continue;
        }
        let next = current.join(name);
        if next.exists() {
            let meta = fs::symlink_metadata(&next).map_err(|_| ConfineError::Io)?;
            if meta.file_type().is_symlink() {
                return Err(ConfineError::Symlink);
            }
            current = next.canonicalize().map_err(|_| ConfineError::Io)?;
            if !current.starts_with(&root_canon) {
                return Err(ConfineError::Escape);
            }
        } else {
            pending.push(name);
        }
    }
    if pending.as_os_str().is_empty() {
        Ok(current)
    } else {
        Ok(current.join(pending))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn stays_inside_and_rejects_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("home");
        fs::create_dir(&root).unwrap();
        let file = confine(&root, Path::new("notes.txt")).unwrap();
        assert!(file.starts_with(root.canonicalize().unwrap()));
        assert!(confine(&root, Path::new("../etc/passwd")).is_err());
        fs::write(root.join("ok.txt"), b"hi").unwrap();
        assert!(confine(&root, Path::new("ok.txt")).is_ok());
    }

    #[test]
    fn rejects_symlink_escape() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("home");
        let outside = dir.path().join("outside");
        fs::create_dir_all(&root).unwrap();
        fs::write(&outside, b"secret").unwrap();
        symlink(&outside, root.join("link")).unwrap();
        assert_eq!(
            confine(&root, Path::new("link")),
            Err(ConfineError::Symlink)
        );
    }
}
