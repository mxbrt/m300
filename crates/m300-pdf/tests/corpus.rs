//! Checks that real print PDFs keep the information the driver needs:
//! page size, vector outlines, exact pen colours and hairline widths.

use hayro_interpret::kurbo::Shape;
use m300_pdf::{PageContent, Painting, read_first_page};

const MILS_PER_MM: f64 = 1000.0 / 25.4;
const HAIRLINE_MILS: f64 = 1.0;

fn corpus(name: &str) -> PageContent {
    let path = format!(
        "{}/../../tests/fixtures/corpus/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    read_first_page(std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

/// `windows-test-small.svg`: 42 x 33 mm page, 8 black fills, a red hairline
/// score line and a blue hairline cut rectangle of 36 x 29 mm at (3, 2) mm.
fn check_small(name: &str) {
    let page = corpus(name);
    assert!(
        close(page.width_mils, 42.0 * MILS_PER_MM, 1.0),
        "{name}: width {}",
        page.width_mils
    );
    assert!(
        close(page.height_mils, 33.0 * MILS_PER_MM, 1.0),
        "{name}: height {}",
        page.height_mils
    );

    let fills = page
        .paths
        .iter()
        .filter(|p| matches!(p.painting, Painting::Fill { rgb: [0, 0, 0] }))
        .count();
    assert_eq!(fills, 8, "{name}: black fills");

    let strokes: Vec<_> = page
        .paths
        .iter()
        .filter_map(|p| match p.painting {
            Painting::Stroke { rgb, width_mils } => Some((rgb, width_mils, p.path.bounding_box())),
            Painting::Fill { .. } => None,
        })
        .collect();
    assert_eq!(strokes.len(), 2, "{name}: strokes");

    let (rgb, width, bbox) = strokes[0];
    assert_eq!(rgb, [255, 0, 0], "{name}: score colour");
    assert!(
        close(width, HAIRLINE_MILS, 0.05),
        "{name}: score width {width}"
    );
    assert!(
        close(bbox.x0, 6.0 * MILS_PER_MM, 1.0),
        "{name}: score x0 {}",
        bbox.x0
    );
    assert!(
        close(bbox.x1, 34.0 * MILS_PER_MM, 1.0),
        "{name}: score x1 {}",
        bbox.x1
    );
    assert!(
        close(bbox.y0, 28.0 * MILS_PER_MM, 1.0),
        "{name}: score y {}",
        bbox.y0
    );

    let (rgb, width, bbox) = strokes[1];
    assert_eq!(rgb, [0, 0, 255], "{name}: cut colour");
    assert!(
        close(width, HAIRLINE_MILS, 0.05),
        "{name}: cut width {width}"
    );
    assert!(
        close(bbox.x0, 3.0 * MILS_PER_MM, 1.0),
        "{name}: cut x0 {}",
        bbox.x0
    );
    assert!(
        close(bbox.y0, 2.0 * MILS_PER_MM, 1.0),
        "{name}: cut y0 {}",
        bbox.y0
    );
    assert!(
        close(bbox.width(), 36.0 * MILS_PER_MM, 1.0),
        "{name}: cut width {}",
        bbox.width()
    );
    assert!(
        close(bbox.height(), 29.0 * MILS_PER_MM, 1.0),
        "{name}: cut height {}",
        bbox.height()
    );
}

#[test]
fn inkscape_export_keeps_vectors_and_colours() {
    check_small("windows-test-small.inkscape.pdf");
}

#[test]
fn quartz_print_keeps_vectors_and_colours() {
    check_small("windows-test-small.quartz.pdf");
}

#[test]
fn full_bed_page_is_24_by_12_inches() {
    for name in ["windows-test.inkscape.pdf", "windows-test.quartz.pdf"] {
        let page = corpus(name);
        assert!(
            close(page.width_mils, 24_000.0, 1.0),
            "{name}: width {}",
            page.width_mils
        );
        assert!(
            close(page.height_mils, 12_000.0, 1.0),
            "{name}: height {}",
            page.height_mils
        );
    }
}
