//! External programs PhotoSift drives: `claude`, `ffmpeg`, `ffprobe`.
//!
//! A desktop app started from the Finder, the Start menu or a Linux launcher does not get the PATH of the user's
//! shell, so a plain lookup misses Homebrew, npm or `~/.local/bin` installs. We look in PATH, then in the usual
//! install folders, then ask the login shell once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex};

use crate::config::home;

static CACHE: LazyLock<Mutex<HashMap<String, Option<PathBuf>>>> = LazyLock::new(Default::default);

fn exe_names(name: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![format!("{name}.exe"), format!("{name}.cmd"), name.to_string()]
    } else {
        vec![name.to_string()]
    }
}

fn candidates_dirs() -> Vec<PathBuf> {
    let h = home();
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend([
        h.join(".local/bin"),
        h.join(".claude/local"),
        h.join(".npm-global/bin"),
        h.join("bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/snap/bin"),
    ]);
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let local = PathBuf::from(local);
            dirs.push(local.join("Programs").join("claude"));
            dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
        }
        dirs.push(h.join("scoop").join("shims"));
        dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
        dirs.push(PathBuf::from(r"C:\Program Files\ffmpeg\bin"));
    }
    dirs
}

fn from_login_shell(name: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let out = Command::new(shell).args(["-lc", &format!("command -v {name}")]).output().ok()?;
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    path.is_file().then_some(path)
}

/// Full path to an executable, or None. Cached for the life of the process; `PHOTOSIFT_<NAME>` overrides it.
pub fn find(name: &str) -> Option<PathBuf> {
    let key = format!("PHOTOSIFT_{}", name.to_uppercase());
    if let Some(p) = std::env::var_os(&key) {
        return Some(PathBuf::from(p));
    }
    let mut cache = CACHE.lock().unwrap();
    if let Some(hit) = cache.get(name) {
        return hit.clone();
    }
    let found = candidates_dirs()
        .iter()
        .flat_map(|d| exe_names(name).into_iter().map(move |n| d.join(n)))
        .find(|p| is_executable(p))
        .or_else(|| from_login_shell(name));
    cache.insert(name.to_string(), found.clone());
    found
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

pub fn ffmpeg_available() -> bool {
    find("ffmpeg").is_some() && find("ffprobe").is_some()
}

/// A command that does not flash a console window on Windows.
pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Show a file in the system's file manager (Finder, Explorer, the Linux file manager).
pub fn reveal(path: &Path) -> std::io::Result<()> {
    if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(path).spawn()?;
    } else if cfg!(windows) {
        command(Path::new("explorer")).arg(format!("/select,{}", path.display())).spawn()?;
    } else {
        Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()?;
    }
    Ok(())
}

/// Open a file with its default app (Photos / Preview, the Photos app, the image viewer…).
pub fn open(path: &Path) -> std::io::Result<()> {
    if cfg!(target_os = "macos") {
        Command::new("open").arg(path).spawn()?;
    } else if cfg!(windows) {
        command(Path::new("cmd")).args(["/C", "start", ""]).arg(path).spawn()?;
    } else {
        Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}

/// What the external tools allow on this machine (ffmpeg for videos, a HEIC decoder).
pub fn summary() -> serde_json::Value {
    serde_json::json!({"ffmpeg": ffmpeg_available(), "heif": crate::media::heif_supported()})
}
