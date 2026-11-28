//! Backup before anything is touched: a .zip (stored: photos are already compressed, so it is fast and opens
//! everywhere) or a .7z (LZMA2, fast preset). Every archive is read back and checked before it counts.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use chrono::{Datelike, Local, Timelike};
use serde_json::{Value, json};

use crate::media::from_timestamp;
use crate::sources::{Entry, Source};

pub fn archive_name(label: &str, fmt: &str) -> String {
    let base = Path::new(label.trim_end_matches(['/', '\\']))
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "library".into());
    let clean: String = base.chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim_matches('_');
    let clean = if clean.is_empty() { "library" } else { clean };
    format!("{clean}_{}.{fmt}", Local::now().format("%Y%m%d-%H%M%S"))
}

pub fn check_space(dest: &Path, needed: u64) -> Result<()> {
    std::fs::create_dir_all(dest).with_context(|| format!("create {}", dest.display()))?;
    let free = fs4::available_space(dest).unwrap_or(u64::MAX);
    if (free as f64) < needed as f64 * 1.05 + 50e6 {
        bail!(
            "Not enough free space in {}: {:.1} GB free, about {:.1} GB needed.",
            dest.display(),
            free as f64 / 1e9,
            needed as f64 / 1e9
        );
    }
    Ok(())
}

/// Counts bytes read, for the progress bar.
struct Counting<'a, R> {
    inner: R,
    done: &'a mut u64,
    total: u64,
    progress: &'a mut dyn FnMut(u64, u64, &str),
    name: &'a str,
    last: Instant,
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        *self.done += n as u64;
        if self.last.elapsed().as_millis() > 300 {
            self.last = Instant::now();
            (self.progress)(*self.done, self.total, self.name);
        }
        Ok(n)
    }
}

/// Write every entry into one archive in `dest`; return its path, size and file count.
pub fn make_backup(
    source: &Source,
    entries: &[Entry],
    dest: &Path,
    fmt: &str,
    progress: &mut dyn FnMut(u64, u64, &str),
    cancelled: &dyn Fn() -> bool,
) -> Result<Value> {
    let total: u64 = entries.iter().map(|e| e.size).sum();
    check_space(dest, total)?;
    let target = dest.join(archive_name(&source.label, fmt));
    let partial = PathBuf::from(format!("{}.part", target.display()));
    let started = Instant::now();
    let result = (|| -> Result<()> {
        let mut done = 0u64;
        match fmt {
            "zip" => {
                let mut zip = zip::ZipWriter::new(BufWriter::with_capacity(4 << 20, File::create(&partial)?));
                for e in entries {
                    if cancelled() {
                        bail!("Backup cancelled");
                    }
                    let t = from_timestamp(e.mtime.max(315_532_800.0)); // zip cannot store dates before 1980
                    let when = zip::DateTime::from_date_and_time(
                        t.year() as u16,
                        t.month() as u8,
                        t.day() as u8,
                        t.hour() as u8,
                        t.minute() as u8,
                        t.second() as u8,
                    )
                    .unwrap_or_default();
                    let opts = zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Stored)
                        .large_file(e.size > u32::MAX as u64)
                        .last_modified_time(when);
                    zip.start_file(e.rel.as_str(), opts)?;
                    let file = File::open(source.path(&e.rel)?)?;
                    let mut reader = Counting {
                        inner: BufReader::with_capacity(4 << 20, file),
                        done: &mut done,
                        total,
                        progress,
                        name: &e.rel,
                        last: Instant::now(),
                    };
                    io::copy(&mut reader, &mut zip)?;
                }
                zip.finish()?.flush()?;
            }
            "7z" => {
                let mut sz = sevenz_rust2::SevenZWriter::create(&partial)?;
                sz.set_content_methods(vec![sevenz_rust2::lzma::LZMA2Options::with_preset(1).into()]);
                for e in entries {
                    if cancelled() {
                        bail!("Backup cancelled");
                    }
                    let path = source.path(&e.rel)?;
                    let reader = Counting {
                        inner: BufReader::with_capacity(4 << 20, File::open(&path)?),
                        done: &mut done,
                        total,
                        progress,
                        name: &e.rel,
                        last: Instant::now(),
                    };
                    sz.push_archive_entry(
                        sevenz_rust2::SevenZArchiveEntry::from_path(&path, e.rel.clone()),
                        Some(reader),
                    )?;
                }
                sz.finish()?;
            }
            other => bail!("Unknown archive format: {other}"),
        }
        progress(total, total, "verifying");
        let count = verify(&partial, fmt)?;
        if count != entries.len() {
            bail!("Archive check failed: {count} files inside, {} expected", entries.len());
        }
        std::fs::rename(&partial, &target)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    Ok(json!({
        "path": target.to_string_lossy(),
        "bytes": std::fs::metadata(&target)?.len(),
        "files": entries.len(),
        "seconds": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    }))
}

/// Read every member back (CRC-checked) and return how many files the archive holds.
pub fn verify(path: &Path, fmt: &str) -> Result<usize> {
    if fmt == "zip" {
        let mut zip = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
        for i in 0..zip.len() {
            let mut member = zip.by_index(i)?;
            let name = member.name().to_string();
            io::copy(&mut member, &mut io::sink()).with_context(|| format!("Corrupted member in archive: {name}"))?;
        }
        return Ok(zip.len());
    }
    let mut count = 0;
    let mut reader = sevenz_rust2::SevenZReader::open(path, sevenz_rust2::Password::empty())?;
    reader.for_each_entries(|entry, data| {
        if !entry.is_directory {
            io::copy(data, &mut io::sink())?;
            count += 1;
        }
        Ok(true)
    })?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_and_7z_backups_are_verified() {
        let lib = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        for (rel, n) in [("a.jpg", 1000), ("2024/b.png", 5000), ("empty.jpg", 0)] {
            let p = lib.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, vec![7u8; n]).unwrap();
        }
        let src = Source::open(lib.path().to_str().unwrap()).unwrap();
        let mut entries = vec![];
        src.walk(|e| {
            entries.push(e);
            Ok(())
        })
        .unwrap();
        for fmt in ["zip", "7z"] {
            let res = make_backup(&src, &entries, out.path(), fmt, &mut |_, _, _| {}, &|| false).unwrap();
            assert_eq!(res["files"], 3);
            assert_eq!(verify(Path::new(res["path"].as_str().unwrap()), fmt).unwrap(), 3);
        }
    }
}
