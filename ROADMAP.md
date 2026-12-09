# Roadmap

Status on 2026-12-09: `v0.1.0-rc.1` is published and CI is green. The hardware checklist has been run on the real M-300 from a MacBook on macOS 15.7 and passed, apart from the items that need another system. What is left is a check on macOS 26 and Linux, the `v0.1.0` release, and the improvements after it.

## 1. Hardware checklist

Done on macOS 15.7; the results are in [docs/hardware-checklist.md](docs/hardware-checklist.md), and the test jobs in `tests/hardware`. No driver fault was found.

- [x] **Panel values** match what `m300 render` prints, for each pen.
- [x] **Dimensions:** a red 20 mm square measures 20.0 × 20.0 mm and is closed.
- [x] **Bed corners:** a design reaching all four corners of the 24 × 12 in page lands where expected.
- [x] **Wood profile on plywood:** red cuts through, blue scores. Done on 3 mm plywood.
- [x] **Cut order and passes:** inner shapes first; `pen-red-passes=2` cuts twice.
- [x] **Resolutions:** 1000, 333, 250 and 200 DPI give the same size and position as 500 DPI.
- [x] **Engraving options:** left to right, bottom-up, both shading modes, two engrave pens in one job.
- [x] **Large job:** an engraving of at least 150 × 100 mm at 500 DPI transfers completely.
- [x] **Mirror and Clipart mode.** Invert has not run on the machine.
- [x] **Port change:** with the adapter moved to another USB port, a job still arrives through `usb://`. Passed on macOS 15.7: the queue still had `location=1130000`, the adapter was at `location=130000`, and the job arrived.
- [x] **Inkscape:** File → Print directly, and a saved PDF printed from a viewer.
- [x] **Failure handling:** adapter unplugged; a second job while one is in the laser's memory.

## 2. Other systems

- [ ] **macOS 26.** The plan names it as a target, and its print sandbox is stricter than on macOS 15. CI has shown that the filter runs there; sending to the adapter from a sandboxed backend has not been tried. Needs a Mac on macOS 26 with the adapter. If `usb` cannot send there, bring back the `m300usb` backend from git history, or build the helper outside the sandbox described in `PLAN.md`.
- [ ] **Linux.** Install the `.deb` or `.rpm` on a machine with the adapter and repeat the connection steps and one job.

## 3. Release 0.1.0

- [x] **Remove our `m300usb` backend** (decided 2026-12-09). The system's `usb` backend sends every job; ours never sent one. If `usb` fails on macOS 26, it can be brought back from git history.
- [x] Remove the four `*.profraw` files tracked under `crates/m300-cups/` and ignore the pattern.
- [x] Record the results in the checklist, `README.md` and `PLAN.md`.
- [ ] Build the package from `main`, install it on the Mac and send one job. The hardware tests ran on 0.1.0-rc.1, before the backend was removed.
- [ ] Decide whether 0.1.0 waits for macOS 26 and Linux, or states that only macOS 15 was verified on hardware.
- [ ] Set the version to `0.1.0`, tag `v0.1.0`, and check the published packages install.

## 4. After 0.1.0

- [ ] **Set up the printer queue automatically.** Today the installer only creates the queue if the adapter is plugged in during installation; otherwise the user runs `sudo m300 setup`. Create the queue at install time regardless, and re-run setup by itself when the profiles file changes, so that no manual step remains.
- [ ] **Select the bed size automatically in the print options.** The PPD already declares "Bed 24 x 12 in" as its default page size, so first find out why the dialog does not pick it.
- [ ] **Tune the material settings.** The built-in profiles are the manual's 25 W values and are untested on real material. Run engrave, score and cut samples for each material in use and correct the defaults, starting with Wood on 3 mm plywood.
- [ ] **Add an override for power settings (engraving, cutting) in the print dialog.** Today per-pen overrides exist only on the command line (`-o pen-red-power=60`). Add print-dialog options for engraving power and cutting power that default to "As in the profile".
- [ ] **Research power settings for different resolutions.** Power and speed are sent unchanged at every resolution, as the Windows driver does, so the same profile engraves darker at 1000 DPI and lighter at 200 DPI than at 500 DPI. Find out what the manual recommends per resolution, measure it on material, and decide whether profiles should carry values per resolution or the driver should scale them.
- [ ] **Fix the preview of shaded areas.** At its default resolution `m300 render --preview` shows them as solid black.
