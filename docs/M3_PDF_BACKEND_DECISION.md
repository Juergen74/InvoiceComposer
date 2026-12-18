# M3 — PDF Back End Decision Record

Date: 2026-12-18 · Status: **proposed — pdf-writer kept**, for Jonny's review
(M0 question Q1, `ARCHITECTURE.md` §12; `TECHNOLOGY_ASSESSMENT.md` §5.2)

## 1. Decision

`composer-pdf` writes PDF/A-3b with **pdf-writer 0.16** plus a small own
writer on top of it (fonts, images, XMP, attachment), with **subsetter 0.2**
for font subsetting and **miniz_oxide 0.9** for Flate compression. krilla is
not adopted.

All nine spike items were demonstrated with pdf-writer, none of them was
disproportionately difficult, and every generated file is `Compliant` according
to StrictPDF v1.0.0. The rule "reassess krilla before building a substantial
custom back end" therefore did not trigger: the whole writer is about 1,500
lines including its unit tests (`crates/composer-pdf/src`), within the
1.5–2.5k lines the technology assessment estimated.

## 2. Evidence: the nine spike items

Each fixture is built in `crates/composer-pdf/tests/common/mod.rs`, written by
`write_pdf`, and validated by `strictpdf::validate_pdfa3b` in
`tests/pdfa.rs` (`every_fixture_is_pdfa_3b_compliant`).

| # | Item | Fixture | Result |
|---|---|---|---|
| 1 | TrueType embedding and subsetting | `truetype` (Lato) | `CIDFontType2` + `FontFile2`, `CIDToGIDMap /Identity`, subset tag; program < ¼ of the font. StrictPDF `Compliant` |
| 2 | CFF embedding and subsetting | `cff` (Source Sans 3 Regular + Bold) | `CIDFontType0` + `FontFile3 /CIDFontType0C` (the subsetter turns name-keyed CFF into CID-keyed CFF). `Compliant` |
| 2 | … with the local Rotis faces | `tests/rotis.rs` (ignored, local) | RotisSemiSansStd and -Bold (CFF, `fsType` 4) embedded as subsets, with the Factur-X attachment. `Compliant`, text extracted, byte-identical on a second run. Run 2026-12-18 against InvoiceTool's files; Rotis is not committed |
| 3 | ToUnicode | all text fixtures | `text_is_extracted_through_to_unicode` decodes every `TJ` through the `ToUnicode` maps and compares with the input; Poppler's `pdftotext` and `pdffonts` (emb/sub/uni = yes) agree, including umlauts, ß, €, the "fi" ligature and kerned "AVATAR" |
| 4 | PNG with transparency | `png` | RGBA PNG → `DeviceRGB` image + 8-bit `SMask`; opaque grey PNG without mask; page transparency group. `Compliant` |
| 5 | Vector paths | `paths` | `m l c h`, both fill rules (`f`, `f*`, `B`, `B*`), stroke, rectangles, lines. `Compliant` |
| 6 | PDF/A-3b metadata, sRGB output intent | all fixtures | XMP with `pdfaid:part 3`, `conformance B`, dc/xmp/pdf properties mirrored in Info; `GTS_PDFA1` output intent with the sRGB v2 "magic" ICC profile (CC0, the one InvoiceTool uses) |
| 7 | Factur-X XMP extension | `combined` | PDF/A extension schema for `urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#` + `fx:DocumentType/DocumentFileName/Version/ConformanceLevel`, in the form of the Factur-X example (as InvoiceTool's `facturx.rs`) |
| 8 | Associated XML attachment | `combined` | Filespec with `/F`, `/UF`, `/AFRelationship /Alternative`, `EmbeddedFile /Subtype /text#2Fxml` with `/Params /Size /ModDate`, listed in the catalog `/AF` and the `EmbeddedFiles` name tree. Extracted bytes equal the input (`the_factur_x_attachment_is_associated_and_unchanged`); `pdfdetach` lists `factur-x.xml` |
| 9 | StrictPDF `Compliant` for the combined document | `combined` | `Compliant`: TrueType + CFF + bold, PNG with alpha, paths, metadata, output intent, Factur-X XMP and attachment on one page |

`strictpdf_rejects_broken_copies` proves the harness: a copy with
`pdfaid:part 2` or without the output intent is not `Compliant`.

## 3. Determinism (guarantee G1)

- Two runs in one process give identical bytes for every fixture.
- The fixtures' bytes are committed (`tests/expected/*.pdf`) and compared on
  Linux, Windows and macOS in CI; locally, debug and release builds and the
  MSRV toolchain (1.95) produce the committed bytes.
- How: object numbers in one fixed traversal order; `BTreeMap`/`Vec` only;
  every number quantised to 1/10 000 before it is written (`units.rs`, no
  exponent notation, no `-0`); dates only from `PdfOptions`; the trailer `/ID`
  is a 128-bit FNV-1a of all objects before it; subset tags hash the font and
  its glyph set; compression level fixed in the pure-Rust `miniz_oxide`;
  `Producer` carries no version number.

## 4. Why not krilla

krilla 0.8.2 would have saved the font and image code, but:

- it writes the XMP packet itself and has no way to add the Factur-X
  extension schema and `fx:` properties (checked in the 0.8.2 source during
  M0); a second library would have to rewrite the finished file, which is the
  overlay approach InvoiceComposer replaces;
- it fixes the output-intent identifiers, and its own PDF/A export checks
  overlap with StrictPDF, which stays the authority;
- with pdf-writer none of the difficult items needed more than a few dozen
  lines, so krilla's convenience buys little.

The choice stays isolated in `composer-pdf`: switching later changes no other
crate.

## 5. Known limits, for later milestones

- **ToUnicode maps one text per glyph** (tracked limitation L1 in the
  roadmap). If two different texts use the same glyph (for example a font
  whose no-break space shares the space glyph), the first one seen is
  extracted for both. The fixtures prove correct extraction for their own
  input only. Fixable with an extra CID per (glyph, text) pair for TrueType
  or `/ActualText`; revisited when text requirements grow (M5 at the latest).
- **Fonts whose licence forbids subsetting** (`fsType` bit 8) are embedded with
  all glyphs, but still pass through the subsetter, which converts CFF to the
  CID form. None of the fonts used so far sets this bit.
- **PNG colour profiles** (`iCCP`, `gAMA`, `cHRM`) are ignored (tracked
  limitation L2): samples are taken as sRGB, and the output intent does not
  convert them, so an image authored in another colour space prints with
  shifted colours. M5 makes the assumption visible to theme authors; later,
  supported profiles are converted. 16-bit PNGs are reduced to 8 bits.
- **No opacity, clipping, gradients, JPEG** yet; the display list does not
  produce them. They are additions to `content.rs` when M5 needs them.
- **`StemV`** is not stored in OpenType fonts; it is estimated from the
  weight class, as common producers do.
