# m300

[![CI](https://github.com/mxbrt/m300/actions/workflows/ci.yml/badge.svg)](https://github.com/mxbrt/m300/actions/workflows/ci.yml)
[![Coverage](https://img.shields.io/endpoint?url=https://mxbrt.github.io/m300/coverage/badge.json)](https://mxbrt.github.io/m300/coverage/)
[![Documentation](https://img.shields.io/badge/docs-user%20guide-blue)](https://mxbrt.github.io/m300/)
[![API](https://img.shields.io/badge/docs-API-blue)](https://mxbrt.github.io/m300/api/)

An open-source printer driver for the **Universal Laser Systems M-300** laser engraver, for macOS and Linux.

The laser appears as an ordinary printer. Draw in any application, print to **M300**, pick a material profile, press Start on the laser.

- **Colour selects the laser settings**, as in the vendor's Windows driver: eight pens, each with its own power, speed and pulse rate.
- **Thin outlines are cut**, everything else is engraved.
- **Seventeen material profiles** from the M-300 manual are built in; your own are a text file, and settings saved by the Windows driver can be imported.
- **`m300 render`** shows what a job will do, with a preview picture, before anything is sent.

```sh
sudo m300 setup                                  # create the printer
m300 render drawing.pdf --preview preview.png    # check a job on screen
lp -d M300 -o Profile=wood drawing.pdf           # or print from any application
```

**[User guide](https://mxbrt.github.io/m300/)** · [Installing](https://mxbrt.github.io/m300/install.html) · [Releases](https://github.com/mxbrt/m300/releases)

## Status

The driver has run on a real M-300 from macOS 15, printing from Preview, Inkscape and the command line: cutting, engraving at all five resolutions, and every option but Invert. The [hardware checklist](docs/hardware-checklist.md) records the results. It has not yet been tried with the machine on macOS 26 or on Linux; there it is tested without the machine only.

A laser cutter can start a fire. Never leave it running unattended.

## Development

```sh
nix develop
cargo test
nix flake check
```

See [docs/development.md](docs/development.md).

## Licence

MIT, see [LICENSE](LICENSE). PDF pages are rendered with [hayro](https://github.com/LaurenzV/hayro), licensed Apache-2.0 or MIT, in a [fork](https://github.com/mxbrt/hayro/tree/path-filter-0.9) with one small addition.

This project is not affiliated with Universal Laser Systems.
