# Hardware checklist

Everything in the driver that can be tested without the machine is tested automatically. This list is what remains: the steps that need the real M-300, ordered from safest to riskiest. Tick them off once; note anything that differs.

Use scrap material, keep the lid closed, switch on the extraction, and stay at the machine.

## Before the first job

- [x] **Read the wattage on the laser cartridge's label.** **It reads UL-25.** The built-in profiles assume 25 W. If it says something else, do not use them unchanged: take the values for your wattage from section 6 of the manual.

## Connection

- [x] Plug in only the USB adapter, laser off. `m300 devices` lists it.
- [x] `lpinfo -v` lists it as `usb://...`. **Yes, on macOS 15.7. Version 0.1.0-rc.1, which still had a USB backend of its own, listed it as `m300usb://...` as well.**
- [x] `sudo m300 setup` creates the queue. Note which device address it chose. **`usb://`, on macOS 15.7.**
- [ ] On macOS 26: the package installs without errors, and a job arrives at the laser through `usb://`.
- [x] Laser on. Print a small design with the **Test (low power)** profile. The panel shows the job name. Do not press Start yet.
- [ ] If nothing arrives: `lpstat -p M300` shows why. Try `sudo m300 send` with a job from `m300 render --job`, which goes to the adapter without the printing system, and note whether that works. If the system's `usb://` cannot send on macOS 26, see [design findings](spike-findings.md) for the options.

## Panel values

- [x] The panel shows the power, speed and PPI that `m300 render` printed for the first pen (speed may differ in the last digit, such as 32.8 for 33).

## Cutting

- [x] **Test** profile, a red 20 mm square on cardboard: it is 20.0 × 20.0 mm and closed. **On macOS 15.7 with `tests/hardware`, 3 mm poplar plywood, Wood profile: the piece measures 19.7 mm and the hole 20.2 mm, so 19.95 mm on the line with a 0.25 mm kerf. Closed.**
- [x] **Wood** profile, 3 mm plywood, a red rectangle around a blue line: the rectangle is cut through, the line is scored. **Run with the test design: red cut through; blue stayed a groove.**
- [x] Two red shapes, one inside the other: the inner one is cut first. **A circle inside a square: the circle was cut first.**
- [x] A red outline with `-o pen-red-passes=2`: it is cut twice. **Run with the magenta pen set to cut with two passes: traced twice.**
- [x] A design that reaches into all four corners of the bed (24 × 12 in page): the corners are where expected, nothing hits the limits. **Marks 15 mm inside each corner landed where expected; the last 15 mm to the limits were not driven.**

## Engraving

- [x] 500 DPI, both directions, text and a filled shape in black: edges are straight, nothing is mirrored or doubled.
- [x] The same at 1000, 333, 250 and 200 DPI: same size and position each time. (Only 500 DPI has run on the machine so far.) **Same size and position at all four. At equal power, 1000 DPI comes out darker and the lower resolutions lighter.**
- [x] **Engraving direction: Left to right**: same picture, slower. **With 1000 DPI.**
- [x] **Engrave from: Bottom**: same picture, built up from the bottom. **With 333 DPI.**
- [x] A photo or grey gradient with **Shades: Halftone pattern** and **Error diffusion**: shades are visible. **Halftone on a 150 × 100 mm fade at 500 DPI, error diffusion on a small bar at 250 DPI. On poplar at full power the shades differ only slightly.**
- [x] Black and green areas in one job (on a profile where green engraves, such as Acrylic): two engraving passes with different settings. **Wood profile with green set to engrave at 60 % speed for the job: the green area is lighter.**
- [x] A large engraving, at least 150 × 100 mm at 500 DPI: the job transfers completely and runs to the end. **150 × 100 mm, complete, no gaps or shifted lines.**

## Options

- [x] **Mirror**: the result is flipped left to right. **With 200 DPI.**
- [x] **Clipart mode** with a coloured drawing: everything is engraved, nothing cut.
- [x] If cut parts are off by a consistent factor, set `vector-scale` and repeat the 20 mm square. **Not needed: the 20 mm square is within 0.05 mm.**
- [x] If vertical engraved edges look jagged, set `bidirectional-offset-mils` and repeat. **Not needed: edges are straight when engraving in both directions.**

## Printing from applications

- [x] Inkscape, **File → Print**, bed-sized page: cut lines are cut, the size is right. **Inkscape 1.4.4 on macOS 15.7, Rendering set to Vector.**
- [x] Inkscape, saved as PDF, printed from a PDF viewer: the same. **Printed from Preview.**
- [x] One other application you use. **Preview, on macOS 15.7.**

## Failure handling

- [x] Unplug the adapter and print: note what the printer status says, and that the job is not lost silently. **On macOS 15.7 the job waited in the queue and arrived by itself once the adapter was plugged back in. While waiting, `lpstat -p M300` said "The printer is offline."**
- [x] Print a second job while the first is still in the laser's memory: note what the laser does. **On macOS 15.7 the second job is accepted, and the panel then shows the second job. The first appears to be replaced; whether it is still stored in one of the laser's other buffers was not checked.**

## Default profiles

- [ ] For each material you use, run a small engrave, score and cut sample with its profile, and adjust the values in your profiles file.
