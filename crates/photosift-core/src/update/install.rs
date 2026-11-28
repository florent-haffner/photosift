//! Installs a newer release in place of the running one, only after the user clicks « Installer »:
//!
//! 1. [`asset`] picks the installer the release workflow published for this system: the `.dmg` on macOS, the
//!    AppImage on Linux, the setup `.exe` on Windows. Its URL is built from the parsed version only. A `.deb`
//!    install, or a copy run from elsewhere, gets no file: the settings open the release page instead;
//! 2. [`fetch`] downloads it with the `.sha256` next to it and refuses it unless the SHA-256 matches;
//! 3. [`install`] puts it in place, so that there is still one PhotoSift, at the same place:
//!    - macOS: the content of the running `PhotoSift.app` is replaced by the one of the disk image;
//!    - Linux: the AppImage is written next to the old one, then renamed over it;
//!    - Windows: nothing yet, the installer does it once PhotoSift has quit;
//! 4. [`relaunch`] starts the new version (on Windows, the installer, which restarts PhotoSift) once this one has
//!    quit.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};

use super::*;

/// The whole download must not hang forever on a dead connection.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// How this copy of PhotoSift is installed, hence what can replace it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// `…/PhotoSift.app`, from the `.dmg`.
    MacBundle(PathBuf),
    /// The AppImage file.
    AppImage(PathBuf),
    /// Installed by the setup `.exe`.
    WindowsSetup,
    /// A `.deb`, a copy built locally: updated by hand, from the release page.
    Manual,
}

impl Kind {
    pub fn current() -> Kind {
        let exe = std::env::current_exe().unwrap_or_default();
        if cfg!(target_os = "macos") {
            // …/PhotoSift.app/Contents/MacOS/photosift-app → …/PhotoSift.app
            match exe.ancestors().nth(3).filter(|b| b.extension().is_some_and(|e| e == "app")) {
                Some(bundle) => Kind::MacBundle(bundle.to_path_buf()),
                None => Kind::Manual,
            }
        } else if cfg!(windows) {
            if is_release_build() { Kind::WindowsSetup } else { Kind::Manual }
        } else {
            std::env::var_os("APPIMAGE").map_or(Kind::Manual, |p| Kind::AppImage(PathBuf::from(p)))
        }
    }
}

/// The installer cargo-packager names for `kind` and this processor (`packaging/*.json`, `scripts/package.sh`).
pub fn asset(version: Version, kind: &Kind, arch: &str) -> Option<String> {
    let x64 = |a: &str| if a == "x86_64" { "x64".to_string() } else { a.to_string() };
    Some(match kind {
        Kind::MacBundle(_) => format!("PhotoSift_{version}_{}.dmg", x64(arch)),
        Kind::AppImage(_) => format!("photosift-app_{version}_{arch}.AppImage"),
        Kind::WindowsSetup => format!("photosift-app_{version}_{}-setup.exe", x64(arch)),
        Kind::Manual => return None,
    })
}

pub fn asset_url(version: Version, name: &str) -> String {
    format!("{REPOSITORY}/releases/download/v{version}/{name}")
}

/// Whether there is something for this system in the release: its installer's `.sha256` answers, or this copy is
/// updated by hand (the release page is enough). A network failure counts as not yet.
pub fn published(version: Version) -> bool {
    match asset(version, &Kind::current(), std::env::consts::ARCH) {
        Some(name) => agent(TIMEOUT).head(&format!("{}.sha256", asset_url(version, &name))).call().is_ok(),
        None => true,
    }
}

/// The hash in a `.sha256` file (`<hex>  <name>`), lower-cased.
pub fn parse_sha256(text: &str) -> Option<String> {
    let hex = text.split_whitespace().next()?.to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

pub fn sha256_of(file: &Path) -> Result<String> {
    let mut f = std::fs::File::open(file).with_context(|| format!("open {}", file.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads `url` to `dest`, reporting the share done (0‥1) as it goes.
pub fn download(url: &str, dest: &Path, progress: &mut dyn FnMut(f32)) -> Result<()> {
    let resp = agent(DOWNLOAD_TIMEOUT).get(url).call().map_err(|e| anyhow!("download {url}: {e}"))?;
    let total: Option<u64> = resp.header("content-length").and_then(|v| v.parse().ok());
    let mut reader = resp.into_reader();
    let mut out = std::fs::File::create(dest).with_context(|| format!("write {}", dest.display()))?;
    let (mut buf, mut done) = (vec![0u8; 1 << 16], 0u64);
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        done += n as u64;
        if let Some(t) = total.filter(|t| *t > 0) {
            progress((done as f64 / t as f64) as f32);
        }
    }
    Ok(out.flush()?)
}

/// Where the download goes: PhotoSift's own folder in the temporary directory.
pub fn work_dir(version: Version) -> PathBuf {
    std::env::temp_dir().join(format!("photosift-update-{version}"))
}

/// Downloads the installer for this system and checks its SHA-256. Returns it.
pub fn fetch(version: Version, kind: &Kind, progress: &mut dyn FnMut(f32)) -> Result<PathBuf> {
    let name = asset(version, kind, std::env::consts::ARCH).ok_or_else(|| anyhow!("no installer for this copy"))?;
    let url = asset_url(version, &name);
    let sums =
        agent(TIMEOUT).get(&format!("{url}.sha256")).call().map_err(|e| anyhow!("download {url}.sha256: {e}"))?;
    let expected = parse_sha256(&sums.into_string()?).ok_or_else(|| anyhow!("unreadable SHA-256 of {name}"))?;
    let dir = work_dir(version);
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(&name);
    download(&url, &file, progress)?;
    if sha256_of(&file)? != expected {
        let _ = std::fs::remove_file(&file);
        bail!("the downloaded file does not match its SHA-256 ({name})");
    }
    Ok(file)
}

fn run(cmd: &mut Command) -> Result<()> {
    let program = cmd.get_program().to_string_lossy().into_owned();
    let out = cmd.output().with_context(|| program.clone())?;
    if !out.status.success() {
        bail!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// Puts the downloaded installer in place of this copy. Returns what [`relaunch`] starts.
pub fn install(file: &Path, kind: &Kind) -> Result<PathBuf> {
    match kind {
        Kind::MacBundle(target) => {
            if target.extension().is_none_or(|e| e != "app") {
                bail!("not an app bundle: {}", target.display());
            }
            let mount = file.with_extension("mnt");
            let _ = std::fs::create_dir_all(&mount);
            run(Command::new("hdiutil")
                .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"])
                .arg(&mount)
                .arg(file))?;
            // in place: the bundle folder stays (same place in the Dock), its content changes
            let mut src = mount.join("PhotoSift.app").into_os_string();
            src.push("/");
            let mut dst = target.as_os_str().to_owned();
            dst.push("/");
            let copied = run(Command::new("rsync").args(["-a", "--delete"]).arg(src).arg(dst));
            let _ = run(Command::new("hdiutil").arg("detach").arg(&mount).arg("-force"));
            copied?;
            // the Dock and the Finder pick up the new version
            let _ = Command::new(
                "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
            )
            .arg("-f")
            .arg(target)
            .output();
            Ok(target.clone())
        }
        Kind::AppImage(target) => {
            let next = target.with_extension("AppImage.new");
            std::fs::copy(file, &next).with_context(|| format!("write {}", next.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755))?;
            }
            std::fs::rename(&next, target).with_context(|| format!("replace {}", target.display()))?;
            Ok(target.clone())
        }
        Kind::WindowsSetup => Ok(file.to_path_buf()),
        Kind::Manual => bail!("this copy is updated by hand"),
    }
}

/// Starts `launch` once this process has quit (the caller then closes the window): the new version never runs
/// beside the old one. On Windows, `launch` is the installer, in passive mode, restarting PhotoSift when done.
pub fn relaunch(launch: &Path, kind: &Kind) -> Result<()> {
    let spawned = if *kind == Kind::WindowsSetup {
        Command::new(launch).args(["/P", "/R"]).spawn()
    } else {
        let start = if matches!(kind, Kind::MacBundle(_)) { "open \"$1\"" } else { "exec \"$1\"" };
        Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("while kill -0 \"$0\" 2>/dev/null; do sleep 0.2; done; {start}"))
            .arg(std::process::id().to_string())
            .arg(launch)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    spawned.map(|_| ()).map_err(|e| anyhow!("could not restart PhotoSift: {e}"))
}

/// At launch: forget what the last update left behind.
pub fn clean_previous() {
    if let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("photosift-update-") {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_names_match_the_release_workflow() {
        let v = Version(0, 4, 1);
        let mac = Kind::MacBundle("/Applications/PhotoSift.app".into());
        assert_eq!(asset(v, &mac, "aarch64").as_deref(), Some("PhotoSift_0.4.1_aarch64.dmg"));
        assert_eq!(
            asset(v, &Kind::AppImage("/x".into()), "x86_64").as_deref(),
            Some("photosift-app_0.4.1_x86_64.AppImage")
        );
        assert_eq!(asset(v, &Kind::WindowsSetup, "x86_64").as_deref(), Some("photosift-app_0.4.1_x64-setup.exe"));
        assert_eq!(asset(v, &Kind::Manual, "x86_64"), None);
        assert_eq!(asset_url(v, "x.dmg"), format!("{REPOSITORY}/releases/download/v0.4.1/x.dmg"));
    }

    #[test]
    fn sha256_files_and_hashes() {
        let h = "a".repeat(64);
        assert_eq!(parse_sha256(&format!("{h}  PhotoSift.dmg\n")), Some(h.clone()));
        assert_eq!(parse_sha256(&h.to_uppercase()), Some(h));
        assert_eq!(parse_sha256("not a hash"), None);
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("abc");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(sha256_of(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn an_appimage_is_replaced_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("PhotoSift.AppImage"), dir.path().join("download.AppImage"));
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        let kind = Kind::AppImage(old.clone());
        assert_eq!(install(&new, &kind).unwrap(), old);
        assert_eq!(std::fs::read(&old).unwrap(), b"new");
        assert!(install(&new, &Kind::Manual).is_err());
        assert!(install(&new, &Kind::MacBundle(dir.path().join("nope"))).is_err());
    }

    /// Replaces a bundle in a temporary folder by the one of a locally built disk image:
    /// `PHOTOSIFT_TEST_DMG=target/release/packages/PhotoSift_….dmg cargo test -- --ignored real_mac_install`.
    #[test]
    #[ignore = "needs a .dmg built by scripts/package.sh (macOS)"]
    fn real_mac_install() {
        let dmg = PathBuf::from(std::env::var_os("PHOTOSIFT_TEST_DMG").expect("PHOTOSIFT_TEST_DMG"));
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("PhotoSift.app");
        std::fs::create_dir_all(target.join("Contents/MacOS")).unwrap();
        std::fs::write(target.join("Contents/MacOS/old"), b"old").unwrap();
        let file = dir.path().join("PhotoSift.dmg");
        std::fs::copy(&dmg, &file).unwrap();
        assert_eq!(install(&file, &Kind::MacBundle(target.clone())).unwrap(), target);
        assert!(target.join("Contents/MacOS/photosift-app").is_file());
        assert!(!target.join("Contents/MacOS/old").exists());
    }
}
