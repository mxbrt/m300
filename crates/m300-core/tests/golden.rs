//! Byte-for-byte comparison with reference output.
//!
//! `tests/fixtures/golden/protocol.json` and `rle.json` were produced by the
//! vendor driver's own spool routines (driver 1.10 N) running in an emulator.
//! The `job-*.bin` files come from the Python encoder that was tested on the
//! machine. `windows-capture.prn` is a real print from the Windows driver.

use std::collections::BTreeMap;

use m300_core::bitmap::Bitmap;
use m300_core::decode::{Command, parse};
use m300_core::job::{JobOptions, Page, RasterLayer, build_job};
use m300_core::protocol::{Direction, Encoder, M300, Pen, RasterDirection, Resolution};
use m300_core::rle;
use serde_json::Value;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&fixture(name)).unwrap()
}

fn hex(value: &Value) -> Vec<u8> {
    let text = value.as_str().unwrap();
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn int(value: &Value) -> i64 {
    value.as_i64().unwrap()
}

fn bits(packed: &[u8], n: usize) -> Vec<bool> {
    (0..n)
        .map(|i| packed[i >> 3] & (0x80 >> (i & 7)) != 0)
        .collect()
}

fn pen(value: &Value) -> Pen {
    Pen {
        power: int(&value[0]) as u16,
        speed: int(&value[1]) as u32,
        ppi: int(&value[2]) as u16,
    }
}

fn encoder(dpi: u32) -> Encoder {
    Encoder::new(M300, Resolution::from_dpi(dpi))
}

#[test]
fn job_header_matches_driver() {
    for case in json("golden/protocol.json")["job_header"]
        .as_array()
        .unwrap()
    {
        let name = case["name"].as_str().unwrap();
        let counter = int(&case["counter"]) as u32;
        assert_eq!(
            encoder(500).job_header(name, counter),
            hex(&case["out"]),
            "{name}"
        );
    }
}

#[test]
fn page_header_matches_driver() {
    for case in json("golden/protocol.json")["page_header"]
        .as_array()
        .unwrap()
    {
        let dpi = int(&case["dpi"]) as u32;
        assert_eq!(encoder(dpi).page_header(), hex(&case["out"]), "{dpi} dpi");
    }
}

#[test]
fn trailers_match_driver() {
    let golden = json("golden/protocol.json");
    assert_eq!(encoder(500).job_trailer(), hex(&golden["job_trailer"]));
    let t = &golden["page_trailer"];
    let p = Pen {
        power: int(&t["power"]) as u16,
        speed: int(&t["speed"]) as u32,
        ppi: int(&t["ppi"]) as u16,
    };
    assert_eq!(
        encoder(500).page_trailer(int(&t["number"]) as u8, &p),
        hex(&t["out"])
    );
}

#[test]
fn pen_settings_match_driver() {
    let golden = json("golden/protocol.json");
    let cases = golden["pen_settings"].as_array().unwrap();
    assert!(cases.len() >= 24);
    for case in cases {
        let p = Pen {
            power: int(&case["power"]) as u16,
            speed: int(&case["speed"]) as u32,
            ppi: int(&case["ppi"]) as u16,
        };
        let number = int(&case["number"]) as u8;
        assert_eq!(
            encoder(500).pen_settings(number, &p),
            hex(&case["out"]),
            "{number} {p:?}"
        );
    }
}

#[test]
fn scanlines_match_driver() {
    let golden = json("golden/protocol.json");
    let sets = golden["scanlines"].as_array().unwrap();
    assert_eq!(sets.len(), 10, "five resolutions, compressed and raw");
    for set in sets {
        let dpi = int(&set["dpi"]) as u32;
        let mut e = encoder(dpi);
        e.compress = set["compress"].as_bool().unwrap();
        // One encoder for all lines: the 333 DPI correction depends on the line before.
        for line in set["lines"].as_array().unwrap() {
            let pixels = bits(&hex(&line["bits"]), int(&line["n"]) as usize);
            let direction = if line["dir"] == "E" {
                Direction::East
            } else {
                Direction::West
            };
            let got = e.scanline(
                &pixels,
                int(&line["x"]) as i32,
                int(&line["y"]) as i32,
                direction,
                false,
            );
            assert_eq!(got, hex(&line["out"]), "{dpi} dpi, row {}", line["y"]);
        }
    }
}

#[test]
fn vector_pass_matches_driver() {
    for case in json("golden/protocol.json")["vectors"].as_array().unwrap() {
        let pens: BTreeMap<u8, Pen> = case["pens"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(number, values)| (number.parse().unwrap(), pen(values)))
            .collect();
        let paths: Vec<(u8, Vec<(i32, i32)>)> = case["paths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|path| {
                let points = path[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| (int(&p[0]) as i32, int(&p[1]) as i32))
                    .collect();
                (int(&path[0]) as u8, points)
            })
            .collect();
        let got = encoder(500)
            .vector_pass(&|n| pens.get(&n).copied(), &paths)
            .unwrap();
        assert_eq!(got, hex(&case["out"]));
    }
}

#[test]
fn compression_matches_driver() {
    let golden = json("golden/rle.json");
    let cases = golden.as_array().unwrap();
    assert!(cases.len() > 200);
    for case in cases {
        let input = hex(&case["in"]);
        let compressed = rle::compress(&input);
        assert_eq!(
            compressed,
            hex(&case["out"]),
            "input of {} bytes",
            input.len()
        );
        assert_eq!(rle::decompress(&compressed).unwrap(), input);
    }
}

#[test]
fn whole_jobs_match_python_encoder() {
    let golden = json("golden/jobs.json");
    let specs = golden.as_array().unwrap();
    assert_eq!(specs.len(), 8);
    for spec in specs {
        let name = spec["name"].as_str().unwrap();
        let pens: BTreeMap<u8, Pen> = spec["pens"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(number, values)| (number.parse().unwrap(), pen(values)))
            .collect();
        let mut page = Page::default();
        for (number, layer) in spec["raster"].as_object().unwrap() {
            let rows: Vec<Vec<u8>> = layer["rows"].as_array().unwrap().iter().map(hex).collect();
            page.raster.insert(
                number.parse().unwrap(),
                RasterLayer {
                    origin: (
                        int(&layer["origin"][0]) as i32,
                        int(&layer["origin"][1]) as i32,
                    ),
                    bitmap: Bitmap::from_packed_rows(int(&layer["width"]) as usize, &rows),
                },
            );
        }
        for path in spec["vectors"].as_array().unwrap() {
            let points = path[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (int(&p[0]) as i32, int(&p[1]) as i32))
                .collect();
            page.vectors.push((int(&path[0]) as u8, points));
        }
        let mut options = JobOptions {
            name: name.to_owned(),
            ..JobOptions::default()
        };
        for (key, value) in spec["options"].as_object().unwrap() {
            match key.as_str() {
                "dpi" => options.dpi = int(value) as u32,
                "compress" => options.compress = value.as_bool().unwrap(),
                "comments" => options.comments = value.as_bool().unwrap(),
                "raster_dir" => {
                    options.raster_direction = match value.as_str().unwrap() {
                        "E" => RasterDirection::East,
                        "W" => RasterDirection::West,
                        _ => RasterDirection::Both,
                    }
                }
                "first_direction" => {
                    options.first_direction = if value == "E" {
                        Direction::East
                    } else {
                        Direction::West
                    }
                }
                other => panic!("unknown option {other}"),
            }
        }
        let got = build_job(&page, &pens, &options).unwrap();
        let want = fixture(&format!("golden/job-{name}.bin"));
        assert!(got == want, "job {name} differs from the reference");
        parse(&got).unwrap_or_else(|e| panic!("job {name} does not decode: {e}"));
    }
}

fn scanlines(data: &[u8]) -> Vec<(usize, m300_core::decode::Scanline)> {
    parse(data)
        .unwrap()
        .into_iter()
        .filter_map(|located| match located.command {
            Command::Scanline(line) => Some((located.offset, line)),
            _ => None,
        })
        .collect()
}

fn raw_command(data: &[u8], offset: usize) -> &[u8] {
    let length = usize::from(u16::from_be_bytes([data[offset + 2], data[offset + 3]]));
    &data[offset..offset + 4 + length]
}

/// Every scanline of the Windows capture, re-encoded from its decoded pixels.
#[test]
fn windows_capture_scanlines_reencode_identically() {
    let capture = fixture("windows-capture.prn");
    let lines = scanlines(&capture);
    assert_eq!(lines.len(), 448);
    let mut e = encoder(500);
    for (offset, line) in &lines {
        let pixels = bits(&line.data, line.data.len() * 8);
        let x = i32::from(line.x) / 2 - 1;
        let y = (12000 - i32::from(line.y)) / 2 - 1;
        let got = e.scanline(&pixels, x, y, line.direction, false);
        assert_eq!(got, raw_command(&capture, *offset), "line at {offset:#x}");
    }
}

/// The page image rebuilt from the capture, laid out again by `build_job`:
/// full-width lines, alternating directions starting west, same positions.
#[test]
fn windows_capture_engraving_pass_is_reproduced() {
    let capture = fixture("windows-capture.prn");
    let lines = scanlines(&capture);
    let row_of = |line: &m300_core::decode::Scanline| (12000 - i32::from(line.y)) / 2 - 1;
    let top = lines.iter().map(|(_, l)| row_of(l)).min().unwrap();
    let bottom = lines.iter().map(|(_, l)| row_of(l)).max().unwrap();
    let mut bitmap = Bitmap::new(12000, (bottom - top + 1) as usize);
    for (_, line) in &lines {
        let n = line.data.len() * 8;
        let mut pixels = bits(&line.data, n);
        let left = match line.direction {
            Direction::East => i32::from(line.x) / 2 - 1,
            Direction::West => {
                pixels.reverse();
                i32::from(line.x) / 2 - 1 - n as i32
            }
        };
        for (i, dot) in pixels.into_iter().enumerate() {
            if dot {
                bitmap.set(
                    (left + i as i32) as usize,
                    (row_of(line) - top) as usize,
                    true,
                );
            }
        }
    }

    let mut page = Page::default();
    page.raster.insert(
        1,
        RasterLayer {
            origin: (0, top),
            bitmap,
        },
    );
    let pens = BTreeMap::from([(
        1,
        Pen {
            power: 1000,
            speed: 1485,
            ppi: 500,
        },
    )]);
    let options = JobOptions {
        name: "Drucken wind".into(),
        full_width: true,
        ..JobOptions::default()
    };
    let job = build_job(&page, &pens, &options).unwrap();

    let ours = scanlines(&job);
    assert_eq!(ours.len(), lines.len());
    for ((our_offset, _), (their_offset, _)) in ours.iter().zip(&lines) {
        assert_eq!(
            raw_command(&job, *our_offset),
            raw_command(&capture, *their_offset),
            "line at {their_offset:#x}"
        );
    }
}
