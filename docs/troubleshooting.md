# Troubleshooting

## The job does not arrive at the laser

Look at the printer's status first. It carries the last message of the driver or of the printing system:

```sh
lpstat -p M300
```

| Message | Meaning and fix |
|---|---|
| `there is nothing to engrave or cut on the page` | Nothing on the page is in the colour of a pen that engraves or cuts. The message says what was left out |
| `there is no profile "x"` | The profile was removed. Run `sudo m300 setup` and choose another |
| `Filter failed`, without more | See the CUPS log below |
| `The printer is offline.` | The printing system cannot find the adapter. Plug it in; the job waits in the queue and is sent by itself once the adapter is back. Moving the adapter to another USB port needs no new setup. To test the connection without the printing system, see [below](#sending-a-job-without-cups) |

A job whose preparation failed stays in the queue, held. Remove it with `cancel -a M300`.

To see what happened to a job in detail:

```sh
grep -i m300 /var/log/cups/error_log | tail -50
```

On macOS 26, if the filter does not run at all, look for sandbox denials:

```sh
log show --last 10m --predicate 'eventMessage CONTAINS "Sandbox" AND eventMessage CONTAINS "pdftom300"'
```

## Lines that should be cut are engraved, or missing

- **The outline is too wide.** Only outlines up to 0.005 inch (0.127 mm) are cut.
- **The colour's pen does not cut.** In the built-in profiles only red and blue cut. `m300 render` warns: `thin outline(s) in the colour of pen N were left out`.
- **The application sent a picture.** Then there are no outlines at all, and everything is engraved. Save as PDF and print that. Check with `m300 render file.pdf`: it must list `cut ... path(s)`.

## Everything is engraved as dots

The colours are not exact pen colours. A dark grey instead of black is engraved as a dot pattern. Use the exact colours in the [table](printing.md#colour-selects-the-pen), or switch off colour management in the application. Choosing **Shades: Black and white** makes every shade either solid or nothing.

## The size or position is wrong

- Print at 100 %, without "fit to page" and without margins.
- Use the bed-sized page, 24 × 12 inches landscape.
- If cut parts are consistently a little too large or small, measure and set `vector-scale` in the [profile](profiles.md#profile-settings).

## Vertical edges look jagged

When engraving in both directions, alternate lines can be offset slightly. Set `bidirectional-offset-mils` in the profile, or choose **Engraving direction: Left to right**, which is slower but always aligned.

## Sending a job without CUPS

To separate driver problems from printing-system problems, make the job and send it directly:

```sh
m300 render drawing.pdf --job drawing.m300
m300 devices
sudo m300 send drawing.m300
```

`m300 decode drawing.m300` lists what the job contains.

`m300 send` reports what went wrong:

| Message | Meaning and fix |
|---|---|
| `the USB adapter was not found; is it plugged in?` | Plug in the adapter. With several USB printers, name the adapter with `--device`, as `m300 devices` lists it |
| `the transfer stopped after N of M bytes ... switch it off and on` | The cable or adapter failed mid-job. The laser holds half a job: switch it off and on, check the parallel cable, send again |
| `the laser is busy, waiting` | The laser is not taking data, for example because its memory is full or it is running a job. The command waits up to ten minutes |
