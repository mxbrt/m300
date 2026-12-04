# Patched copy of hayro 0.9.0

This directory is a copy of the [`hayro`](https://github.com/LaurenzV/hayro) PDF
rasteriser, version 0.9.0, by Laurenz Stampfl, licensed Apache-2.0 OR MIT (see
`LICENSE-APACHE` and `LICENSE-MIT`).

## Why it is copied

The M-300 driver must render a page *without* its cut lines: thin outlines are
sent to the laser as vectors and must not also be engraved. hayro keeps its
drawing device private, so there is no way to leave individual paths out from
the outside.

## What was changed

Only `src/lib.rs`:

- `PathAction` and `PathFilter`: a callback that decides, for each path, whether
  to draw it, skip it, or draw only its fill.
- `render_into_filtered`: like `render_into`, with such a callback.
- `#![allow(clippy::all)]`, because the workspace lints are stricter than upstream's.
- `Renderer` carries the optional callback and asks it in `draw_path` and
  `draw_rect`.

Each change is marked with a `// m300:` comment. To update to a newer hayro,
copy its `src/` over this one and reapply those marked changes.
