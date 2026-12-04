//! Turns print PDFs into vector and raster work for the M-300.
//!
//! The rules are those of the vendor's Windows driver:
//!
//! - **Colour picks the pen.** Each of the eight pens has a colour. Anything
//!   drawn in another colour goes to the pen it resembles most.
//! - **Thin outlines are cut**, everything else is engraved.
//! - **Engraving is what you see**: an object on top hides what is under it,
//!   and white engraves nothing. Outlines are cut even when something covers
//!   them.
//! - **Lighter shades** of a pen colour are engraved as a dot pattern.

mod raster;
mod vector;

pub mod colour;

use std::collections::BTreeMap;

use hayro::hayro_interpret::hayro_syntax::Pdf;
use m300_core::job::{Point, RasterLayer};

pub use colour::{Dither, PEN_COLOURS, Palette, Rgb};

/// PDF points per inch.
const POINTS_PER_INCH: f64 = 72.0;

/// Mils (1/1000 inch) per PDF point.
const MILS_PER_POINT: f64 = 1000.0 / POINTS_PER_INCH;

/// What a pen does with artwork in its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PenRule {
    /// The pen's colour.
    pub colour: Rgb,
    /// Engrave fills, thick outlines, text and images in this colour.
    pub raster: bool,
    /// Cut thin outlines in this colour.
    pub vector: bool,
}

/// How a page is turned into work for the laser.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Rules for pens 1 to 8.
    pub pens: [PenRule; 8],
    /// Engraving resolution in dots per inch.
    pub dpi: u32,
    /// Outlines up to this width, in mils, are cut; wider ones are engraved.
    pub hairline_mils: f64,
    /// How shades become dots.
    pub dither: Dither,
    /// Engrave everything with pen 1, shades as dot patterns, and cut nothing.
    /// Meant for artwork that was not drawn for a laser.
    pub clipart: bool,
    /// Engrave the negative: what was white becomes black.
    pub invert: bool,
    /// Flip the page left to right, for engraving the back of clear material.
    pub mirror: bool,
    /// Scale factors for cut paths, to correct the machine's calibration.
    pub vector_scale: (f64, f64),
    /// Bed size in mils.
    pub bed_mils: (i32, i32),
    /// How far a cut path may stray from a curve, in mils.
    pub curve_tolerance_mils: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            pens: PEN_COLOURS.map(|colour| PenRule {
                colour,
                raster: true,
                vector: true,
            }),
            dpi: 500,
            hairline_mils: 5.0,
            dither: Dither::default(),
            clipart: false,
            invert: false,
            mirror: false,
            vector_scale: (1.0, 1.0),
            bed_mils: (24_000, 12_000),
            curve_tolerance_mils: 0.5,
        }
    }
}

impl Settings {
    fn palette(&self) -> Palette {
        Palette::new(self.pens.map(|p| p.colour))
    }
}

/// An error while reading a PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The data is not a PDF that can be read.
    InvalidPdf(String),
    /// The PDF has no pages.
    NoPages,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::InvalidPdf(why) => write!(f, "cannot read the PDF: {why}"),
            Error::NoPages => write!(f, "the PDF has no pages"),
        }
    }
}

impl std::error::Error for Error {}

/// Something about the document that the user should know.
#[derive(Debug, Clone, PartialEq)]
pub enum Warning {
    /// Only the first page is used.
    ExtraPages {
        /// Number of pages in the document.
        pages: usize,
    },
    /// The page is larger than the bed; what lies outside is not engraved.
    PageLargerThanBed {
        /// Page width in mils.
        width_mils: f64,
        /// Page height in mils.
        height_mils: f64,
    },
    /// Cut paths reached outside the bed and were shortened.
    CutsOutsideBed,
    /// Thin outlines were left out because their pen does not cut.
    OutlinesNotCut {
        /// The pen number.
        pen: u8,
        /// How many outlines.
        count: usize,
    },
    /// Artwork was left out because its pen does not engrave.
    NotEngraved {
        /// The pen number.
        pen: u8,
    },
}

impl std::fmt::Display for Warning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Warning::ExtraPages { pages } => {
                write!(f, "the document has {pages} pages; only the first is used")
            }
            Warning::PageLargerThanBed {
                width_mils,
                height_mils,
            } => write!(
                f,
                "the page ({:.1} x {:.1} in) is larger than the bed; the part outside is left out",
                width_mils / 1000.0,
                height_mils / 1000.0
            ),
            Warning::CutsOutsideBed => {
                write!(f, "some cut lines reach outside the bed and were shortened")
            }
            Warning::OutlinesNotCut { pen, count } => write!(
                f,
                "{count} thin outline(s) in the colour of pen {pen} were left out: that pen is not set to cut"
            ),
            Warning::NotEngraved { pen } => write!(
                f,
                "artwork in the colour of pen {pen} was left out: that pen is not set to engrave"
            ),
        }
    }
}

/// The work found on a page, in page coordinates: mils or pixels from the
/// top-left corner, Y down.
#[derive(Debug, Clone, PartialEq)]
pub struct Artwork {
    /// Page width in mils.
    pub width_mils: f64,
    /// Page height in mils.
    pub height_mils: f64,
    /// Dots to engrave per pen number, at the job's resolution.
    pub raster: BTreeMap<u8, RasterLayer>,
    /// Paths to cut as (pen number, points in mils), in drawing order.
    pub vectors: Vec<(u8, Vec<Point>)>,
    /// Things the user should know.
    pub warnings: Vec<Warning>,
}

/// Reads the first page of a PDF and sorts its content into pens.
pub fn read(data: Vec<u8>, settings: &Settings) -> Result<Artwork, Error> {
    let pdf = Pdf::new(data).map_err(|e| Error::InvalidPdf(format!("{e:?}")))?;
    let pages = pdf.pages();
    let page = pages.iter().next().ok_or(Error::NoPages)?;

    let (width_pt, height_pt) = page.render_dimensions();
    let width_mils = f64::from(width_pt) * MILS_PER_POINT;
    let height_mils = f64::from(height_pt) * MILS_PER_POINT;

    let mut warnings = Vec::new();
    if pages.len() > 1 {
        warnings.push(Warning::ExtraPages { pages: pages.len() });
    }
    // Half a mil of slack for page sizes that were rounded to whole points.
    if width_mils > f64::from(settings.bed_mils.0) + 0.5
        || height_mils > f64::from(settings.bed_mils.1) + 0.5
    {
        warnings.push(Warning::PageLargerThanBed {
            width_mils,
            height_mils,
        });
    }

    let outlines = vector::collect(
        &pdf,
        page,
        settings,
        (width_mils, height_mils),
        &mut warnings,
    );
    let raster = raster::render(page, settings, &outlines.raster_rows, &mut warnings);

    Ok(Artwork {
        width_mils,
        height_mils,
        raster,
        vectors: outlines.paths,
        warnings,
    })
}
