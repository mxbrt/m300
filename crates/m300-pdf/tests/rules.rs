//! The driver's rules for sorting artwork into pens, checked on small PDFs
//! written for the purpose. Positions are in mils; at the default 500 DPI
//! one pixel is 2 mils.

mod common;

use common::{bounds, coverage, dot_at, pdf, read};
use m300_pdf::{Dither, Error, Settings, Warning};

const PAGE: (f64, f64) = (4000.0, 3000.0);

fn artwork(content: &str) -> m300_pdf::Artwork {
    read(PAGE.0, PAGE.1, content, &Settings::default())
}

fn artwork_with(content: &str, settings: &Settings) -> m300_pdf::Artwork {
    read(PAGE.0, PAGE.1, content, settings)
}

// ---- outlines -------------------------------------------------------------

#[test]
fn thin_outlines_are_cut_with_the_pen_of_their_colour() {
    let art = artwork(
        "1 w 1 0 0 RG 100 100 m 900 100 l S \
         0 0 1 RG 200 200 600 400 re S",
    );
    assert!(art.raster.is_empty(), "nothing is engraved");
    assert!(art.warnings.is_empty(), "{:?}", art.warnings);
    assert_eq!(
        art.vectors,
        vec![
            (2, vec![(100, 100), (900, 100)]),
            (
                5,
                vec![(200, 200), (800, 200), (800, 600), (200, 600), (200, 200)]
            ),
        ]
    );
}

#[test]
fn thick_outlines_are_engraved_not_cut() {
    let art = artwork("20 w 1 0 0 RG 100 500 m 900 500 l S");
    assert!(art.vectors.is_empty());
    let red = &art.raster[&2];
    assert_eq!(art.raster.len(), 1);
    // 800 x 20 mils is 400 x 10 pixels.
    assert_eq!(bounds(red), (50, 245, 449, 254));
    assert_eq!(coverage(red, 50, 245, 450, 255), 1.0);
}

#[test]
fn the_width_limit_is_adjustable() {
    let content = "4 w 1 0 0 RG 100 500 m 900 500 l S";
    assert_eq!(
        artwork(content).vectors.len(),
        1,
        "4 mils is thin by default"
    );
    let strict = Settings {
        hairline_mils: 2.0,
        ..Settings::default()
    };
    let art = artwork_with(content, &strict);
    assert!(art.vectors.is_empty());
    assert!(art.raster.contains_key(&2));
}

#[test]
fn outline_width_is_measured_after_scaling() {
    // A 1-unit stroke inside a 50x enlargement is 50 mils wide: engraved.
    let art = artwork("q 50 0 0 50 0 0 cm 1 w 1 0 0 RG 2 10 m 18 10 l S Q");
    assert!(art.vectors.is_empty());
    assert!(art.raster.contains_key(&2));
    // A 100-unit stroke shrunk 100x is 1 mil wide: cut.
    let art = artwork("q 0.01 0 0 0.01 0 0 cm 100 w 1 0 0 RG 10000 10000 m 90000 10000 l S Q");
    assert_eq!(art.vectors, vec![(2, vec![(100, 100), (900, 100)])]);
}

#[test]
fn outlines_are_cut_even_when_a_fill_covers_them() {
    let art = artwork(
        "1 w 0 0 1 RG 200 200 600 400 re S \
         0 0 0 rg 100 100 800 600 re f",
    );
    assert_eq!(art.vectors.len(), 1);
    assert_eq!(art.vectors[0].0, 5);
    assert_eq!(coverage(&art.raster[&1], 50, 50, 450, 350), 1.0);
}

#[test]
fn cut_lines_leave_no_trace_in_the_engraving() {
    // A red hairline across a black block: the block must stay solid black,
    // and no red dot may appear.
    let art = artwork(
        "0 0 0 rg 100 100 800 600 re f \
         1 w 1 0 0 RG 0 400 m 1000 400 l S",
    );
    assert_eq!(art.raster.keys().copied().collect::<Vec<_>>(), vec![1]);
    assert_eq!(coverage(&art.raster[&1], 50, 50, 450, 350), 1.0);
    assert_eq!(art.vectors, vec![(2, vec![(0, 400), (1000, 400)])]);
}

#[test]
fn a_shape_with_fill_and_thin_outline_is_engraved_and_cut() {
    let art = artwork("1 w 0 0 0 rg 1 0 0 RG 200 200 400 400 re B");
    assert_eq!(art.vectors.len(), 1);
    assert_eq!(art.vectors[0].0, 2);
    assert_eq!(bounds(&art.raster[&1]), (100, 100, 299, 299));
    assert!(!art.raster.contains_key(&2));
}

#[test]
fn overlapping_outlines_are_all_cut() {
    let art = artwork("1 w 1 0 0 RG 100 100 m 900 100 l S 100 100 m 900 100 l S");
    assert_eq!(art.vectors.len(), 2, "the manual: duplicates cut deeper");
}

#[test]
fn curves_follow_the_shape_closely() {
    // A circle of radius 500 mils around (1000, 1000), as four Bezier arcs.
    let k = 276.142;
    let art = artwork(&format!(
        "1 w 0 0 1 RG 1500 1000 m \
         1500 {a} {b} 1500 1000 1500 c {c} 1500 500 {a} 500 1000 c \
         500 {d} {c} 500 1000 500 c {b} 500 1500 {d} 1500 1000 c h S",
        a = 1000.0 + k,
        b = 1000.0 + k,
        c = 1000.0 - k,
        d = 1000.0 - k,
    ));
    assert_eq!(art.vectors.len(), 1);
    let points = &art.vectors[0].1;
    assert!(points.len() > 40, "only {} points", points.len());
    assert_eq!(points.first(), points.last(), "closed");
    for &(x, y) in points {
        let radius = f64::from(x - 1000).hypot(f64::from(y - 1000));
        assert!(
            (radius - 500.0).abs() < 1.5,
            "({x}, {y}) is {radius} from the centre"
        );
    }
}

#[test]
fn dashed_outlines_are_cut_as_dashes() {
    let art = artwork("1 w 1 0 0 RG [100 100] 0 d 0 500 m 1000 500 l S");
    let mut got: Vec<_> = art.vectors.iter().map(|(_, p)| (p[0].0, p[1].0)).collect();
    got.sort_unstable();
    assert_eq!(
        got,
        vec![(0, 100), (200, 300), (400, 500), (600, 700), (800, 900)]
    );
}

#[test]
fn white_and_invisible_outlines_are_ignored() {
    let art = artwork("1 w 1 1 1 RG 100 100 m 900 100 l S 100 200 m 900 200 l n");
    assert!(art.vectors.is_empty());
    assert!(art.raster.is_empty());
}

#[test]
fn an_off_colour_outline_goes_to_the_nearest_pen() {
    let art =
        artwork("1 w 0.9 0.1 0.1 RG 100 100 m 900 100 l S 0.3 0.3 0.3 RG 100 200 m 900 200 l S");
    assert_eq!(
        art.vectors.iter().map(|v| v.0).collect::<Vec<_>>(),
        vec![2, 1]
    );
}

// ---- engraving -------------------------------------------------------------

#[test]
fn fills_are_engraved_with_the_pen_of_their_colour() {
    let art = artwork(
        "0 0 0 rg 100 100 200 200 re f \
         1 0 0 rg 500 100 200 200 re f \
         1 0.4 0 rg 900 100 200 200 re f",
    );
    assert!(art.vectors.is_empty());
    assert_eq!(
        art.raster.keys().copied().collect::<Vec<_>>(),
        vec![1, 2, 8]
    );
    assert_eq!(bounds(&art.raster[&1]), (50, 50, 149, 149));
    assert_eq!(bounds(&art.raster[&2]), (250, 50, 349, 149));
    assert_eq!(bounds(&art.raster[&8]), (450, 50, 549, 149));
    for layer in art.raster.values() {
        assert_eq!(layer.bitmap.count_dots(), 100 * 100, "solid");
    }
}

#[test]
fn what_is_on_top_hides_what_is_below() {
    // Black block, red block over its right half, white block over the middle.
    let art = artwork(
        "0 0 0 rg 100 100 800 400 re f \
         1 0 0 rg 500 100 400 400 re f \
         1 1 1 rg 400 200 200 200 re f",
    );
    let (black, red) = (&art.raster[&1], &art.raster[&2]);
    assert!(
        dot_at(black, 100, 75) && !dot_at(red, 100, 75),
        "left: black"
    );
    assert!(
        dot_at(red, 400, 75) && !dot_at(black, 400, 75),
        "right: red only"
    );
    assert!(
        !dot_at(black, 250, 150) && !dot_at(red, 250, 150),
        "white engraves nothing"
    );
    // Black: 200 x 200 px minus the white part over it (50 x 100).
    assert_eq!(black.bitmap.count_dots(), 200 * 200 - 50 * 100);
    assert_eq!(red.bitmap.count_dots(), 200 * 200 - 50 * 100);
}

#[test]
fn greys_become_dot_patterns_of_the_black_pen() {
    for (grey, expected) in [(0.75, 0.25), (0.5, 0.5), (0.2, 0.8)] {
        for dither in [Dither::Halftone, Dither::ErrorDiffusion] {
            let settings = Settings {
                dither,
                ..Settings::default()
            };
            let art = artwork_with(&format!("{grey} g 200 200 1600 1600 re f"), &settings);
            assert_eq!(art.raster.keys().copied().collect::<Vec<_>>(), vec![1]);
            let got = coverage(&art.raster[&1], 100, 100, 900, 900);
            assert!(
                (got - expected).abs() < 0.02,
                "grey {grey} {dither:?}: {got}"
            );
        }
    }
}

#[test]
fn threshold_mode_makes_shades_solid_or_empty() {
    let settings = Settings {
        dither: Dither::Threshold,
        ..Settings::default()
    };
    let art = artwork_with(
        "0.3 g 200 200 400 400 re f 0.7 g 800 200 400 400 re f",
        &settings,
    );
    let black = &art.raster[&1];
    assert_eq!(bounds(black), (100, 100, 299, 299), "only the dark square");
    assert_eq!(black.bitmap.count_dots(), 200 * 200);
}

#[test]
fn tints_are_engraved_lightly_with_the_pen_of_their_hue() {
    // Half-strength red.
    let art = artwork("1 0.5 0.5 rg 200 200 1600 1600 re f");
    assert_eq!(art.raster.keys().copied().collect::<Vec<_>>(), vec![2]);
    let got = coverage(&art.raster[&2], 100, 100, 900, 900);
    assert!((got - 0.5).abs() < 0.02, "{got}");
}

#[test]
fn text_is_engraved() {
    let art = artwork("BT /F1 400 Tf 1 0 0 -1 200 1000 Tm (HI) Tj ET");
    assert!(art.vectors.is_empty());
    let black = &art.raster[&1];
    let (left, top, right, bottom) = bounds(black);
    // 400-mil Helvetica capitals are about 290 mils tall and sit on y = 1000.
    assert!((95..=120).contains(&left), "left {left}");
    assert!((350..=365).contains(&top), "top {top}");
    assert!((495..=501).contains(&bottom), "bottom {bottom}");
    // "HI" is about 400 mils wide.
    assert!((270..=300).contains(&right), "right {right}");
    let ink = coverage(black, left, top, right + 1, bottom + 1);
    assert!((0.2..0.6).contains(&ink), "letters, not a block: {ink}");
}

#[test]
fn images_are_engraved_by_shade() {
    // A 2 x 1 pixel grey image, black then white, stretched to 800 x 400 mils.
    let art = artwork(
        "q 800 0 0 -400 200 600 cm \
         BI /W 2 /H 1 /CS /G /BPC 8 /F /AHx ID 00FF> EI Q",
    );
    let black = &art.raster[&1];
    assert_eq!(bounds(black), (100, 100, 299, 299), "only the black half");
    assert_eq!(coverage(black, 100, 100, 300, 300), 1.0);
}

#[test]
fn engraving_resolution_sets_the_pixel_size() {
    for (dpi, pixels) in [(1000, 400), (500, 200), (250, 100), (200, 80)] {
        let settings = Settings {
            dpi,
            ..Settings::default()
        };
        let art = artwork_with("0 g 400 400 400 400 re f", &settings);
        let black = &art.raster[&1];
        assert_eq!(
            (black.bitmap.width(), black.bitmap.height()),
            (pixels, pixels),
            "{dpi} dpi"
        );
        assert_eq!(black.origin, (pixels as i32, pixels as i32), "{dpi} dpi");
    }
    // 333 DPI: 3.003 mils per pixel.
    let settings = Settings {
        dpi: 333,
        ..Settings::default()
    };
    let black = &artwork_with("0 g 400 400 400 400 re f", &settings).raster[&1];
    assert!(
        (132..=134).contains(&black.bitmap.width()),
        "{}",
        black.bitmap.width()
    );
    assert!((132..=134).contains(&black.origin.0), "{}", black.origin.0);
}

// ---- pen modes and options --------------------------------------------------

#[test]
fn a_pen_that_does_not_cut_leaves_its_outlines_out() {
    let mut settings = Settings::default();
    settings.pens[1].vector = false;
    let art = artwork_with(
        "1 w 1 0 0 RG 100 100 m 900 100 l S 100 200 m 900 200 l S 0 0 1 RG 100 300 m 900 300 l S",
        &settings,
    );
    assert_eq!(art.vectors.iter().map(|v| v.0).collect::<Vec<_>>(), vec![5]);
    assert!(art.raster.is_empty(), "a thin outline is never engraved");
    assert_eq!(
        art.warnings,
        vec![Warning::OutlinesNotCut { pen: 2, count: 2 }]
    );
}

#[test]
fn a_pen_that_does_not_engrave_leaves_its_fills_out() {
    let mut settings = Settings::default();
    settings.pens[1].raster = false;
    let art = artwork_with(
        "1 0 0 rg 100 100 200 200 re f 0 g 500 100 200 200 re f",
        &settings,
    );
    assert_eq!(art.raster.keys().copied().collect::<Vec<_>>(), vec![1]);
    assert_eq!(art.warnings, vec![Warning::NotEngraved { pen: 2 }]);
}

#[test]
fn clipart_mode_engraves_everything_in_black_and_cuts_nothing() {
    let settings = Settings {
        clipart: true,
        ..Settings::default()
    };
    let art = artwork_with(
        "1 0 0 rg 200 200 1600 1600 re f 1 w 0 0 1 RG 100 100 m 900 100 l S",
        &settings,
    );
    assert!(art.vectors.is_empty());
    assert_eq!(art.raster.keys().copied().collect::<Vec<_>>(), vec![1]);
    // Pure red is about 70 % dark.
    let got = coverage(&art.raster[&1], 100, 100, 900, 900);
    assert!((got - 0.70).abs() < 0.02, "{got}");
}

#[test]
fn mirroring_flips_engraving_and_cuts_left_to_right() {
    let settings = Settings {
        mirror: true,
        ..Settings::default()
    };
    let art = artwork_with(
        "0 g 100 100 200 400 re f 1 w 1 0 0 RG 100 600 m 900 700 l S",
        &settings,
    );
    // The page is 4000 mils (2000 px) wide.
    assert_eq!(bounds(&art.raster[&1]), (2000 - 150, 50, 2000 - 51, 249));
    assert_eq!(art.vectors, vec![(2, vec![(3900, 600), (3100, 700)])]);
}

#[test]
fn inverting_engraves_the_background_instead() {
    let settings = Settings {
        invert: true,
        ..Settings::default()
    };
    let art = read(1000.0, 1000.0, "0 g 200 200 600 600 re f", &settings);
    let black = &art.raster[&1];
    assert_eq!(bounds(black), (0, 0, 499, 499));
    assert_eq!(black.bitmap.count_dots(), 500 * 500 - 300 * 300);
    assert!(!dot_at(black, 250, 250));
}

#[test]
fn vector_scaling_corrects_cut_sizes_only() {
    let settings = Settings {
        vector_scale: (1.01, 0.99),
        ..Settings::default()
    };
    let art = artwork_with(
        "1 w 1 0 0 RG 1000 1000 m 2000 2000 l S 0 g 100 100 200 200 re f",
        &settings,
    );
    assert_eq!(art.vectors, vec![(2, vec![(1010, 990), (2020, 1980)])]);
    assert_eq!(bounds(&art.raster[&1]), (50, 50, 149, 149));
}

// ---- page and document -------------------------------------------------------

#[test]
fn cuts_are_shortened_at_the_bed_edge() {
    let settings = Settings {
        bed_mils: (2000, 1000),
        ..Settings::default()
    };
    let art = read(
        3000.0,
        1500.0,
        "1 w 1 0 0 RG 500 500 m 2500 500 l S 500 1200 m 2500 1200 l S 0 g 1900 900 400 400 re f",
        &settings,
    );
    assert_eq!(art.vectors, vec![(2, vec![(500, 500), (2000, 500)])]);
    assert!(art.warnings.contains(&Warning::CutsOutsideBed));
    assert!(
        art.warnings
            .iter()
            .any(|w| matches!(w, Warning::PageLargerThanBed { .. })),
        "{:?}",
        art.warnings
    );
    // Engraving stops at the bed edge too: 1000 x 500 px.
    assert_eq!(bounds(&art.raster[&1]), (950, 450, 999, 499));
}

#[test]
fn a_path_leaving_and_returning_is_cut_in_pieces() {
    let settings = Settings {
        bed_mils: (1000, 1000),
        ..Settings::default()
    };
    let art = read(
        1000.0,
        1000.0,
        "1 w 1 0 0 RG 100 500 m 1500 500 l 1500 800 l 100 800 l S",
        &settings,
    );
    assert_eq!(
        art.vectors,
        vec![
            (2, vec![(100, 500), (1000, 500)]),
            (2, vec![(1000, 800), (100, 800)])
        ]
    );
}

#[test]
fn only_the_first_page_is_used() {
    let data = pdf(
        1000.0,
        1000.0,
        &[
            "1 w 1 0 0 RG 100 100 m 900 100 l S",
            "1 w 0 0 1 RG 100 200 m 900 200 l S",
        ],
    );
    let art = m300_pdf::read(data, &Settings::default()).unwrap();
    assert_eq!(art.vectors, vec![(2, vec![(100, 100), (900, 100)])]);
    assert_eq!(art.warnings, vec![Warning::ExtraPages { pages: 2 }]);
}

#[test]
fn an_empty_page_gives_no_work() {
    let art = artwork("");
    assert!(art.raster.is_empty() && art.vectors.is_empty() && art.warnings.is_empty());
    assert_eq!(
        (art.width_mils.round(), art.height_mils.round()),
        (4000.0, 3000.0)
    );
}

#[test]
fn broken_documents_are_reported() {
    assert!(matches!(
        m300_pdf::read(b"this is not a PDF".to_vec(), &Settings::default()),
        Err(Error::InvalidPdf(_))
    ));
    assert!(matches!(
        m300_pdf::read(Vec::new(), &Settings::default()),
        Err(Error::InvalidPdf(_))
    ));
}

#[test]
fn warnings_read_as_sentences() {
    let texts = [
        Warning::ExtraPages { pages: 3 }.to_string(),
        Warning::PageLargerThanBed {
            width_mils: 30_000.0,
            height_mils: 12_000.0,
        }
        .to_string(),
        Warning::CutsOutsideBed.to_string(),
        Warning::OutlinesNotCut { pen: 2, count: 4 }.to_string(),
        Warning::NotEngraved { pen: 3 }.to_string(),
        Error::NoPages.to_string(),
        Error::InvalidPdf("bad header".into()).to_string(),
    ];
    assert_eq!(texts[0], "the document has 3 pages; only the first is used");
    assert!(texts[1].contains("30.0 x 12.0 in"));
    assert!(texts[3].contains("4 thin outline(s)") && texts[3].contains("pen 2"));
    assert!(texts.iter().all(|t| !t.is_empty()));
}
