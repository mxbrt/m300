# Drawing and printing

## How to draw

Set the page to the bed size, **24 × 12 inches (609.6 × 304.8 mm), landscape**. The top-left corner of the page is the top-left corner of the bed. A smaller page also works; it is placed in the top-left corner.

### Colour selects the pen

The driver has eight pens. Each has a colour, and a profile gives each pen its power, speed and pulse rate.

| Pen | Colour | Red | Green | Blue |
|---|---|---|---|---|
| 1 | Black | 0 | 0 | 0 |
| 2 | Red | 255 | 0 | 0 |
| 3 | Green | 0 | 255 | 0 |
| 4 | Yellow | 255 | 255 | 0 |
| 5 | Blue | 0 | 0 | 255 |
| 6 | Magenta | 255 | 0 | 255 |
| 7 | Cyan | 0 | 255 | 255 |
| 8 | Orange | 255 | 102 | 0 |

In the built-in profiles:

- **black** engraves,
- **red** cuts through,
- **blue** scores (a thin line on the surface),
- **green** engraves deeper, for materials where the manual gives a second setting,
- the other pens are skipped.

Use exactly these colours. A colour that is not a pen colour goes to the pen it resembles most: every grey goes to black, pink goes to red. When engraved, a lighter shade becomes a pattern of dots.

### Thin outlines are cut, everything else is engraved

- An outline up to **0.005 inch (0.127 mm)** wide is a cut line. Use your application's "hairline", or 0.001 inch.
- Fills, text, images and wider outlines are engraved.
- A shape with both a fill and a thin outline is engraved and cut.

Engraving is what you see: an object on top hides what is under it, and white engraves nothing, so a white shape can mask part of an engraving. Cut lines are different: they are cut even when another object covers them, and two outlines on top of each other are cut twice.

The laser cuts along the middle of the line and removes some material on both sides. On 3 mm poplar plywood with the Wood profile the cut is about 0.25 mm wide: a square drawn 20 mm wide came out as a 19.7 mm piece and a 20.2 mm hole. The driver does not correct for this; draw parts that must fit larger by that amount.

The laser engraves first, pen by pen, then cuts, pen by pen. Within a pen, inner shapes are cut before the shapes around them, so a part does not drop out before its holes are cut.

## Printing

Print as usual and choose the printer **M300**. The driver's settings are in the print dialog, on macOS under **Printer Options**:

| Option | Choices | Meaning |
|---|---|---|
| Material profile | your profiles | Power, speed and pulse rate for every pen |
| Engraving resolution | 1000, 500, 333, 250, 200 dpi | Finer is slower, and darker: see below |
| Shades | Halftone pattern, Error diffusion, Black and white | How greys and tints become dots |
| Engraving direction | Both directions, Left to right, Right to left | Both is fastest |
| Engrave from | Top, Bottom | Bottom-up keeps smoke off finished areas on some materials |
| Cutting order | Inner shapes first, As drawn | |
| Clipart mode | On, Off | Engraves everything with the black pen and cuts nothing; for artwork not drawn for a laser |
| Mirror | On, Off | Flips the page, for engraving the back of clear material |
| Invert | On, Off | Engraves the negative |

Every option except the profile starts at **As in the profile**.

A profile's power and speed belong to its resolution. They are sent unchanged at any other, as the Windows driver does: at 1000 dpi the lines are twice as dense as at 500 dpi, so the engraving comes out darker and deeper, and at 200 dpi lighter. For a finer resolution, lower the power or raise the speed.

Make sure the application prints at 100 % scale and does not add margins or "fit to page".

When the job has been sent, the laser's panel shows its name and the first pen's settings. Check them, switch on the extraction, and press Start.

### From the command line

```sh
lp -d M300 -o Profile=acrylic -o EngraveDPI=250 drawing.pdf
```

Single pen settings can be changed for one job:

```sh
lp -d M300 -o pen-red-power=60 -o pen-red-speed=2 -o pen-red-passes=2 drawing.pdf
```

The pen settings are `power`, `speed`, `ppi`, `passes` and `mode` (`engrave+cut`, `engrave`, `cut` or `skip`).

### From Inkscape

Set **File → Document Properties** to 609.6 × 304.8 mm. Give cut lines a stroke width of 0.025 mm and no fill.

If printing from Inkscape gives a wrong size, or engraves lines that should be cut, Inkscape has sent the page as a picture. Use **File → Save a Copy → PDF** and print the PDF from a PDF viewer or with `lp`. In Inkscape's print dialog, the **Rendering** tab must be set to **Vector**.

## Checking a job before it runs

`m300 render` does everything the driver does, without sending anything:

```sh
m300 render drawing.pdf --profile wood --preview preview.png
```

```text
profile: Wood (wood)
pen 1 (black): engrave 354 lines at 500 dpi, power 100 %, speed 33 %, 500 ppi
pen 2 (red): cut 1 path(s), 28 mm, power 50 %, speed 1.3 %, 250 ppi
area: 36.0 x 29.0 mm, 71.0 mm from the left and 11.0 mm from the top of the bed
time: more than 29 s
```

The preview shows engraving in black and cut lines in their pen colour, on the bed. Warnings name anything that was left out, such as outlines in a colour whose pen does not cut.

The time is a lower bound: it counts the laser-on travel at the set speeds, without acceleration and the moves in between.
