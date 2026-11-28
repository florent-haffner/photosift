//! Looks for a newer release of PhotoSift on GitHub, and installs it on demand ([`install`]).
//!
//! One anonymous request to the public GitHub API, nothing else: no identifier, no data about the machine or the
//! library, only a user agent naming PhotoSift and its version. Turned off in the settings, or with the
//! `PHOTOSIFT_NO_UPDATE_CHECK` environment variable.

mod install;

pub use install::*;

use std::fmt;
use std::time::Duration;

use anyhow::{Result, anyhow};

/// Public page of the project.
pub const REPOSITORY: &str = "https://github.com/florent-haffner/photosift";
/// Latest published release (drafts and pre-releases excluded by GitHub).
const LATEST_API: &str = "https://api.github.com/repos/florent-haffner/photosift/releases/latest";
/// A slow or unreachable network must not keep a thread busy for long.
const TIMEOUT: Duration = Duration::from_secs(10);

/// `major.minor.patch`, compared field by field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u64, pub u64, pub u64);

impl Version {
    /// `1.2.3` or `v1.2.3`; anything else (pre-release suffix included) is refused, so that a parsed tag is always
    /// safe to put in a URL.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.strip_prefix('v').unwrap_or(s);
        let mut parts = s
            .split('.')
            .map(|p| (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse::<u64>().ok()).flatten());
        let v = Version(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(v)
    }

    /// Version of this build.
    pub fn current() -> Self {
        Self::parse(crate::VERSION).unwrap_or(Version(0, 0, 0))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Whether this binary was built by the release workflow (`PHOTOSIFT_CHANNEL=release`). A local build is the newest
/// code there is: it is never offered an update.
pub fn is_release_build() -> bool {
    option_env!("PHOTOSIFT_CHANNEL") == Some("release")
}

/// "0.3.0", or "0.3.0 · dev" for a local build.
pub fn build_label() -> String {
    if is_release_build() { crate::VERSION.to_string() } else { format!("{} · dev", crate::VERSION) }
}

/// A published release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
}

impl Release {
    /// Its page on GitHub, built from the parsed version only: nothing from the server's answer ends up in the URL.
    pub fn url(&self) -> String {
        format!("{REPOSITORY}/releases/tag/v{}", self.version)
    }
}

/// The release described by GitHub's JSON answer, if it is a final one.
pub fn parse_release(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let flag = |k: &str| v.get(k).and_then(serde_json::Value::as_bool) == Some(true);
    if flag("draft") || flag("prerelease") {
        return None;
    }
    Some(Release { version: Version::parse(v.get("tag_name")?.as_str()?)? })
}

/// `release` if it is newer than `current`.
pub fn newer(release: Option<Release>, current: Version) -> Option<Release> {
    release.filter(|r| r.version > current)
}

/// Whether `PHOTOSIFT_NO_UPDATE_CHECK` is set to anything but empty or `0`.
pub fn disabled_by_env() -> bool {
    std::env::var_os("PHOTOSIFT_NO_UPDATE_CHECK").is_some_and(|v| !v.is_empty() && v != "0")
}

pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(timeout).user_agent(&format!("PhotoSift/{}", crate::VERSION)).build()
}

/// Asks GitHub for the latest release; `Some` only when it is newer than this build. No release published yet is
/// not an error.
pub fn check() -> Result<Option<Release>> {
    let answer = agent(TIMEOUT).get(LATEST_API).set("Accept", "application/vnd.github+json").call();
    let body = match answer {
        Ok(r) => r.into_string()?,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(e) => return Err(anyhow!("GitHub unreachable: {e}")),
    };
    // A release is announced once this system's file is published: just after the tag, it is still being built.
    Ok(newer(parse_release(&body), Version::current()).filter(|r| published(r.version)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_and_compare_numerically() {
        assert_eq!(Version::parse("v1.2.3"), Some(Version(1, 2, 3)));
        assert!(Version(0, 10, 0) > Version(0, 9, 9));
        assert_eq!(Version(1, 0, 2).to_string(), "1.0.2");
        for bad in ["", "v1.2", "1.2.3.4", "1.2.3-beta", "v1..3", "1.2.x", "+1.2.3"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        assert_eq!(Version::current().to_string(), crate::VERSION);
    }

    #[test]
    fn only_newer_final_releases_count() {
        let json = |extra: &str| format!(r#"{{"tag_name":"v0.4.1","html_url":"x"{extra}}}"#);
        let r = parse_release(&json("")).expect("release");
        assert_eq!(r.version, Version(0, 4, 1));
        assert_eq!(r.url(), format!("{REPOSITORY}/releases/tag/v0.4.1"));
        assert_eq!(parse_release(&json(r#","prerelease":true"#)), None);
        assert_eq!(parse_release(&json(r#","draft":true"#)), None);
        assert_eq!(parse_release(r#"{"tag_name":"nightly"}"#), None);
        let current = Version(0, 4, 0);
        assert_eq!(newer(Some(r.clone()), current), Some(r));
        assert_eq!(newer(Some(Release { version: current }), current), None);
        assert_eq!(newer(None, current), None);
    }
}
