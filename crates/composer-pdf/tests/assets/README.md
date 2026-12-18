# Test assets

- `factur-x.xml` — a short CII document used as the attachment. The writer
  embeds it unchanged and never parses it; it is not a complete EN 16931
  invoice.

The display lists, and the PNGs they place, are shared with the raster
preview's tests: `testdata/display/fixtures.rs` and
`testdata/display/assets/`. The fonts come from
`crates/composer-core/tests/fonts` (OFL). Tests with InvoiceTool's Rotis
faces read them from a local folder and never commit them or the PDFs made
with them (`tests/rotis.rs`).
