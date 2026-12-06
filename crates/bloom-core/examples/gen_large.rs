// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Bloom contributors

//! Builds the large folder for performance checks (NFR-1): 10,000 images in nested folders, the
//! same every time. `pnpm gen:large`, or
//! `cargo run --release -p bloom-core --example gen_large -- [folder] [count]`.
//!
//! The mix stands for a design project: 70% JPEG at 1920 × 1280, 20% PNG screenshots at
//! 1280 × 800, 10% JPEG photos at 4000 × 3000.

use std::error::Error;
use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{Rgb, RgbImage};

const SEED: u64 = 0xB100_4A11;
const COUNT: usize = 10_000;
/// Images per leaf folder.
const PER_FOLDER: usize = 100;

/// SplitMix64: small, and the same on every platform.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, limit: u32) -> u32 {
        (self.next() % u64::from(limit)) as u32
    }
}

struct Spec {
    path: PathBuf,
    width: u32,
    height: u32,
    png: bool,
}

/// The `index`th image: where it goes and what it is.
fn spec(index: usize) -> Spec {
    let (width, height, png) = match index % 10 {
        0..7 => (1920, 1280, false),
        7 | 8 => (1280, 800, true),
        _ => (4000, 3000, false),
    };
    let folder = index / PER_FOLDER;
    let name = format!(
        "img{}.{}",
        index % PER_FOLDER,
        if png { "png" } else { "jpg" }
    );
    let path = PathBuf::from(format!("set{}", folder / 10))
        .join(format!("shoot{}", folder % 10))
        .join(name);
    Spec {
        path,
        width,
        height,
        png,
    }
}

/// A gradient with blocks and a little grain, so files compress like real pictures rather than
/// like flat colour or pure noise. PNGs get no grain, like screenshots.
fn pixels(index: usize, width: u32, height: u32, grain: bool) -> RgbImage {
    let mut random = Random(SEED ^ index as u64);
    let base = [random.below(200), random.below(200), random.below(200)];
    let blocks: Vec<([u32; 4], [u8; 3])> = (0..12)
        .map(|_| {
            let (x, y) = (random.below(width), random.below(height));
            let area = [
                x,
                y,
                x + random.below(width / 3),
                y + random.below(height / 3),
            ];
            let colour = random.next().to_le_bytes();
            (area, [colour[0], colour[1], colour[2]])
        })
        .collect();
    let mut image = RgbImage::from_fn(width, height, |x, y| {
        Rgb([
            (base[0] + x * 55 / width) as u8,
            (base[1] + y * 55 / height) as u8,
            base[2] as u8,
        ])
    });
    for ([left, top, right, bottom], colour) in blocks {
        for y in top..bottom.min(height) {
            for x in left..right.min(width) {
                image.put_pixel(x, y, Rgb(colour));
            }
        }
    }
    if grain {
        for chunk in image.chunks_mut(8) {
            for (value, noise) in chunk.iter_mut().zip(random.next().to_le_bytes()) {
                *value = value.saturating_add(noise & 7);
            }
        }
    }
    image
}

fn write(root: &Path, index: usize) -> Result<(), Box<dyn Error + Send + Sync>> {
    let spec = spec(index);
    let path = root.join(&spec.path);
    fs::create_dir_all(path.parent().ok_or("no parent folder")?)?;
    let image = pixels(index, spec.width, spec.height, !spec.png);
    let mut file = BufWriter::new(fs::File::create(path)?);
    if spec.png {
        image.write_with_encoder(PngEncoder::new(&mut file))?;
    } else {
        image.write_with_encoder(JpegEncoder::new_with_quality(&mut file, 85))?;
    }
    Ok(())
}

fn generate(root: &Path, count: usize) -> Result<(), Box<dyn Error + Send + Sync>> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= count {
                            return Ok(());
                        }
                        write(root, index)?;
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .try_for_each(|w| w.join().map_err(|_| "a worker panicked")?)
    })
}

fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let mut args = std::env::args().skip(1);
    let root = args.next().map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/large"),
        PathBuf::from,
    );
    let count = args.next().map_or(Ok(COUNT), |n| n.parse())?;
    let start = std::time::Instant::now();
    generate(&root, count)?;
    println!(
        "{count} images in {} ({:.1?})",
        root.display(),
        start.elapsed()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nfr1_the_large_folder_is_the_same_every_time() {
        let (first, second) = (
            tempfile::tempdir().expect("temp"),
            tempfile::tempdir().expect("temp"),
        );
        generate(first.path(), 10).expect("generate");
        generate(second.path(), 10).expect("generate");
        for index in 0..10 {
            let path = spec(index).path;
            let a = fs::read(first.path().join(&path)).expect("first");
            assert_eq!(
                a,
                fs::read(second.path().join(&path)).expect("second"),
                "{path:?}"
            );
        }
    }

    #[test]
    fn nfr1_ten_thousand_images_in_nested_folders() {
        let specs: Vec<Spec> = (0..COUNT).map(spec).collect();
        let paths: std::collections::HashSet<_> = specs.iter().map(|s| &s.path).collect();
        assert_eq!(paths.len(), 10_000);
        let folders: std::collections::HashSet<_> =
            paths.iter().filter_map(|p| p.parent()).collect();
        assert_eq!(folders.len(), 100);
        assert_eq!(specs.iter().filter(|s| s.png).count(), 2_000);
    }
}
