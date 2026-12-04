//! Encoder for the M-300 (machine family 5) job stream.
//!
//! Every method mirrors one spool routine of the vendor driver (`uls2000.dll`
//! 1.10 N) and is tested byte for byte against it; see `docs/protocol.md`.
//!
//! Positions are mils (1/1000 inch) in machine coordinates: origin at the
//! bottom-left of the bed, Y up.

use crate::rle;

const ESC: u8 = 0x1B;

/// Driver identification sent in the job header, copied from driver 1.10 N.
pub const DRIVER_COPYRIGHT: &str = "(C) ULS 2015-05-20 XP/Vista/7/8 V1.10 N";
/// Driver build time sent in the job header, copied from driver 1.10 N.
pub const DRIVER_TIMESTAMP: &str = "DRIVER COMPILED TIMESTAMP:May 20 2015 13:30:05";

/// Largest value the driver sends for `ESC v` (64.8 inch/s).
const MAX_SPEED_VALUE: i64 = 0xFD20;

/// The driver's `_ftol(x + 0.5)`: add a half, then truncate toward zero.
pub(crate) fn round_half_up(x: f64) -> i64 {
    (x + 0.5) as i64
}

fn push_u16(out: &mut Vec<u8>, value: i64) {
    out.push((value >> 8) as u8);
    out.push(value as u8);
}

/// Fixed properties of a laser model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    /// Machine family; decides which optional commands are sent.
    pub family: u8,
    /// Identifier sent with `ESC x`.
    pub machine_id: u8,
    /// Bed width in mils.
    pub bed_width_mils: i32,
    /// Bed height in mils.
    pub bed_height_mils: i32,
    /// Speed that the panel shows as 100 %, in 0.01 inch/s.
    pub max_speed_cips: u32,
}

/// The Universal Laser Systems M-300.
pub const M300: Machine = Machine {
    family: 5,
    machine_id: 52,
    bed_width_mils: 24_000,
    bed_height_mils: 12_000,
    max_speed_cips: 4_500,
};

/// Settings of one pen, in the driver's internal units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Pen {
    /// Power in tenths of a percent, 0..=1000.
    pub power: u16,
    /// Speed in 0.01 inch/s. The panel shows it as a percentage of the
    /// machine's maximum (45 inch/s on the M-300).
    pub speed: u32,
    /// Laser pulses per inch.
    pub ppi: u16,
}

impl Pen {
    /// Builds a pen from power and speed in percent, as shown on the panel.
    pub fn from_percent(power: f64, speed: f64, ppi: u16, machine: &Machine) -> Self {
        Pen {
            power: round_half_up(power * 10.0) as u16,
            speed: round_half_up(speed / 100.0 * f64::from(machine.max_speed_cips)) as u32,
            ppi,
        }
    }
}

/// Engraving resolution. The machine supports steps of whole mils, so only
/// 1000, 500, 333, 250 and 200 DPI (and coarser) exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolution {
    step: u8,
}

impl Resolution {
    /// Picks the closest resolution the machine supports.
    pub fn from_dpi(dpi: u32) -> Self {
        let step = round_half_up(1000.0 / f64::from(dpi.max(1))).clamp(1, 10);
        Resolution { step: step as u8 }
    }

    /// Distance between pixels in mils, as sent with `ESC r`.
    pub fn step(self) -> u8 {
        self.step
    }

    /// The resolution actually used, in dots per inch.
    pub fn effective_dpi(self) -> u32 {
        round_half_up(1000.0 / f64::from(self.step)) as u32
    }

    /// Mils per pixel as the driver computes it (3.003 at 333 DPI, not 3).
    pub fn scale(self) -> f64 {
        1000.0 / f64::from(self.effective_dpi())
    }
}

/// Direction in which the head engraves a scanline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Left to right.
    East,
    /// Right to left.
    West,
}

impl Direction {
    /// The letter used in the job stream.
    pub fn letter(self) -> u8 {
        match self {
            Direction::East => b'E',
            Direction::West => b'W',
        }
    }
}

/// Which directions the head engraves in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RasterDirection {
    /// Every line left to right.
    East,
    /// Every line right to left.
    West,
    /// Alternating, which halves the travel.
    #[default]
    Both,
}

/// `ESC j`: a comment that the firmware skips.
pub fn comment(text: &str) -> Vec<u8> {
    let mut body = b"\r\n<".to_vec();
    body.extend(latin1(text));
    body.extend_from_slice(b">\r\n");
    let mut out = vec![ESC, b'j'];
    push_u16(&mut out, body.len() as i64);
    out.extend(body);
    out
}

/// Encodes text as Latin-1, replacing other characters with `?`.
fn latin1(text: &str) -> impl Iterator<Item = u8> + '_ {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
}

/// Packs pixels into bytes, one bit per pixel, most significant bit first.
pub fn pack_bits(pixels: &[bool]) -> Vec<u8> {
    let mut out = vec![0u8; pixels.len().div_ceil(8)];
    for (i, &dot) in pixels.iter().enumerate() {
        if dot {
            out[i >> 3] |= 0x80 >> (i & 7);
        }
    }
    out
}

/// Stateful encoder for one job. Each method returns the bytes of one element.
#[derive(Debug, Clone)]
pub struct Encoder {
    /// The target machine.
    pub machine: Machine,
    /// Engraving resolution.
    pub resolution: Resolution,
    /// Whether to include `ESC j` comments, as the vendor driver does.
    pub comments: bool,
    /// Whether to compress scanlines when that makes them smaller.
    pub compress: bool,
    /// Speed calibration factor; 1.0 unless the machine was calibrated.
    pub speed_scale: f64,
    /// Bidirectional engraving compensation in mils (the driver's `LLTweak`).
    pub ll_tweak: i32,

    pen_is_up: bool,
    y_fine: i64,
    y_previous: i64,
    last_direction: Option<Direction>,
}

impl Encoder {
    /// Creates an encoder with the vendor driver's defaults.
    pub fn new(machine: Machine, resolution: Resolution) -> Self {
        Encoder {
            machine,
            resolution,
            comments: true,
            compress: true,
            speed_scale: 1.0,
            ll_tweak: 0,
            pen_is_up: false,
            y_fine: 0,
            y_previous: 0,
            last_direction: None,
        }
    }

    fn comment(&self, text: &str) -> Vec<u8> {
        if self.comments {
            comment(text)
        } else {
            Vec::new()
        }
    }

    fn pen_up(&mut self) -> &'static [u8] {
        if self.pen_is_up {
            b""
        } else {
            self.pen_is_up = true;
            b"PU"
        }
    }

    fn pen_down(&mut self) -> &'static [u8] {
        if self.pen_is_up {
            self.pen_is_up = false;
            b"PD"
        } else {
            b""
        }
    }

    /// Emits `PU` regardless of the tracked pen state.
    fn force_pen_up(&mut self) -> &'static [u8] {
        self.pen_is_up = false;
        self.pen_up()
    }

    /// Start of the job: padding, reset, identification, job name, HPGL setup.
    pub fn job_header(&self, name: &str, counter: u32) -> Vec<u8> {
        let mut out = vec![0u8; 1024];
        out.extend_from_slice(b"\r\n\x1bZ");
        out.extend(self.comment("JOBHEADER"));
        out.extend(self.comment(DRIVER_COPYRIGHT));
        out.extend(self.comment(DRIVER_TIMESTAMP));
        if self.machine.family > 4 {
            out.extend_from_slice(&[ESC, b'x', self.machine.machine_id]);
        }
        out.extend(job_name(name, counter));
        out.extend_from_slice(b"\r\n;IN;DF;PS0;DT~\r\n");
        out.extend_from_slice(b";SP0;");
        out
    }

    /// Start of the page: resolution and pen-up.
    pub fn page_header(&self) -> Vec<u8> {
        let mut out = self.comment("PAGEHEADER");
        out.extend_from_slice(&[ESC, b'b', 0, 1]);
        out.extend_from_slice(&[ESC, b'r', self.resolution.step()]);
        out.extend_from_slice(b"\r\n;PU;\r\n");
        out
    }

    /// Speed, power and pulse rate for the pen with this number (1..=8).
    pub fn pen_settings(&self, number: u8, pen: &Pen) -> Vec<u8> {
        let power = i64::from(pen.power) << 5;
        let mut out = self.comment(&format!(
            "PEN# {number} SPD:{} PWR:{power} PPI:{}",
            u64::from(pen.speed) * 10,
            pen.ppi
        ));
        let speed =
            round_half_up(f64::from(pen.speed) * self.speed_scale * 10.0).min(MAX_SPEED_VALUE);
        out.extend_from_slice(&[ESC, b'v']);
        push_u16(&mut out, speed);
        out.extend_from_slice(&[ESC, b'p']);
        push_u16(&mut out, power);
        out.extend_from_slice(&[ESC, b's', (pen.ppi / 10) as u8]);
        out
    }

    /// End of the page; repeats the settings of the first pen used.
    pub fn page_trailer(&self, first_pen_number: u8, first_pen: &Pen) -> Vec<u8> {
        let mut out = self.comment("PAGETRAILER");
        out.extend(self.pen_settings(first_pen_number, first_pen));
        out.extend_from_slice(b"PU;\r\n");
        out
    }

    /// End of the job.
    pub fn job_trailer(&self) -> Vec<u8> {
        let mut out = self.comment("JOBTRAILER");
        out.extend_from_slice(b"PU;\r\n\x1be");
        out
    }

    /// Makes the next bidirectional line go in `first`.
    pub fn start_bidirectional_with(&mut self, first: Direction) {
        self.last_direction = Some(match first {
            Direction::East => Direction::West,
            Direction::West => Direction::East,
        });
    }

    /// Direction for the next line that has dots.
    pub fn next_direction(&mut self, raster: RasterDirection) -> Direction {
        let direction = match raster {
            RasterDirection::East => Direction::East,
            RasterDirection::West => Direction::West,
            RasterDirection::Both => {
                if self.last_direction == Some(Direction::East) {
                    Direction::West
                } else {
                    Direction::East
                }
            }
        };
        self.last_direction = Some(direction);
        direction
    }

    /// One `ESC l` scanline.
    ///
    /// `pixels` are in travel order. For an east line `x` is the pixel column
    /// of the first pixel; for a west line it is the column after the
    /// rightmost pixel, which is where the head starts. `y` is the pixel row
    /// counted from the top of the page.
    pub fn scanline(
        &mut self,
        pixels: &[bool],
        x: i32,
        y: i32,
        direction: Direction,
        bottom_up: bool,
    ) -> Vec<u8> {
        let scale = self.resolution.scale();
        let packed = pack_bits(pixels);

        let mut xf = f64::from(x + 1) * scale;
        let mut yf = f64::from(y + 1) * scale;
        let tweak = self.ll_tweak.abs();
        let high = (tweak + 1) >> 1;
        let low = tweak - high;
        match direction {
            Direction::East => xf += f64::from(if self.ll_tweak < 0 { -high } else { high }),
            Direction::West => xf += f64::from(if self.ll_tweak > 0 { -low } else { low }),
        }
        if xf < 0.0 {
            xf = 0.0;
        }

        if self.resolution.effective_dpi().is_multiple_of(333) {
            yf = self.even_out_333(yf, bottom_up);
        }

        let x_mils = round_half_up(xf);
        let y_mils = i64::from(self.machine.bed_height_mils) - round_half_up(yf);
        let mut direction_byte = direction.letter();

        let mut payload = packed;
        let mut raw_length = None;
        if self.compress {
            let compressed = rle::compress(&payload);
            if compressed.len() + 8 < payload.len() + 6 {
                raw_length = Some(payload.len());
                payload = compressed;
                direction_byte |= 0x20;
            }
        }

        let length = payload.len() + 6 + if raw_length.is_some() { 2 } else { 0 };
        let mut out = vec![ESC, b'l'];
        push_u16(&mut out, length as i64);
        push_u16(&mut out, x_mils);
        push_u16(&mut out, y_mils);
        out.push(0);
        out.push(direction_byte);
        if let Some(raw) = raw_length {
            push_u16(&mut out, raw as i64);
        }
        out.extend(payload);
        out
    }

    /// At 333 DPI, keeps consecutive lines exactly 3 mils apart.
    fn even_out_333(&mut self, mut yf: f64, bottom_up: bool) -> f64 {
        let fine = yf * 1000.0;
        let distance = (fine - self.y_fine as f64).abs();
        self.y_fine = fine as i64;
        if (3000.0..=4000.0).contains(&distance) && self.y_previous != 0 {
            let step = if bottom_up { -3000 } else { 3000 };
            yf = (self.y_previous + step) as f64 * 0.001;
        }
        self.y_previous = (yf * 1000.0) as i64;
        yf
    }

    /// The whole vector pass: pens 1 to 8 in order, each pen's settings before
    /// its first path. Points are machine mils.
    pub fn vector_pass(
        &mut self,
        pens: &dyn Fn(u8) -> Option<Pen>,
        paths: &[(u8, Vec<(i32, i32)>)],
    ) -> Result<Vec<u8>, MissingPen> {
        let mut out = Vec::new();
        out.extend_from_slice(self.force_pen_up());
        out.extend_from_slice(self.force_pen_up());
        out.extend_from_slice(&[ESC, b'U']);
        out.extend_from_slice(&[ESC, b'r', self.resolution.step()]);
        for number in 1..=8u8 {
            let mut first = true;
            let mut previous_end: Option<(i32, i32)> = None;
            for (pen, points) in paths {
                let Some(&last) = points.last() else {
                    continue;
                };
                if *pen != number {
                    previous_end = Some(last);
                    continue;
                }
                if first {
                    let settings = pens(number).ok_or(MissingPen(number))?;
                    out.extend(self.pen_settings(number, &settings));
                    first = false;
                }
                // The driver drops a path whose points all equal the end of
                // the path before it.
                if let Some(end) = previous_end
                    && points.iter().all(|&p| p == end)
                {
                    continue;
                }
                out.extend(self.path(points));
                previous_end = Some(last);
            }
        }
        out.extend_from_slice(self.force_pen_up());
        Ok(out)
    }

    /// One path: move with the laser off, then draw through the other points.
    fn path(&mut self, points: &[(i32, i32)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(self.pen_up());
        let (x, y) = points[0];
        out.extend_from_slice(format!("PA{x},{y}").as_bytes());
        if self.pen_is_up {
            out.extend_from_slice(self.pen_down());
        } else {
            out.push(b' ');
        }
        for (i, (x, y)) in points[1..].iter().enumerate() {
            if i != 0 {
                out.push(b' ');
            }
            out.extend_from_slice(format!("{x},{y}").as_bytes());
        }
        out.extend_from_slice(self.pen_up());
        out
    }
}

/// `ESC t`: the job name shown on the panel, at most 12 characters, followed
/// by a two-digit counter.
pub fn job_name(name: &str, counter: u32) -> Vec<u8> {
    let mut out = vec![ESC, b't'];
    out.extend(latin1(name).take(12));
    out.extend_from_slice(format!("-{:02}~", counter.min(99)).as_bytes());
    out
}

/// A path uses a pen number that has no settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingPen(pub u8);

impl std::fmt::Display for MissingPen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "pen {} is used but has no settings", self.0)
    }
}

impl std::error::Error for MissingPen {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolutions_snap_to_whole_mil_steps() {
        let cases = [
            (1000, 1, 1000),
            (500, 2, 500),
            (333, 3, 333),
            (250, 4, 250),
            (200, 5, 200),
        ];
        for (dpi, step, effective) in cases {
            let r = Resolution::from_dpi(dpi);
            assert_eq!((r.step(), r.effective_dpi()), (step, effective), "{dpi}");
        }
        assert_eq!(Resolution::from_dpi(600).effective_dpi(), 500);
        assert_eq!(Resolution::from_dpi(50).step(), 10);
        assert_eq!(Resolution::from_dpi(5000).step(), 1);
    }

    #[test]
    fn percent_pen_uses_panel_units() {
        // Values confirmed on the M-300 panel: 33 % speed is 14.85 inch/s.
        let pen = Pen::from_percent(100.0, 33.0, 500, &M300);
        assert_eq!(
            pen,
            Pen {
                power: 1000,
                speed: 1485,
                ppi: 500
            }
        );
    }

    #[test]
    fn job_name_is_cut_to_twelve_characters() {
        assert_eq!(
            job_name("a-very-long-document-name", 123),
            b"\x1bta-very-long--99~"
        );
    }

    #[test]
    fn bidirectional_lines_alternate() {
        let mut e = Encoder::new(M300, Resolution::from_dpi(500));
        e.start_bidirectional_with(Direction::West);
        let got: Vec<_> = (0..3)
            .map(|_| e.next_direction(RasterDirection::Both))
            .collect();
        assert_eq!(got, [Direction::West, Direction::East, Direction::West]);
        assert_eq!(e.next_direction(RasterDirection::East), Direction::East);
    }
}
