//! Renders the page without its cut lines and turns the picture into dots
//! per pen.

use std::collections::BTreeMap;

use hayro::hayro_interpret::hayro_syntax::page::Page;
use hayro::hayro_interpret::kurbo::{Affine, BezPath};
use hayro::hayro_interpret::{DrawMode, DrawProps, InterpreterSettings};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{PathAction, RenderCache, RenderSettings, render_into_filtered};
use m300_core::bitmap::Bitmap;
use m300_core::job::RasterLayer;
use m300_core::protocol::Resolution;

use crate::colour::{Ditherer, Palette};
use crate::vector::hairline;
use crate::{POINTS_PER_INCH, Settings, Warning};

/// Rows rendered at a time. Keeps memory use flat however large the page is.
const BAND_ROWS: usize = 256;

pub(crate) fn render(
    page: &Page<'_>,
    settings: &Settings,
    raster_rows: &Option<(f64, f64)>,
    warnings: &mut Vec<Warning>,
) -> BTreeMap<u8, RasterLayer> {
    let mut layers = BTreeMap::new();
    if raster_rows.is_none() && !settings.invert {
        return layers; // nothing to engrave: a pure cutting job
    }

    let resolution = Resolution::from_dpi(settings.dpi);
    let mils_per_pixel = resolution.scale();
    let pixels_per_point = f64::from(resolution.effective_dpi()) / POINTS_PER_INCH;

    let (page_width_pt, page_height_pt) = page.render_dimensions();
    let bed_width = (f64::from(settings.bed_mils.0) / mils_per_pixel).floor() as usize;
    let bed_height = (f64::from(settings.bed_mils.1) / mils_per_pixel).floor() as usize;
    let width = ((f64::from(page_width_pt) * pixels_per_point).round() as usize).min(bed_width);
    let height = ((f64::from(page_height_pt) * pixels_per_point).round() as usize).min(bed_height);
    if width == 0 || height == 0 {
        return layers;
    }

    // Rows that can hold engraving, from the first pass over the page.
    let (first_row, last_row) = match raster_rows {
        Some((top, bottom)) if !settings.invert => (
            ((top / mils_per_pixel).floor().max(0.0) as usize).min(height),
            ((bottom / mils_per_pixel).ceil().max(0.0) as usize).min(height),
        ),
        _ => (0, height),
    };

    let mut to_pixels =
        Affine::scale(pixels_per_point) * Affine::new(page.initial_transform(true).as_coeffs());
    if settings.mirror {
        let page_width = f64::from(page_width_pt) * pixels_per_point;
        to_pixels = Affine::new([-1.0, 0.0, 0.0, 1.0, page_width, 0.0]) * to_pixels;
    }

    let filter = |_: &BezPath, props: &DrawProps<'_>, mode: &DrawMode| match (
        hairline(props, mode, mils_per_pixel, settings),
        mode,
    ) {
        (None, _) => PathAction::Draw,
        (Some(_), DrawMode::FillAndStroke(..)) => PathAction::FillOnly,
        (Some(_), _) => PathAction::Skip,
    };

    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    // No anti-aliasing: an edge pixel is either the object's colour or not,
    // so pen colours stay exact and edges stay crisp.
    let render_settings = RenderSettings {
        aliasing_threshold: Some(127),
        ..RenderSettings::default()
    };

    let palette = settings.palette();
    let mut bitmaps: Vec<Option<Bitmap>> = vec![None; 8];
    let mut ditherers: Vec<Ditherer> = (0..8)
        .map(|_| Ditherer::new(settings.dither, width))
        .collect();
    let mut not_engraved = [false; 8];

    let mut top = first_row;
    while top < last_row {
        let rows = BAND_ROWS.min(last_row - top);
        let mut context = RenderContext::new(width as u16, rows as u16);
        render_into_filtered(
            page,
            &cache,
            &interpreter_settings,
            &render_settings,
            &mut context,
            Affine::translate((0.0, -(top as f64))) * to_pixels,
            Some(&filter),
        );
        context.flush();
        let mut pixmap = Pixmap::new(width as u16, rows as u16);
        context.render_with(
            &mut pixmap,
            &mut Resources::default(),
            RasterizerSettings {
                target_init: TargetInit::Clear(WHITE),
                ..Default::default()
            },
        );

        let pixels = pixmap.data();
        for row in 0..rows {
            let y = top + row;
            for x in 0..width {
                let pixel = pixels[row * width + x];
                let mut rgb = [pixel.r, pixel.g, pixel.b];
                if settings.invert {
                    rgb = rgb.map(|v| 255 - v);
                }
                if rgb == [255, 255, 255] {
                    continue;
                }
                let (pen, shade) = if settings.clipart {
                    (0, Palette::darkness(rgb))
                } else {
                    match palette.pen_for(rgb) {
                        Some(found) => found,
                        None => continue,
                    }
                };
                if !settings.pens[pen].raster {
                    not_engraved[pen] = true;
                    continue;
                }
                if ditherers[pen].dot(x, y, shade) {
                    bitmaps[pen]
                        .get_or_insert_with(|| Bitmap::new(width, height))
                        .set(x, y, true);
                }
            }
            for ditherer in &mut ditherers {
                ditherer.end_row();
            }
        }
        top += rows;
    }

    for (index, skipped) in not_engraved.into_iter().enumerate() {
        if skipped {
            warnings.push(Warning::NotEngraved {
                pen: index as u8 + 1,
            });
        }
    }
    for (index, bitmap) in bitmaps.into_iter().enumerate() {
        let Some(bitmap) = bitmap else { continue };
        if let Some((left, top, right, bottom)) = bitmap.bounds() {
            layers.insert(
                index as u8 + 1,
                RasterLayer {
                    origin: (left as i32, top as i32),
                    bitmap: bitmap.crop(left, top, right, bottom),
                },
            );
        }
    }
    layers
}
