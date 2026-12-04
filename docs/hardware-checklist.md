# Hardware checklist

Everything in the driver that can be tested without the machine is tested automatically. This list is what remains: the steps that need the real M-300, ordered from safest to riskiest. Tick them off once; note anything that differs.

Use scrap material, keep the lid closed, switch on the extraction, and stay at the machine.

## Before the first job

- [ ] **Read the wattage on the laser cartridge's label.** The built-in profiles assume 25 W. If it says something else, do not use them unchanged: take the values for your wattage from section 6 of the manual.

## Connection

- [ ] Plug in only the USB adapter, laser off. `m300 devices` lists it.
- [ ] `lpinfo -v` lists it. Note whether as `usb://...` (the system's backend), `m300usb://...` (ours), or both.
- [ ] `sudo m300 setup` creates the queue. Note which device address it chose.
- [ ] On macOS 26: the package installed without errors, and `ls /usr/libexec/cups/backend/m300usb` shows whether the backend could be installed.
- [ ] Laser on. Print a small design with the **Test (low power)** profile. The panel shows the job name. Do not press Start yet.
- [ ] If nothing arrives: `lpstat -p M300` shows why. If the queue uses `usb://`, repeat with `sudo m300 setup --device m300usb://...` and the other way round. Note which works. If neither does on macOS 26, that is the case the design keeps a third option for; see [design findings](spike-findings.md).

## Panel values

- [ ] The panel shows the power, speed and PPI that `m300 render` printed for the first pen (speed may differ in the last digit, such as 32.8 for 33).

## Cutting

- [ ] **Test** profile, a red 20 mm square on cardboard: it is 20.0 × 20.0 mm and closed.
- [ ] **Wood** profile, 3 mm plywood, a red rectangle around a blue line: the rectangle is cut through, the line is scored.
- [ ] Two red shapes, one inside the other: the inner one is cut first.
- [ ] A red outline with `-o pen-red-passes=2`: it is cut twice.
- [ ] A design that reaches into all four corners of the bed (24 × 12 in page): the corners are where expected, nothing hits the limits.

## Engraving

- [ ] 500 DPI, both directions, text and a filled shape in black: edges are straight, nothing is mirrored or doubled.
- [ ] The same at 1000, 333, 250 and 200 DPI: same size and position each time. (Only 500 DPI has run on the machine so far.)
- [ ] **Engraving direction: Left to right**: same picture, slower.
- [ ] **Engrave from: Bottom**: same picture, built up from the bottom.
- [ ] A photo or grey gradient with **Shades: Halftone pattern** and **Error diffusion**: shades are visible.
- [ ] Black and green areas in one job (on a profile where green engraves, such as Acrylic): two engraving passes with different settings.
- [ ] A large engraving, at least 150 × 100 mm at 500 DPI: the job transfers completely and runs to the end.

## Options

- [ ] **Mirror**: the result is flipped left to right.
- [ ] **Clipart mode** with a coloured drawing: everything is engraved, nothing cut.
- [ ] If cut parts are off by a consistent factor, set `vector-scale` and repeat the 20 mm square.
- [ ] If vertical engraved edges look jagged, set `bidirectional-offset-mils` and repeat.

## Printing from applications

- [ ] Inkscape, **File → Print**, bed-sized page: cut lines are cut, the size is right.
- [ ] Inkscape, saved as PDF, printed from a PDF viewer: the same.
- [ ] One other application you use.

## Failure handling

- [ ] Unplug the adapter and print: the printer status says the adapter was not found, and the job is not lost silently.
- [ ] Print a second job while the first is still in the laser's memory: note what the laser does.

## Default profiles

- [ ] For each material you use, run a small engrave, score and cut sample with its profile, and adjust the values in your profiles file.
