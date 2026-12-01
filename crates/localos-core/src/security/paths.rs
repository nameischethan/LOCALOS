//! Path-safety helpers. Std-only on purpose so they can be tested in isolation.
//!
//! Threat model: a remote peer controls the relative paths it sends. Nothing it
//! sends may be able to write or read outside the directory we chose.

use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum PathError {
    Empty,
    TooLong,
    Absolute,
    Traversal,
    InvalidCharacter,
    InvalidComponent,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            PathError::Empty => "path is empty",
            PathError::TooLong => "path is too long",
            PathError::Absolute => "absolute paths are not allowed",
            PathError::Traversal => "parent-directory ('..') segments are not allowed",
            PathError::InvalidCharacter => "path contains an invalid character",
            PathError::InvalidComponent => "path contains an invalid name",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for PathError {}

const MAX_PATH_LEN: usize = 4096;
const MAX_COMPONENT_LEN: usize = 255;

/// Validate a `/`-separated relative path received from a peer.
/// Returns a clean relative `PathBuf` made only of normal components.
pub fn sanitize_rel_path(input: &str) -> Result<PathBuf, PathError> {
    let path = sanitize_rel_path_allow_empty(input)?;
    if path.as_os_str().is_empty() {
        Err(PathError::Empty)
    } else {
        Ok(path)
    }
}

/// Like [`sanitize_rel_path`] but an empty input (the share root) is allowed.
pub fn sanitize_rel_path_allow_empty(input: &str) -> Result<PathBuf, PathError> {
    if input.len() > MAX_PATH_LEN {
        return Err(PathError::TooLong);
    }
    if input
        .chars()
        .any(|c| c == '\0' || c == '\\' || c.is_control())
    {
        return Err(PathError::InvalidCharacter);
    }
    if input.starts_with('/') {
        return Err(PathError::Absolute);
    }
    let mut out = PathBuf::new();
    for part in input.split('/') {
        match part {
            "" | "." => continue,
            ".." => return Err(PathError::Traversal),
            name => {
                if name.len() > MAX_COMPONENT_LEN {
                    return Err(PathError::InvalidComponent);
                }
                // ':' blocks Windows drive prefixes ("C:") and alternate data streams.
                if name.contains(':') {
                    return Err(PathError::InvalidCharacter);
                }
                if name.ends_with(' ') || name.ends_with('.') {
                    return Err(PathError::InvalidComponent);
                }
                out.push(name);
            }
        }
    }
    Ok(out)
}

/// Turn an arbitrary display string (e.g. a device name) into a safe single
/// directory/file name.
pub fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "device".to_string()
    } else {
        cleaned.chars().take(64).collect()
    }
}

/// If `path` exists, return "name (1).ext", "name (2).ext", ... so we never
/// overwrite a user's existing file.
pub fn unique_path(path: &Path) -> PathBuf {
    if path.symlink_metadata().is_err() {
        return path.to_path_buf();
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    for n in 1..10_000 {
        let candidate = parent.join(format!("{stem} ({n}){ext}"));
        if candidate.symlink_metadata().is_err() {
            return candidate;
        }
    }
    parent.join(format!("{stem}-{}{ext}", std::process::id()))
}

/// Compute where a *new* file `rel` (already sanitized) should be written under
/// `root`, creating intermediate directories one at a time and refusing to
/// follow any symlink that leads outside `root`.
pub fn resolve_new_file_within(root: &Path, rel: &Path) -> io::Result<PathBuf> {
    let canon_root = root.canonicalize()?;
    let mut current = canon_root.clone();
    if let Some(parent_rel) = rel.parent() {
        for component in parent_rel.components() {
            let Component::Normal(name) = component else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "unexpected path component",
                ));
            };
            current.push(name);
            match current.symlink_metadata() {
                Ok(_) => {
                    let canon = current.canonicalize()?;
                    if !canon.starts_with(&canon_root) || !canon.is_dir() {
                        return Err(io::Error::new(
                            io::ErrorKind::PermissionDenied,
                            "path escapes the destination directory",
                        ));
                    }
                    current = canon;
                }
                Err(_) => std::fs::create_dir(&current)?,
            }
        }
    }
    let file_name = rel
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing file name"))?;
    Ok(current.join(file_name))
}

/// Resolve an *existing* path `rel` under `root`, following symlinks, and make
/// sure the final location is still inside `root`.
pub fn resolve_existing_within(root: &Path, rel: &Path) -> io::Result<PathBuf> {
    let canon_root = root.canonicalize()?;
    if rel.as_os_str().is_empty() {
        return Ok(canon_root);
    }
    let candidate = canon_root.join(rel).canonicalize()?;
    if candidate.starts_with(&canon_root) {
        Ok(candidate)
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "path escapes the shared directory",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "localos-paths-{}-{}-{}",
            tag,
            std::process::id(),
            n
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn accepts_normal_paths() {
        assert_eq!(sanitize_rel_path("a.txt").unwrap(), PathBuf::from("a.txt"));
        assert_eq!(
            sanitize_rel_path("dir/sub/b.txt").unwrap(),
            PathBuf::from("dir/sub/b.txt")
        );
        assert_eq!(
            sanitize_rel_path("./dir//b.txt").unwrap(),
            PathBuf::from("dir/b.txt")
        );
    }

    #[test]
    fn rejects_traversal_and_absolute() {
        assert_eq!(sanitize_rel_path("../x"), Err(PathError::Traversal));
        assert_eq!(sanitize_rel_path("a/../../b"), Err(PathError::Traversal));
        assert_eq!(sanitize_rel_path("a/.."), Err(PathError::Traversal));
        assert_eq!(sanitize_rel_path("/etc/passwd"), Err(PathError::Absolute));
    }

    #[test]
    fn rejects_windows_and_control_tricks() {
        assert_eq!(
            sanitize_rel_path("C:/Windows/x"),
            Err(PathError::InvalidCharacter)
        );
        assert_eq!(sanitize_rel_path("a\\b"), Err(PathError::InvalidCharacter));
        assert_eq!(sanitize_rel_path("a\0b"), Err(PathError::InvalidCharacter));
        assert_eq!(
            sanitize_rel_path("file.txt:stream"),
            Err(PathError::InvalidCharacter)
        );
        assert_eq!(
            sanitize_rel_path("trailing./x"),
            Err(PathError::InvalidComponent)
        );
    }

    #[test]
    fn rejects_empty_and_overlong() {
        assert_eq!(sanitize_rel_path(""), Err(PathError::Empty));
        assert_eq!(sanitize_rel_path("./"), Err(PathError::Empty));
        assert_eq!(
            sanitize_rel_path(&"a".repeat(5000)),
            Err(PathError::TooLong)
        );
        assert_eq!(
            sanitize_rel_path(&"a".repeat(300)),
            Err(PathError::InvalidComponent)
        );
        assert_eq!(sanitize_rel_path_allow_empty("").unwrap(), PathBuf::new());
    }

    #[test]
    fn file_name_sanitizer() {
        assert_eq!(sanitize_file_name("Chethan's MacBook"), "Chethan's MacBook");
        assert_eq!(
            sanitize_file_name("../../etc"),
            "_.._etc".trim_matches('.').to_string()
        );
        assert_eq!(sanitize_file_name("   "), "device");
        assert!(!sanitize_file_name("a/b\\c:d").contains(['/', '\\', ':']));
    }

    #[test]
    fn unique_path_never_overwrites() {
        let dir = temp_dir("unique");
        let target = dir.join("report.pdf");
        assert_eq!(unique_path(&target), target);
        std::fs::write(&target, b"x").unwrap();
        assert_eq!(unique_path(&target), dir.join("report (1).pdf"));
        std::fs::write(dir.join("report (1).pdf"), b"x").unwrap();
        assert_eq!(unique_path(&target), dir.join("report (2).pdf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_file_resolution_creates_dirs_inside_root() {
        let root = temp_dir("newfile");
        let out = resolve_new_file_within(&root, Path::new("a/b/c.txt")).unwrap();
        assert!(out.starts_with(root.canonicalize().unwrap()));
        assert!(out.parent().unwrap().is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn new_file_resolution_blocks_symlink_escape() {
        let root = temp_dir("escape-root");
        let outside = temp_dir("escape-outside");
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        let err = resolve_new_file_within(&root, Path::new("link/evil.txt")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(!outside.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn existing_resolution_stays_inside_root() {
        let root = temp_dir("existing");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/f.txt"), b"hi").unwrap();
        assert!(resolve_existing_within(&root, Path::new("sub/f.txt")).is_ok());
        assert_eq!(
            resolve_existing_within(&root, Path::new("")).unwrap(),
            root.canonicalize().unwrap()
        );
        assert!(resolve_existing_within(&root, Path::new("missing")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn existing_resolution_blocks_symlink_escape() {
        let root = temp_dir("share-root");
        let outside = temp_dir("share-outside");
        std::fs::write(outside.join("secret.txt"), b"secret").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), root.join("link.txt")).unwrap();
        let err = resolve_existing_within(&root, Path::new("link.txt")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
