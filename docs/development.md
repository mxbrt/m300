# Development

```sh
nix develop          # Rust, CUPS tools, mdbook, nfpm, gh
cargo test           # all tests
nix flake check      # format, lints, build and tests, as CI runs them
```

Without Nix you need a Rust toolchain; the tests that print through CUPS also need `cupsd`, `lp`, `lpadmin`, `lpstat`, `lpinfo` and `cupstestppd`, and are skipped with a note where those are missing.

## Layout

| Path | Contents |
|---|---|
| `crates/m300-core` | The job format: encoder, compression, job assembly, decoder, simulator, path ordering |
| `crates/m300-pdf` | Reads a print PDF: cut lines, colour-to-pen rules, rendering, dithering |
| `crates/m300-profile` | Profiles, the PPD file, job options, `.LAS` import |
| `crates/m300-cups` | The program: CUPS filter and admin tool |
| `third_party/hayro` | A patched copy of the hayro PDF renderer; its README says what was changed |
| `tests/fixtures` | Reference bytes from the vendor driver, a Windows capture, print PDFs |
| `packaging/` | Installers and the install test |
| `ci/` | Scripts for coverage and documentation |

## How a print becomes a job

1. CUPS runs `pdftom300` with the job's PDF, its options, and the queue's PPD.
2. The filter reads the profiles from the PPD and applies the job's options.
3. `m300-pdf` walks the page twice: once to collect thin outlines as cut paths, once to render everything else into a bitmap, band by band, which it sorts into pens and dithers.
4. `m300-core` orders the cut paths and encodes the job.
5. CUPS hands the job to its own `usb` backend, which writes it to the USB adapter.

## Testing without the machine

- **Golden files.** `tests/fixtures/golden` holds bytes produced by the vendor driver's own routines in an emulator. The encoder must reproduce them exactly. They cannot be regenerated here, because the vendor driver is not distributed with this project.
- **The simulator.** `m300_core::simulate` replays a job into engraved dots and cut paths. Tests build a job and check that the simulator shows what went in.
- **The print corpus.** `tests/fixtures/corpus` holds PDFs as Inkscape and the macOS print system produce them.
- **A private CUPS server.** `crates/m300-cups/tests/cups.rs` starts `cupsd` as the current user and prints through it.
- **A simulated USB adapter** stands in for the hardware in the tests of `m300 send`.

What none of this covers is in the [hardware checklist](hardware-checklist.md).

## The macOS sandbox

On macOS, CUPS runs filters in a sandbox, and since macOS 26.2 always in its strict form. Two rules follow:

- The filter reads only its input and the PPD, opens no network connection and starts no program.
- A released binary must link only system libraries. A binary built in the Nix shell links `libiconv` from `/nix/store` and is blocked. `packaging/macos/build-pkg.sh` refuses to package such a binary.

To run the CUPS test in strict mode locally, build with the system linker and set `M300_CUPS_SANDBOX=strict`. On CI's macOS runners that test is skipped, because only root may run the `cupsd` that comes with macOS and no other is installed; there, the package install test prints through Apple's server on macOS 15 and 26 instead.

## Releasing

1. Set the version in `Cargo.toml` (`[workspace.package]`) and run `cargo update --workspace`.
2. Commit, then tag: `git tag v0.2.0 && git push origin main v0.2.0`.
3. The release workflow builds the installers, tests each on a clean system, and publishes them with checksums.
