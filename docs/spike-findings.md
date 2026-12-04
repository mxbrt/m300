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

## The CUPS sandbox on macOS

Checked on macOS 15.7 with CUPS 2.4.20 from Nix, run as an ordinary user in a scratch directory (the test in `crates/m300-cups/tests/cups.rs` does the same). That server applies the CUPS sandbox profile to filters, as Apple's does.

- **`Sandboxing strict` works**: a job printed with `lp` goes through the filter and comes out as a correct laser job. The filter reads its input and the PPD and nothing else.
- **The filter must link only system libraries.** A build from the Nix dev shell links `libiconv` from `/nix/store`; the strict sandbox blocks that and the filter dies before it starts. A build with the system linker links `/usr/lib/libiconv.2.dylib` and runs. Release builds for macOS are therefore made with the system toolchain, not with Nix.
- **A failed filter holds the job** and its error message becomes the printer's status, so the user sees the reason. Nothing is sent to the device.

## Apple's CUPS on macOS 15 and macOS 26

Checked on GitHub's `macos-15` and `macos-26` runners (macOS 26.7.2) by `packaging/test-install.sh`, after installing the package:

- **The filter runs under Apple's `cupsd`**, which since macOS 26.2 always uses the strict sandbox. A document printed with `lp` came out as exactly the job `m300 render` predicts.
- **A third-party backend can still be installed.** The installer could write `m300usb` to `/usr/libexec/cups/backend`, and `lpinfo -v` lists it, so `cupsd` runs it for device discovery.
- **The package installs unsigned** from the command line. In Finder, macOS asks for confirmation first.

## Not checked yet

- **A print from Inkscape's own print dialog.** It needs a person at the GUI. The Cairo export is the closest stand-in; forum reports describe scaling and page-size problems in the dialog path.
- **Chrome.** Headless Chrome ignores the SVG's page size without a printer to take it from, so its output said nothing about the driver and was left out.
- **Opening the USB adapter from a backend under the sandbox.** Discovery works, but sending needs the adapter; part of the [hardware checklist](hardware-checklist.md).
