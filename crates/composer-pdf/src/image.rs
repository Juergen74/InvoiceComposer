//! Raster images (`docs/ARCHITECTURE.md` §8.3): 8-bit `DeviceRGB` or
//! `DeviceGray` samples, Flate-compressed, with the alpha channel as an
//! `SMask` (transparency is allowed in PDF/A-3, decided in the M0 review).

use composer_core::display::{ImageColor, RasterImage};
use pdf_writer::{Chunk, Filter, Finish, Name, Ref};

/// Writes an image XObject at `id`; a soft mask, if needed, takes the next
/// reference. Returns whether the image has a soft mask.
pub(crate) fn write(chunk: &mut Chunk, image: &RasterImage, id: Ref, next: &mut Ref) -> bool {
    let width = i32::try_from(image.width()).unwrap_or(i32::MAX);
    let height = i32::try_from(image.height()).unwrap_or(i32::MAX);
    let mask = image.alpha().map(|alpha| (next.bump(), alpha));

    let samples = crate::deflate(image.samples());
    let mut xobject = chunk.image_xobject(id, &samples);
    xobject
        .width(width)
        .height(height)
        .bits_per_component(8)
        .color_space_name(match image.color() {
            ImageColor::Gray => Name(b"DeviceGray"),
            ImageColor::Rgb => Name(b"DeviceRGB"),
        });
    if let Some((mask_id, _)) = mask {
        xobject.s_mask(mask_id);
    }
    xobject.filter(Filter::FlateDecode);
    xobject.finish();

    if let Some((mask_id, alpha)) = mask {
        let alpha = crate::deflate(alpha);
        let mut soft_mask = chunk.image_xobject(mask_id, &alpha);
        soft_mask
            .width(width)
            .height(height)
            .bits_per_component(8)
            .color_space_name(Name(b"DeviceGray"));
        soft_mask.filter(Filter::FlateDecode);
    }
    mask.is_some()
}
