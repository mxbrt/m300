//! Replays a job stream into what the laser would do: which dots it engraves
//! and which paths it cuts, in page coordinates.
//!
//! This is the offline stand-in for the machine. It follows the firmware
//! behaviour confirmed on the M-300: scanline data is in travel order, so a
//! west line's first bit is its rightmost dot.

use crate::bitmap::Bitmap;
use crate::decode::{Command, DecodeError, Located, parse};
use crate::job::Point;
use crate::protocol::{Direction, M300, Machine};

/// Pen settings as found in the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PenState {
    /// Pen number, known only when the job carries comments.
    pub number: Option<u8>,
    /// `ESC v` value: speed in 0.001 inch/s.
    pub speed: u16,
    /// `ESC p` value: power in 1/320 percent.
    pub power: u16,
    /// `ESC s` value: pulses per inch divided by ten.
    pub ppi: u8,
}

impl PenState {
    /// Power in percent.
    pub fn power_percent(&self) -> f64 {
        f64::from(self.power) / 320.0
    }

    /// Speed in percent of the machine's maximum, as the panel shows it.
    pub fn speed_percent(&self, machine: &Machine) -> f64 {
        f64::from(self.speed) / (f64::from(machine.max_speed_cips) * 10.0) * 100.0
    }

    /// Pulses per inch.
    pub fn pulses_per_inch(&self) -> u32 {
        u32::from(self.ppi) * 10
    }
}

/// The dots engraved with one pen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngravedPass {
    /// The pen settings in effect.
    pub pen: PenState,
    /// Dots on the whole bed, one pixel per raster step, top row first.
    pub bitmap: Bitmap,
    /// Number of scanlines.
    pub lines: usize,
    /// Head travel while engraving, in mils (line lengths only).
    pub travel_mils: u64,
}

/// One path cut or scored with the laser on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutPath {
    /// The pen settings in effect.
    pub pen: PenState,
    /// Points in page mils: origin top-left, Y down.
    pub points: Vec<Point>,
}

/// What a job does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simulation {
    /// The machine the job was replayed on.
    pub machine: Machine,
    /// Job name from the header.
    pub name: Option<String>,
    /// Raster step in mils.
    pub step: u8,
    /// Engraving passes in the order they run.
    pub engraved: Vec<EngravedPass>,
    /// Vector paths in the order they run.
    pub cuts: Vec<CutPath>,
    /// Whether the stream ends with the end-of-job command.
    pub complete: bool,
}

impl Simulation {
    /// Pixel position of a scanline's first dot: `(column, row, column step)`.
    fn locate(&self, x: u16, y: u16, direction: Direction) -> (i64, i64, i64) {
        // The encoder sends (pixel + 1) * scale, rounded; undo that.
        let scale = 1000.0 / (1000.0 / f64::from(self.step) + 0.5).floor();
        let row =
            (f64::from(self.machine.bed_height_mils - i32::from(y)) / scale).round() as i64 - 1;
        let column = (f64::from(x) / scale).round() as i64 - 1;
        match direction {
            Direction::East => (column, row, 1),
            Direction::West => (column - 1, row, -1),
        }
    }

    /// Total length of all cut paths in mils.
    pub fn cut_length_mils(&self) -> f64 {
        self.cuts.iter().map(|c| path_length(&c.points)).sum()
    }

    /// Smallest rectangle in page mils that holds everything the job does:
    /// `(left, top, right, bottom)`, or `None` for an empty job.
    pub fn bounds_mils(&self) -> Option<(i32, i32, i32, i32)> {
        let step = i32::from(self.step);
        let mut boxes: Vec<(i32, i32, i32, i32)> = Vec::new();
        for pass in &self.engraved {
            if let Some((l, t, r, b)) = pass.bitmap.bounds() {
                let mils = |v: usize, extra: i32| (v as i32 + extra) * step;
                boxes.push((mils(l, 0), mils(t, 0), mils(r, 1), mils(b, 1)));
            }
        }
        for cut in &self.cuts {
            for &(x, y) in &cut.points {
                boxes.push((x, y, x, y));
            }
        }
        boxes
            .into_iter()
            .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
    }
}

fn path_length(points: &[Point]) -> f64 {
    points
        .windows(2)
        .map(|w| f64::from(w[1].0 - w[0].0).hypot(f64::from(w[1].1 - w[0].1)))
        .sum()
}

/// Replays a job stream on an M-300.
pub fn simulate(job: &[u8]) -> Result<Simulation, DecodeError> {
    Ok(simulate_commands(&parse(job)?, M300))
}

/// Replays already parsed commands.
pub fn simulate_commands(commands: &[Located], machine: Machine) -> Simulation {
    let mut sim = Simulation {
        machine,
        name: None,
        step: 2,
        engraved: Vec::new(),
        cuts: Vec::new(),
        complete: false,
    };
    let mut pen = PenState::default();
    let mut vector_mode = false;
    let mut pen_down = false;
    let mut position: Point = (0, 0);
    // The path being drawn, if the laser is on.
    let mut current: Option<Vec<Point>> = None;
    // Whether the engraving pass at the end of `sim.engraved` uses `pen`.
    let mut pass_open = false;

    let to_page = |x: i32, y: i32| (x, machine.bed_height_mils - y);

    fn finish(current: &mut Option<Vec<Point>>, pen: PenState, cuts: &mut Vec<CutPath>) {
        if let Some(points) = current.take()
            && points.len() > 1
        {
            cuts.push(CutPath { pen, points });
        }
    }

    for located in commands {
        match &located.command {
            Command::JobName(name) => sim.name = Some(name.clone()),
            Command::Comment(text) => {
                if let Some(rest) = text.strip_prefix("PEN# ") {
                    pen.number = rest.split_whitespace().next().and_then(|n| n.parse().ok());
                    pass_open = false;
                }
            }
            Command::Escape {
                letter, arguments, ..
            } => {
                let value = arguments.first().copied().unwrap_or(0);
                match letter {
                    'r' => sim.step = ((value & 0x0F) as u8).max(1),
                    'v' => {
                        finish(&mut current, pen, &mut sim.cuts);
                        pen.speed = value;
                        pass_open = false;
                    }
                    'p' => {
                        pen.power = value;
                        pass_open = false;
                    }
                    's' => {
                        pen.ppi = value as u8;
                        pass_open = false;
                    }
                    'U' => vector_mode = true,
                    'e' => sim.complete = true,
                    _ => {}
                }
            }
            Command::Scanline(line) => {
                if !pass_open {
                    let width = (machine.bed_width_mils / i32::from(sim.step)) as usize;
                    let height = (machine.bed_height_mils / i32::from(sim.step)) as usize;
                    sim.engraved.push(EngravedPass {
                        pen,
                        bitmap: Bitmap::new(width, height),
                        lines: 0,
                        travel_mils: 0,
                    });
                    pass_open = true;
                }
                let (column, row, direction) = sim.locate(line.x, line.y, line.direction);
                let step = u64::from(sim.step);
                let pass = sim.engraved.last_mut().expect("a pass was just opened");
                pass.lines += 1;
                pass.travel_mils += line.data.len() as u64 * 8 * step;
                for i in 0..line.data.len() * 8 {
                    if line.data[i >> 3] & (0x80 >> (i & 7)) != 0 {
                        let x = column + direction * i as i64;
                        if x >= 0 && row >= 0 {
                            pass.bitmap.set(x as usize, row as usize, true);
                        }
                    }
                }
            }
            Command::Hpgl { name, numbers } if vector_mode => {
                match name.as_str() {
                    "PU" => {
                        pen_down = false;
                        finish(&mut current, pen, &mut sim.cuts);
                    }
                    "PD" => pen_down = true,
                    "PA" => {}
                    _ => continue,
                }
                for pair in numbers.as_chunks::<2>().0 {
                    let target = to_page(pair[0], pair[1]);
                    if pen_down {
                        current.get_or_insert_with(|| vec![position]).push(target);
                    }
                    position = target;
                }
            }
            Command::Coordinates(numbers) if vector_mode => {
                for pair in numbers.as_chunks::<2>().0 {
                    let target = to_page(pair[0], pair[1]);
                    if pen_down {
                        current.get_or_insert_with(|| vec![position]).push(target);
                    }
                    position = target;
                }
            }
            _ => {}
        }
    }
    finish(&mut current, pen, &mut sim.cuts);
    sim
}

/// An RGB image, eight bits per channel, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// `width * height * 3` bytes.
    pub rgb: Vec<u8>,
}

impl Image {
    fn put(&mut self, x: i64, y: i64, colour: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            let i = (y as usize * self.width + x as usize) * 3;
            self.rgb[i..i + 3].copy_from_slice(&colour);
        }
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64), colour: [u8; 3]) {
        let steps = (to.0 - from.0)
            .abs()
            .max((to.1 - from.1).abs())
            .ceil()
            .max(1.0);
        for i in 0..=steps as usize {
            let t = i as f64 / steps;
            let x = from.0 + (to.0 - from.0) * t;
            let y = from.1 + (to.1 - from.1) * t;
            self.put(x.round() as i64, y.round() as i64, colour);
        }
    }
}

/// Colours used for pens 1 to 8 in previews: the Windows driver's pen colours.
pub const PEN_COLOURS: [[u8; 3]; 8] = [
    [0, 0, 0],
    [255, 0, 0],
    [0, 160, 0],
    [200, 180, 0],
    [0, 0, 255],
    [255, 0, 255],
    [0, 180, 200],
    [255, 102, 0],
];

const TRAVEL_COLOUR: [u8; 3] = [200, 200, 200];
const BORDER_COLOUR: [u8; 3] = [136, 136, 136];

/// Draws a simulation as a picture of the bed: engraved dots in black, cut
/// paths in their pen's colour, moves between paths in light grey.
pub fn render(sim: &Simulation, pixels_per_inch: u32) -> Image {
    let ppi = f64::from(pixels_per_inch);
    let width = (f64::from(sim.machine.bed_width_mils) / 1000.0 * ppi) as usize;
    let height = (f64::from(sim.machine.bed_height_mils) / 1000.0 * ppi) as usize;
    let mut image = Image {
        width,
        height,
        rgb: vec![255; width * height * 3],
    };
    let scale = ppi / 1000.0;

    let step = f64::from(sim.step);
    for pass in &sim.engraved {
        let Some((left, top, right, bottom)) = pass.bitmap.bounds() else {
            continue;
        };
        for y in top..=bottom {
            for x in left..=right {
                if pass.bitmap.get(x, y) {
                    let px = (x as f64 * step * scale) as i64;
                    let py = (y as f64 * step * scale) as i64;
                    image.put(px, py, [0, 0, 0]);
                }
            }
        }
    }

    let to_px = |p: Point| (f64::from(p.0) * scale, f64::from(p.1) * scale);
    let mut previous_end: Option<Point> = None;
    for cut in &sim.cuts {
        if let (Some(end), Some(&start)) = (previous_end, cut.points.first()) {
            image.line(to_px(end), to_px(start), TRAVEL_COLOUR);
        }
        previous_end = cut.points.last().copied();
    }
    for cut in &sim.cuts {
        let colour = PEN_COLOURS[usize::from(cut.pen.number.unwrap_or(1).clamp(1, 8)) - 1];
        for segment in cut.points.windows(2) {
            image.line(to_px(segment[0]), to_px(segment[1]), colour);
        }
    }

    for x in 0..width as i64 {
        image.put(x, 0, BORDER_COLOUR);
        image.put(x, height as i64 - 1, BORDER_COLOUR);
    }
    for y in 0..height as i64 {
        image.put(0, y, BORDER_COLOUR);
        image.put(width as i64 - 1, y, BORDER_COLOUR);
    }
    image
}
