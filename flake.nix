{
  description = "CUPS driver for the Universal Laser Systems M-300";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; };

        m300 = pkgs.rustPlatform.buildRustPackage {
          pname = "m300";
          version = (pkgs.lib.importTOML ./Cargo.toml).workspace.package.version;
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          # Tests validate the PPD with cupstestppd and print through a private cupsd.
          nativeCheckInputs = [ pkgs.cups ];
          M300_REQUIRE_CUPS = "1";
          M300_REQUIRE_CUPSD = "1";
          # A Nix build on macOS is sandboxed already, and a sandbox cannot be
          # started inside another. The CUPS sandbox is exercised by
          # `cargo test` in the dev shell and in CI instead.
          M300_CUPS_SANDBOX = "off";
          # One program, installed once per role; its file name selects the
          # role. The layout is what CUPS expects of a driver package, e.g.
          # for NixOS: services.printing.drivers = [ m300 ].
          postInstall = ''
            install -Dm755 $out/bin/m300 $out/lib/cups/filter/pdftom300
            install -Dm755 $out/bin/m300 $out/lib/cups/backend/m300usb
            mkdir -p $out/share/cups/model/m300
            M300_PROFILES=/nonexistent $out/bin/m300 ppd --filter pdftom300 \
              > $out/share/cups/model/m300/m300.ppd
          '';
          meta = {
            description = "CUPS driver for the Universal Laser Systems M-300";
            homepage = "https://github.com/mxbrt/m300";
            license = pkgs.lib.licenses.mit;
            mainProgram = "m300";
          };
        };
      in {
        packages.default = m300;
        packages.m300 = m300;

        checks = {
          # Builds the workspace and runs its tests.
          inherit m300;

          clippy = m300.overrideAttrs (old: {
            pname = "m300-clippy";
            nativeBuildInputs = old.nativeBuildInputs ++ [ pkgs.clippy ];
            # third_party/hayro is upstream code and keeps its own style.
            buildPhase = "cargo clippy --workspace --exclude m300-hayro --all-targets --offline -- -D warnings";
            doCheck = false;
            installPhase = "touch $out";
          });

          fmt = pkgs.runCommand "m300-fmt" {
            nativeBuildInputs = [ pkgs.cargo pkgs.rustfmt ];
          } ''
            cd ${pkgs.lib.cleanSource ./.}
            cargo fmt --all --check
            touch $out
          '';
        };

        devShells.default = pkgs.mkShell {
          packages = [
            pkgs.cargo
            pkgs.rustc
            pkgs.clippy
            pkgs.rustfmt
            pkgs.rust-analyzer
            pkgs.cargo-llvm-cov
            pkgs.cups # cupsd, lp, lpadmin, cupstestppd for the private test server
            pkgs.gh
            pkgs.mdbook      # ci/docs.sh
            pkgs.nfpm        # packaging/linux/build-packages.sh
            pkgs.actionlint  # checks .github/workflows
          ];
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
          # For cargo-llvm-cov (ci/coverage.sh): the tools of rustc's own LLVM.
          LLVM_COV = "${pkgs.rustc.llvmPackages.llvm}/bin/llvm-cov";
          LLVM_PROFDATA = "${pkgs.rustc.llvmPackages.llvm}/bin/llvm-profdata";
        };
      });
}
