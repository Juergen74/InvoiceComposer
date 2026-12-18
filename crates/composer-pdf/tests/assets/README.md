# Test assets

- `logo-rgba.png` — 240 × 96 RGBA: transparent background, a half-transparent
  ring, an opaque core and an alpha gradient. Drawn with Pillow for these
  tests; no third-party artwork.
- `stripes-gray.png` — 64 × 64 opaque greyscale stripes, drawn the same way.
- `factur-x.xml` — a short CII document used as the attachment. The writer
  embeds it unchanged and never parses it; it is not a complete EN 16931
  invoice.

The fonts come from `crates/composer-core/tests/fonts` (OFL). Tests with
InvoiceTool's Rotis faces read them from a local folder and never commit them
or the PDFs made with them (`tests/rotis.rs`).
