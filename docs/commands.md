# Command reference

`m300` is the driver's admin tool. Printing itself goes through the print dialog or `lp`.

| Command | What it does |
|---|---|
| `m300 setup` | Creates or updates the print queue from the profiles. Needs `sudo` |
| `m300 profiles list` | Lists the profiles |
| `m300 profiles show ID` | Shows one profile's settings |
| `m300 profiles path` | Prints where the profiles file is |
| `m300 profiles init` | Writes the built-in profiles to the profiles file, for editing |
| `m300 profiles check [FILE]` | Checks a profiles file for mistakes |
| `m300 profiles import-las FILE --id ID` | Adds settings saved by the Windows driver as a profile |
| `m300 render FILE.pdf` | Shows what a job would do; `--job` and `--preview` write the job and a picture |
| `m300 decode FILE` | Lists the commands in a job file |
| `m300 devices` | Lists USB adapters the laser may be connected to |
| `m300 send FILE` | Sends a job file straight to the laser, without CUPS. With several adapters, `--device ADDRESS` names one as `m300 devices` lists it, such as `067b:2305`; a device file such as `/dev/usb/lp0` works too |
| `m300 ppd` | Prints the PPD file that `setup` installs |

Every command explains its options with `--help`.

## Job options

These can be set in the print dialog, with `lp -o NAME=VALUE`, or with `m300 render -o NAME=VALUE`.

| Option | Values |
|---|---|
| `Profile` | a profile identifier |
| `EngraveDPI` | `1000`, `500`, `333`, `250`, `200` |
| `Dither` | `Halftone`, `ErrorDiffusion`, `Threshold` |
| `RasterDirection` | `Both`, `LeftToRight`, `RightToLeft` |
| `EngraveFrom` | `Top`, `Bottom` |
| `CutOrder` | `Optimized`, `AsDrawn` |
| `Clipart`, `Mirror`, `Invert` | `On`, `Off` |
| `pen-COLOUR-power`, `-speed`, `-ppi`, `-passes`, `-mode` | as in a [profile](profiles.md#pen-settings) |

Each of the first eight also accepts `Profile`, meaning "as in the profile".

## Environment

| Variable | Meaning |
|---|---|
| `M300_PROFILES` | Use this profiles file instead of the installed one |

## Files

| Path | Contents |
|---|---|
| `/Library/Printers/M300/` (macOS) | The program, as `m300` and as the filter `pdftom300`, and the uninstaller |
| `/usr/bin/m300`, `/usr/lib/cups/filter/pdftom300` (Linux) | The program in its two roles |
| `/Library/Application Support/m300/profiles.toml`, `/etc/m300/profiles.toml` | Your profiles, if you created the file |
