# Implementation plan: M-300 CUPS driver in Rust

Status: plan agreed 2026-12-04. All phases are implemented and released as 0.1.0-rc.1. The hardware checklist (`docs/hardware-checklist.md`) was run on macOS 15.7 on 2026-12-09 and passed; macOS 26 and Linux have not been tried with the machine. What comes next is in `ROADMAP.md`.

Workflow: commits are local on `main`; pushing to GitHub and running CI happens once, at the end. Everything that needs a GitHub runner (the macOS 26 sandbox check, system-level install tests, Pages, releases) is therefore verified last, and the workflows are written but unexercised until then.

## Requirements

1. A classic CUPS driver (PPD + filter) for the Universal Laser Systems M-300 that accepts PDF from any application.
2. Runs on **macOS 26** (and macOS 15) and on Linux (Debian/Ubuntu, Fedora, Nix).
3. Colour-to-pen model, as in the Windows driver, with every Windows-driver setting that applies to the M-300, stored in profiles.
4. Default profiles from the M-300 manual's 25 W tables.
5. Installers: unsigned universal macOS `.pkg` (no Apple Developer ID), `.deb`, `.rpm`, Nix package.
6. A Nix flake providing the dev shell, the package and the checks.
7. GitHub CI that tests and releases, with coverage and documentation badges.
8. Everything testable is tested offline. Hardware tests happen once, at the end, by Max.
9. `main` stays clean: Rust driver, fixtures, docs. The local `python` branch is the reference and is never pushed (it contains proprietary ULS files).
10. Licence: MIT.

## Design

```
any app ─ print dialog ─▶ cupsd queue "M300" ─▶ filter (ours) ─▶ backend ─▶ USB-parallel adapter ─▶ M-300
                │                                   ▲
                └── options from the PPD (ours) ────┘
```

### Constraints from the macOS sandbox

From macOS 26.2 on, `cupsd` ignores `cups-files.conf` and always runs filters and backends under the strict sandbox. The design therefore assumes strict sandboxing everywhere:

- **The filter is a pure function.** PDF on stdin, options in argv, PPD path from the environment, job bytes on stdout, messages on stderr. No network, no subprocesses, no files other than the PPD and `TMPDIR`.
- **All settings travel in the PPD.** Profiles (pen tables and globals) are embedded in the queue's PPD by the admin command. The filter never reads a configuration file, so home directories and custom paths, which the sandbox blocks, are not needed.
- **One statically linked binary.** No bundled interpreters or shared libraries; pure-Rust PDF handling preferred. Installed under `/Library/Printers/M300/`, owned by root, ad-hoc signed.
- **Transport uses stock backends where possible**, in this order of preference:
  1. the stock `usb` backend (the PL2305 adapter is a USB printer-class device);
  2. our own `m300` backend, the same binary, with the stall recovery from the Python `device.py`;
  3. contingency only: the stock `socket` backend talking to a small launchd/systemd helper that owns the USB device outside the sandbox.

  Which one is used on a given system is decided at install time by the admin command. Options 1 and 2 are built; option 3 is built only if the hardware test shows both fail on macOS 26.

  **Update 2026-12-09:** option 2 was built as the `m300usb` backend and shipped in 0.1.0-rc.1. On the real machine, on macOS 15.7, option 1 sent every job and option 2 was never needed, so it was removed; `usb` is now the only transport. If `usb` fails on macOS 26, the backend can be restored from the git history (last present in `v0.1.0-rc.1`).

### Components

| Path | Contents |
|---|---|
| `crates/m300-core` | Protocol encoder, RLE, job assembly, decoder, planner, simulator |
| `crates/m300-pdf` | PDF parsing, vector/raster classification, rasterising, dithering |
| `crates/m300-profile` | Profile schema, defaults, `.LAS` importer, PPD generator and reader |
| `crates/m300-cups` | The single binary: filter and admin subcommands |
| `tests/fixtures` | Golden job bytes, captured print PDFs, the Windows capture |
| `packaging/` | pkg, deb, rpm definitions and install scripts |
| `docs/` | User guide, protocol reference, hardware checklist |
| `flake.nix`, `.github/workflows/` | Build, checks, CI |

Admin subcommands of the binary (not a second way to print): `setup` (create or update the queue), `profiles` (list, import `.LAS`, regenerate the PPD), `devices`, `render` (PDF to job file and preview image), `decode`.

Ported from the `python` branch: `docs/protocol.md`, `captures/test.prn`, `captures/claude.las`, the manual-settings table, and golden outputs generated once from the Python encoder and the vendor-driver emulator. No vendor files, no Python code.

## Phases

Each phase ends with its tests passing in `nix flake check` and in CI.

### 1. Foundation
- Flake: Rust toolchain, CUPS, `gh`; workspace skeleton; MIT licence.
- CI: format, lint, tests on Linux and macOS.
- Local pre-push hook refusing to push `python`.

### 2. Spike: prove the risky parts first
- **macOS 26 in CI (deferred to the final push):** a trivial pass-through filter and PPD, packaged as a `.pkg`, installed on a `macos-26` runner, printed to with `lp` through the system `cupsd` into a `socket://127.0.0.1` listener. Confirms that an unsigned, ad-hoc-signed Rust filter runs under the strict sandbox, that it can read its PPD, and whether a third-party backend can still be installed and run.
- **Print corpus:** a private, unprivileged `cupsd` from the flake with a capture filter; collect PDFs printed from Inkscape 1.4, Preview and a browser, plus Inkscape PDF exports. Record what survives: vectors, colours, stroke widths, page size.
- **PDF crate:** evaluate `hayro` against the corpus, pdfium as fallback.
- Exit: findings note in `docs/`, corpus in `tests/fixtures`, design confirmed or revised.

### 3. Core port
- Encoder, RLE, job assembly, decoder, planner.
- Exit: byte-identical to all golden files and to the Windows capture.

### 4. Simulator
- Replays a job stream into an image, including right-to-left line reversal.
- Exit: reproduces the reference previews from the `python` branch.

### 5. PDF ingest
- Path extraction (colour, width, transform, clipping, nested forms), classification, per-pen 1-bit rasters, dithering.
- Handling of non-pen colours matched to the decompiled Windows driver.
- Exit: for every corpus PDF, the simulated job matches an independent rendering of the PDF within tolerance.

### 6. Profiles and options
- TOML schema, 25 W defaults, `.LAS` import, PPD embedding.
- Remaining options: vector scaling, mirror, invert, raster and print direction, bidirectional compensation, passes.
- Exit: `claude.las` imports to a profile that reproduces the Windows capture; PPD round trip is lossless.

### 7. CUPS integration
- PPD generator (validated with `cupstestppd`), filter (options, status messages, cancellation, job naming), `m300` backend with mocked USB, admin subcommands.
- Exit: `lp` through the private `cupsd` into a capturing backend yields the expected job on macOS and Linux.

### 8. Packaging and release
- pkg, deb, rpm, Nix package; uninstallers.
- CI: install, print through the system `cupsd`, uninstall, on `macos-26`, `macos-15`, Debian and Fedora.
- Coverage (`cargo-llvm-cov`) and docs (user guide + API) published to GitHub Pages with badges.
- Tagged releases with artefacts and checksums.

### 9. Hand-over
- User guide and hardware checklist.

## Hardware checklist (Max, at the end)

Ordered from safest to riskiest.

1. **Check the cartridge label is 25 W.** The default profiles assume it.
2. Plug in the adapter only: does `lpinfo -v` list it under the stock `usb` backend, on macOS 26 and on Linux?
3. Install the package and create the queue; send a job with the laser off and confirm transport (stock `usb`, else `m300` backend).
4. Low-power vector square; check panel values and dimensions.
5. Raster test at 500 DPI, bidirectional.
6. Untested resolutions (1000, 333, 250, 200 DPI).
7. Several pens in one job, including two engrave pens.
8. Designs at the bed edges; a large job.
9. Each default profile on scrap material.
10. Print directly from Inkscape and from one other application.

## Risks

| Risk | Mitigation |
|---|---|
| macOS 26 strict sandbox blocks something the filter needs | Filter needs only stdin, stdout and its PPD; verified on a `macos-26` runner in phase 2 |
| USB access from `cupsd` on macOS 26 cannot be tested without the adapter | Three transport options; the first is in use, the second was built and removed (see above), the third is specified |
| Inkscape's print path does not deliver clean vectors | Fallback: export PDF and print that; settled in phase 2 |
| The chosen pure-Rust PDF crate mishandles real print output | Corpus tests; pdfium fallback |
| Firmware behaviour for features never run on the machine | Hardware checklist |
| Apple removes PPD drivers in a later macOS | The filter core is reusable inside a printer application |
