//! From a PDF and a profile to the bytes for the laser.

use std::collections::BTreeMap;
use std::fmt;

use m300_core::job::{Page, Point, build_job};
use m300_core::plan::order_paths;
use m300_core::protocol::M300;
use m300_core::simulate::{Simulation, simulate};
use m300_profile::{CutOrder, PEN_NAMES, Profile};

/// A job ready to send, with what the user should know about it.
#[derive(Debug, Clone)]
pub struct Prepared {
    /// The job stream.
    pub job: Vec<u8>,
    /// Problems that did not stop the job.
    pub warnings: Vec<String>,
    /// What the job does.
    pub summary: Summary,
}

/// What one pen does in a job.
#[derive(Debug, Clone, PartialEq)]
pub struct PenWork {
    /// Pen number, 1 to 8.
    pub pen: u8,
    /// Engraved scanlines.
    pub engraved_lines: usize,
    /// Number of cut paths.
    pub cut_paths: usize,
    /// Length of the cut paths in millimetres.
    pub cut_mm: f64,
    /// Power in percent.
    pub power: f64,
    /// Speed in percent.
    pub speed: f64,
    /// Pulses per inch.
    pub ppi: u16,
}

/// What a job does, for messages and previews.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// Work per pen, in the order the laser does it: engraving, then cutting.
    pub pens: Vec<PenWork>,
    /// Area the job touches, in millimetres from the top-left corner of the
    /// bed: left, top, right, bottom.
    pub bounds_mm: Option<(f64, f64, f64, f64)>,
    /// A lower bound for the running time in seconds: laser-on travel at the
    /// set speeds, without acceleration and moves between paths.
    pub seconds: f64,
    /// Engraving resolution in dots per inch.
    pub dpi: u32,
}

const MM_PER_MIL: f64 = 0.0254;

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for work in &self.pens {
            let name = PEN_NAMES[usize::from(work.pen) - 1];
            write!(f, "pen {} ({name}): ", work.pen)?;
            if work.engraved_lines > 0 {
                write!(
                    f,
                    "engrave {} lines at {} dpi",
                    work.engraved_lines, self.dpi
                )?;
            } else {
                write!(f, "cut {} path(s), {:.0} mm", work.cut_paths, work.cut_mm)?;
            }
            writeln!(
                f,
                ", power {} %, speed {} %, {} ppi",
                work.power, work.speed, work.ppi
            )?;
        }
        if let Some((left, top, right, bottom)) = self.bounds_mm {
            writeln!(
                f,
                "area: {:.1} x {:.1} mm, {:.1} mm from the left and {:.1} mm from the top of the bed",
                right - left,
                bottom - top,
                left,
                top
            )?;
        }
        let minutes = self.seconds / 60.0;
        if minutes >= 1.0 {
            write!(f, "time: more than {minutes:.0} min")
        } else {
            write!(f, "time: more than {:.0} s", self.seconds)
        }
    }
}

fn summarise(simulation: &Simulation, profile: &Profile) -> Summary {
    let settings = |pen: u8| profile.pens[usize::from(pen.clamp(1, 8)) - 1];
    let mut pens = Vec::new();
    let mut seconds = 0.0;
    for pass in &simulation.engraved {
        let pen = pass.pen.number.unwrap_or(1);
        let inches_per_second = f64::from(pass.pen.speed) / 1000.0;
        seconds += pass.travel_mils as f64 / 1000.0 / inches_per_second.max(0.001);
        pens.push(PenWork {
            pen,
            engraved_lines: pass.lines,
            cut_paths: 0,
            cut_mm: 0.0,
            power: settings(pen).power,
            speed: settings(pen).speed,
            ppi: settings(pen).ppi,
        });
    }
    let mut cuts: BTreeMap<u8, (usize, f64)> = BTreeMap::new();
    for cut in &simulation.cuts {
        let length: f64 = cut
            .points
            .windows(2)
            .map(|w| f64::from(w[1].0 - w[0].0).hypot(f64::from(w[1].1 - w[0].1)))
            .sum();
        let entry = cuts.entry(cut.pen.number.unwrap_or(1)).or_default();
        entry.0 += 1;
        entry.1 += length;
        seconds += length / 1000.0 / (f64::from(cut.pen.speed) / 1000.0).max(0.001);
    }
    for (pen, (paths, mils)) in cuts {
        pens.push(PenWork {
            pen,
            engraved_lines: 0,
            cut_paths: paths,
            cut_mm: mils * MM_PER_MIL,
            power: settings(pen).power,
            speed: settings(pen).speed,
            ppi: settings(pen).ppi,
        });
    }
    let mm = |mils: i32| f64::from(mils) * MM_PER_MIL;
    Summary {
        pens,
        bounds_mm: simulation
            .bounds_mils()
            .map(|(l, t, r, b)| (mm(l), mm(t), mm(r), mm(b))),
        seconds,
        dpi: profile.dpi,
    }
}

/// Makes a name the laser's panel can show: plain ASCII, no path, no
/// extension.
pub fn panel_name(title: &str) -> String {
    let base = title.rsplit(['/', '\\']).next().unwrap_or(title);
    let stem = match base.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && extension.len() <= 4 => stem,
        _ => base,
    };
    let name: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = name.trim();
    if name.is_empty() {
        "UNTITLED".to_owned()
    } else {
        name.to_owned()
    }
}

/// Turns a PDF into a job, using the settings of a profile.
pub fn prepare(pdf: Vec<u8>, profile: &Profile, title: &str) -> Result<Prepared, String> {
    let artwork = m300_pdf::read(pdf, &profile.artwork_settings()).map_err(|e| e.to_string())?;
    let warnings: Vec<String> = artwork.warnings.iter().map(ToString::to_string).collect();

    // Group the outlines by pen, order them, and repeat them for extra passes.
    let mut by_pen: BTreeMap<u8, Vec<Vec<Point>>> = BTreeMap::new();
    for (pen, points) in artwork.vectors {
        by_pen.entry(pen).or_default().push(points);
    }
    let mut vectors = Vec::new();
    for (pen, paths) in by_pen {
        let paths = match profile.cut_order {
            CutOrder::Optimized => order_paths(paths),
            CutOrder::AsDrawn => paths,
        };
        for _ in 0..profile.pens[usize::from(pen) - 1].passes {
            vectors.extend(paths.iter().cloned().map(|points| (pen, points)));
        }
    }

    let page = Page {
        raster: artwork.raster,
        vectors,
    };
    if page.raster.is_empty() && page.vectors.is_empty() {
        let mut message = String::from("there is nothing to engrave or cut on the page");
        for warning in &warnings {
            message.push_str("; ");
            message.push_str(warning);
        }
        return Err(message);
    }

    let options = profile.job_options(&panel_name(title));
    debug_assert_eq!(options.machine, M300);
    let job = build_job(&page, &profile.machine_pens(), &options).map_err(|e| e.to_string())?;
    let simulation =
        simulate(&job).map_err(|e| format!("internal error: the job does not decode: {e}"))?;
    Ok(Prepared {
        job,
        warnings,
        summary: summarise(&simulation, profile),
    })
}
