//! Comparing two renderings within a pixel tolerance: guarantee G3
//! (`docs/ARCHITECTURE.md` §6.6) and the PDF-vs-preview check (§7.4).
//!
//! The preview is reproducible on one platform, but tiny-skia uses
//! different SIMD code (SSE2, AVX2, NEON, scalar) on different CPUs, so
//! anti-aliased edges may differ slightly between platforms. A tolerance
//! has four parts: the size of the square blocks of pixels that are
//! averaged before comparing (1 compares single pixels), how far a channel
//! of a block may be off and still count as "close", how many blocks must
//! be close, and how far any channel of any block may be off at all. The
//! numbers and how they were calibrated are in `docs/M4_RASTER_PREVIEW.md`.

use std::fmt;

use crate::RgbaImage;

/// A pixel tolerance. Both images are cut into `block` × `block` squares
/// (smaller at the right and bottom edge) whose channels are averaged. The
/// images are within the tolerance when at least `min_close_ppm` per
/// million blocks have every channel within `close` of the other image,
/// and no channel of any block differs by more than `max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Tolerance {
    /// Side of the averaged blocks in pixels; 1 compares single pixels.
    pub block: u8,
    /// A block is close when no channel differs by more than this (of 255).
    pub close: u8,
    /// Blocks per million that must be close.
    pub min_close_ppm: u32,
    /// No channel of any block may differ by more than this (of 255).
    pub max: u8,
}

impl Tolerance {
    /// A tolerance; a `block` of 0 counts as 1.
    pub const fn new(block: u8, close: u8, min_close_ppm: u32, max: u8) -> Self {
        Self {
            block: if block == 0 { 1 } else { block },
            close,
            min_close_ppm,
            max,
        }
    }

    /// Exact equality.
    pub const EXACT: Self = Self::new(1, 0, 1_000_000, 0);
}

/// Guarantee G3: preview golden images on every platform. Calibrated in M4
/// (`docs/M4_RASTER_PREVIEW.md` §3): single pixels; every channel within
/// 2/255 on at least 99.99 % of the pixels, none off by more than 32/255.
pub const G3: Tolerance = Tolerance::new(1, 2, 999_900, 32);

/// How two images compare, block by block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Comparison {
    /// Blocks compared (pixels, for a block size of 1).
    pub pixels: u64,
    /// Blocks whose channels all differ by at most the tolerance's `close`.
    pub close: u64,
    /// Blocks that differ at all.
    pub different: u64,
    /// Largest difference of any channel of any block (of 255).
    pub max_diff: u8,
}

impl Comparison {
    /// Close pixels per million.
    pub fn close_ppm(&self) -> u64 {
        (self.close * 1_000_000)
            .checked_div(self.pixels)
            .unwrap_or(1_000_000)
    }

    /// Whether the comparison is within `tolerance`.
    pub fn within(&self, tolerance: Tolerance) -> bool {
        self.close_ppm() >= u64::from(tolerance.min_close_ppm) && self.max_diff <= tolerance.max
    }
}

impl fmt::Display for Comparison {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} of {} blocks differ, {:.4} % close, max channel difference {}",
            self.different,
            self.pixels,
            self.close_ppm() as f64 / 10_000.0,
            self.max_diff
        )
    }
}

/// Compares two images with the block size and the `close` limit of
/// `tolerance`. `None` if the sizes differ.
pub fn compare(a: &RgbaImage, b: &RgbaImage, tolerance: Tolerance) -> Option<Comparison> {
    if (a.width, a.height) != (b.width, b.height)
        || a.pixels.len() != b.pixels.len()
        || a.pixels.len() != a.width as usize * a.height as usize * 4
    {
        return None;
    }
    let block = usize::from(tolerance.block.max(1));
    let (width, height) = (a.width as usize, a.height as usize);
    let mut result = Comparison {
        pixels: 0,
        close: 0,
        different: 0,
        max_diff: 0,
    };
    for top in (0..height).step_by(block) {
        for left in (0..width).step_by(block) {
            let (bottom, right) = ((top + block).min(height), (left + block).min(width));
            let count = ((bottom - top) * (right - left)) as u64;
            let (mut sum_a, mut sum_b) = ([0u64; 4], [0u64; 4]);
            for y in top..bottom {
                let row = (y * width + left) * 4..(y * width + right) * 4;
                for (pa, pb) in a.pixels[row.clone()]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(b.pixels[row].as_chunks::<4>().0.iter())
                {
                    for channel in 0..4 {
                        sum_a[channel] += u64::from(pa[channel]);
                        sum_b[channel] += u64::from(pb[channel]);
                    }
                }
            }
            // Difference of the rounded means of the block.
            let diff = (0..4)
                .map(|channel| {
                    let mean_a = (sum_a[channel] * 2 + count) / (count * 2);
                    let mean_b = (sum_b[channel] * 2 + count) / (count * 2);
                    mean_a.abs_diff(mean_b)
                })
                .max()
                .unwrap_or(0);
            let diff = u8::try_from(diff).unwrap_or(u8::MAX);
            result.pixels += 1;
            if diff <= tolerance.close {
                result.close += 1;
            }
            if diff > 0 {
                result.different += 1;
            }
            result.max_diff = result.max_diff.max(diff);
        }
    }
    Some(result)
}

/// Whether `actual` is within `tolerance` of `expected`, with the
/// comparison for the message. `None` if the sizes differ.
pub fn check(
    expected: &RgbaImage,
    actual: &RgbaImage,
    tolerance: Tolerance,
) -> Option<(bool, Comparison)> {
    let comparison = compare(expected, actual, tolerance)?;
    Some((comparison.within(tolerance), comparison))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(pixels: &[[u8; 4]]) -> RgbaImage {
        RgbaImage::new(pixels.len() as u32, 1, pixels.concat()).unwrap()
    }

    #[test]
    fn counts_close_and_different_pixels() {
        let a = image(&[[0, 0, 0, 255], [100, 100, 100, 255], [9, 9, 9, 255]]);
        let b = image(&[[0, 0, 0, 255], [102, 100, 99, 255], [9, 79, 9, 255]]);
        let c = compare(&a, &b, Tolerance::new(1, 2, 0, 0)).unwrap();
        assert_eq!((c.pixels, c.close, c.different, c.max_diff), (3, 2, 2, 70));
        assert!(!c.within(G3));
        assert!(c.within(Tolerance::new(1, 2, 600_000, 70)));
        assert!(compare(&a, &image(&[[0; 4]]), G3).is_none());
        assert!(check(&a, &a, Tolerance::EXACT).unwrap().0);
    }

    #[test]
    fn blocks_average_before_comparing() {
        // Two pixels a shade apart each way average to the same block; the
        // partial block at the right edge is averaged over its own pixel.
        let a = image(&[[100, 0, 0, 255], [0, 0, 0, 255], [7, 7, 7, 255]]);
        let b = image(&[[0, 0, 0, 255], [100, 0, 0, 255], [7, 7, 7, 255]]);
        let blocks = compare(&a, &b, Tolerance::new(2, 0, 0, 0)).unwrap();
        assert_eq!(
            (blocks.pixels, blocks.different, blocks.max_diff),
            (2, 0, 0)
        );
        let pixels = compare(&a, &b, Tolerance::new(1, 0, 0, 0)).unwrap();
        assert_eq!(
            (pixels.pixels, pixels.different, pixels.max_diff),
            (3, 2, 100)
        );
    }
}
