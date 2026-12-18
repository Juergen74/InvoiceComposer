# M6 — GUI framework for the theme designer

Date: 2026-12-18 · Status: **proposed: egui/eframe**, for Jonny's review
(`IMPLEMENTATION_ROADMAP.md` M6 and M7; `ARCHITECTURE.md` Q11: "decided at
M6; no GUI dependencies before; egui is a candidate")

## 1. What the designer needs from a GUI framework

From the M7 scope and acceptance:

- Show a preview **image** that `composer-raster` already draws (RGBA
  pixels of the shared display list) with zoom and scrolling; overlays and
  the selection highlight are drawn by `composer-raster` too.
- **Click to select**: map a pointer position to millimetres and call
  `hit_test`; show the selected element's properties.
- Forms: numeric fields, colour pickers, font/logo file pickers, labels
  per language, undo/redo; save atomically.
- **Every edit visible within 0.5 s.**
- macOS, Windows, Linux; built with cargo like the rest; MIT-compatible
  licence; no `unsafe` in our crates; reviewable supply chain.
- Jonny maintains it, alongside InvoiceTool.

Nothing of the layout or the preview is drawn by the GUI framework: it
shows pixels and forms. This keeps the choice narrow and replaceable.

## 2. Candidates (versions current on 2026-12-18)

| | egui / eframe 0.38.1 | iced 0.14 | Slint 1.19 | Tauri (web UI) |
|---|---|---|---|---|
| Model | immediate mode | Elm architecture | declarative `.slint` markup | HTML/JS front end + Rust back end |
| Licence | MIT/Apache-2.0 | MIT | GPL-3.0 or Slint royalty-free / commercial | MIT/Apache-2.0 |
| Image from RGBA | `ColorImage` → texture, one call | `image::Handle::from_rgba` | `SharedPixelBuffer` | encode PNG/base64 or custom protocol per frame |
| Forms, sliders, colour picker, file dialog | built in (file dialog via `rfd`) | built in (colour picker in a widget crate) | built in | HTML |
| Release pace | ~quarterly, breaking minor versions | slower; last release Dec 2025 | stable 1.x | stable 2.x |
| Already used by Jonny | **InvoiceTool (egui 0.37)** | no | no | no |
| Second language/toolchain | no | no | `.slint` DSL | JS/TS, npm, WebView per OS |

Tauri is out: a second toolchain (npm) and WebView differences per OS for a
tool whose job is pixel-exact preview, and pixels would cross an IPC
boundary on every edit. Slint is good, but its licence is GPL or a separate
royalty-free licence with conditions, not MIT like Jonny's apps, and it
brings a DSL. iced would work; its update model suits undo/redo, but its
releases are slow and nothing is shared with InvoiceTool.

## 3. The spike

`spikes/studio-egui/` (outside the workspace, like `fuzz/`; never part of
the product build) is the designer's core loop in eframe 0.38.1, about 250
lines and no `unsafe`:

- load theme + demo document, lay out (the M6 engine, all pages);
- preview texture from `render_page_with`, page navigation, zoom, element
  bounds overlay;
- click → `hit_test` → highlight (drawn by `composer-raster`) and the
  element's id, data path and frame in millimetres;
- "Reload theme" (⌘R) re-reads `theme.json` from disk and times the loop,
  which is what an edit costs;
- `--bench` runs the same loop without a window.

Measured in the cloud container (Intel Xeon 2.3 GHz, 4 cores, release
build), median of 10, page 1 at 100 % on a 2× screen (≈ 7.6 px/mm) with
bounds and highlight:

| Theme × document | load theme + layout | render page |
|---|---|---|
| LayArt × domestic | 3.8 ms | 35.5 ms |
| LayArt × sixty-positions (6 pages) | 8.3 ms | 35.3 ms |
| Classic × sixty-positions (4 pages) | 7.4 ms | 45.6 ms |
| Modern × sixty-positions (4 pages) | 7.8 ms | 43.3 ms |

An edit costs about 50 ms, a tenth of the 0.5 s budget, so M7 can simply
re-lay-out and re-render on every change; no incremental layout, no
background thread needed at first. The spike compiles and its headless
loop runs here; the window itself could not be opened in the container
(no display) and should be tried on the Mac
(`cd spikes/studio-egui && cargo run --release -- ../../themes/classic
../../demo/sixty-positions.json`).

Findings for M7:

- eframe 0.38 renamed the app entry point (`App::ui` with a `Ui` instead of
  `update` with a `Context`; `Panel::left` instead of `SidePanel`): egui's
  minor versions break APIs, as InvoiceTool has seen. Pin the minor
  version, upgrade deliberately, together with InvoiceTool where possible.
- The pixel density must go into `px_per_mm` (zoom × 96 dpi ×
  `pixels_per_point`) so the preview is sharp on Retina screens; hit
  testing divides by the same factor.
- eframe pulls in ~200 crates (winit, glow, platform crates). They belong
  to `apps/composer-studio` only; layer-check must keep every library
  crate free of them (as `ARCHITECTURE.md` §3 already requires), and
  `deny.toml` will need their licences reviewed when M7 adds the app.

## 4. Proposal

**egui/eframe** for `apps/composer-studio` (M7):

- shows the preview the library draws, with the least glue (one call);
- immediate mode fits a form-heavy tool whose state is the theme;
- MIT/Apache-2.0, pure Rust, cargo only, all three desktop platforms;
- the framework Jonny already maintains in InvoiceTool, so widgets,
  conventions and, at M8, preview code can be shared;
- measured fast enough with a large margin.

Costs: breaking changes between minor versions (pin and upgrade on
purpose); immediate mode needs care for undo/redo (keep an explicit edit
history of theme changes, not widget state); accessibility is weaker than
Slint's (AccessKit is integrated, but less complete).

**Decision (Jonny, 2026-12-18): egui/eframe accepted.** The version is
pinned exactly (`=0.38.x`) in `apps/composer-studio` and upgraded on
purpose; egui/eframe and every other GUI dependency stay inside that crate
(the library crates never depend on them; M7 adds that rule to layer-check).

M7 creates `apps/composer-studio` with eframe; the spike is then deleted
(done in M7, `M7_THEME_DESIGNER.md`).
