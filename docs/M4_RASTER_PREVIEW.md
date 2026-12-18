# M4 — Raster Preview Decision Record

Date: 2026-12-18 · Status: **accepted** by Jonny on 2026-12-18 (§8)
(`IMPLEMENTATION_ROADMAP.md` M4; `ARCHITECTURE.md` §6.6 G3, §7)

## 1. What M4 delivers

`composer-raster` draws one page of a `LaidOutDocument` into an RGBA8 image
and answers "what is under this point". It is the second consumer of the
display list, next to `composer-pdf`, and the facade exposes it as
`render_page`, `render_page_with` (with `RenderOptions` / `Overlays`),
`hit_test` and `tolerance`.

**No second layout, no second text shaping.** The preview never decides where
anything goes. It reads the same `LaidOutDocument` the PDF writer reads and
draws exactly its items in their painting order:

| Primitive | PDF writer (M3) | Preview (M4) |
|---|---|---|
| `GlyphRun` | `TJ` with the run's glyph ids; positions from the run's integer advances and offsets | Fills the outline of each glyph id from the run's own `FontFace` (`GlyphOutlines`, unhinted, the M2 API) at `origin.x + (advances before + x_offset) × size / upem`, `y_offset` above the baseline: the display list's own contract |
| `Rect`, `Line`, `Path` | `re`/`m l c h`, `f f* B B* S`, PDF default caps/joins | Same path, same fill rule, stroke centred, butt caps, miter joins, miter limit 10 (the PDF defaults); width 0 is a one-pixel hairline in both |
| `Image` | Image XObject (+ `SMask`) stretched to the rectangle | The decoded `RasterImage` from the document's `ImageSet`, bilinear, anti-aliased edges; samples taken as sRGB (tracked limitation L2) |

Nothing in `composer-raster` calls `wrap`, `shape`, `text_items` or any
`layout` function, and it does not depend on `composer-pdf`
(`tools/layer-check`, `deny.toml`). A primitive it does not know is an error
(`UnsupportedPrimitive`), as in the PDF writer, never a silent skip.

Paper is white, there is no colour management (display-list colours are
sRGB), the page size in pixels is each side rounded to the nearest pixel
(A4 at 150 dpi = 1240 × 1754), and at most 16 384 px a side.

### Inspection features (§7.3)

- **Overlays** (`Overlays`): element rectangles (`SourceTag::rect`), glyph-run
  baselines, page margins (passed by the caller; the display list does not
  know the theme's margins), and the highlight of one `SourceTag` (the
  designer's selection). One device pixel wide, half transparent, drawn on
  top; never part of the PDF.
- **`hit_test(page, x_mm, y_mm)`**: every `SourceTag` whose element
  rectangle, or whose drawn bounds, contain the point, topmost first, each
  tag once. Drawn bounds: glyph runs from descender to ascender over their
  advance, lines and outlines widened by half the stroke, images and
  rectangles where placed, paths within the box around their points. So a
  rule with a zero-height element rectangle is still hit on its stroke.
  Works in millimetres, independent of the scale.
- Overflow markers wait for the layout engine's warnings (M5).

## 2. Dependencies

| Crate | Where | Kind | Licence |
|---|---|---|---|
| tiny-skia 0.12 (default features off: `std`, `simd`; no `png-format`) | `composer-raster` | normal | BSD-3-Clause (+ tiny-skia-path BSD-3-Clause, arrayref BSD-2-Clause, strict-num, arrayvec, log: MIT/Apache) |
| png 0.18 | `composer-raster` | **dev only** (golden PNGs, render example) | MIT/Apache |
| hayro 0.10 (default features off) | `invoicecomposer` | **dev only** (PDF-vs-preview test) | Apache-2.0 OR MIT |

`deny.toml` gains BSD-2-Clause and BSD-3-Clause and the wrappers above;
hayro's own tree (skrifa via hayro-font, png via vello, miniz_oxide 0.8 via
hayro-syntax) is allowed as wrappers of those dev crates only.
`tools/layer-check` gains a `dev_external` list per crate: hayro and png are
permitted **only** as dev dependencies, and a test proves that hayro as a
normal dependency is rejected. BSD-3-Clause needs the notice in binary
distributions; this matters from the first shipped application (M7/M8),
like the AGL notice via StrictPDF.

## 3. Guarantee G3: calibration

**Fixed tolerance (`composer_raster::tolerance::G3`)**: compared pixel by
pixel, every channel within **2/255** on at least **99.99 %** of the pixels,
and **no channel of any pixel off by more than 32/255**.

Golden PNGs: every page of every shared display-list fixture (the M3 display
lists plus the invoice page, §5) at **72 and 150 dpi**, 16 files,
`crates/composer-raster/tests/expected`, 0.5 MB.

How it was calibrated:

| Run | Result against the goldens (rendered on Linux x86-64, SSE2 build) |
|---|---|
| Same machine, debug and release | identical (0 pixels differ) |
| `-C target-cpu=native` (AVX2, FMA, AVX-512) | identical |
| tiny-skia **without** its `simd` feature (scalar code) | identical |
| CI ubuntu-latest (x86-64), stable 1.100 and MSRV 1.95 | identical, all 16 files |
| CI windows-latest (x86-64, MSVC) | identical, all 16 files |
| CI macos-latest (Apple silicon, aarch64 NEON) | identical, all 16 files |

(CI run of commit `98ed58f`, PR #5, 2026-12-18.) So the
preview is in fact **pixel-identical on every platform tested**, including
NEON vs SSE2 and the scalar fallback: tiny-skia's pipelines are integer and
correctly rounded float code, and the preview uses no libm transcendental
function. G3 nevertheless stays a tolerance, as `ARCHITECTURE.md` §6.6
decided: identity is observed, not promised, and the tolerance keeps
headroom for a future CPU path or tiny-skia release. Promoting G3 to
pixel identity is a possible later decision (§7).

The CI numbers are printed on every run by the "Preview tolerance report"
step, so drift on a new runner or toolchain is visible before it fails.

Why these numbers and not the M0 proposal (≤ 2/255 on ≥ 99.5 %, max 32):
the proposal's 0.5 % share would let a whole missing rule through (a
0.25 mm rule across an A4 page is ≈ 0.09 % of its pixels at 150 dpi).
99.99 % (≈ 220 pixels at 150 dpi) still leaves room for edge pixels that a
future SIMD path rounds differently, while `g3_detects_small_real_changes`
proves that a text line moved by 0.1 mm and a missing table rule both fail
it. If CI ever shows a platform outside G3, the step is: look at the
difference image, and only widen the tolerance for anti-aliasing noise,
never for a geometric difference.

## 4. PDF-vs-preview comparison (§7.4)

`crates/invoicecomposer/tests/pdf_vs_preview.rs` writes every fixture as PDF,
rasterises it with hayro at 150 dpi (unhinted, no glyph bitmap cache, image
interpolation on, white background), renders the same display list with the
preview, and compares them.

**Agreed tolerance (`PDF_VS_PREVIEW`)**: on the means of **4 × 4 pixel
blocks** (0.68 mm at 150 dpi), every channel within **16/255** on at least
**99.9 %** of the blocks, none off by more than **64/255**.

Per-pixel comparison does not work between two different anti-aliasing
rasterisers: the same glyph edge is up to 87/255 apart on single pixels, on
0.1–0.6 % of the page. Averaging 4 × 4 blocks removes that noise (text
≤ 20/255 on a handful of blocks) but keeps real differences. Measured, and
identical on all three CI platforms:

| Page | Blocks differing > 16/255 | Max block difference |
|---|---|---|
| truetype, cff, paths, combined, two pages | 0 | ≤ 15 |
| invoice | 0.002 % (3 blocks of dense small text) | 20 |
| png | 0.057 % (the image edges: hayro fills an image's partial edge pixel completely, the preview anti-aliases it) | 50 |
| Rotis (local, ignored test, 8/10/14 pt) | 0 | 15 |
| *negative:* every text run moved 0.2 mm | 0.74 % | 83 |
| *negative:* 0.25 mm table rule missing | 0.18 % | 29 |
| *negative:* totals box recoloured by 24/255 | 1.36 % | 24 |

`the_comparison_catches_real_differences` asserts that the three negatives
fail. Two settings matter: hayro's glyph cache snaps glyphs to sub-pixel
steps (switched off; with it, text differed by up to 163/255), and hinting
(off in both, as `ARCHITECTURE.md` §7.2 decided).

## 5. Speed

An invoice page is not available from the layout engine before M5. The
`invoice` fixture stands in for it: `demo/many-positions.json` (36 positions,
two VAT rates, logo, banded table, totals; 222 display-list items) placed at
fixed coordinates in test code with the same `wrap`/`text_items` the layout
will use. It is a **test fixture, not a layout implementation**, and is
replaced by the real layout's output in M5/M6.

`cargo run --release -p composer-raster --example render -- <dir>` (median of
20 runs, Linux x86-64 container, 4 cores): **13 ms** for the invoice page at
150 dpi, 4–6 ms for the sparse pages (most of which is clearing and
converting 8.7 MB of pixels). Target < 50 ms: met. The example is also the
minimal CLI viewer of the roadmap (PNG files, `--dpi`, `--overlays`); a
window toolkit only arrives with the designer (M7), so `deny.toml` still bans
winit/softbuffer.

## 6. Other changes

- **Shared fixtures.** The M3 display lists moved from
  `composer-pdf/tests/common` to `testdata/display/fixtures.rs` (with the two
  PNGs), included with `#[path]` by the PDF tests, the preview tests and the
  facade's comparison. The golden PDFs are unchanged (byte-identical).
- **Errors.** `RasterError` lost `NotImplemented` and gained
  `PageOutOfRange`, `InvalidScale`, `PageTooLarge`, `UnknownFont`,
  `UnknownImage`, `Font`, `InvalidPath`, `UnsupportedPrimitive`.
- **CI** prints the G3 and PDF-vs-preview comparisons per platform.
- **Bless**: `INVOICECOMPOSER_BLESS=1 cargo test -p composer-raster --test golden`;
  `INVOICECOMPOSER_PNG_OUT=<dir>` keeps the renderings (and the PDF, preview
  and difference images of the comparison).

## 7. Open points for review

1. G3 as fixed in §3, and the looser block-based PDF-vs-preview tolerance in §4.
2. Image edges are anti-aliased in the preview (like rectangle edges), unlike
   hayro and many PDF viewers. Alternative: hard pixel edges.
3. `hit_test` counts the drawn bounds as well as the element rectangle
   (§1). Alternative: element rectangles only.
4. Overlay colours and widths are fixed in the crate; the designer (M7) may
   want them configurable.
5. CI shows pixel-identical previews on Linux, Windows and macOS (§3). G3
   stays a tolerance for now; tightening it to identity later would be a
   one-line change (`G3 = Tolerance::EXACT`) if Jonny wants that promise.

## 8. Review decisions (Jonny, 2026-12-18)

M4 accepted. All four proposals in §7 accepted:

1. **G3 stays a tolerance** as fixed in §3 (≤ 2/255 on ≥ 99.99 %, max
   32/255). It is **not** tightened to pixel identity: identity observed in
   the tested environments is not a promise for every future one. Revisit
   only for a compelling reason.
2. **Image edges stay anti-aliased.** The preview is a good visual
   representation, not a copy of one PDF viewer's rasterisation; the
   difference to hayro is documented and measured (§4).
3. **Hit testing uses the element rectangle or the drawn bounds**, topmost
   first, each tag once. This is deliberately *selection* hit testing for the
   designer, not exact geometric intersection.
4. **Overlay colours stay fixed.** Configurability belongs with the designer
   (M7) if it proves useful.

Point 5 of §7 is settled by decision 1.

**For later (not M4):** `MAX_SIDE_PX` limits each side to 16 384 px, which
still allows a very large allocation when both sides approach it. Before the
interactive designer (M7), add an explicit total-pixel or memory budget, to
protect the GUI from accidental excessive zoom or render requests. Tracked as
L3 in `IMPLEMENTATION_ROADMAP.md`.
