# M7 — Theme designer (`composer-studio`)

Date: 2026-12-18 · Status: **implemented, for Jonny's review**
(`IMPLEMENTATION_ROADMAP.md` M7; GUI framework decided in
`M6_GUI_FRAMEWORK.md`: egui/eframe, pinned exactly)

> **Changed on 2026-12-22** (`M0_REVIEW_DECISIONS.md` §5): the Labels tab is gone,
> because labels come from the document. New blocks "Logo" and "Side image"
> place the images of the document; "Replace image" is for decoration. The
> positions table has switches for the page subtotals. The contract is
> `INTEGRATION.md`. This document otherwise records the milestone as it was.

## 1. What M7 delivers

`apps/composer-studio`, a desktop application that edits theme folders with
a live preview:

- **Themes**: new from a bundled template (Classic, Modern; new id), open a
  theme folder, save (atomic), save as, duplicate (new id), import a zip
  archive, export as a folder or a zip archive, export a sample PDF.
- **Documents**: the eight demo invoices, or an invoice exported by
  InvoiceTool as a print document (JSON). The designer adds the sample side
  image to the demos that have none and leaves out the amount still to pay
  ("Zu zahlen"), which InvoiceTool does not send.
- **Preview**: every page, zoom 25–400 %, element bounds, click an element
  to select it (highlighted on the page), the selected element's whole
  extent highlighted, layout and render times shown.
- **Editing**: position and size of every element (numeric fields, mm),
  its text style and alignment, kind-specific spacing (table row height and
  gaps incl. the flexible `row_gap_min`/`row_gap_max`, header height and gap,
  column widths (the description gives or takes the space, the columns
  between move along),
  the table frame on following pages, totals row spacing and padding, field
  and column gaps, line colour and width), text templates of text elements;
  text styles (font role, size, bold, colour, line height, first baseline;
  the heading style first); the colour palette (picker or hex, new colours);
  decoration images (PNG/SVG); font files of each
  role (regular/bold); theme name, description, `page.flow_bottom`.
- **Block list** (added after Jonny's first try, §11): every element of
  the theme in painting order; add a text, image, box or line, duplicate
  any element (address, fields, table … included), remove, move backward
  or forward in the painting order.
- **Undo/redo** of every edit (⌘Z, ⇧⌘Z); a drag or a typed value is one
  step. Closing or replacing a theme with unsaved changes asks first.

Drag handles on the page are left for M7.1, as the roadmap allows.

## 2. How it is built

**No second layout or drawing path.** The designer edits data and asks the
library for everything else: `Theme::from_spec` resolves and checks the
edited theme exactly as loading a folder does, `layout` lays out the
document, `render_page_with` (composer-raster) draws the page the user looks
at from that same `LaidOutDocument` the PDF writer reads, and `hit_test`
maps a click back to the element. The window only shows the pixels.

**Library additions** (facade re-exports, no compatibility promise):

- `ThemeSpec` (`invoicecomposer::theme_spec`): the editable form of
  `theme.json`, the former internal schema types made public, serialisable
  and comparable, with helpers (`element_mut`, `KindSpec::frame_mut`,
  `style_mut`, `anchor_mut`, `referenced_files`, `font_files`).
- `ThemeSpec::to_json`: the **canonical text** the designer writes: fields
  in a fixed order, optional fields at their default left out, whole numbers
  without `.0`, short objects on one line, elements packed onto lines of at
  most 120 columns. Reading it and writing it again gives the same bytes.
  The format itself (v1, `docs/theme.schema.json`) is unchanged; the
  hand-written bundled themes stay as they are.
- `ThemeFiles`: a theme folder's files in memory (shared bytes, so undo
  snapshots are cheap), read with `ThemeFiles::read_folder` (links must stay
  inside the folder, at most 512 files and 256 MiB, system files such as
  `.DS_Store` skipped).
- `Theme::from_spec(spec, files, options)`: resolves a theme held in memory;
  fonts the files do not contain come from the font folders of the options.
  `Theme::load` and `from_spec` share the resolver.
- `Overlays::highlight_element`: highlight every item of an element.
- The pixel budget of limitation L3 (§6).

**Application structure.** `composer-studio` is a library (`src/lib.rs`:
`Project`, `Edit`, saving, archives, templates, documents) plus the egui
window (`src/main.rs`, `app.rs`, `inspector.rs`). The library part has no
GUI code and is tested in CI on all three platforms without a display.

- `Project` holds the theme as `ThemeSpec` + `ThemeFiles`, the resolved
  `Theme` (or why it cannot be resolved), the undo and redo stacks
  (snapshots, at most 500) and the user's font folders.
- `Edit` is the command layer of `ARCHITECTURE.md` §9: `Rename`, `Describe`,
  `MoveElement`, `SetElement`, `SetColor`, `SetTextStyle`, `SetLabel`,
  `SetFlowBottom`, `ReplaceImage`, `SetFontFile`. Values are put on the
  1/1000 mm grid.
- **Every edit is checked by resolving the whole theme.** An edit that makes
  a valid theme invalid is refused with the composer's own error text
  (`ThemeError`'s message: "font `fonts/X.otf`: …embedding…", "SVG
  `assets/logo.svg`: …", "element `heading` lies partly outside the page")
  and changes nothing, history included. A layout error that depends on the
  document (an overflow with this invoice) does not refuse the edit: the
  last good preview stays, with the error above it.
- While a theme cannot be resolved (typically a missing font), edits are
  accepted so that it can be repaired (choose the font file or add a font
  folder).
- Text fields keep what is typed while they have focus, so a template can
  pass through invalid states (`{vat.` before `{vat.rate}`); the value takes
  effect as soon as it is valid.

## 3. Saving, import and export

- **Atomic save**: the theme is written into a new hidden folder next to
  the target and renamed into place. An existing theme folder is renamed
  aside first and removed only once the new one is in place (put back if
  the rename fails). Save As and export write only into a new or empty
  folder; a folder with other contents is never written into.
- **Zip export** is deterministic (one top folder named after the file,
  fixed timestamps and permissions, deflate via miniz_oxide): the same theme
  gives the same archive on every platform.
- **Zip import** unpacks nothing to disk: entries go into memory and are
  checked like a folder's files. Refused: absolute paths, `..`, links,
  encrypted entries, more than 1024 entries or 256 MiB, a file over 32 MiB.
  `theme.json` may be at the root or in the only top folder; `__MACOSX/` and
  `.DS_Store` are skipped. An imported theme keeps its id and is saved with
  Save As.

## 4. Fonts and the licensing boundary (`M0_REVIEW_DECISIONS.md` §4.2)

- A theme **describes** its fonts (`fonts` roles with file paths). A font
  file chosen in the designer is checked at once (embedding rights:
  restricted-licence and bitmap-only fonts are refused with the composer's
  error) and copied into the theme's `fonts/` folder.
- Fonts the user may not pass on stay outside the theme: **font folders**
  (`--font-dir`, or Fonts → Add font folder) supply files the theme names but
  does not contain, by file name. LayArt works this way: it names
  `fonts/RotisSemiSansStd.otf`, which comes from InvoiceTool's font folder
  and is never copied into the theme. The Fonts tab shows for every face
  whether it is in the theme, from a font folder, or missing.
- **Export leaves font files out by default.** They are included only when
  the user ticks "I confirm that the licences of these fonts allow me to
  distribute them". Fonts from font folders are never exported. A theme
  exported without its fonts still names them; opening it reports the
  missing fonts and lets the user supply licensed copies.
- The sample PDF goes through `compose_pdf`, so the PDF writer checks the
  embedding rights again.

## 5. LayArt

On Jonny's request (§11) the artwork of LayArt is now two plain image
fields holding his own files, as Affinity exports them:

- `logo` = `assets/layart-logo.svg` (letters, square, brush stroke, cursor
  and its shadow, which is a PNG inside the SVG), 85.005 × 20.066 mm at
  (18.43, 12.59), on every page;
- `services` = `assets/layart-services.svg` (web address, orange box with
  the services as outlines, e-mail address), 27.94 × 60.621 mm at
  (162.1, 20.05), first page.

The sizes are the files' own (300 dpi pixels); the positions were found by
rendering old and new at 20 px/mm and matching them (within 0.05 mm). The
redrawn artwork (`logo.svg`, `cursor.svg`, `cursor-shadow.png`,
`sidebar.svg`), the `services` labels and the `sidebar` text styles are
gone. Everything else of LayArt is unchanged: apart from the logo and
services items, every LayArt golden file lists the same items at the same
positions (checked line by line; font numbers shift because the bold
sidebar face is no longer used). The services are no longer translated
(the English labels are gone), as Jonny asked.

A test opens LayArt in the designer, saves it to a new folder and checks
that the saved theme lays out exactly as the original (same display list
for three demos) with every asset byte-identical.

## 6. Tracked limitation L3: pixel budget

`composer-raster` now has an explicit budget besides the 16 384 px side
limit: `MAX_PIXELS` = 36 million pixels (A4 at 600 dpi, 4961 × 7016, fits;
about 137 MiB as RGBA, drawn in place). A larger request fails with
`RasterError::OverBudget { width, height, max_pixels }` before anything is
allocated; `RenderOptions::max_pixels` can lower the budget, never raise it.
`max_px_per_mm(size, budget)` gives the largest scale that fits; the
designer clamps its zoom with it (and says so). A4 at 1200 dpi (139 million
pixels, about 557 MiB), which the side limit alone allowed, is now refused.

## 7. Acceptance

| Criterion | Evidence |
|---|---|
| Every edit visible within 0.5 s | `tests/latency.rs` (release, CI on Linux): apply + resolve, lay out sixty positions, draw page 1 at 200 % on a 2× screen with overlays. Container (Xeon 2.3 GHz): LayArt 64 ms, Classic 78 ms, Modern 72 ms median; slowest 80 ms. |
| A theme created in the app loads unchanged on another OS | `tests/designer.rs`: a theme edited with every kind of edit is saved; its `theme.json` equals `tests/expected/edited-classic/theme.json` byte for byte, and the folder loaded with `Theme::load` lays out exactly as in the designer, on Linux, Windows and macOS CI. Zip export is byte-identical for the same theme. |
| Invalid inputs show the composer's error and leave the theme unchanged | `tests/designer.rs`: a font with `fsType` 2, an SVG with `<text>`, a frame off the page, a bad colour, an unknown style: each refused with the `ThemeError` text; spec, files, undo history and modified flag unchanged. |
| Export leaves fonts out by default | `tests/designer.rs`: folder and zip export without fonts, with fonts after confirmation, font-folder fonts never exported. |
| Drag handles (optional in M7) | Not in M7; planned for M7.1. |

The window itself was tried in the container under a virtual X display
(Xvfb, Mesa): open Classic, click the heading (selected, highlighted, its
fields shown), drag its `y` value (the page follows live), ⌘Z (back in one
step), the styles and colours tabs. Screenshots are in the project files
(`m7/`). It has not run on macOS yet (§9).

## 8. Dependencies (composer-studio only)

- **eframe `=0.38.1`** (egui; glow, x11, wayland; no persistence). It
  brings ~200 crates, among them its own text stack (an older skrifa and
  harfrust under epaint) and `image` for the window icon; `deny.toml` permits
  these edges only under eframe's crates. egui's built-in UI fonts are
  embedded under OFL-1.1 and the Ubuntu Font Licence, libloading is ISC:
  allowed as crate-specific licence exceptions.
- **rfd 0.18** native file dialogs; on Linux through the XDG desktop portal
  (no GTK needed to build).
- **uuid 1** (v4) for new theme ids, as InvoiceTool.
- **zip 9.10** with deflate only (flate2 → miniz_oxide, already in the
  graph), as InvoiceTool's dev dependency.

`tools/layer-check` has a rule for the application (`Kind::App`): only the
facade from the workspace, only these four external crates; libraries
still may not use any GUI crate. `deny.toml` bans every GUI framework except
eframe, and eframe outside `composer-studio`; tests prove that a library
using eframe and the application bypassing the facade are both rejected.
The M6 spike (`spikes/studio-egui/`) is deleted.

## 9. To try on the Mac

```sh
cd ~/Development/Claude/InvoiceComposer && git fetch && git checkout claude/project-thread-o8luzn
cargo run --release -p composer-studio -- themes/layart \
    --font-dir ../InvoiceTool/resources/fonts
```

1. LayArt opens with Rotis; the preview looks like your invoice. Click the
   heading, the totals, the footer: each is highlighted and its fields
   appear on the right.
2. Drag a value (e.g. the heading's `y`): the page follows while dragging;
   ⌘Z undoes the whole drag, ⇧⌘Z redoes it. Retina sharpness of the preview.
3. Colours: change `heading` with the picker; Text styles: change a size.
4. File → New from template → Classic; Element → `logo` → Replace image with
   an SVG or PNG of yours; Save As into a new folder; reopen it.
5. File → Export…: zip without fonts; then with the confirmation ticked;
   Import zip… the first one: the Fonts tab shows the fonts as missing.
6. Choose a commercial font with restricted embedding (if you have one) or
   an SVG with text: the error appears in the status bar and nothing changes.
7. File → Export sample PDF… and open it.
8. Close the window with unsaved changes: you are asked first.
9. Do not save over `themes/layart` in the repository unless you mean to:
   the designer writes canonical JSON, which reformats the hand-written file
   (same content).

## 10. Questions for the review

1. **Canonical `theme.json`.** The designer writes its own layout (sorted
   maps, packed element lines). Saving a hand-written theme reformats it,
   content unchanged. The bundled themes in the repository stay
   hand-written. Acceptable, or should the bundled themes be converted to
   the canonical form once?
2. **Font files chosen in the designer are copied into the theme**
   (export still leaves them out by default). Fonts that must stay outside
   (Rotis) come from font folders. Is that the split you want?
3. **Font folders are not remembered between runs** (pass `--font-dir` or
   add them in the Fonts tab each time). Remember them (and recent themes)
   in M7.1?
4. **Layout errors do not refuse an edit** (they depend on the document);
   theme errors do. Agreed?
5. **Not editable yet**: adding or removing elements, text styles, label
   keys or languages, table columns (except their widths), footer column entries, date and
   amount formats; `pages` of an element. These remain hand edits of
   `theme.json` for now. Which of them matter for M7.1 besides drag handles?

## 11. After Jonny's first try (2026-12-18)

Jonny tried the designer on his Mac and asked for three things.

1. **"Replace image" did nothing with his `layart-logo.svg`.** The status
   bar said why, but it was easy to miss: the SVG subset refused every
   DTD, and Affinity (like Illustrator) writes a plain
   `<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" …>` line; his logo also
   holds the cursor's shadow as an embedded PNG. Now:
   - a DOCTYPE without declarations is ignored (one with an internal subset,
     `<!DOCTYPE svg [ … ]>`, is still refused: entities stay off);
   - PNG images embedded as `data:image/png;base64,…` are drawn, upright
     (scaled and moved; rotation or skew up to 1/1000 of the scale, the
     rounding residue of design tools, is dropped; more is refused), in
     painting order with the paths, at most 64 per file. They reach the
     display list as ordinary `Primitive::Image` items, so the PDF and the
     preview need nothing new. `VectorGraphic::paths` became `parts`
     (paths and images).
   - A refused image or font file now opens a dialog with the reason, as
     does a file that cannot be read.
2. **LayArt's logo and services as plain image fields**: §5.
3. **A block list, like the Gutenberg editor**, to build an invoice from
   scratch. M7 now has the list and four blocks made from scratch (text,
   image, box, line) plus duplicating any element; an image block asks
   for the file first and takes its proportions. "Match the picture's
   proportions" sets an image's height from its width. Still to come
   (proposal for M7.1): groups (move blocks together), blocks of the other
   kinds from scratch (address window, fields, positions table, totals,
   footer columns — today they come with Classic or Modern and can be
   duplicated), drag handles on the page.

