# m300

`m300` is an open-source printer driver for the **Universal Laser Systems M-300** laser engraver. It runs on macOS and Linux and takes the place of the vendor's Windows-only driver.

The laser appears as an ordinary printer. You draw in any application that can print, choose **M300** in the print dialog, pick a material profile, and press Start on the laser.

It works like the vendor driver:

- **Colour selects the laser settings.** Eight pen colours each have their own power, speed and pulse rate.
- **Thin outlines are cut**, everything else is engraved.
- **A profile** holds the settings for one material. Seventeen come built in, taken from the M-300 manual.

## Status

The driver is complete but new. What has been checked, and how:

| Part | Checked by |
|---|---|
| Bytes sent to the laser | Compared byte for byte with the vendor driver's own code and with a real print from the Windows driver |
| Job layout, vector cutting, 500 DPI engraving | Run on a real M-300 with the earlier Python version of this encoder, which the current one reproduces exactly |
| Reading print jobs, colours, dithering, profiles | Automated tests, including prints through a real CUPS server |
| Running inside the macOS printing sandbox | Automated tests in strict sandbox mode |
| This version on a real M-300 | **Not yet.** See the [hardware checklist](hardware-checklist.md) |

Until the hardware checklist is done, treat every first job on a material as a test: check the panel before pressing Start and stay at the machine.

## Safety

A laser cutter can start a fire. This driver does not change that:

- Never leave the machine running unattended.
- Switch on the extraction before pressing Start. The driver cannot do it.
- The built-in profiles are the manual's sample values for a 25 W laser. They are starting points, not guarantees. Test on scrap first.
- This project is not affiliated with Universal Laser Systems and comes without warranty.
