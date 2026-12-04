//! The simulator must show exactly what a job was built from, at every
//! resolution and in every engraving direction. If scanline data were not in
//! travel order (the bug found on the machine), these tests fail.

use std::collections::BTreeMap;

use m300_core::bitmap::Bitmap;
use m300_core::job::{JobOptions, Page, RasterLayer, build_job};
use m300_core::protocol::{Direction, M300, Pen, RasterDirection};
use m300_core::simulate::{render, simulate};

/// A deterministic test image without left-right symmetry.
fn pattern(width: usize, height: usize) -> Bitmap {
    let mut bitmap = Bitmap::new(width, height);
    let mut state = 0x2545_F491u32;
    for y in 0..height {
        if y % 9 == 4 {
            continue; // blank rows must not disturb the alternation
        }
        for x in 0..width {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            if state.is_multiple_of(3) && x * 3 < width * 2 + y {
                bitmap.set(x, y, true);
            }
        }
    }
    bitmap
}

fn pens() -> BTreeMap<u8, Pen> {
    BTreeMap::from([
        (1, Pen::from_percent(100.0, 33.0, 500, &M300)),
        (2, Pen::from_percent(80.0, 8.3, 500, &M300)),
        (5, Pen::from_percent(50.0, 1.3, 250, &M300)),
    ])
}

/// The engraved bitmap of pass `index`, cut to where the layer was placed.
fn engraved_region(job: &[u8], index: usize, layer: &RasterLayer) -> Bitmap {
    let sim = simulate(job).unwrap();
    let pass = &sim.engraved[index];
    let (x0, y0) = (layer.origin.0 as usize, layer.origin.1 as usize);
    let mut region = Bitmap::new(layer.bitmap.width(), layer.bitmap.height());
    for y in 0..region.height() {
        for x in 0..region.width() {
            region.set(x, y, pass.bitmap.get(x0 + x, y0 + y));
        }
    }
    // Nothing may be engraved outside the layer.
    assert_eq!(
        pass.bitmap.count_dots(),
        region.count_dots(),
        "dots outside the layer"
    );
    region
}

#[test]
fn engraving_round_trips_at_every_resolution_and_direction() {
    for dpi in [1000, 500, 333, 250, 200] {
        for raster_direction in [
            RasterDirection::East,
            RasterDirection::West,
            RasterDirection::Both,
        ] {
            for first_direction in [Direction::East, Direction::West] {
                for compress in [true, false] {
                    let layer = RasterLayer {
                        origin: (37, 21),
                        bitmap: pattern(131, 40),
                    };
                    let mut page = Page::default();
                    page.raster.insert(1, layer.clone());
                    let options = JobOptions {
                        dpi,
                        raster_direction,
                        first_direction,
                        compress,
                        ..JobOptions::default()
                    };
                    let job = build_job(&page, &pens(), &options).unwrap();
                    let got = engraved_region(&job, 0, &layer);
                    assert!(
                        got == layer.bitmap,
                        "{dpi} dpi {raster_direction:?} first {first_direction:?} compress {compress}"
                    );
                }
            }
        }
    }
}

#[test]
fn bottom_up_engraving_gives_the_same_picture() {
    let layer = RasterLayer {
        origin: (5, 5),
        bitmap: pattern(64, 30),
    };
    let mut page = Page::default();
    page.raster.insert(1, layer.clone());
    for dpi in [500, 333] {
        let options = JobOptions {
            dpi,
            bottom_up: true,
            ..JobOptions::default()
        };
        let job = build_job(&page, &pens(), &options).unwrap();
        assert!(
            engraved_region(&job, 0, &layer) == layer.bitmap,
            "{dpi} dpi"
        );
    }
}

#[test]
fn full_width_lines_give_the_same_picture() {
    let layer = RasterLayer {
        origin: (100, 50),
        bitmap: pattern(90, 12),
    };
    let mut page = Page::default();
    page.raster.insert(1, layer.clone());
    let options = JobOptions {
        full_width: true,
        ..JobOptions::default()
    };
    let job = build_job(&page, &pens(), &options).unwrap();
    assert!(engraved_region(&job, 0, &layer) == layer.bitmap);
}

#[test]
fn pens_and_paths_come_back_in_order() {
    let square = vec![
        (1000, 1000),
        (1787, 1000),
        (1787, 1787),
        (1000, 1787),
        (1000, 1000),
    ];
    let line = vec![(100, 11_900), (23_900, 11_900)];
    let mut page = Page::default();
    page.raster.insert(
        1,
        RasterLayer {
            origin: (10, 10),
            bitmap: pattern(40, 10),
        },
    );
    page.vectors = vec![(5, square.clone()), (2, line.clone())];

    let job = build_job(&page, &pens(), &JobOptions::default()).unwrap();
    let sim = simulate(&job).unwrap();

    assert!(sim.complete);
    assert_eq!(sim.name.as_deref(), Some("UNTITLED-01"));
    assert_eq!(sim.step, 2);
    assert_eq!(sim.engraved.len(), 1);
    let engrave = sim.engraved[0].pen;
    assert_eq!(engrave.number, Some(1));
    assert_eq!(engrave.power_percent(), 100.0);
    assert!((engrave.speed_percent(&M300) - 33.0).abs() < 0.01);
    assert_eq!(engrave.pulses_per_inch(), 500);

    // Pens run in number order, whatever the order of the paths.
    assert_eq!(sim.cuts.len(), 2);
    assert_eq!(
        (sim.cuts[0].pen.number, &sim.cuts[0].points),
        (Some(2), &line)
    );
    assert_eq!(
        (sim.cuts[1].pen.number, &sim.cuts[1].points),
        (Some(5), &square)
    );
    assert_eq!(sim.cuts[1].pen.pulses_per_inch(), 250);
    assert!((sim.cut_length_mils() - (4.0 * 787.0 + 23_800.0)).abs() < 1e-6);
    assert_eq!(sim.bounds_mils(), Some((20, 20, 23_900, 11_900)));
}

#[test]
fn two_engraving_pens_stay_separate() {
    let a = RasterLayer {
        origin: (0, 0),
        bitmap: pattern(30, 8),
    };
    let b = RasterLayer {
        origin: (500, 300),
        bitmap: pattern(50, 9),
    };
    let mut page = Page::default();
    page.raster.insert(1, a.clone());
    page.raster.insert(2, b.clone());
    let job = build_job(&page, &pens(), &JobOptions::default()).unwrap();
    assert!(engraved_region(&job, 0, &a) == a.bitmap);
    assert!(engraved_region(&job, 1, &b) == b.bitmap);
}

#[test]
fn jobs_without_comments_still_replay() {
    let page = Page {
        vectors: vec![(2, vec![(0, 0), (500, 0)])],
        ..Page::default()
    };
    let options = JobOptions {
        comments: false,
        ..JobOptions::default()
    };
    let sim = simulate(&build_job(&page, &pens(), &options).unwrap()).unwrap();
    assert_eq!(sim.cuts.len(), 1);
    assert_eq!(sim.cuts[0].pen.number, None);
    assert_eq!(sim.cuts[0].points, vec![(0, 0), (500, 0)]);
}

#[test]
fn windows_capture_replays_to_the_test_design() {
    let path = format!(
        "{}/../../tests/fixtures/windows-capture.prn",
        env!("CARGO_MANIFEST_DIR")
    );
    let sim = simulate(&std::fs::read(path).unwrap()).unwrap();
    assert!(sim.complete);
    assert_eq!(sim.engraved.len(), 1);
    assert!(
        sim.cuts.is_empty(),
        "Inkscape printed the page as one image"
    );
    let pass = &sim.engraved[0];
    assert_eq!(pass.lines, 448);
    // The design spans 71..107 mm across and 11..40 mm down. Windows drew the
    // hairline outline a few pixels wide, hence the half-millimetre tolerance.
    let (left, top, right, bottom) = pass.bitmap.bounds().unwrap();
    let mm = |pixels: usize| pixels as f64 * 2.0 * 0.0254;
    assert!((mm(left) - 71.0).abs() < 0.5, "left {}", mm(left));
    assert!((mm(top) - 11.0).abs() < 0.5, "top {}", mm(top));
    assert!((mm(right) - 107.0).abs() < 0.5, "right {}", mm(right));
    assert!((mm(bottom) - 40.0).abs() < 0.5, "bottom {}", mm(bottom));
}

#[test]
fn preview_shows_engraving_and_cuts_in_place() {
    let mut page = Page::default();
    let mut block = Bitmap::new(500, 500);
    for y in 0..500 {
        for x in 0..500 {
            block.set(x, y, true);
        }
    }
    page.raster.insert(
        1,
        RasterLayer {
            origin: (1000, 500),
            bitmap: block,
        },
    ); // 2..3 in, 1..2 in
    page.vectors = vec![(2, vec![(5000, 6000), (9000, 6000)])];
    let job = build_job(&page, &pens(), &JobOptions::default()).unwrap();
    let image = render(&simulate(&job).unwrap(), 50);

    assert_eq!((image.width, image.height), (1200, 600));
    let pixel = |x: usize, y: usize| {
        let i = (y * image.width + x) * 3;
        [image.rgb[i], image.rgb[i + 1], image.rgb[i + 2]]
    };
    assert_eq!(pixel(125, 75), [0, 0, 0], "inside the engraved block");
    assert_eq!(pixel(175, 75), [255, 255, 255], "right of the block");
    assert_eq!(pixel(350, 300), [255, 0, 0], "on the pen 2 line");
    assert_eq!(pixel(350, 310), [255, 255, 255], "below the line");
}
