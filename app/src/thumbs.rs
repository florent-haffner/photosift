//! Thumbnails as GPU textures: decoded on worker threads, uploaded when ready, the least recently shown dropped
//! beyond a budget, so a review of 100 000 photos keeps a bounded memory.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{ColorImage, TextureHandle, TextureOptions};

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    file: PathBuf,
}

struct Entry {
    texture: TextureHandle,
    last_used: u64,
}

pub struct Thumbs {
    cache: HashMap<Key, Entry>,
    pending: HashSet<Key>,
    failed: HashSet<Key>,
    tx: Sender<(Key, Option<ColorImage>)>,
    rx: Receiver<(Key, Option<ColorImage>)>,
    frame: u64,
    budget: usize,
}

impl Default for Thumbs {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { cache: HashMap::new(), pending: HashSet::new(), failed: HashSet::new(), tx, rx, frame: 0, budget: 900 }
    }
}

/// The thumbnail file of an item: 360 px, or 1280 px when `large`.
pub fn file(job_root: &Path, item: i64, large: bool) -> PathBuf {
    job_root.join("thumbs").join(if large { format!("{item}_l.jpg") } else { format!("{item}.jpg") })
}

fn decode(path: &Path) -> Option<ColorImage> {
    let data = std::fs::read(path).ok()?;
    let (img, _, _) = photosift_core::media::decode_jpeg(&data, 4096).ok()?;
    Some(ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw()))
}

impl Thumbs {
    /// Called once per frame: upload what the workers finished, drop what was not shown for a while.
    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        let mut got = false;
        while let Ok((key, image)) = self.rx.try_recv() {
            self.pending.remove(&key);
            match image {
                Some(image) => {
                    let name = key.file.to_string_lossy().into_owned();
                    let texture = ctx.load_texture(name, image, TextureOptions::LINEAR);
                    self.cache.insert(key, Entry { texture, last_used: self.frame });
                }
                None => {
                    self.failed.insert(key);
                }
            }
            got = true;
        }
        if got {
            ctx.request_repaint();
        }
        if self.cache.len() > self.budget {
            let mut ages: Vec<(u64, Key)> = self.cache.iter().map(|(k, e)| (e.last_used, k.clone())).collect();
            ages.sort_by_key(|(t, _)| *t);
            for (_, k) in ages.into_iter().take(self.cache.len() - self.budget * 3 / 4) {
                self.cache.remove(&k);
            }
        }
    }

    /// The texture of a thumbnail file, or None while it loads (the request is queued on first call).
    pub fn get(&mut self, ctx: &egui::Context, path: PathBuf) -> Option<TextureHandle> {
        let key = Key { file: path };
        if let Some(e) = self.cache.get_mut(&key) {
            e.last_used = self.frame;
            return Some(e.texture.clone());
        }
        if !self.pending.contains(&key) && !self.failed.contains(&key) {
            self.pending.insert(key.clone());
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            rayon::spawn(move || {
                let image = decode(&key.file);
                let _ = tx.send((key, image));
                ctx.request_repaint();
            });
        }
        None
    }

    /// Forget everything (another job, files moved by apply / undo).
    pub fn clear(&mut self) {
        self.cache.clear();
        self.failed.clear();
    }
}
