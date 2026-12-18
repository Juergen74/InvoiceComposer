# InvoiceComposer — Technology Assessment

Status: **M0 accepted with corrections** (2026-12-18, see `M0_REVIEW_DECISIONS.md`). Versions, dates and licences
were taken from crates.io on 2026-12-18; source was read where a claim matters
(noted). **No dependency is added in M0.** Each choice below is a proposal; the
risky ones are confirmed by a spike milestone before they are relied on.

Selection criteria, in order: (1) correctness and suitability for PDF/A-3b,
(2) reproducibility and testability (the guarantees G1–G3 in `ARCHITECTURE.md` §6.6), (3) pure Rust / no native libraries in the
library crates, (4) small dependency footprint, (5) permissive licence
(MIT/Apache-2.0/BSD/Zlib), (6) maintenance activity. Familiarity is not a criterion.

## 1. Summary of proposals

| Area | Proposal | Alternatives considered |
|---|---|---|
| PDF writing | **pdf-writer** 0.16 + own small writer — *initial candidate*, kept after the M3 spike (`M3_PDF_BACKEND_DECISION.md`) | **krilla** 0.8 (designated alternative); lopdf 0.48, printpdf 0.13, typst |
| Font parsing, metrics, outlines | **skrifa** 0.50 (fontations) | ttf-parser 0.25, swash |
| Text shaping | **harfrust** 0.16 | rustybuzz 0.20 (superseded), swash, no shaping |
| Text layout (wrapping) | **own** (small: spaces + newlines) | parley 0.14, cosmic-text 0.19 |
| Font subsetting | **subsetter** 0.2 | embed full fonts (as InvoiceTool today) |
| SVG | **usvg** 0.51 with `default-features = false`, converted to own paths | krilla-svg, resvg, own parser |
| Raster images | **png** 0.18 (+ **zune-jpeg** later) | image 0.25 |
| Preview rasteriser | **tiny-skia** 0.12 (CPU) | vello_cpu 0.5, vello (GPU), egui painter, PDFium |
| Compression | **flate2** 1.1 with the pure-Rust miniz_oxide backend | — |
| Theme/model serialisation | **serde** + **serde_json** | quick-xml, toml |
| Hash for IDs | **sha2** 0.11 (already used by InvoiceTool) | md5 |
| XMP | own string builder (small, fixed packet) or **xmp-writer** 0.3 | — |
| PDF/A validation | **StrictPDF** v1.0.0 (tests; optional facade feature) | — (veraPDF/Java excluded) |
| PDF→pixels test oracle (dev only) | **hayro** 0.10 | PDFium in CI |
| GUI for the designer | decide at M6; **egui/eframe** is the low-risk default | iced, Slint, Tauri, own winit+softbuffer |

## 2. Preview rendering options

| Option | How | Pros | Cons | Verdict |
|---|---|---|---|---|
| **CPU rasteriser on the display list** (tiny-skia) | Draw glyph outlines, paths, rects, images into an RGBA buffer; GUI shows it as a texture | Pure Rust, small, reproducible (within the G3 tolerance across platforms), same fonts/glyphs as the PDF, works headless (tests, CI), GUI-independent, fast enough for one A4 page (ms) | Must implement drawing of each primitive (small: 5 primitive kinds); anti-aliasing differs slightly from PDF viewers | **Proposed** |
| CPU rasteriser vello_cpu 0.5 | Same idea, newer Linebender engine | Faster, modern, active | Young API (0.x, frequent breaking releases), larger | Keep as fallback; tiny-skia is mature and sufficient |
| GPU renderer (vello on wgpu) | Upload paths to GPU | Very fast, smooth zoom | Large dependency tree (wgpu), driver differences, output varies by GPU/driver, needs a window/GPU in tests | Not justified for single pages |
| Draw with the GUI toolkit's painter (e.g. egui shapes + egui text) | Map display list to GUI shapes | No extra crate | Text would be rendered with the toolkit's font system, not our fonts/glyph positions → preview ≠ PDF; ties preview to one GUI | Rejected |
| Rasterise the generated PDF (PDFium, today's InvoiceTool approach; or hayro) | PDF → pixels | Shows exactly "a" PDF rendering | Needs a PDF interpreter (PDFium is a bundled C++ library with notarisation/bundling burden); no element inspection; it is the "general PDF viewer" the brief does not want | Rejected for the product; hayro used as a **test oracle** only |
| Platform 2D APIs (CoreGraphics, Direct2D, Cairo) | Native drawing | Native quality | Three implementations, macOS-specific code, output varies by OS | Rejected |

## 3. GUI options (application only)

The preview component produces an RGBA image and hit-test answers; any GUI can
host it. The GUI decision therefore only affects the designer app and can be
taken at M6 with a prototype.

| Framework | Model | Licence | Fit | Notes |
|---|---|---|---|---|
| **egui / eframe** 0.38 | Immediate mode | MIT/Apache | Good: forms, sliders, colour pickers, image texture display, drag handles are easy | InvoiceTool already uses egui 0.37, so showing the preview image inside InvoiceTool is trivial (the designer itself stays a separate app, Q8). Look is "tool-like" |
| iced 0.14 | Elm-style retained | MIT | Good structure for a document editor; canvas widget for overlays | Fewer ready-made widgets (colour picker, file dialogs via rfd); last release a year ago |
| Slint 1.19 | Declarative markup + Rust | GPL-3 / royalty-free (with attribution conditions) / commercial | Polished native-looking UI | Licence conditions need review for distribution; extra DSL |
| Tauri (webview + Rust) | HTML/JS UI | MIT/Apache | Rich UI quickly | Brings a JS front end and webview differences per OS; preview image transfer over IPC; most dependencies of all options |
| Own minimal window (winit 0.30 + softbuffer 0.4) | Blit pixels into a window | MIT/Apache | Ideal for a **standalone preview window** (debug viewer, CLI `--view`) | No widgets: not suitable for the designer itself |

Recommendation: build the preview component and a minimal winit+softbuffer
viewer (useful for development and for checking a PDF-free preview path) early;
choose the designer GUI at M6 after a one-week prototype (decided, Q11: no GUI
dependency before M6; egui is a reasonable candidate). The designer stays an
independent app (Q8); InvoiceTool reuses the library and the preview API, not
the designer.

## 4. Font handling and text shaping

### 4.1 Requirements

TTF and OTF (TrueType and CFF outlines; InvoiceTool's Rotis faces are CFF),
regular/bold pairing, Unicode, embedding in PDF with subsetting, identical
metrics in layout, PDF and preview, embedding-permission check, no system fonts.

### 4.2 Candidates

| Crate | Version / date / licence | Role | Assessment |
|---|---|---|---|
| **skrifa** (fontations, Google) | 0.50.0, 2026-11, MIT/Apache | Parse tables, charmap, advances, glyph outlines (TrueType + CFF/CFF2) through a pen API | Proposed. InvoiceTool already uses skrifa (0.45) for metrics; outlines feed both the rasteriser and nothing else. Very actively maintained |
| ttf-parser | 0.25.1, 2024-11, MIT/Apache | Same role | Mature but development moved to fontations; would duplicate skrifa |
| **harfrust** | 0.16.2, 2026-11, MIT | OpenType shaping (HarfBuzz port on read-fonts) | Proposed: kerning, ligatures, correct GSUB/GPOS; same font stack as skrifa; krilla, usvg and parley use it |
| rustybuzz | 0.20.1, 2024-11, MIT | Shaping (older port on ttf-parser) | Superseded by harfrust |
| swash | 0.2.11, MIT/Apache | Shaping + scaling | Less complete shaping, overlaps skrifa |
| No shaping (cmap + advance widths) | — | InvoiceTool today | Simplest, but no kerning → visibly worse typography for a product whose purpose is document design. Could be M1's first step, with shaping added in M2 |
| parley / cosmic-text | 0.14 / 0.19 | Full rich-text layout with font fallback | Too much: system font discovery, fallback and bidi make output environment-dependent. We need a few hundred lines of wrapping on top of shaping |
| **subsetter** (typst) | 0.2.6, 2026-06, MIT/Apache | Subset TrueType and CFF fonts for PDF | Proposed: smaller PDFs (Rotis full embedding today), used in production by typst/krilla. Fallback if a font fails to subset: embed the full font (still valid PDF/A) |

### 4.3 Design consequences

- One `FontFace` type wraps the font bytes and provides: charmap, advances,
  shaping (harfrust), outlines (skrifa), embedding permission. Layout, PDF and
  raster all use it, so metrics cannot diverge.
- Glyph IDs, not characters, flow into the display list.
- Font bytes come only from the theme folder or from files the user supplies
  for a theme's described fonts. Bundled example themes use SIL OFL fonts
  (e.g. Source Sans 3, Inter, Noto Sans) so the InvoiceComposer repository can
  be public; commercial fonts are only ever user-supplied and are not exported
  with a theme unless the user confirms the right to distribute them.
- Embedding rights (OS/2 `fsType`) are verified at PDF export; fonts that
  cannot legally be embedded are rejected (`ARCHITECTURE.md` §5.1).

## 5. PDF generation

### 5.1 Candidates

| Crate | Version / date / licence | Level | Assessment |
|---|---|---|---|
| **pdf-writer** (typst) | 0.16.0, 2026-12, MIT/Apache | Low-level, write-only, typed object writers (catalog, pages, fonts, XObjects, file specs incl. `AFRelationship`, output intents, metadata streams) | **Initial candidate.** Full control over every object, which is what PDF/A-3b + Factur-X need; byte-reproducible output; tiny dependency set; battle-tested by typst. We write fonts/images/XMP ourselves (~1.5–2.5k lines estimated) |
| krilla | 0.8.2, 2026-06, MIT/Apache | High-level on pdf-writer: glyph runs, paths, images, subsetting, SVG (krilla-svg), PDF/A-1…4 export modes with built-in rule checks, embedded files with `AssociationKind` | **Designated alternative**, less work. **But** (verified in the 0.8.2 source): krilla generates the XMP packet itself and offers no way to add a custom XMP extension schema, so Factur-X's `fx:` properties would need a second library to rewrite the file afterwards (as InvoiceTool does with lopdf today). It also fixes the output-intent identifier to "Custom"/"sRGB", and it is a 0.x API with breaking releases |
| lopdf | 0.48.0, 2026-12, MIT | Object model read/write | Good for editing existing PDFs (InvoiceTool's use case); for generation it offers no font/text help and no subsetting. Not needed once we generate from scratch |
| printpdf | 0.13.4, 2026-12, MIT AND BSD-3-Clause | High-level on lopdf, plus its own HTML-ish layout | Larger, mixes layout concerns, PDF/A support is less rigorous |
| typst (as a library) | 0.15.1, Apache-2.0 | Full typesetting system | Excellent output, but a markup language and a huge dependency; "general-purpose publishing system" the brief excludes |

### 5.2 Decision path

No irreversible decision is taken in M0. `pdf-writer` is the initial candidate,
`krilla` the alternative. The **M3 feasibility spike** must demonstrate, with
`pdf-writer`, every item below; each ends in a PDF that StrictPDF reports
`Compliant`:

1. TrueType font embedding and subsetting.
2. CFF font embedding and subsetting, including a **locally supplied Rotis
   font** (user-provided, never committed).
3. Correct ToUnicode extraction (extracted text equals the input strings).
4. PNG with transparency (SMask).
5. Vector paths.
6. PDF/A-3b metadata (XMP identification) and sRGB output intent.
7. Factur-X XMP extension schema and `fx:` properties.
8. Associated XML attachment (`/AF`, `EmbeddedFiles`, `AFRelationship`,
   MIME subtype, `/Params`), extracted bytes equal to the input.
9. A StrictPDF `Compliant` result for the combined document.

If any item is disproportionately difficult with `pdf-writer`, **reassess krilla
before implementing a substantial custom PDF back end** — including how the
Factur-X XMP extension would be added (krilla 0.8.2 has no custom-XMP hook) —
and record the outcome in a decision record. Either way the display list
isolates the choice: only `composer-pdf` changes.

### 5.3 PDF/A-3b specifics checked against StrictPDF

StrictPDF evaluates all 146 rules of the veraPDF PDF/A-3B profile plus
supplementary ISO checks. The items most likely to bite a new writer, and
therefore covered by dedicated fixtures:

- Font program vs `W` widths consistency; no `.notdef` references; CIDSet
  absent or complete; ToUnicode well-formed.
- XMP: `pdfaid` part/conformance, extension schema description for every
  non-predefined property (`fx:`), Info dictionary ⇔ XMP consistency.
- Output intent present and its ICC profile valid; device colour use only with it.
- Embedded file: `/AFRelationship`, `/Subtype`, `/Params/ModDate`, referenced
  from `/AF`; MIME type syntax (`text#2Fxml`).
- Transparency: SMask images ⇒ page group / blending colour space rules.
- Trailer `/ID`; no encryption; header version consistent with features used.

## 6. SVG rendering

Logos are the main use. Supporting all of SVG is neither needed nor safe
(themes are exchanged files).

- **usvg** 0.51 (Apache/MIT) parses SVG and normalises it to a simple tree:
  CSS resolved, shapes converted to paths, transforms flattened, units resolved.
  With `default-features = false` it has no text engine, no system-font access
  and no file-system access for fonts.
- InvoiceComposer converts that tree into its own `VectorGraphic` (paths with
  solid fill/stroke) and **rejects** anything outside the controlled subset with
  a named error:

| Supported in v1 | Rejected in v1 (error) |
|---|---|
| `path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon` (as paths) | `text` (logos must be outlined) |
| Transforms, `viewBox`, groups | Embedded raster `image` (use PNG assets instead), external references |
| Solid fill/stroke colours, fill rules, stroke width/caps/joins/dashes | Filters, masks, patterns, `foreignObject`, scripts, animation |
| Opacity on fill/stroke (transparency allowed, Q6; verified by StrictPDF) | Group opacity / blend modes (later if needed) |
| — later: linear/radial gradients, clip paths | |

- resvg (the renderer) is not needed: our rasteriser draws the converted paths.
- krilla-svg would only be relevant on the krilla path.

## 7. Raster images

- **png** 0.18 (MIT/Apache): decode PNG (8/16-bit, palette, grey, alpha).
  Output for PDF: Flate-compressed 8-bit RGB/Gray + SMask; for preview: RGBA.
  16-bit and ICC-tagged PNGs are converted/treated as sRGB (documented).
- JPEG via **zune-jpeg** only when needed (photos are rare in invoice themes).
- `image` 0.25 is not used: it pulls many codecs we do not need.

## 8. Cross-platform considerations

| Topic | Approach |
|---|---|
| Native libraries | None in the library crates (all pure Rust). InvoiceTool's PDFium dependency disappears after migration |
| Fonts | Never system fonts; only theme files → identical output on all OSes |
| Determinism of floating point | Geometry in `f32` with IEEE semantics; no transcendental functions in layout; positions quantised before emission. Display lists (G2) and PDF bytes (G1) must be identical on all three OSes (CI check) |
| Rasteriser SIMD paths | tiny-skia picks SSE2/AVX2/NEON at runtime/compile time → previews are only guaranteed visually equivalent within the G3 pixel tolerance, not pixel-identical across platforms |
| File paths | Theme paths are relative, `/`-separated, validated; no case-only differences allowed (Windows/macOS are case-insensitive) |
| Line endings | JSON parsing independent of CRLF; text content newlines normalised to `\n` at the model boundary |
| GUI | winit-based frameworks run on all three; macOS-specific APIs only behind the GUI crate if ever needed |
| Packaging | Designer app: plain binary per OS; macOS bundle and signing like InvoiceTool's scripts, but without PDFium |
| CI | Linux, Windows, macOS runners (StrictPDF/StrictInvoice use Linux + Windows; add macOS because InvoiceTool's users are on macOS) |

## 9. Dependencies and licensing

Proposed runtime dependencies of the library crates (direct):

| Crate | Licence | Used by |
|---|---|---|
| serde, serde_json | MIT OR Apache-2.0 | core |
| skrifa (→ read-fonts, font-types, bytemuck) | MIT OR Apache-2.0 | core |
| harfrust | MIT | core |
| usvg (no default features: roxmltree, svgtypes, kurbo, tiny-skia-path, …) | Apache-2.0 OR MIT | core |
| png (→ fdeflate, crc32fast, flate2) | MIT OR Apache-2.0 | core |
| pdf-writer | MIT OR Apache-2.0 | pdf |
| subsetter | MIT OR Apache-2.0 | pdf |
| flate2 (miniz_oxide backend) | MIT OR Apache-2.0 (miniz_oxide: MIT OR Zlib OR Apache-2.0) | pdf |
| sha2 | MIT OR Apache-2.0 | pdf |
| tiny-skia | BSD-3-Clause | raster |
| strictpdf (optional feature; dev-dependency) | MIT; its verification crate MIT AND BSD-3-Clause (Adobe Glyph List) | facade/tests |
| hayro (dev-dependency only) | Apache-2.0 OR MIT | tests |

Resources: sRGB v2 ICC profile from saucecontrol/Compact-ICC-Profiles (CC0),
the same file InvoiceTool ships today. Bundled theme fonts: SIL OFL only.

Licence policy: `cargo deny` with an allow-list (MIT, Apache-2.0, BSD-2/3-Clause,
Zlib, ISC, Unicode-3.0, CC0-1.0 for data), as in the sibling projects.
BSD-3-Clause (tiny-skia, AGL via StrictPDF) requires the notice in binary
distributions — collected in a `NOTICE` file. The exact transitive tree and
binary size are measured in M1/M3 with `cargo tree` and `cargo deny list`;
the target is well under InvoiceTool's current graph, which includes egui,
lopdf and pdfium-render.

Explicitly excluded: Java runtime, veraPDF, PdfCraft, PDFium in the product,
system font libraries (fontconfig etc.), C/C++ dependencies in library crates.

## 10. Risks

| Risk | Mitigation |
|---|---|
| Writing font embedding ourselves produces subtle PDF/A errors | StrictPDF on every fixture; fixtures per font type; spike in M3 before committing |
| CFF subsetting edge cases (Rotis-like fonts) | Fallback to full embedding; test with the user's real fonts locally (not committed) |
| Preview and PDF look different | Same display list + same glyph outlines; PDF-vs-preview pixel comparison in CI |
| 0.x crates break APIs (skrifa, harfrust, usvg, pdf-writer) | Pin versions; isolate each behind one module; update deliberately |
| Theme files are untrusted input | Strict parsing, size limits, SVG subset, path validation, fuzzing |
| Reproducibility across OSes | Byte-compare PDFs (G1) and display-list dumps (G2) from all CI runners; previews within the G3 tolerance |
