//! Assembles a complete job from raster images and vector paths.
//!
//! The byte-level pieces come from [`Encoder`]. Their order (engraving passes
//! by pen number, then the vector pass) was confirmed on the machine.

use std::collections::BTreeMap;

use crate::bitmap::Bitmap;
use crate::protocol::{
    Direction, Encoder, M300, Machine, MissingPen, Pen, RasterDirection, Resolution,
};

/// A point in mils.
pub type Point = (i32, i32);

/// The dots one pen engraves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterLayer {
    /// Pixel position of the bitmap's top-left corner on the page.
    pub origin: (i32, i32),
    /// The dots, at the job's resolution.
    pub bitmap: Bitmap,
}

/// Everything one job does, in page coordinates: origin at the top-left of
/// the bed, Y down.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    /// Engraving per pen number.
    pub raster: BTreeMap<u8, RasterLayer>,
    /// Vector paths as (pen number, points in mils), in cutting order.
    pub vectors: Vec<(u8, Vec<Point>)>,
}

/// Settings that apply to the whole job.
#[derive(Debug, Clone, PartialEq)]
pub struct JobOptions {
    /// Name shown on the laser's panel (first 12 characters).
    pub name: String,
    /// The target machine.
    pub machine: Machine,
    /// Engraving resolution in dots per inch.
    pub dpi: u32,
    /// Engraving direction.
    pub raster_direction: RasterDirection,
    /// Direction of the first line when engraving in both directions.
    pub first_direction: Direction,
    /// Engrave from the bottom of the page upwards.
    pub bottom_up: bool,
    /// Compress scanlines when that makes them smaller.
    pub compress: bool,
    /// Include comments, as the vendor driver does.
    pub comments: bool,
    /// Send every scanline across the whole bed, as the vendor driver does
    /// when an application prints the page as one image. Slow on the machine;
    /// only useful for reproducing such captures.
    pub full_width: bool,
    /// Bidirectional engraving compensation in mils.
    pub ll_tweak: i32,
    /// Speed calibration factor.
    pub speed_scale: f64,
}

impl Default for JobOptions {
    fn default() -> Self {
        JobOptions {
            name: "UNTITLED".to_owned(),
            machine: M300,
            dpi: 500,
            raster_direction: RasterDirection::Both,
            // The Windows driver starts bidirectional engraving with a west line.
            first_direction: Direction::West,
            bottom_up: false,
            compress: true,
            comments: true,
            full_width: false,
            ll_tweak: 0,
            speed_scale: 1.0,
        }
    }
}

/// Pixel columns of a full-width scanline as the Windows driver sends them:
/// east lines start at X = 10 mils, west lines at X = bed width - 6 mils.
fn full_width_span(machine: &Machine, resolution: Resolution) -> (i32, i32) {
    let scale = resolution.scale();
    let left = ((10.0 / scale).ceil() as i32 - 1).max(0);
    let right = (f64::from(machine.bed_width_mils - 6) / scale).floor() as i32 - 2;
    let width = right - left + 1;
    (left, left + (width / 8) * 8 - 1)
}

/// Builds the byte stream for one job.
pub fn build_job(
    page: &Page,
    pens: &BTreeMap<u8, Pen>,
    options: &JobOptions,
) -> Result<Vec<u8>, MissingPen> {
    let resolution = Resolution::from_dpi(options.dpi);
    let mut encoder = Encoder::new(options.machine, resolution);
    encoder.compress = options.compress;
    encoder.comments = options.comments;
    encoder.ll_tweak = options.ll_tweak;
    encoder.speed_scale = options.speed_scale;
    encoder.start_bidirectional_with(options.first_direction);
    let pen = |number: u8| pens.get(&number).copied().ok_or(MissingPen(number));

    let mut out = encoder.job_header(&options.name, 1);
    out.extend(encoder.page_header());

    let mut first_raster_pen = None;
    for (&number, layer) in &page.raster {
        if layer.bitmap.is_empty() {
            continue;
        }
        first_raster_pen.get_or_insert(number);
        out.extend(encoder.pen_settings(number, &pen(number)?));
        raster_pass(&mut out, &mut encoder, layer, options);
    }

    let height = options.machine.bed_height_mils;
    let machine_paths: Vec<(u8, Vec<Point>)> = page
        .vectors
        .iter()
        .map(|(number, points)| {
            (
                *number,
                points.iter().map(|&(x, y)| (x, height - y)).collect(),
            )
        })
        .collect();
    if !machine_paths.is_empty() {
        out.extend(encoder.vector_pass(&|number| pens.get(&number).copied(), &machine_paths)?);
    }

    let first_vector_pen = page
        .vectors
        .iter()
        .filter(|(_, points)| !points.is_empty())
        .map(|(number, _)| *number)
        .min();
    match first_raster_pen.or(first_vector_pen) {
        Some(number) => out.extend(encoder.page_trailer(number, &pen(number)?)),
        None => out.extend(encoder.page_trailer(1, &pens.get(&1).copied().unwrap_or_default())),
    }
    out.extend(encoder.job_trailer());
    Ok(out)
}

fn raster_pass(
    out: &mut Vec<u8>,
    encoder: &mut Encoder,
    layer: &RasterLayer,
    options: &JobOptions,
) {
    let bitmap = &layer.bitmap;
    let (x0, y0) = layer.origin;
    let span = full_width_span(&options.machine, encoder.resolution);

    let rows: Box<dyn Iterator<Item = usize>> = if options.bottom_up {
        Box::new((0..bitmap.height()).rev())
    } else {
        Box::new(0..bitmap.height())
    };
    for row in rows {
        let Some((first, last)) = bitmap.row_span(row) else {
            continue;
        };
        let (x_left, mut pixels): (i32, Vec<bool>) = if options.full_width {
            let (left, right) = span;
            let mut pixels = vec![false; (right - left + 1).max(0) as usize];
            for i in first..=last {
                let column = x0 + i as i32 - left;
                if bitmap.get(i, row) && (0..pixels.len() as i32).contains(&column) {
                    pixels[column as usize] = true;
                }
            }
            (left, pixels)
        } else {
            // Pad the right end to a whole byte. The driver truncates instead,
            // which can drop up to seven dots.
            let end = first + (last - first + 8) / 8 * 8;
            let pixels = (first..end).map(|i| bitmap.get(i, row)).collect();
            (x0 + first as i32, pixels)
        };

        let direction = encoder.next_direction(options.raster_direction);
        let x = match direction {
            Direction::East => x_left,
            Direction::West => {
                // West lines are sent in travel order, right to left. Sending
                // them unreversed mirrored every other line on the machine.
                pixels.reverse();
                x_left + pixels.len() as i32
            }
        };
        out.extend(encoder.scanline(&pixels, x, y0 + row as i32, direction, options.bottom_up));
    }
}
