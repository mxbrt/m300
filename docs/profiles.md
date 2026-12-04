# Profiles

A profile holds the laser settings for one material: what each of the eight pens does, and the job-wide options. It is what the vendor driver saves in a `.LAS` file.

## Built-in profiles

Seventeen profiles carry the sample settings from section 6 of the M-300 manual **for a 25 W laser**, plus **Test (low power)** for a first trial. If your laser cartridge has a different wattage, the values will be too strong or too weak: the manual lists them for 15 to 50 W.

```sh
m300 profiles list
m300 profiles show wood
```

```text
wood: Wood
  M-300 manual, 25 W
  engraving: 500 dpi, Halftone shades
  pen      mode         power  speed   ppi  passes
  black    engrave       100 %    33 %  500      1
  red      cut            50 %   1.3 %  250      1
  green    skip
  yellow   skip
  blue     cut            80 %   4.2 %  500      1
  ...
```

## Your own profiles

Profiles live in one file:

| System | File |
|---|---|
| macOS | `/Library/Application Support/m300/profiles.toml` |
| Linux | `/etc/m300/profiles.toml` |

As long as the file does not exist, the built-in profiles are used. To start editing, write them to the file:

```sh
sudo m300 profiles init
```

Edit the file, check it, and update the printer:

```sh
m300 profiles check
sudo m300 setup
```

The print dialog shows the new profiles after `m300 setup`. The profiles are copied into the printer's description at that moment; editing the file alone changes nothing.

## File format

```toml
default = "birch-3mm"

[profiles.birch-3mm]
name = "Birch plywood 3 mm"
note = "Tested 2026-12, 25 W"

[profiles.birch-3mm.pens]
black = { mode = "engrave", power = 100, speed = 33, ppi = 500 }
red   = { mode = "cut", power = 50, speed = 1.3, ppi = 250, passes = 2 }
blue  = { mode = "cut", power = 80, speed = 8.3, ppi = 500 }
```

The identifier in `[profiles.<identifier>]` is what you pass to `lp -o Profile=`: up to 30 lower-case letters, digits and hyphens.

### Pen settings

Pens are named after their colours: `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `orange`. A pen that is not listed is skipped.

| Setting | Values | Meaning |
|---|---|---|
| `mode` | `engrave`, `cut`, `engrave+cut`, `skip` | What the pen does with artwork in its colour. These are the vendor driver's RAST, VECT, RAST/VECT and SKIP |
| `power` | 0 to 100 | Laser power in percent |
| `speed` | above 0, up to 100 | Speed in percent; 100 % is 45 inches per second |
| `ppi` | 10 to 1000 | Laser pulses per inch |
| `passes` | 1 to 20, default 1 | How often each outline is cut |
| `colour` | e.g. `"#ff6600"` | A different colour for this pen; rarely needed |

A pen has one power and speed for both engraving and cutting. That is why the built-in profiles use separate colours for engraving and cutting.

### Profile settings

All are optional.

| Setting | Values | Default |
|---|---|---|
| `name` | text shown in the print dialog | the identifier |
| `note` | free text | |
| `dpi` | 1000, 500, 333, 250, 200 | 500 |
| `dither` | `halftone`, `error-diffusion`, `threshold` | `halftone` |
| `raster-direction` | `both`, `left-to-right`, `right-to-left` | `both` |
| `engrave-from` | `top`, `bottom` | `top` |
| `cut-order` | `optimized`, `as-drawn` | `optimized` |
| `clipart` | `true`, `false` | `false` |
| `mirror` | `true`, `false` | `false` |
| `invert` | `true`, `false` | `false` |
| `hairline-mils` | 0 to 100 | 5 (outlines up to 0.005 inch are cut) |
| `vector-scale` | `[x, y]`, each 0.9 to 1.1 | `[1.0, 1.0]` |
| `bidirectional-offset-mils` | -50 to 50 | 0 |

`vector-scale` corrects cut sizes if parts come out slightly too large or small. `bidirectional-offset-mils` shifts every other engraving line, to fix vertical edges that look jagged when engraving in both directions.

## Importing settings from the Windows driver

In the Windows driver, save your settings to a `.LAS` file. Then:

```sh
sudo m300 profiles import-las plywood.las --id plywood --name "Plywood"
sudo m300 setup
```

Power, speed, pulse rate, mode and colour of all eight pens are taken over, along with resolution, engraving direction, mirror, invert, vector scaling and the cutting order. The command lists what it could not take over; the dither method is one of those and must be set by hand.

Importing rewrites the profiles file, so comments in it are lost.
