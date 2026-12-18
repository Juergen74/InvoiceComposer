//! Raster images: PNG decoded once, for both back ends
//! (`docs/ARCHITECTURE.md` §6.2, §8.3).
//!
//! A [`RasterImage`] holds 8-bit samples, grey or RGB, and an optional
//! separate alpha channel. The PDF writer re-encodes the samples as a Flate
//! image and the alpha as its `SMask`; the raster preview (M4) draws the same
//! samples. Neither back end decodes PNG itself.
//!
//! Every PNG colour type and bit depth is accepted: palettes are expanded,
//! 1/2/4-bit grey is scaled to 8 bits, 16-bit samples are reduced to their
//! high byte, and a `tRNS` colour key becomes an alpha channel. An alpha
//! channel that is fully opaque everywhere is dropped. Colour profile chunks
//! (`iCCP`, `gAMA`, `cHRM`, `sRGB`) are ignored: samples are taken as sRGB,
//! the colour space of the whole document.
//!
//! The `png` crate is used only in this module.

use std::fmt;
use std::io::Cursor;
use std::sync::Arc;

/// Largest width or height accepted, in pixels.
pub const MAX_DIMENSION: u32 = 16_384;

/// Largest decoded size accepted, in bytes (samples plus alpha).
pub const MAX_DECODED_BYTES: usize = 128 << 20;

/// Colour channels of a [`RasterImage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageColor {
    /// One grey sample per pixel.
    Gray,
    /// Red, green and blue samples per pixel.
    Rgb,
}

impl ImageColor {
    /// Samples per pixel.
    pub const fn channels(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::Rgb => 3,
        }
    }
}

/// A decoded raster image with 8-bit samples.
///
/// Cloning is cheap (shared). Two images are equal when their pixels are.
#[derive(Clone, PartialEq, Eq)]
pub struct RasterImage {
    inner: Arc<Inner>,
}

#[derive(PartialEq, Eq)]
struct Inner {
    width: u32,
    height: u32,
    color: ImageColor,
    samples: Vec<u8>,
    alpha: Option<Vec<u8>>,
    fingerprint: u64,
}

impl RasterImage {
    /// Decodes a PNG file.
    pub fn from_png(bytes: &[u8]) -> Result<Self, ImageError> {
        let mut decoder = png::Decoder::new_with_limits(
            Cursor::new(bytes),
            png::Limits {
                bytes: MAX_DECODED_BYTES,
            },
        );
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(ImageError::png)?;
        let (width, height) = {
            let info = reader.info();
            (info.width, info.height)
        };
        if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(ImageError::Size { width, height });
        }
        let size = reader
            .output_buffer_size()
            .filter(|&size| size <= MAX_DECODED_BYTES)
            .ok_or(ImageError::Size { width, height })?;
        let mut buffer = vec![0; size];
        let output = reader.next_frame(&mut buffer).map_err(ImageError::png)?;
        if output.bit_depth != png::BitDepth::Eight {
            return Err(ImageError::Png {
                message: format!("unexpected output bit depth {:?}", output.bit_depth),
            });
        }
        let (color, has_alpha) = match output.color_type {
            png::ColorType::Grayscale => (ImageColor::Gray, false),
            png::ColorType::GrayscaleAlpha => (ImageColor::Gray, true),
            png::ColorType::Rgb => (ImageColor::Rgb, false),
            png::ColorType::Rgba => (ImageColor::Rgb, true),
            png::ColorType::Indexed => {
                return Err(ImageError::Png {
                    message: "palette was not expanded".into(),
                });
            }
        };
        let channels = color.channels() + usize::from(has_alpha);
        let row = width as usize * channels;
        let pixels = width as usize * height as usize;
        let mut samples = Vec::with_capacity(pixels * color.channels());
        let mut alpha = Vec::with_capacity(if has_alpha { pixels } else { 0 });
        for line in buffer.chunks(output.line_size).take(height as usize) {
            let Some(line) = line.get(..row) else {
                return Err(ImageError::Png {
                    message: "short scan line".into(),
                });
            };
            if has_alpha {
                for pixel in line.chunks_exact(channels) {
                    let (color_samples, a) = pixel.split_at(channels - 1);
                    samples.extend_from_slice(color_samples);
                    alpha.extend_from_slice(a);
                }
            } else {
                samples.extend_from_slice(line);
            }
        }
        if samples.len() != pixels * color.channels() {
            return Err(ImageError::Png {
                message: "image data is incomplete".into(),
            });
        }
        let alpha = (has_alpha && alpha.iter().any(|&a| a != u8::MAX)).then_some(alpha);
        Ok(Self::assemble(width, height, color, samples, alpha))
    }

    /// An image from 8-bit samples, row by row, top to bottom, and an
    /// optional alpha channel (one byte per pixel). `None` if the sizes do
    /// not match or a dimension is zero or larger than [`MAX_DIMENSION`].
    pub fn from_samples(
        width: u32,
        height: u32,
        color: ImageColor,
        samples: Vec<u8>,
        alpha: Option<Vec<u8>>,
    ) -> Option<Self> {
        if width == 0 || height == 0 || width > MAX_DIMENSION || height > MAX_DIMENSION {
            return None;
        }
        let pixels = width as usize * height as usize;
        if samples.len() != pixels * color.channels()
            || alpha.as_ref().is_some_and(|alpha| alpha.len() != pixels)
        {
            return None;
        }
        Some(Self::assemble(width, height, color, samples, alpha))
    }

    fn assemble(
        width: u32,
        height: u32,
        color: ImageColor,
        samples: Vec<u8>,
        alpha: Option<Vec<u8>>,
    ) -> Self {
        let mut hash = Fnv1a::new();
        hash.write(&width.to_be_bytes());
        hash.write(&height.to_be_bytes());
        hash.write(&[color.channels() as u8]);
        hash.write(&samples);
        if let Some(alpha) = &alpha {
            hash.write(b"alpha");
            hash.write(alpha);
        }
        Self {
            inner: Arc::new(Inner {
                width,
                height,
                color,
                samples,
                alpha,
                fingerprint: hash.finish(),
            }),
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.inner.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.inner.height
    }

    /// Grey or RGB.
    pub fn color(&self) -> ImageColor {
        self.inner.color
    }

    /// The colour samples, row by row from the top, without padding.
    pub fn samples(&self) -> &[u8] {
        &self.inner.samples
    }

    /// The alpha channel, one byte per pixel; `None` if the image is opaque.
    pub fn alpha(&self) -> Option<&[u8]> {
        self.inner.alpha.as_deref()
    }

    /// A 64-bit FNV-1a hash of size, colour and pixels. Identifies the image
    /// in display list dumps; not a security property.
    pub fn fingerprint(&self) -> u64 {
        self.inner.fingerprint
    }
}

impl fmt::Debug for RasterImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RasterImage")
            .field("width", &self.inner.width)
            .field("height", &self.inner.height)
            .field("color", &self.inner.color)
            .field("alpha", &self.inner.alpha.is_some())
            .finish()
    }
}

/// Colour information in a PNG that [`RasterImage::from_png`] ignores
/// (tracked limitation L2): the samples are always taken as sRGB.
///
/// Empty when the file declares sRGB (`sRGB` chunk) or declares nothing.
/// Otherwise names each chunk that would change the colours if it were
/// honoured: `iCCP` (an embedded ICC profile), `gAMA` with a gamma other
/// than sRGB's 1/2.2 (45 455), and `cHRM`. Theme loading reports these to
/// the theme author, so a logo authored in another colour space is noticed.
pub fn ignored_color_chunks(bytes: &[u8]) -> Result<Vec<&'static str>, ImageError> {
    let decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: MAX_DECODED_BYTES,
        },
    );
    let reader = decoder.read_info().map_err(ImageError::png)?;
    let info = reader.info();
    let mut chunks = Vec::new();
    if info.srgb.is_some() {
        return Ok(chunks);
    }
    if info.icc_profile.is_some() {
        chunks.push("iCCP");
    }
    if info
        .gama_chunk
        .is_some_and(|gamma| gamma.into_scaled() != 45_455)
    {
        chunks.push("gAMA");
    }
    if info.chrm_chunk.is_some() {
        chunks.push("cHRM");
    }
    Ok(chunks)
}

/// Why an image could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageError {
    /// Not a PNG file, or a damaged one.
    Png {
        /// The decoder's message.
        message: String,
    },
    /// Zero, or larger than [`MAX_DIMENSION`] or [`MAX_DECODED_BYTES`].
    Size {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
}

impl ImageError {
    fn png(error: png::DecodingError) -> Self {
        match error {
            png::DecodingError::LimitsExceeded => Self::Png {
                message: format!("decoded image larger than {MAX_DECODED_BYTES} bytes"),
            },
            other => Self::Png {
                message: other.to_string(),
            },
        }
    }
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Png { message } => write!(f, "not a readable PNG image: {message}"),
            Self::Size { width, height } => write!(
                f,
                "image size {width} × {height} is empty or larger than \
                 {MAX_DIMENSION} pixels a side or {MAX_DECODED_BYTES} bytes decoded"
            ),
        }
    }
}

impl std::error::Error for ImageError {}

struct Fnv1a(u64);

impl Fnv1a {
    const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    const fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal PNG encoder for the tests: stored (uncompressed) deflate.
    fn png(width: u32, height: u32, color_type: u8, bit_depth: u8, rows: &[Vec<u8>]) -> Vec<u8> {
        fn crc(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &byte in data {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 {
                        (crc >> 1) ^ 0xEDB8_8320
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend_from_slice(data);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crc(&body).to_be_bytes());
        }
        let mut raw = Vec::new();
        for row in rows {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let mut zlib = vec![0x78, 0x01, 1];
        let len = raw.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw);
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in &raw {
            a = (a + u32::from(byte)) % 65521;
            b = (b + a) % 65521;
        }
        zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        header.extend_from_slice(&[bit_depth, color_type, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &header);
        chunk(&mut out, b"IDAT", &zlib);
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn rgba_png_splits_samples_and_alpha() {
        let bytes = png(2, 1, 6, 8, &[vec![255, 0, 0, 255, 0, 0, 255, 128]]);
        let image = RasterImage::from_png(&bytes).unwrap();
        assert_eq!((image.width(), image.height()), (2, 1));
        assert_eq!(image.color(), ImageColor::Rgb);
        assert_eq!(image.samples(), &[255, 0, 0, 0, 0, 255]);
        assert_eq!(image.alpha(), Some(&[255, 128][..]));
    }

    #[test]
    fn opaque_alpha_is_dropped_and_grey_is_kept() {
        let bytes = png(2, 1, 4, 8, &[vec![10, 255, 20, 255]]);
        let image = RasterImage::from_png(&bytes).unwrap();
        assert_eq!(image.color(), ImageColor::Gray);
        assert_eq!(image.samples(), &[10, 20]);
        assert_eq!(image.alpha(), None);
    }

    #[test]
    fn sixteen_bit_and_one_bit_become_eight_bit() {
        let bytes = png(1, 1, 2, 16, &[vec![0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC]]);
        let image = RasterImage::from_png(&bytes).unwrap();
        assert_eq!(image.samples(), &[0x12, 0x56, 0x9A]);
        let bytes = png(8, 1, 0, 1, &[vec![0b1010_0000]]);
        let image = RasterImage::from_png(&bytes).unwrap();
        assert_eq!(image.samples(), &[255, 0, 255, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn broken_and_empty_images_are_errors() {
        assert!(matches!(
            RasterImage::from_png(b"not a png"),
            Err(ImageError::Png { .. })
        ));
        assert!(RasterImage::from_samples(0, 1, ImageColor::Gray, vec![], None).is_none());
        assert!(RasterImage::from_samples(1, 1, ImageColor::Rgb, vec![1], None).is_none());
        let a = RasterImage::from_samples(1, 1, ImageColor::Gray, vec![1], Some(vec![9])).unwrap();
        let b = RasterImage::from_samples(1, 1, ImageColor::Gray, vec![1], Some(vec![9])).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.fingerprint(), b.fingerprint());
    }
}
