# Spike findings

As of 2026-12-04. What was checked before porting, and what is still open.

## Print PDFs keep what the driver needs

The corpus in `tests/fixtures/corpus` was made from the SVGs in `tests/fixtures/corpus/src`:

| File | Made with | Stands for |
|---|---|---|
| `*.inkscape.pdf` | Inkscape 1.4.4 `--export-type=pdf` (Cairo) | Inkscape's PDF export, and GTK printing on Linux, which uses the same Cairo PDF writer |
| `*.quartz.pdf` | The Inkscape PDF redrawn through a Quartz PDF context | What the macOS print system spools for an application that draws vectors |

In both, `crates/m300-pdf/tests/corpus.rs` confirms:

- **Page size** survives: 24 × 12 in for the full bed, 42 × 33 mm for the small page.
- **Outlines stay vector**, at the right position and size (within 1 mil).
- **Pen colours are exact**: pure red and pure blue come out as `255,0,0` and `0,0,255`, also through Quartz, which tags colours with an ICC profile.
- **Hairlines stay hairlines**: a 0.0254 mm stroke arrives as 1.0 mil.

## PDF crate

`hayro` 0.9 (pure Rust, MIT/Apache-2.0) is used, for both jobs:

- **Reading outlines:** its interpreter calls back with each path, its transform, colour and stroke properties.
- **Rendering the engraving:** its rasteriser draws the page into a bitmap.

No C library is required, so the filter stays one static binary.

The rasteriser keeps its drawing device private, so there was no way to leave the cut lines out of the engraving. `third_party/hayro` is therefore a copy of the crate with a small filter hook added; its README lists the changes.

## Not checked yet

- **A print from Inkscape's own print dialog.** It needs a person at the GUI. The Cairo export is the closest stand-in; forum reports describe scaling and page-size problems in the dialog path.
- **Chrome.** Headless Chrome ignores the SVG's page size without a printer to take it from, so its output said nothing about the driver and was left out.
- **macOS 26 sandbox.** Needs a GitHub `macos-26` runner; deferred to the final push (see `PLAN.md`).
