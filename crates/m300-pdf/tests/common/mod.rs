//! Helpers shared by the integration tests: a minimal PDF writer and
//! shortcuts for inspecting the resulting artwork.
#![allow(dead_code)]

use m300_core::job::RasterLayer;
use m300_pdf::{Artwork, Settings};

/// Builds a PDF with one page per content stream. Inside a stream,
/// coordinates are in mils from the top-left corner of the page, y down,
/// so tests can state positions the way the driver reports them.
pub fn pdf(width_mils: f64, height_mils: f64, pages: &[&str]) -> Vec<u8> {
    let (w, h) = (width_mils * 0.072, height_mils * 0.072);
    let mut objects: Vec<String> = Vec::new();
    let kids: Vec<String> = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + i * 2))
        .collect();
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        pages.len()
    ));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
    for (i, content) in pages.iter().enumerate() {
        let stream = format!("0.072 0 0 -0.072 0 {h} cm\n{content}\n");
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R \
             /Resources << /Font << /F1 3 0 R >> >> >>",
            5 + i * 2
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}endstream",
            stream.len()
        ));
    }

    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{object}\nendobj\n", i + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

/// Reads a one-page test PDF of the given size.
pub fn read(width_mils: f64, height_mils: f64, content: &str, settings: &Settings) -> Artwork {
    m300_pdf::read(pdf(width_mils, height_mils, &[content]), settings).expect("test PDF is valid")
}

/// Reads a file from the print corpus.
pub fn corpus(name: &str, settings: &Settings) -> Artwork {
    let path = format!(
        "{}/../../tests/fixtures/corpus/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    m300_pdf::read(data, settings).expect("corpus PDF is valid")
}

/// Whether the layer has a dot at this page pixel.
pub fn dot_at(layer: &RasterLayer, x: i32, y: i32) -> bool {
    let (x, y) = (x - layer.origin.0, y - layer.origin.1);
    x >= 0 && y >= 0 && layer.bitmap.get(x as usize, y as usize)
}

/// Fraction of dots in the page-pixel rectangle `[x0, x1) x [y0, y1)`.
pub fn coverage(layer: &RasterLayer, x0: i32, y0: i32, x1: i32, y1: i32) -> f64 {
    let mut dots = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            dots += usize::from(dot_at(layer, x, y));
        }
    }
    dots as f64 / f64::from((x1 - x0) * (y1 - y0))
}

/// Page-pixel bounds of a layer: `(left, top, right, bottom)`, inclusive.
pub fn bounds(layer: &RasterLayer) -> (i32, i32, i32, i32) {
    let (x, y) = layer.origin;
    (
        x,
        y,
        x + layer.bitmap.width() as i32 - 1,
        y + layer.bitmap.height() as i32 - 1,
    )
}
