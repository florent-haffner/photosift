//! What the folder picker offers: the usual places, mounted drives and shares, a folder's contents, mounting an SMB
//! share on Linux.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::home;
use crate::media::is_media;

use crate::sources::{display_path, expand, skip};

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
