//! File access for a library: a folder on this computer, an external drive, or a network share mounted by the
//! operating system (SMB, NFS, AFP; on Windows a `\\nas\photos` UNC path works directly).
//!
//! Everything above this module talks in *relative* POSIX paths (`2023/IMG_0001.jpg`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::config::home;

/// Folder PhotoSift moves rejected files into, inside the library (undoable).
pub const TRASH_DIR: &str = "_PhotoSift_Trash";

/// Folders PhotoSift creates or that hold OS / NAS metadata: never scanned, never backed up.
const SKIP_DIRS: &[&str] = &[
    TRASH_DIR,
    ".photosift",
    "@eaDir",
    ".Trashes",
    ".Spotlight-V100",
    ".fseventsd",
    "$RECYCLE.BIN",
    "System Volume Information",
    ".thumbnails",
    "#recycle",
    "#snapshot",
    "@Recycle",
    "@Recently-Snapshot",
    ".@__thumb",
    "@__thumb",
    ".git",
];

pub fn skip(name: &str) -> bool {
    SKIP_DIRS.contains(&name) || name.starts_with('.')
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub rel: String,
    pub size: u64,
    pub mtime: f64,
}

#[derive(Clone, Debug)]
pub struct Source {
    pub root: PathBuf,
    pub label: String,
}

impl Source {
    pub fn open(path: &str) -> Result<Self> {
        let expanded = expand(path);
        let root = fs::canonicalize(&expanded).with_context(|| format!("Not a folder: {}", expanded.display()))?;
        if !root.is_dir() {
            bail!("Not a folder: {}", root.display());
        }
        Ok(Self { label: display_path(&root), root })
    }

    /// Absolute path of a relative POSIX path, refusing anything that would leave the library.
    pub fn path(&self, rel: &str) -> Result<PathBuf> {
        let mut out = self.root.clone();
        for part in Path::new(rel).components() {
            match part {
                Component::Normal(p) => out.push(p),
                Component::CurDir => {}
                _ => bail!("Path escapes the library: {rel}"),
            }
        }
        Ok(out)
    }

    pub fn walk(&self, mut f: impl FnMut(Entry) -> Result<()>) -> Result<()> {
        let walker = walkdir::WalkDir::new(&self.root)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !skip(&e.file_name().to_string_lossy()));
        for entry in walker.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(rel) = entry.path().strip_prefix(&self.root) else { continue };
            f(Entry { rel: to_posix(rel), size: meta.len(), mtime: mtime(&meta) })?;
        }
        Ok(())
    }

    pub fn read(&self, rel: &str) -> Result<Vec<u8>> {
        let p = self.path(rel)?;
        fs::read(&p).with_context(|| format!("read {}", p.display()))
    }

    /// The first `n` bytes of a file (videos are hashed on their head only).
    pub fn read_head(&self, rel: &str, n: usize) -> Result<Vec<u8>> {
        use std::io::Read;
        let mut buf = Vec::with_capacity(n.min(1 << 24));
        fs::File::open(self.path(rel)?)?.take(n as u64).read_to_end(&mut buf)?;
        Ok(buf)
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.path(rel).map(|p| p.exists()).unwrap_or(false)
    }

    pub fn move_to(&self, rel: &str, new_rel: &str) -> Result<()> {
        let src = self.path(rel)?;
        let dst = self.path(new_rel)?;
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::rename(&src, &dst).is_err() {
            // another volume (rare inside one library): copy then remove
            fs::copy(&src, &dst).with_context(|| format!("move {} → {}", src.display(), dst.display()))?;
            fs::remove_file(&src)?;
        }
        Ok(())
    }

    pub fn remove(&self, rel: &str) -> Result<()> {
        Ok(fs::remove_file(self.path(rel)?)?)
    }

    /// Remove folders our moves left empty, walking up to (never including) the library root.
    pub fn prune_empty(&self, rel_dirs: &BTreeSet<String>) -> usize {
        let mut dirs: Vec<&String> = rel_dirs.iter().collect();
        dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
        let mut removed = 0;
        for rel in dirs {
            let Ok(mut path) = self.path(rel) else { continue };
            while path != self.root && path.is_dir() {
                let Ok(children) = fs::read_dir(&path) else { break };
                let children: Vec<_> = children.flatten().collect();
                if children.iter().any(|c| !matches!(c.file_name().to_str(), Some(".DS_Store" | "Thumbs.db"))) {
                    break;
                }
                for c in children {
                    let _ = fs::remove_file(c.path());
                }
                if fs::remove_dir(&path).is_err() {
                    break;
                }
                removed += 1;
                if !path.pop() {
                    break;
                }
            }
        }
        removed
    }
}

fn to_posix(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

pub fn mtime(meta: &fs::Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub(crate) fn expand(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        return home().join(rest);
    }
    if path == "~" {
        return home();
    }
    PathBuf::from(path)
}

/// A path as the user expects to read it (no `\\?\` prefix on Windows).
pub(crate) fn display_path(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(unc) => format!(r"\\{unc}"),
        None => s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_cannot_escape_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let src = Source::open(dir.path().to_str().unwrap()).unwrap();
        assert!(src.path("a/b.jpg").is_ok());
        assert!(src.path("../x").is_err());
        assert!(src.path("/etc/passwd").is_err());
    }

    #[test]
    fn walk_skips_metadata_folders() {
        let dir = tempfile::tempdir().unwrap();
        for rel in ["a.jpg", "@eaDir/a.jpg/SYNOPHOTO_THUMB_XL.jpg", ".hidden/b.jpg", "2024/c.jpg"] {
            let p = dir.path().join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        let src = Source::open(dir.path().to_str().unwrap()).unwrap();
        let mut seen = vec![];
        src.walk(|e| {
            seen.push(e.rel);
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, ["2024/c.jpg", "a.jpg"]);
    }
}
