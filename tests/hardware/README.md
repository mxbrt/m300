# Hardware test jobs

Seven jobs that cover the cutting, engraving and option items of the [hardware checklist](../../docs/hardware-checklist.md) on one sheet, without moving it.

```sh
sh tests/hardware/run.sh        # all steps
sh tests/hardware/run.sh 4      # from step 4
```

The script sends one job at a time with `lp`, says what to check, and waits while you press Start on the laser.

**Sheet:** 3 mm plywood, at least 420 × 140 mm, in the top-left corner of the bed. Where the sheet does not reach the other bed corners, masking tape on the table catches the corner marks. All jobs use the Wood profile.

| Step | File | Job settings | Checklist items |
|---|---|---|---|
| 1 | `1-cuts.pdf` | green set to engrave; magenta set to cut with two passes; blue at low power | 20 mm square, inner shape first, two passes, two engrave pens, bed corners |
| 2 | `2-patch.pdf` | 1000 DPI, left to right | resolution, engraving direction |
| 3 | `3-patch.pdf` | 333 DPI, from the bottom | resolution, engrave from |
| 4 | `4-patch.pdf` | 250 DPI, error diffusion | resolution, shades |
| 5 | `5-patch-mirror.pdf` | 200 DPI, mirror | resolution, mirror |
| 6 | `6-clipart.pdf` | clipart mode | clipart mode |
| 7 | `7-large.pdf` | defaults (500 DPI, halftone) | large engraving, shades |

Steps 2 to 5 pair a resolution with another option to keep the number of jobs down. If one comes out wrong, send it again with only one of the two settings to see which is at fault.

The Wood profile has no settings for green and magenta, so step 1 gives them for that job: green engraves at 100 % power and 60 % speed, magenta cuts at 40 % power and 4.2 % speed, twice.

The corner marks are 15 mm inside the bed's corners (the bed is 609.6 × 304.8 mm). In step 1 blue draws only these marks, and runs at 10 % power and 20 % speed so that it marks tape on the bare table without burning through to it. The mirrored patch is drawn on the far side of the page, so that the mirrored job lands in the row with the others.

`make.py` wrote the PDFs: `python3 tests/hardware/make.py tests/hardware`.

`overview.pdf` shows all seven jobs on one bed-sized page as they should come out, with labels, for comparing with the sheet. It is not a job: do not print it to the laser.

## Inkscape

`inkscape-1-print.svg` and `inkscape-2-pdf.svg` are the same design on a bed-sized page, 30 and 100 mm from the left and 130 mm from the top: black text, a dot and a bar to engrave, a red 20 mm square to cut, a blue 50 × 40 mm frame to score. Print the first with **File → Print** (Rendering: Vector). Save the second with **File → Save a Copy → PDF** and print the PDF from a viewer. Both should come out alike, with a 20 mm square.
