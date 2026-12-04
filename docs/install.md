# Installing

You need the M-300 connected through a **USB-to-parallel adapter** (the driver was developed with a Prolific PL2305 adapter), and administrator rights on the computer.

Download the package for your system from the [releases page](https://github.com/mxbrt/m300/releases).

## macOS

Works on macOS 15 and macOS 26, on Apple silicon and Intel.

1. Open `m300-<version>-macos.pkg`. The package is not signed with an Apple developer certificate, so macOS refuses it at first: open **System Settings → Privacy & Security** and click **Open Anyway**.
2. Plug in the USB adapter.
3. In Terminal, run:
   ```sh
   sudo m300 setup
   ```
   This creates the printer **M300**. If the adapter was plugged in during installation, the installer has already done it.

To remove the driver: `sudo /Library/Printers/M300/uninstall.sh`.

## Debian and Ubuntu

```sh
sudo apt install ./m300_<version>_amd64.deb
sudo m300 setup
```

## Fedora

```sh
sudo dnf install ./m300-<version>-1.x86_64.rpm
sudo m300 setup
```

Packages for 64-bit ARM (`arm64`, `aarch64`) are on the releases page too.

## NixOS

The flake's package is laid out as a CUPS driver:

```nix
{
  inputs.m300.url = "github:mxbrt/m300";
  # ...
  services.printing.enable = true;
  services.printing.drivers = [ inputs.m300.packages.${pkgs.system}.default ];
  environment.systemPackages = [ inputs.m300.packages.${pkgs.system}.default ];
}
```

Then run `sudo m300 setup`.

## What `m300 setup` does

It writes the driver's PPD file from your [profiles](profiles.md) and creates or updates the print queue with `lpadmin`. Run it again whenever you change the profiles.

It finds the laser's adapter by itself when exactly one USB printer device is connected. If you have other USB printers, list the devices and name the right one:

```sh
lpinfo -v                                   # lists devices; look for usb:// or m300usb://
sudo m300 setup --device 'usb://...'
```

Other options: `--queue NAME` for a different printer name, and `--dry-run` to see what would be done.

## First test

Before sending anything to the laser, check a job on screen:

```sh
m300 render drawing.pdf --preview preview.png
```

Then print a small design with the **Test (low power)** profile on cardboard, and compare the values on the laser's panel with what `m300 render` printed.
