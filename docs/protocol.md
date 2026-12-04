# ULS M-300 job format

This describes the byte stream the ULS Windows driver sends to an M-300. It was reconstructed by static analysis of the vendor driver; see [Sources](#sources) and [Confidence](#confidence).

The parts listed under [Confirmed on the machine](#confirmed-on-the-machine) have been checked on a real M-300; the rest comes from the driver's code alone. Every claim is tagged:

- **[code]**: read directly from the driver's code.
- **[inferred]**: a reasonable reading of the code that could still be wrong.
- **[unverified]**: needs a capture or a test on the machine.

## Overview

- The M-300 belongs to machine family 5 (see [Machine table](#machine-table)). Families below 7 share an **HPGL-based format with ULS escape sequences**. Families 7 and up (VL, VLS, PLS) use a different text format with tagged settings such as `DPI(500)`; that format is not covered here.
- A job is a single byte stream. It mixes:
  - binary escape commands: `ESC <letter> <args>`, with multi-byte integers **big-endian**;
  - HPGL text: `IN;`, `PU`, `PD`, `PA`, …;
  - binary raster scanlines: `ESC l …`.
- **Units:** both vector and raster positions are in **mils** (1/1000 inch). The origin is the **bottom-left** of the bed and Y points up (away from the operator). Both are Y-flipped relative to the page: `Y = bed_height_mils − y`. **[code]**
- **Work area:** 24000 × 12000 mils (609.6 × 304.8 mm). **[code]** (machine table)

## Job layout (family 5)

```
JOB HEADER
  00 × 1024                       padding                                   [code]
  "\r\n"
  ESC Z                           reset                                     [code]
  ESC j …"JOBHEADER"              comment (see Comments)                    [code]
  ESC j …"(C) ULS 2015-05-20 XP/Vista/7/8 V1.10 N"                          [code]
  ESC j …"DRIVER COMPILED TIMESTAMP:May 20 2015 13:30:05"                   [code]
  ESC x <u8 machine_id>           machine id; 52 (0x34) for the M-300      [code]
  ESC t <name> "-" <NN> "~"       job name (see Job name)                   [code]
  "\r\n;IN;DF;PS0;DT~\r\n"        HPGL init, defaults, plot size 0, label terminator '~'   [code]
  ";SP0;"                         select pen 0                              [code]

PAGE HEADER (once per page)
  ESC j …"PAGEHEADER"
  ESC b <u16 1>                                                             [code]
  [ESC d <u16> / ESC # <u8> <u8>] only when the deflection/calibration option is on   [code]
  ESC r <u8 step | flags>         raster step (see Resolution)              [code]
  "\r\n;PU;\r\n"

RASTER PASSES (once per pen whose mode allows raster, see Pens)
  <pen settings block>            see Pen settings                          [code]
  ESC l …                         one command per scanline with dots        [code]

VECTOR PASS
  "PU" ESC U                                                                [code]
  ESC r <u8 step>                                                           [code]
  for pen = 1..8, if the pen has vectors:
    <pen settings block>
    paths: "PA" x "," y ("PD" | " ") x "," y " " x "," y … "PU"          [code]
  "PU"

PAGE TRAILER
  ESC j …"PAGETRAILER"
  <pen settings block for the first used pen>                               [code]
  "PU;\r\n"

JOB TRAILER
  ESC j …"JOBTRAILER"
  "PU;\r\n"
  ESC e                           end of job                                [code]
```

The order is raster passes first, then the vector pass. It comes from the banding state machine (`FUN_10003451`, `DrvNextBand`), and I haven't traced every branch yet. **[inferred]**

## Primitives

### Comments: `ESC j`

```
1B 6A  <u16 len>  "\r\n<"  text  ">\r\n"        len = strlen(text) + 6
```

`len` counts every byte after the length field. The firmware presumably skips comments. Our encoder may omit them, but should include them at first, to stay as close to the original as possible. **[code]**

### Job name: `ESC t`

```
1B 74  name[≤12 chars]  "-"  NN  "~"
```

- `name` is the document title truncated to 12 characters (`%-*.*S` with width = precision = min(len, 12), so it is never padded).
- `NN` is a two-digit counter (`%02d`, capped at 99) from `pdev+0x6d8`, most likely a job or page number.
- Its role in the machine's multi-file memory is a guess: the manual's "NONAME" placeholder suggests this is the name shown on the control panel. **[inferred]**

## Pen settings

Up to 8 pens. In the Windows driver, each pen corresponds to one drawing color; the default order is Black, Red, Green, Yellow, Blue, Magenta, Cyan, Orange.

Block for family 5 (`SpoolPenSettings`, `0x1000a30a`):

```
ESC j …"PEN# n SPD:… PWR:… PPI:…"     comment                         [code]
ESC v  <u16 speed>                    speed  = min(round(pen.speed × k × 10), 64800)    [code]
ESC p  <u16 power>                    power  = pen.power << 5                           [code]
ESC s  <u8  ppi>                      ppi    = pen.ppi / 10   (see note)                [code]
[ESC a <u8 air_assist>]               only if air assist is enabled and the value changed   [code]
```

- `k` is 1.0 unless a speed-calibration option (`pdev+0x1064`) is set; then `k = pdev[0xad4] / pdev[0xad8]`. **[code]**
- `round` means `trunc(x + 0.5)`. **[code]**
- In some raster modes (photo, 3D, or `pdev+0x10e4`) PPI is replaced by the constant `100`. **[code]**
- **Value ranges [confirmed on the M-300 panel]:**
  - `pen.power` is 0–1000, tenths of a percent, so 100 % = `ESC p 32000`. `ESC p 3200` showed as POWER 10.
  - `pen.speed` is in **0.01 inch/s** (`PenSpeedsCips`), so `ESC v` is in 0.001 inch/s. The panel shows speed as a percentage of the machine's maximum: 45 IPS on the M-300 (machine record `+0x44` = 4500), i.e. 100 % = `ESC v 45000`. `ESC v 5000` showed as SPEED 11.1 (5 / 45 IPS).
  - `pen.ppi` is pulses per inch, sent as `ppi/10`. `ESC s 50` showed as PPI 500.
  - The 64800 cap on `ESC v` matches the fastest machines in the table (64.8 IPS).

Per-pen DEVMODE record (`0x6c` bytes each, at DEVMODE+`0x454`, which is `pdev+0xb84`):

| Offset | Field (registry name) | Meaning |
|---|---|---|
| `+0x00` | `PenColorName` | UTF-16 color name, 32 chars |
| `+0x40` | `PenColorValue` | RGB color |
| `+0x48` | `PenSpeedsCips` | speed |
| `+0x4c` | `PenPowers` | power |
| `+0x50` | `PenRates` | PPI |
| `+0x54` | `PenZDisp` | Z offset (not sent for family 5) |
| `+0x58` | `PenMode` | 0 = RAST/VECT, 1 = RAST, 2 = VECT, 3 = SKIP, 4 = vector-only (no UI label) |
| `+0x64` | `PenAirAssist` | value for `ESC a` |

The pen mode decides which passes a pen appears in: raster passes if the mode is 0 or 1 (`bShouldRaster`, `0x10004844`), vectors if it is 0, 2 or 4 (`bShouldVector`, `0x100048c2`). **[code]**

## Resolution

- The DPI the user picks is turned into a step size (the UI's DPI setter, `uls2kui.dll` `0x10011c9a`): **[code]**
  ```
  step          = clamp(trunc(1000 / dpi + 0.5), 1, 10)
  effective_dpi = trunc(1000 / step + 0.5)
  scale         = 1000 / effective_dpi                      mils per pixel (double)
  ```
- This gives 1000, 500, 333, 250 or 200 DPI for steps 1–5, the list in the M-300 manual.
- `ESC r <u8>` sends `step`, ORed with `0x10` in photo/3D modes. **[code]**
- At 333 DPI (step 3, scale 3.003) the driver applies a small rounding correction to scanline Y positions (`pdev+0x258/0x25c`). **[code]**
- Separate vertical (LPI) settings exist (`Resolution`, DEVMODE+`0x7c4` and +`0x7cc`). **[code]**

## Raster scanlines: `ESC l`

```
1B 6C  <u16 len>  <u16 X>  <u16 Y>  00  <dir>  [<u16 raw_len>]  <data>
```

| Field | Meaning |
|---|---|
| `len` | Byte count after this field: `raw_len + 6` uncompressed, `comp_len + 8` compressed. **[code]** |
| `X` | Start X in mils: `trunc((x_px + 1) × scale + tweak + 0.5)`, clamped to ≥ 0. `tweak` is a bidirectional compensation from `LLTweak` (`pdev+0x1068`); it is applied with opposite signs for E and W lines. **[code]** |
| `Y` | `bed_height_mils − trunc((y_px + 1) × scale + 0.5)`. `bed_height_mils` is 12000 for the M-300. **[code]** |
| `00` | Always zero (single head). **[code]** |
| `dir` | `'E'` (0x45), left→right, or `'W'` (0x57), right→left. In portrait orientation these become `'S'` and `'N'`. The M-300 normally runs landscape (orientation 2), which the UI forces unless rotary is on. **[code]** |
| | `dir \| 0x20` (lowercase `e`/`w`) marks compressed data; then `raw_len` follows. Compression is used when the `Compress` option is on and the result is smaller. **[code]** |
| `data` | Packed pixels, uncompressed or compressed (see below). **[code]** |

- **Bit packing:** 1 bit per pixel, MSB first; any nonzero pixel is a dot. `raw_len = ceil(width / 8)`. Photo and 3D modes use 4 bits per pixel instead (high nibble first). **[code]**
- **Line selection (`SpoolRasterBand`, `0x1000b6f1`):** the driver only emits lines that contain dots. For each line it keeps the leftmost and rightmost dot (`plLeftPixelStart`, `plRightPixelStart`) and a direction chosen per line (`piScanDir`). **[code]**
- **Line order:** top row first. With `PrintDir` (`pdev+0x1138`) = `'U'`, the order reverses to bottom-up. **[code]**
- **`'W'` lines are sent in travel order, right to left.** X is computed from the column *after* the rightmost pixel, i.e. where the head starts. Before spooling a band, the driver **reverses the pixels of every `W` row** (`ReverseWestRows`, `0x100033c3`), so the first bit of a `W` line is its rightmost pixel. **[code]**
  - Confirmed on the machine: our first plywood job sent `W` lines left to right, and every other line came out mirrored. The circle appeared as arcs next to the "F", and the "F" and thin lines appeared inside the circle. A solid block looked fine because it mirrors onto itself.
  - Also confirmed by `crates/m300-core/tests/golden.rs`, which rebuilds the Windows capture byte-identically including the reversal.
- **Direction (`AssignScanDirections`, `0x1000301d`):** `RasterDir` (`pdev+0x113c`) is `'E'`, `'W'` or `'B'`. With `'B'`, every line that contains dots alternates direction, starting with `'E'`. The alternation state (`pdev+0x250`) persists across bands. **[code]**
- **Bounds (`ExtendScanBounds`, `0x100031f5`):**
  - Optionally, both ends are widened by an overscan margin. The margin is enabled by `pdev+0xf30` and grows with pen speed, from 0.008″ up to 2.5″ at the current DPI. **[code]**
  - The right end is then **trimmed** so the width is a multiple of 8 pixels. Without overscan this can drop up to 7 dots at the end of a line. That looks like a driver quirk, so our encoder pads to a whole byte instead. **[code]**

### Compression

A PackBits-style run-length encoding (`FUN_1000aad7`): **[code]**

```
0x03..0x7F  v          a run: repeat byte v, n times (n = control byte, 3..127)
0x81..0xFF  b1..bn     a literal: copy the next n bytes (n = control − 0x80, 1..127)
```

- Only runs of 3 or more identical bytes are encoded as runs. Runs longer than 127 are split into `0x7F v` chunks. If a split leaves 1–2 bytes, they are pushed back into the input and become the start of the next literal or run.
- Literals longer than 127 bytes are split into chunks of `0xFF` + 127 bytes.
- The control bytes `0x00`–`0x02` and `0x80` are never produced.

A byte-exact reimplementation is in `crates/m300-core/src/rle.rs`, tested against output of the original routine (`tests/fixtures/golden/rle.json`).

## Vectors

- Vector output is HPGL text with no `;` terminators between coordinate pairs: **[code]**
  ```
  PU PA x0,y0 PD x1,y1 x2,y2 … PU
  ```
  More precisely, `PA` + the first point, then `PD` if the pen was up (otherwise a space), then the remaining points separated by spaces.
- **Pen state:** the driver tracks pen up/down (`pdev+0x260`) and only emits `PU`/`PD` when the state changes. **[code]**
- **Coordinates:** GDI paths come in 28.4 fixed-point device pixels. The driver converts them to mils in 28.4 (`trunc(v × scale + 0.5)`), flips Y (`H − y`), then emits `(v + 8) >> 4`, i.e. mils rounded to the nearest unit. **[code]**
- **Options:**
  - `VectorXScale`/`VectorYScale` (10000 = 1.0) scale the coordinates. **[code]**
  - `Mirror` flips X. **[code]**
  - The `VectorOptimizer` option reorders paths (`FUN_1000eeaf`). **[code]**
- **Path storage:** paths are buffered in records of `0x210` bytes: pen, continuation flag, closed flag, count, then up to 32 X and 32 Y values. The driver closes a figure by repeating its start point. **[code]**
- **Order:** pens are sent in index order 1..8. Each pen's settings block is sent once, before its first path. **[code]**

## Machine table

`uls2000.dll` contains 109 machine records, `0xF0` bytes each (`0x10018c40`). They are copied into the DEVMODE at `+0x364` (`LookupMachineByName`, `0x10010f0d`). The M-300 record at `0x1001c840`, with offsets relative to the record:

| Offset | Value | Meaning |
|---|---|---|
| `+0x00` | `"M-300"` | name (UTF-16, 32 chars) |
| `+0x44` | 4500 | max vector speed in 0.01 IPS (45 IPS, matching the INF comment) |
| `+0x50` / `+0x54` | 3048 / 6096 | bed height / width in 0.1 mm |
| `+0x58` / `+0x5c` | 12000 / 24000 | bed height / width in mils (`pdev+0xaec` / `+0xaf0`) |
| `+0x60` / `+0x64` | 1000 / 1000 | max DPI / LPI |
| `+0x68` | 52 | machine id, sent as `ESC x` |
| `+0xa4` | 5 | **family** (`pdev+0xb38`): 5 = M-300 / M-class / LASER 2001 99, 6 = M-360/V-460/X-660/SuperSpeed, 7 = VL, 8 = VLS/PLS/ILS |
| `+0xa8` | 5 | variant (`pdev+0xb3c`) |

The M-300 record is identical to "M CLASS", "LASER 2001 99" and "ISL2001 99" apart from the name.

## DEVMODE fields used above

These are offsets into the DEVMODE (the driver's PDEV holds it at `pdev+0x730`). The names come from the UI's registry and INI persistence code.

| DEVMODE | PDEV | Name | Notes |
|---|---|---|---|
| `0x4c` | `0x77c` | `dmOrientation` | 2 = landscape (normal) |
| `0x5a` | `0x78a` | `dmPrintQuality` | effective DPI |
| `0x364` | `0xa94` | machine record | see Machine table |
| `0x454` | `0xb84` | pens[8] | see Pen settings |
| `0x7c0` | `0xef0` | `ScanResolution` | DPI the user picked |
| `0x7c4` | `0xef4` | `Resolution` | |
| `0x7c8` | `0xef8` | raster step | `ESC r` |
| `0x7d0` / `0x7d8` | `0xf00` / `0xf08` | X / Y scale | mils per pixel |
| `0x7f0` | `0xf20` | `Mirror` | |
| `0x924` | `0x1054` | `Compress` | enables RLE |
| `0x93c` | `0x106c` | `LLTweak` | |

## Verification against the driver code

The reference output was produced by running the driver's own spool functions under Unicorn, a CPU emulator. That tooling needs the vendor driver and is not part of this repository; its results are stored in `tests/fixtures/golden`. The emulator harness:

- It builds a synthetic M-300 PDEV, with the machine record copied from the driver's own table, and sets fields the way the UI DLL's setters do.
- It calls `SpoolJobHeader`, `SpoolPageHeader`, `SpoolPenSettings`, `SpoolScanline`, `SpoolNormalVectors`, `SpoolPageTrailer` and `SpoolJobTrailer`.
- It collects the bytes the driver writes.

Tests compare our encoder (`crates/m300-core/src/protocol.rs`) with that output **byte for byte**:

```
nix develop --command cargo test -p m300-core
```

| Covered | Details |
|---|---|
| Header, trailers | job name truncation and counter |
| Page header | at every DPI |
| Pen settings | edge values |
| Scanlines | E/W, compressed and raw, all 5 DPIs, including the 333 DPI Y correction |
| Vector passes | multiple pens, paths over 32 points, degenerate paths |
| RLE | edge cases and 500 random lines |

This shows our encoder matches the driver's byte-level output. It does **not** cover:

- the order in which the driver's banding loop calls these pieces;
- how GDI drawing turns into pens and paths;
- how the firmware behaves.

## Confirmed on the machine

From the first tests on a real M-300, sent over a Prolific PL2305 USB-to-parallel adapter (`usb:067b:2305`):

- **Job file:** the M-300 accepts our job (header, page structure, pen block, trailer, `ESC e`).
- **Panel:** it lists the job under the `ESC t` name and shows the first pen's settings.
- **Units:**
  - power: `ESC p` = ‰ × 32;
  - speed: `ESC v` = 0.001 inch/s, 100 % = 45 IPS;
  - PPI: `ESC s` = PPI / 10.
- **Vector coordinates:** in mils, origin top-left as seen from the front (machine Y = 12000 − page y). A 20 mm square measured 20.0 × 20.0 mm.
- **Vector stream:** `PA x,y PD x,y x,y …` with space-separated pairs cuts the expected outline. At 10 % power and 50 % speed on wood the corners did not close; at 80 % / 8.3 % they did. So the gaps came from too little energy, not from the path.
- **USB:** the adapter's bulk OUT endpoint can be left stalled. Clearing the halt before writing fixes it.

### Windows driver capture (`tests/fixtures/windows-capture.prn`)

`tests/fixtures/corpus/src/windows-test.svg` was printed from Inkscape with driver 1.10 N at 500 DPI, bidirectional; the settings are in `tests/fixtures/windows-capture.las`. Inkscape sent the page as one image, so everything was engraved with pen 1 and the vector pass is empty. What it shows:

- **Scanlines:** every line is **full width**, 1499 bytes (pixels 4–11995). `E` lines start at X = 10 mils and `W` lines at X = 23994. All lines are compressed.
- **Line order:** only lines that contain dots are sent, top to bottom, alternating directions and **starting with `W`**.
- **Our encoder:** re-encodes all 448 lines byte-identically, and `build_job` reproduces the whole engraving pass byte-identically (`crates/m300-core/tests/golden.rs`).
- **Units:** the saved settings confirm them: 33 % speed = `PenSpeedsCips` 1485 (of 4500), power is stored in tenths of a percent, pen mode 2 = VECT.
- **Why the lines are full width:** Inkscape prints the page as one bitmap, white background included, and the driver bounds each line by the bitmap, not by the dots. Sent to the M-300 from the Mac, this capture engraves, but the head sweeps the full 24″ for every line. So full-width lines are an Inkscape side effect, **not** a firmware requirement. `build_job` crops lines to the dots by default (`full_width=False`).
- **Still unexplained:** our first engraving test, with cropped lines, produced "weird circular shapes" on the plywood.

Later tests on the machine, with jobs that send cropped, travel-ordered lines:

- **Raster engraving** at 500 DPI, in both directions, with compressed lines, engraves correctly.
- **Several pens in one job** run in the order engrave, then vectors by pen number.
- **A stalled USB transfer** is recovered by clearing the endpoint's halt; the laser must be restarted before resending.

Not yet run on the machine: the other resolutions (1000, 333, 250, 200 DPI), two or more engraving pens in one job, jobs larger than 27 KB, and designs at the bed edges.

## Sources

- Primary: `uls2000.dll` (rendering) and `uls2kui.dll` (UI) of the ULS Windows driver, version 1.10 N (2015-05-20). The driver is proprietary and not part of this repository.
- Function names and addresses in this document refer to that version, as decompiled with Ghidra.

## Confidence

- **High:** the byte layout of every command listed above. It comes directly from the code that writes it.
- **Medium:**
  - the units of pen power and speed;
  - the exact order of passes;
  - whether the firmware needs the 1024-byte padding and the comments.
- **Unknown until tested on the machine:**
  - how the firmware reacts to anything we change;
  - flow control on the parallel port;
  - the behaviour of `ESC b`, `ESC U`, `ESC x`, and the job name's `NN` field.
