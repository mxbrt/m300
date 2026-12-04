//! Finds the outlines that are cut, and where on the page there is anything
//! to engrave.

use hayro::hayro_interpret::font::GlyphRun;
use hayro::hayro_interpret::hayro_syntax::Pdf;
use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::kurbo::{Affine, BezPath, PathEl, Rect, Shape};
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, Paint, SoftMask, StrokeProps, interpret_page,
};
use m300_core::job::Point;

use crate::colour::{Palette, Rgb};
use crate::{MILS_PER_POINT, Settings, Warning};

/// A thin outline: its colour and stroke.
pub(crate) struct Hairline<'s> {
    pub rgb: Rgb,
    pub stroke: &'s StrokeProps,
}

/// Decides whether a painted path has an outline thin enough to be cut.
///
/// `units_to_mils` converts the transform's target units to mils. The same
/// test is used when extracting cut paths and when leaving them out of the
/// engraving, so an outline is never both cut and engraved.
pub(crate) fn hairline<'s>(
    props: &DrawProps<'_>,
    mode: &'s DrawMode,
    units_to_mils: f64,
    settings: &Settings,
) -> Option<Hairline<'s>> {
    if settings.clipart {
        return None;
    }
    let stroke = match mode {
        DrawMode::Stroke(stroke) | DrawMode::FillAndStroke(_, stroke) => stroke,
        DrawMode::Fill(_) | DrawMode::Invisible => return None,
    };
    let Paint::Color(colour) = &props.paint else {
        return None;
    };
    let [r, g, b, alpha] = colour.to_rgba().to_rgba8();
    if alpha == 0 {
        return None;
    }
    let scale = props.transform.determinant().abs().sqrt();
    let width_mils = f64::from(stroke.line_width) * scale * units_to_mils;
    (width_mils <= settings.hairline_mils).then_some(Hairline {
        rgb: [r, g, b],
        stroke,
    })
}

/// What the first pass over the page found.
pub(crate) struct Outlines {
    /// Cut paths as (pen number, points in page mils), in drawing order.
    pub paths: Vec<(u8, Vec<Point>)>,
    /// Vertical extent, in mils, of everything that may be engraved, or
    /// `None` if there is nothing to engrave.
    pub raster_rows: Option<(f64, f64)>,
}

pub(crate) fn collect(
    pdf: &Pdf,
    page: &Page<'_>,
    settings: &Settings,
    page_mils: (f64, f64),
    warnings: &mut Vec<Warning>,
) -> Outlines {
    let to_mils =
        Affine::scale(MILS_PER_POINT) * Affine::new(page.initial_transform(true).as_coeffs());
    let cache = InterpreterCache::new();
    let mut context = Context::new(
        to_mils,
        Rect::new(0.0, 0.0, page_mils.0, page_mils.1),
        &cache,
        pdf.xref(),
        InterpreterSettings::default(),
    );
    let mut collector = Collector {
        settings,
        palette: settings.palette(),
        paths: Vec::new(),
        raster_rows: None,
        not_cut: [0; 8],
        outside: false,
        page_width_mils: page_mils.0,
    };
    interpret_page(page, &mut context, &mut collector);

    for (index, &count) in collector.not_cut.iter().enumerate() {
        if count > 0 {
            warnings.push(Warning::OutlinesNotCut {
                pen: index as u8 + 1,
                count,
            });
        }
    }
    if collector.outside {
        warnings.push(Warning::CutsOutsideBed);
    }
    Outlines {
        paths: collector.paths,
        raster_rows: collector.raster_rows,
    }
}

struct Collector<'s> {
    settings: &'s Settings,
    palette: Palette,
    paths: Vec<(u8, Vec<Point>)>,
    raster_rows: Option<(f64, f64)>,
    not_cut: [usize; 8],
    outside: bool,
    page_width_mils: f64,
}

impl Collector<'_> {
    fn note_raster(&mut self, top: f64, bottom: f64) {
        self.raster_rows = Some(match self.raster_rows {
            None => (top, bottom),
            Some((t, b)) => (t.min(top), b.max(bottom)),
        });
    }

    fn note_raster_everywhere(&mut self) {
        self.note_raster(f64::NEG_INFINITY, f64::INFINITY);
    }

    fn path(&mut self, path: &BezPath, props: &DrawProps<'_>, mode: &DrawMode) {
        let thin = hairline(props, mode, 1.0, self.settings);
        let engraved = match mode {
            DrawMode::Fill(_) | DrawMode::FillAndStroke(..) => true,
            DrawMode::Stroke(_) => thin.is_none(),
            DrawMode::Invisible => false,
        };
        if engraved {
            let mut bounds = (props.transform * path.clone()).bounding_box();
            if let DrawMode::Stroke(stroke) | DrawMode::FillAndStroke(_, stroke) = mode {
                let scale = props.transform.determinant().abs().sqrt();
                // Miter joins can reach further than half the width.
                let reach =
                    f64::from(stroke.line_width) * scale * f64::from(stroke.miter_limit.max(1.0));
                bounds = bounds.inflate(reach, reach);
            }
            self.note_raster(bounds.y0, bounds.y1);
        }

        let Some(thin) = thin else {
            return;
        };
        // A white outline is invisible and has no pen.
        let Some((pen, _)) = self.palette.pen_for(thin.rgb) else {
            return;
        };
        if !self.settings.pens[pen].vector {
            self.not_cut[pen] += 1;
            return;
        }

        let dashed;
        let outline = if thin.stroke.dash_array.is_empty() {
            path
        } else {
            let dashes: Vec<f64> = thin
                .stroke
                .dash_array
                .iter()
                .map(|&d| f64::from(d))
                .collect();
            dashed = BezPath::from_iter(hayro::hayro_interpret::kurbo::dash(
                path.elements().iter().copied(),
                f64::from(thin.stroke.dash_offset),
                &dashes,
            ));
            &dashed
        };
        let outline = props.transform * outline.clone();
        for polyline in flatten(&outline, self.settings.curve_tolerance_mils) {
            for points in self.place(polyline) {
                self.paths.push((pen as u8 + 1, points));
            }
        }
    }

    /// Applies mirroring and scaling, cuts the path at the bed's edges and
    /// rounds it to whole mils.
    fn place(&mut self, polyline: Vec<(f64, f64)>) -> Vec<Vec<Point>> {
        let (bed_width, bed_height) = (
            f64::from(self.settings.bed_mils.0),
            f64::from(self.settings.bed_mils.1),
        );
        let (scale_x, scale_y) = self.settings.vector_scale;
        let mirror = self.settings.mirror;
        let page_width = self.page_width_mils;
        let moved: Vec<(f64, f64)> = polyline
            .into_iter()
            .map(|(x, y)| {
                let x = if mirror { page_width - x } else { x };
                (x * scale_x, y * scale_y)
            })
            .collect();

        let mut pieces: Vec<Vec<Point>> = Vec::new();
        let mut current: Vec<Point> = Vec::new();
        for segment in moved.windows(2) {
            match clip_segment(segment[0], segment[1], bed_width, bed_height) {
                Some((a, b, clipped)) => {
                    self.outside |= clipped;
                    let a = (a.0.round() as i32, a.1.round() as i32);
                    let b = (b.0.round() as i32, b.1.round() as i32);
                    if current.last() != Some(&a) {
                        if current.len() > 1 {
                            pieces.push(std::mem::take(&mut current));
                        }
                        current = vec![a];
                    }
                    if current.last() != Some(&b) {
                        current.push(b);
                    }
                }
                None => {
                    self.outside = true;
                    if current.len() > 1 {
                        pieces.push(std::mem::take(&mut current));
                    }
                    current.clear();
                }
            }
        }
        if current.len() > 1 {
            pieces.push(current);
        }
        pieces
    }
}

/// Turns a path into polylines, one per subpath.
fn flatten(path: &BezPath, tolerance: f64) -> Vec<Vec<(f64, f64)>> {
    let mut polylines: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut current: Vec<(f64, f64)> = Vec::new();
    hayro::hayro_interpret::kurbo::flatten(path.elements().iter().copied(), tolerance, |element| {
        match element {
            PathEl::MoveTo(p) => {
                if current.len() > 1 {
                    polylines.push(std::mem::take(&mut current));
                }
                current = vec![(p.x, p.y)];
            }
            PathEl::LineTo(p) => current.push((p.x, p.y)),
            PathEl::ClosePath => {
                if let Some(&start) = current.first() {
                    current.push(start);
                }
            }
            // `flatten` only produces lines.
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
        }
    });
    if current.len() > 1 {
        polylines.push(current);
    }
    polylines
}

/// The two ends of a clipped segment, and whether anything was cut off.
type Clipped = ((f64, f64), (f64, f64), bool);

/// Shortens a segment to the part inside the bed. Returns the two ends and
/// whether anything was cut off, or `None` if it lies outside entirely.
fn clip_segment(a: (f64, f64), b: (f64, f64), width: f64, height: f64) -> Option<Clipped> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-dx, a.0),
        (dx, width - a.0),
        (-dy, a.1),
        (dy, height - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    let at = |t: f64| (a.0 + dx * t, a.1 + dy * t);
    Some((at(t0), at(t1), t0 > 0.0 || t1 < 1.0))
}

impl<'a> Device<'a> for Collector<'_> {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        self.path(path, &props, mode);
    }
    fn draw_glyph_run(&mut self, _: &GlyphRun<'_, 'a>, _: DrawProps<'a>, mode: &DrawMode) {
        if !matches!(mode, DrawMode::Invisible) {
            self.note_raster_everywhere();
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {
        self.note_raster_everywhere();
    }
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_are_cut_at_the_bed_edges() {
        let inside = clip_segment((10.0, 10.0), (20.0, 30.0), 100.0, 50.0).unwrap();
        assert_eq!(inside, ((10.0, 10.0), (20.0, 30.0), false));

        let crossing = clip_segment((50.0, 25.0), (150.0, 25.0), 100.0, 50.0).unwrap();
        assert_eq!(crossing, ((50.0, 25.0), (100.0, 25.0), true));

        let through = clip_segment((-10.0, -10.0), (110.0, 110.0), 100.0, 50.0).unwrap();
        assert_eq!(through, ((0.0, 0.0), (50.0, 50.0), true));

        assert!(clip_segment((120.0, 10.0), (130.0, 40.0), 100.0, 50.0).is_none());
        assert!(clip_segment((10.0, -5.0), (90.0, -5.0), 100.0, 50.0).is_none());
    }

    #[test]
    fn closed_subpaths_return_to_their_start() {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((10.0, 0.0));
        path.line_to((10.0, 10.0));
        path.close_path();
        path.move_to((50.0, 50.0));
        path.line_to((60.0, 50.0));
        let got = flatten(&path, 0.5);
        assert_eq!(got.len(), 2);
        assert_eq!(
            got[0],
            vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 0.0)]
        );
        assert_eq!(got[1], vec![(50.0, 50.0), (60.0, 50.0)]);
    }
}
