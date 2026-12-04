# m300

[![CI](https://github.com/mxbrt/m300/actions/workflows/ci.yml/badge.svg)](https://github.com/mxbrt/m300/actions/workflows/ci.yml)

An open-source CUPS driver for the **Universal Laser Systems M-300** laser engraver, for macOS and Linux.

**Status: in development, not usable yet.** See [PLAN.md](PLAN.md).

This project is not affiliated with Universal Laser Systems.

## Development

```sh
nix develop          # Rust toolchain, CUPS tools, gh
cargo test
nix flake check      # everything CI runs
```

## Licence

MIT, see [LICENSE](LICENSE).
