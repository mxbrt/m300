//! Turns print PDFs into vector and raster work for the M-300.

use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::kurbo::{Affine, BezPath, Rect};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, Paint, SoftMask, interpret_page,
};

/// PDF points per inch.
const POINTS_PER_INCH: f64 = 72.0;

/// Mils (1/1000 inch) per PDF point.
const MILS_PER_POINT: f64 = 1000.0 / POINTS_PER_INCH;

/// An error while reading a PDF.
#[derive(Debug)]
pub enum Error {
    /// The data is not a PDF that can be read.
    InvalidPdf(String),
    /// The PDF has no pages.
    NoPages,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::InvalidPdf(why) => write!(f, "cannot read PDF: {why}"),
            Error::NoPages => write!(f, "the PDF has no pages"),
        }
    }
}

impl std::error::Error for Error {}

/// How a path is painted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Painting {
    /// Filled with this colour.
    Fill {
        /// RGB fill colour.
        rgb: [u8; 3],
    },
    /// Stroked with this colour.
    Stroke {
        /// RGB stroke colour.
        rgb: [u8; 3],
        /// Stroke width in mils, after all transforms.
        width_mils: f64,
    },
}

/// A painted path in page coordinates: mils, origin top-left, y down.
#[derive(Debug, Clone)]
pub struct PaintedPath {
    /// The outline, in mils.
    pub path: BezPath,
    /// How it is painted.
    pub painting: Painting,
}

/// The drawing content of one page.
#[derive(Debug, Clone)]
pub struct PageContent {
    /// Page width in mils.
    pub width_mils: f64,
    /// Page height in mils.
    pub height_mils: f64,
    /// Painted paths in drawing order.
    pub paths: Vec<PaintedPath>,
}

/// Reads the painted paths of the first page of a PDF.
pub fn read_first_page(data: Vec<u8>) -> Result<PageContent, Error> {
    let pdf = Pdf::new(data).map_err(|e| Error::InvalidPdf(format!("{e:?}")))?;
    let page = pdf.pages().iter().next().ok_or(Error::NoPages)?;

    let (width_pt, height_pt) = page.render_dimensions();
    let to_mils =
        Affine::scale(MILS_PER_POINT) * Affine::new(page.initial_transform(true).as_coeffs());

    let cache = InterpreterCache::new();
    let mut context = Context::new(
        to_mils,
        Rect::new(
            0.0,
            0.0,
            f64::from(width_pt) * MILS_PER_POINT,
            f64::from(height_pt) * MILS_PER_POINT,
        ),
        &cache,
        pdf.xref(),
        InterpreterSettings::default(),
    );

    let mut collector = Collector { paths: Vec::new() };
    interpret_page(page, &mut context, &mut collector);

    Ok(PageContent {
        width_mils: f64::from(width_pt) * MILS_PER_POINT,
        height_mils: f64::from(height_pt) * MILS_PER_POINT,
        paths: collector.paths,
    })
}

struct Collector {
    paths: Vec<PaintedPath>,
}

impl Collector {
    fn push(&mut self, path: &BezPath, props: &DrawProps<'_>, mode: &DrawMode) {
        let Paint::Color(color) = &props.paint else {
            return;
        };
        let [r, g, b, _] = color.to_rgba().to_rgba8();
        let rgb = [r, g, b];
        let outline = props.transform * path.clone();
        // Uniform scale factor of the transform, for the stroke width.
        let scale = props.transform.determinant().abs().sqrt();

        let (fill, stroke) = match mode {
            DrawMode::Fill(_) => (true, None),
            DrawMode::Stroke(s) => (false, Some(s)),
            DrawMode::FillAndStroke(_, s) => (true, Some(s)),
            DrawMode::Invisible => (false, None),
        };
        if fill {
            self.paths.push(PaintedPath {
                path: outline.clone(),
                painting: Painting::Fill { rgb },
            });
        }
        if let Some(s) = stroke {
            self.paths.push(PaintedPath {
                path: outline,
                painting: Painting::Stroke {
                    rgb,
                    width_mils: f64::from(s.line_width) * scale,
                },
            });
        }
    }
}

impl<'a> Device<'a> for Collector {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        self.push(path, &props, mode);
    }
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph_run(&mut self, _: &GlyphRun<'_, 'a>, _: DrawProps<'a>, _: &DrawMode) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
