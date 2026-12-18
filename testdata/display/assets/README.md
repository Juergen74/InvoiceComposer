# Display-list test assets

Used by `../fixtures.rs` (the display lists shared by the PDF writer, the
raster preview and the PDF-vs-preview comparison).

- `logo-rgba.png` — 240 × 96 RGBA: transparent background, a half-transparent
  ring, an opaque core and an alpha gradient. Drawn with Pillow for these
  tests; no third-party artwork.
- `stripes-gray.png` — 64 × 64 opaque greyscale stripes, drawn the same way.

The fonts come from `crates/composer-core/tests/fonts` (OFL).
