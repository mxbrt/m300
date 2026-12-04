# Test fixtures

| Path | What it is | Where it came from |
|---|---|---|
| `golden/protocol.json` | Job header, page header, trailers, pen settings, scanlines at all five resolutions, one vector pass | The vendor driver's own spool routines (driver 1.10 N) run in a CPU emulator |
| `golden/rle.json` | Compressed scanlines: edge cases and 200 random lines | The vendor driver's compression routine, same emulator |
| `golden/jobs.json`, `golden/job-*.bin` | Whole jobs and the inputs they were built from | The Python encoder whose job layout was confirmed on the machine |
| `windows-capture.prn` | A real job: a test design printed from Inkscape through the Windows driver at 500 DPI | Captured from the Windows print spooler |
| `windows-capture.las` | The Windows driver settings used for that capture | Saved from the driver's settings dialog |
| `corpus/` | Print PDFs and the SVGs they were made from | See `docs/spike-findings.md` |

The golden files cannot be regenerated from this repository: the generator needs the proprietary driver, which is not distributed here. They only need regenerating if new reference cases are wanted.
