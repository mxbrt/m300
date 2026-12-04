//! Real print PDFs, from Inkscape (Cairo) and from the macOS print system
//! (Quartz), taken all the way to a job and replayed in the simulator.
//!
//! The design (`tests/fixtures/corpus/src/windows-test*.svg`): black shapes to
//! engrave, a red hairline to score, a blue hairline rectangle to cut.

mod common;

use std::collections::BTreeMap;

use common::{corpus, coverage, dot_at};
use m300_core::job::{JobOptions, Page, build_job};
use m300_core::protocol::{M300, Pen};
use m300_core::simulate::simulate;
use m300_pdf::Settings;

const MM: f64 = 1000.0 / 25.4;

/// Pixel at a position in millimetres, at 500 DPI.
fn px(mm: f64) -> i32 {
    (mm * MM / 2.0).round() as i32
}

/// Checks the design with its top-left corner at `(ox, oy)` millimetres.
fn check_design(name: &str, ox: f64, oy: f64) {
    let art = corpus(name, &Settings::default());
    assert!(art.warnings.is_empty(), "{name}: {:?}", art.warnings);

    // --- cuts: the red score line, then the blue outline ---
    assert_eq!(art.vectors.len(), 2, "{name}");
    let (pen, line) = &art.vectors[0];
    assert_eq!(*pen, 2, "{name}: red is pen 2");
    let near = |got: (i32, i32), x_mm: f64, y_mm: f64| {
        (f64::from(got.0) - (ox + x_mm) * MM).abs() <= 1.0
            && (f64::from(got.1) - (oy + y_mm) * MM).abs() <= 1.0
    };
    assert!(
        near(line[0], 6.0, 28.0) && near(line[1], 34.0, 28.0),
        "{name}: {line:?}"
    );

    let (pen, outline) = &art.vectors[1];
    assert_eq!(*pen, 5, "{name}: blue is pen 5");
    assert_eq!(outline.len(), 5, "{name}: {outline:?}");
    assert_eq!(outline.first(), outline.last(), "{name}: closed");
    for (corner, (x, y)) in outline
        .iter()
        .zip([(3.0, 2.0), (39.0, 2.0), (39.0, 31.0), (3.0, 31.0)])
    {
        assert!(
            near(*corner, x, y),
            "{name}: corner {corner:?} is not at {x}, {y} mm"
        );
    }

    // --- engraving: black only, and nothing where the cut lines run ---
    assert_eq!(
        art.raster.keys().copied().collect::<Vec<_>>(),
        vec![1],
        "{name}"
    );
    let black = &art.raster[&1];
    let at = |x_mm: f64, y_mm: f64| dot_at(black, px(ox + x_mm), px(oy + y_mm));
    assert!(at(7.0, 11.0), "{name}: stem of the F");
    assert!(at(12.0, 6.0), "{name}: top bar of the F");
    assert!(!at(12.0, 8.5), "{name}: gap in the F");
    assert!(at(31.0, 11.0), "{name}: centre of the disc");
    assert!(!at(27.3, 7.3), "{name}: outside the disc's corner");
    assert!(at(20.0, 23.0), "{name}: the block");
    assert!(
        at(18.1, 11.0) && !at(19.0, 11.0),
        "{name}: the 0.2 mm bar and the gap after it"
    );
    assert!(!at(3.0, 16.0), "{name}: the blue outline is not engraved");
    assert!(!at(20.0, 28.0), "{name}: the red line is not engraved");

    // Engraved area: F 44, bars 16.8, disc 50.27, block 168 mm².
    let expected = (44.0 + 16.8 + 16.0f64 * std::f64::consts::PI + 168.0) / (0.0508 * 0.0508);
    let dots = black.bitmap.count_dots() as f64;
    assert!(
        (dots / expected - 1.0).abs() < 0.015,
        "{name}: {dots} dots, expected {expected:.0}"
    );
    let block = coverage(
        black,
        px(ox + 6.5),
        px(oy + 20.5),
        px(ox + 33.5),
        px(oy + 25.5),
    );
    assert_eq!(block, 1.0, "{name}: the block is solid");
}

#[test]
fn inkscape_small_page() {
    check_design("windows-test-small.inkscape.pdf", 0.0, 0.0);
}

#[test]
fn quartz_small_page() {
    check_design("windows-test-small.quartz.pdf", 0.0, 0.0);
}

#[test]
fn inkscape_full_bed() {
    check_design("windows-test.inkscape.pdf", 68.0, 9.0);
}

#[test]
fn quartz_full_bed() {
    check_design("windows-test.quartz.pdf", 68.0, 9.0);
}

#[test]
fn both_print_paths_give_the_same_job() {
    let inkscape = corpus("windows-test.inkscape.pdf", &Settings::default());
    let quartz = corpus("windows-test.quartz.pdf", &Settings::default());
    assert_eq!(inkscape.vectors, quartz.vectors);
    let (a, b) = (&inkscape.raster[&1], &quartz.raster[&1]);
    assert_eq!(a.origin, b.origin);
    assert!(a.bitmap == b.bitmap, "the engraved dots differ");
}

/// From PDF to job bytes to what the laser does.
#[test]
fn the_job_replays_to_the_design() {
    let art = corpus("windows-test.quartz.pdf", &Settings::default());
    let page = Page {
        raster: art.raster.clone(),
        vectors: art.vectors.clone(),
    };
    let pens = BTreeMap::from([
        (1, Pen::from_percent(100.0, 33.0, 500, &M300)),
        (2, Pen::from_percent(80.0, 8.3, 500, &M300)),
        (5, Pen::from_percent(50.0, 1.3, 250, &M300)),
    ]);
    let job = build_job(&page, &pens, &JobOptions::default()).unwrap();
    let sim = simulate(&job).unwrap();

    assert!(sim.complete);
    assert_eq!(sim.engraved.len(), 1);
    assert_eq!(
        sim.engraved[0].bitmap.count_dots(),
        art.raster[&1].bitmap.count_dots()
    );
    let cuts: Vec<_> = sim
        .cuts
        .iter()
        .map(|c| (c.pen.number.unwrap(), c.points.clone()))
        .collect();
    assert_eq!(cuts, art.vectors);

    // Everything stays inside the 36 x 29 mm outline at (71, 11) mm.
    let (left, top, right, bottom) = sim.bounds_mils().unwrap();
    let mm = |mils: i32| f64::from(mils) / MM;
    assert!((mm(left) - 71.0).abs() < 0.05 && (mm(top) - 11.0).abs() < 0.05);
    assert!((mm(right) - 107.0).abs() < 0.05 && (mm(bottom) - 40.0).abs() < 0.05);
}
