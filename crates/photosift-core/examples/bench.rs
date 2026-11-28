//! Throughput of the local pieces: `cargo run --release --example bench -p photosift-core -- <folder of JPEGs>`.

use std::time::Instant;

use photosift_core::media;
use rayon::prelude::*;

fn main() -> anyhow::Result<()> {
    let dir = std::env::args().nth(1).expect("folder of JPEG files");
    let files: Vec<_> = std::fs::read_dir(&dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| media::kind_of(&p.to_string_lossy()) == Some("image"))
        .take(512)
        .collect();
    let t = Instant::now();
    let one = std::fs::read(&files[0])?;
    for _ in 0..20 {
        media::read_image(&one, "x.jpg", None)?;
    }
    println!("decode at 1280 px, one thread: {:.1} ms/photo", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
    let t = Instant::now();
    let imgs: Vec<_> = files
        .par_iter()
        .filter_map(|p| media::read_image(&std::fs::read(p).ok()?, &p.to_string_lossy(), None).ok()?.0)
        .collect();
    println!("decode, all cores: {:.0} photos/s", imgs.len() as f64 / t.elapsed().as_secs_f64());
    #[cfg(feature = "siglip")]
    {
        let e = photosift_core::prefilter::embedder()?;
        let refs: Vec<_> = imgs.iter().take(32).collect();
        e.images(&refs)?; // warm-up: the GPU backend compiles its shaders on first use
        let refs: Vec<_> = imgs.iter().take(imgs.len() / 32 * 32).collect();
        let t = Instant::now();
        e.images(&refs)?;
        println!("SigLIP on {}: {:.0} images/s", e.device, refs.len() as f64 / t.elapsed().as_secs_f64());
    }
    Ok(())
}
