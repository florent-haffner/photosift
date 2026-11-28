//! File access for a library: a folder on this computer, an external drive, or a network share mounted by the
//! operating system (SMB, NFS, AFP; on Windows a `\\nas\photos` UNC path works directly).
//!
//! Everything above this module talks in *relative* POSIX paths (`2023/IMG_0001.jpg`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::home;
use crate::media::is_media;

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

fn expand(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        return home().join(rest);
    }
    if path == "~" {
        return home();
    }
    PathBuf::from(path)
}

/// A path as the user expects to read it (no `\\?\` prefix on Windows).
fn display_path(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(unc) => format!(r"\\{unc}"),
        None => s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s),
    }
}

// --- folder picker -----------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct Place {
    label: String,
    path: String,
    kind: &'static str,
}

const NETWORK_FS: &[&str] =
    &["nfs", "nfs4", "smbfs", "cifs", "smb3", "afpfs", "webdav", "fuse.sshfs", "9p", "davfs", "fuse.gvfsd-fuse"];

/// Shortcuts shown in the folder picker: home, pictures, drives and mounted network shares.
pub fn places() -> Vec<Place> {
    let h = home();
    let mut out = vec![Place { label: "Home".into(), path: display_path(&h), kind: "home" }];
    for name in ["Pictures", "Images", "Photos", "Desktop", "Downloads"] {
        if h.join(name).is_dir() {
            out.push(Place { label: name.into(), path: display_path(&h.join(name)), kind: "folder" });
        }
    }
    if cfg!(windows) {
        for letter in 'A'..='Z' {
            let root = format!("{letter}:\\");
            if Path::new(&root).exists() {
                out.push(Place { label: root.clone(), path: root, kind: "drive" });
            }
        }
    } else {
        out.extend(mounts());
    }
    out
}

fn mounts() -> Vec<Place> {
    let mut found = vec![];
    if cfg!(target_os = "linux") {
        let text = fs::read_to_string("/proc/mounts").unwrap_or_default();
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 3 {
                continue;
            }
            let (mount, fstype) = (parts[1].replace("\\040", " "), parts[2]);
            let network = NETWORK_FS.contains(&fstype);
            if network || ["/media/", "/mnt/", "/run/media/"].iter().any(|p| mount.starts_with(p)) {
                let name = Path::new(&mount).file_name().map(|n| n.to_string_lossy().into_owned());
                out_push(&mut found, format!("{} ({fstype})", name.unwrap_or(mount.clone())), mount, network);
            }
        }
        // shares mounted by the file manager (GNOME / gvfs)
        {
            let gvfs = PathBuf::from(format!("/run/user/{}/gvfs", user_id()));
            for e in fs::read_dir(gvfs).into_iter().flatten().flatten() {
                out_push(&mut found, e.file_name().to_string_lossy().into_owned(), display_path(&e.path()), true);
            }
        }
    } else if let Ok(out) = std::process::Command::new("mount").output() {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let Some((_, rest)) = line.split_once(" on ") else { continue };
            let Some((mount, opts)) = rest.rsplit_once(" (") else { continue };
            let fstype = opts.split(',').next().unwrap_or("").trim_end_matches(')');
            let network = NETWORK_FS.contains(&fstype);
            if network || (mount.starts_with("/Volumes/") && !opts.contains("nobrowse")) {
                let name = Path::new(mount).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                out_push(&mut found, format!("{name} ({fstype})"), mount.to_string(), network);
            }
        }
    }
    found
}

fn out_push(found: &mut Vec<Place>, label: String, path: String, network: bool) {
    found.push(Place { label, path, kind: if network { "network" } else { "drive" } });
}

/// The Linux user id, for the folder where the file manager (gvfs) mounts network shares.
fn user_id() -> String {
    std::env::var("UID").or_else(|_| fs::read_to_string("/proc/self/loginuid")).unwrap_or_default().trim().to_string()
}

/// Sub-folders of `path` plus a count of the media files directly inside, for the picker.
pub fn list_dir(path: &str) -> Result<Value> {
    let root = expand(if path.is_empty() { "~" } else { path });
    if !root.is_dir() {
        bail!("Not a folder: {}", root.display());
    }
    let mut dirs = vec![];
    let mut media = 0;
    let mut children: Vec<_> =
        fs::read_dir(&root).with_context(|| format!("Permission denied: {}", root.display()))?.flatten().collect();
    children.sort_by_key(|c| c.file_name().to_string_lossy().to_lowercase());
    for child in children {
        let name = child.file_name().to_string_lossy().into_owned();
        if skip(&name) {
            continue;
        }
        let Ok(ft) = child.file_type() else { continue };
        let is_dir = ft.is_dir() || (ft.is_symlink() && child.path().is_dir());
        if is_dir {
            dirs.push(json!({"name": name, "path": display_path(&child.path())}));
        } else if is_media(&name) {
            media += 1;
        }
    }
    let shown = fs::canonicalize(&root).unwrap_or(root.clone());
    Ok(json!({
        "path": display_path(&shown),
        "parent": shown.parent().map(display_path),
        "dirs": dirs,
        "media_here": media,
    }))
}

/// Ask the operating system to mount `smb://host/share` (it asks for the password and keeps it in the keychain)
/// and return where the share will appear. On Windows the UNC path is usable as is.
pub fn mount_share(host: &str, share: &str) -> Result<Value> {
    let host = host.trim().trim_start_matches("smb://").trim_matches(['/', '\\']);
    let share = share.trim().trim_matches(['/', '\\']);
    anyhow::ensure!(
        !host.is_empty() && host.chars().all(|c| c.is_alphanumeric() || "-._:[]".contains(c)),
        "Invalid server name"
    );
    anyhow::ensure!(!share.is_empty() && !share.contains(['/', '\\', '"', '\'']), "Invalid share name");
    if cfg!(windows) {
        let unc = format!(r"\\{host}\{share}");
        return Ok(json!({"path": unc, "mounted": Path::new(&unc).is_dir()}));
    }
    let url = format!("smb://{host}/{share}");
    if cfg!(target_os = "macos") {
        // Finder mounts it under /Volumes/<share>, asking for credentials if needed.
        std::process::Command::new("open").arg(&url).spawn()?;
        let path = format!("/Volumes/{share}");
        return Ok(json!({"path": path, "mounted": Path::new(&path).is_dir(), "pending": true}));
    }
    let status = std::process::Command::new("gio").args(["mount", &url]).status();
    let path = format!("/run/user/{}/gvfs/smb-share:server={},share={}", user_id(), host.to_lowercase(), share);
    Ok(json!({"path": path, "mounted": Path::new(&path).is_dir(), "pending": status.is_err()}))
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
